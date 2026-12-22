//! Stores the refusal a classification panic unwinds into.
//! `HookFormat::render_failure` builds the body. This writes it when the process panics.
//! The panic payload can carry the command, so it is never written.

use std::io::{self, Read, Write};
use std::process;
use std::sync::Mutex;

use safe_chains::targets::{HookFormat, HookInput, HookResponse, ParseFault, RefusalCause};

struct StoredDeny {
    stdout: String,
    exit_code: i32,
}

static FAILURE_DENY: Mutex<Option<StoredDeny>> = Mutex::new(None);

pub(crate) fn arm(response: HookResponse) {
    if let Ok(mut slot) = FAILURE_DENY.lock() {
        *slot = Some(StoredDeny { stdout: response.stdout, exit_code: response.exit_code });
    }
    std::panic::set_hook(Box::new(exit_with_the_failure_deny));
}

fn exit_with_the_failure_deny(info: &std::panic::PanicHookInfo<'_>) {
    let _ = write_panic_notice(info);
    let _ = writeln!(io::stderr(), "{}", RefusalCause::Crashed.sentence());
    let _ = io::stderr().flush();
    let stored = FAILURE_DENY
        .try_lock()
        .ok()
        .and_then(|slot| slot.as_ref().map(|deny| (deny.stdout.clone(), deny.exit_code)));
    if let Some((stdout, code)) = stored {
        let _ = io::stdout().write_all(stdout.as_bytes());
        let _ = io::stdout().flush();
        process::exit(code);
    }
    process::exit(2);
}

/// Stdin as text. Bytes that are not UTF-8 cannot be an envelope. With a format, that is the
/// shared unreadable refusal. Print-cwd has no format and exits quietly.
pub(crate) fn read_stdin(format: Option<&dyn HookFormat>) -> String {
    let mut bytes = Vec::new();
    let read = io::stdin().read_to_end(&mut bytes);
    match (read, String::from_utf8(bytes)) {
        (Ok(_), Ok(text)) => text,
        (_, _) => match format {
            Some(format) => emit_refusal(format, RefusalCause::Unreadable),
            None => process::exit(0),
        },
    }
}

pub(crate) fn emit_abstain(format: &dyn HookFormat, reason: &str) -> ! {
    let response = format.render_abstain(reason);
    let _ = io::stdout().write_all(response.stdout.as_bytes());
    process::exit(response.exit_code);
}

pub(crate) fn emit_refusal(format: &dyn HookFormat, cause: RefusalCause) -> ! {
    let response = format.render_failure(cause);
    if response.stdout.is_empty() {
        eprintln!("{}", cause.sentence());
    }
    let _ = io::stdout().write_all(response.stdout.as_bytes());
    process::exit(response.exit_code);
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
