//! The answers a hook gives when it cannot finish: classification panicked, or took too long.
//! `HookFormat::render_failure` builds the bodies before the work starts. Every answer leaves
//! through here, so only one of them is ever written.
//! The panic payload can carry the command, so it is never written.

use std::io::{self, Write};
use std::process;
use std::sync::{Mutex, Once};
use std::time::Duration;

use safe_chains::targets::{HookFormat, HookInput, HookResponse, ParseFault, RefusalCause};

/// How long a hook may take. Setup gives Cursor's entry 30 seconds, and a harness may run a command
/// whose hook timed out, so the refusal has to be written well before that on a loaded machine.
const DEADLINE: Duration = Duration::from_secs(10);

static CRASHED: Mutex<Option<HookResponse>> = Mutex::new(None);
static TOO_SLOW: Mutex<Option<HookResponse>> = Mutex::new(None);
/// Held from the first byte of an answer until the process exits.
static ANSWERING: Mutex<()> = Mutex::new(());

/// Store what to say if this hook cannot finish in `format`, and start the clock on the first call.
pub(crate) fn arm(format: &dyn HookFormat) {
    static CLOCK: Once = Once::new();
    if let Ok(mut slot) = CRASHED.lock() {
        *slot = Some(format.render_failure(RefusalCause::Crashed));
    }
    if let Ok(mut slot) = TOO_SLOW.lock() {
        *slot = Some(format.render_failure(RefusalCause::TooSlow));
    }
    std::panic::set_hook(Box::new(exit_with_the_failure_deny));
    CLOCK.call_once(start_the_clock);
}

fn deadline() -> Duration {
    #[cfg(any(test, feature = "test-home"))]
    if let Some(ms) = std::env::var("SAFE_CHAINS_TEST_HOOK_DEADLINE_MS").ok().and_then(|v| v.parse().ok()) {
        return Duration::from_millis(ms);
    }
    DEADLINE
}

fn start_the_clock() {
    let deadline = deadline();
    if deadline.is_zero() {
        answer_too_slow();
    }
    let clock = std::thread::Builder::new().spawn(move || {
        std::thread::sleep(deadline);
        answer_too_slow();
    });
    // Without a clock nothing bounds the answer, so this is already too slow.
    if clock.is_err() {
        answer_too_slow();
    }
}

fn answer_too_slow() -> ! {
    let stored = TOO_SLOW.lock().ok().and_then(|slot| slot.clone());
    let Some(response) = stored else { process::exit(2) };
    if response.stdout.is_empty() {
        eprintln!("{}", RefusalCause::TooSlow.sentence());
    }
    answer(&response)
}

/// Write a hook's answer and exit.
pub(crate) fn answer(response: &HookResponse) -> ! {
    let _only = ANSWERING.lock();
    let _ = io::stdout().write_all(response.stdout.as_bytes());
    let _ = io::stdout().flush();
    process::exit(response.exit_code);
}

fn exit_with_the_failure_deny(info: &std::panic::PanicHookInfo<'_>) {
    let _ = write_panic_notice(info);
    let _ = writeln!(io::stderr(), "{}", RefusalCause::Crashed.sentence());
    let _ = io::stderr().flush();
    let stored = CRASHED.try_lock().ok().and_then(|slot| slot.clone());
    if let Some(response) = stored {
        let _ = io::stdout().write_all(response.stdout.as_bytes());
        let _ = io::stdout().flush();
        process::exit(response.exit_code);
    }
    process::exit(2);
}

pub(crate) fn emit_abstain(format: &dyn HookFormat, reason: &str) -> ! {
    answer(&format.render_abstain(reason))
}

pub(crate) fn emit_refusal(format: &dyn HookFormat, cause: RefusalCause) -> ! {
    let response = format.render_failure(cause);
    if response.stdout.is_empty() {
        eprintln!("{}", cause.sentence());
    }
    answer(&response)
}

pub(crate) fn parsed_or_refuse(format: &dyn HookFormat, buf: &str) -> HookInput {
    match format.parse_input(buf) {
        Ok(input) => input,
        Err(err) => match err.fault {
            ParseFault::Unplaceable => emit_refusal(format, RefusalCause::Unplaceable),
            ParseFault::Unparseable | ParseFault::UnknownEvent => emit_refusal(format, RefusalCause::Unreadable),
            ParseFault::ForeignTool | ParseFault::Declined => process::exit(0),
        },
    }
}

/// A fixed line plus the source location. The payload is omitted: it can carry the command.
fn write_panic_notice(info: &std::panic::PanicHookInfo<'_>) -> io::Result<()> {
    match info.location() {
        Some(location) => writeln!(io::stderr(), "classification panicked at {location}"),
        None => writeln!(io::stderr(), "classification panicked"),
    }
}
