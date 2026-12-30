//! The answers a hook gives when it cannot finish: classification panicked, or took too long.
//! `HookFormat::render_failure` builds the bodies before the work starts. Every answer leaves
//! through here, so only one of them is ever written.
//! The panic payload can carry the command, so it is never written.

use std::cell::Cell;
use std::io::{self, Write};
use std::process;
use std::sync::{Mutex, MutexGuard, Once, OnceLock};
use std::time::{Duration, Instant};

use safe_chains::targets::{HOOK_DEADLINE, HookFormat, HookInput, HookResponse, ParseFault, RefusalCause};

const RECHECK_MIN_REMAINING: Duration = Duration::from_secs(2);

static DEADLINE_AT: OnceLock<Instant> = OnceLock::new();
static CRASHED: Mutex<Option<HookResponse>> = Mutex::new(None);
static TOO_SLOW: Mutex<Option<HookResponse>> = Mutex::new(None);
static ANSWERING: Mutex<bool> = Mutex::new(false);

thread_local! {
    static IN_ANSWER: Cell<bool> = const { Cell::new(false) };
}

struct InAnswerGuard;

impl InAnswerGuard {
    fn enter() -> Self {
        IN_ANSWER.with(|flag| flag.set(true));
        Self
    }
}

impl Drop for InAnswerGuard {
    fn drop(&mut self) {
        IN_ANSWER.with(|flag| flag.set(false));
    }
}

pub(crate) fn arm(format: &dyn HookFormat) {
    arm_answers(format.render_failure(RefusalCause::Crashed), format.render_failure(RefusalCause::TooSlow));
    if deadline().is_zero() {
        answer_too_slow();
    }
}

pub(crate) fn arm_exit_two() {
    let refuse = HookResponse { stdout: String::new(), exit_code: 2 };
    arm_answers(refuse.clone(), refuse);
}

fn arm_answers(crashed: HookResponse, too_slow: HookResponse) {
    static CLOCK: Once = Once::new();
    if let Ok(mut slot) = CRASHED.lock() {
        *slot = Some(crashed);
    }
    if let Ok(mut slot) = TOO_SLOW.lock() {
        *slot = Some(too_slow);
    }
    std::panic::set_hook(Box::new(exit_with_the_failure_deny));
    CLOCK.call_once(start_the_clock);
}

fn deadline() -> Duration {
    #[cfg(any(test, feature = "test-home"))]
    if let Some(ms) = std::env::var("SAFE_CHAINS_TEST_HOOK_DEADLINE_MS").ok().and_then(|v| v.parse().ok()) {
        return Duration::from_millis(ms);
    }
    HOOK_DEADLINE
}

fn start_the_clock() {
    let deadline = deadline();
    if deadline.is_zero() {
        return;
    }
    let _ = DEADLINE_AT.set(Instant::now() + deadline);
    let clock = std::thread::Builder::new().spawn(move || {
        std::thread::sleep(deadline);
        answer_too_slow();
    });
    if clock.is_err() {
        answer_too_slow();
    }
}

pub(crate) fn has_time_for_recheck() -> bool {
    DEADLINE_AT
        .get()
        .is_none_or(|end| end.saturating_duration_since(Instant::now()) >= RECHECK_MIN_REMAINING)
}

fn lock_and_write(out: &mut impl Write, body: &str) -> Option<MutexGuard<'static, bool>> {
    let Ok(mut answered) = ANSWERING.lock() else {
        return None;
    };
    if *answered {
        return None;
    }
    *answered = true;
    let _ = out.write_all(body.as_bytes());
    let _ = out.flush();
    Some(answered)
}

fn answer_with_stderr(response: &HookResponse, stderr_line: Option<&str>) -> ! {
    let _in = InAnswerGuard::enter();
    let only = lock_and_write(&mut io::stdout(), &response.stdout);
    if only.is_some()
        && let Some(line) = stderr_line
        && response.stdout.is_empty()
        && response.exit_code != 0
    {
        let _ = writeln!(io::stderr(), "{line}");
    }
    process::exit(response.exit_code);
}

fn answer_too_slow() -> ! {
    let stored = TOO_SLOW.lock().ok().and_then(|slot| slot.clone());
    let Some(response) = stored else { process::exit(2) };
    answer_with_stderr(&response, Some(RefusalCause::TooSlow.sentence()))
}

pub(crate) fn answer(response: &HookResponse) -> ! {
    answer_with_stderr(response, None)
}

fn exit_with_the_failure_deny(info: &std::panic::PanicHookInfo<'_>) {
    let _ = write_panic_notice(info);
    let _ = writeln!(io::stderr(), "{}", RefusalCause::Crashed.sentence());
    let _ = io::stderr().flush();
    let (_only, code) = write_crashed_stdout(&mut io::stdout());
    process::exit(code);
}

fn write_crashed_stdout(out: &mut impl Write) -> (Option<MutexGuard<'static, bool>>, i32) {
    if IN_ANSWER.with(Cell::get) {
        return (None, 2);
    }
    let stored = CRASHED.try_lock().ok().and_then(|slot| slot.clone());
    let (body, code) = match stored {
        Some(response) => (response.stdout, response.exit_code),
        None => (String::new(), 2),
    };
    let guard = lock_and_write(out, &body);
    (guard, code)
}

pub(crate) fn emit_abstain(format: &dyn HookFormat, reason: &str) -> ! {
    answer(&format.render_abstain(reason))
}

pub(crate) fn emit_refusal(format: &dyn HookFormat, cause: RefusalCause) -> ! {
    let response = format.render_failure(cause);
    answer_with_stderr(&response, Some(cause.sentence()))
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

fn write_panic_notice(info: &std::panic::PanicHookInfo<'_>) -> io::Result<()> {
    match info.location() {
        Some(location) => writeln!(io::stderr(), "classification panicked at {location}"),
        None => writeln!(io::stderr(), "classification panicked"),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    use safe_chains::targets::RefusalCause;

    use super::{ANSWERING, CRASHED, InAnswerGuard, write_crashed_stdout};

    struct ResetAnswering;

    impl Drop for ResetAnswering {
        fn drop(&mut self) {
            if let Ok(mut slot) = ANSWERING.lock() {
                *slot = false;
            }
        }
    }

    #[test]
    fn a_panic_during_timeout_answer_cannot_write_a_second_answer() {
        let _reset = ResetAnswering;
        let cursor = safe_chains::targets::find("cursor").expect("cursor");
        let fmt = cursor.hook_format().expect("cursor format");
        if let Ok(mut slot) = CRASHED.lock() {
            *slot = Some(fmt.render_failure(RefusalCause::Crashed));
        }

        let buf = Arc::new(Mutex::new(Vec::<u8>::new()));
        let mut guard = ANSWERING.lock().expect("hold answering lock");
        *guard = true;

        let buf_for_panic = Arc::clone(&buf);
        let handle = std::thread::spawn(move || {
            let mut local = Vec::new();
            let _ = write_crashed_stdout(&mut local);
            buf_for_panic.lock().expect("buf").extend_from_slice(&local);
        });

        std::thread::sleep(Duration::from_millis(50));
        assert!(
            buf.lock().expect("buf").is_empty(),
            "panic path wrote a second answer while timeout held ANSWERING: {}",
            String::from_utf8_lossy(&buf.lock().expect("buf"))
        );

        drop(guard);
        handle.join().expect("join panic writer");
        assert!(
            buf.lock().expect("buf").is_empty(),
            "panic path wrote a second answer after timeout answered: {}",
            String::from_utf8_lossy(&buf.lock().expect("buf"))
        );

        *ANSWERING.lock().expect("reset answering") = false;
        let mut same_thread = Vec::new();
        {
            let _in = InAnswerGuard::enter();
            let (lock, code) = write_crashed_stdout(&mut same_thread);
            assert!(lock.is_none());
            assert_eq!(code, 2);
        }
        assert!(same_thread.is_empty(), "same-thread panic during answer wrote: {}", String::from_utf8_lossy(&same_thread));

        let mut first = Vec::new();
        let (lock, code) = write_crashed_stdout(&mut first);
        assert!(lock.is_some());
        assert_eq!(code, 0);
        assert!(String::from_utf8_lossy(&first).contains("\"deny\""), "control panic must write deny");
        drop(lock);

        let mut second = Vec::new();
        let (lock, _) = write_crashed_stdout(&mut second);
        assert!(lock.is_none());
        assert!(second.is_empty(), "second write after panic wrote: {}", String::from_utf8_lossy(&second));
    }
}
