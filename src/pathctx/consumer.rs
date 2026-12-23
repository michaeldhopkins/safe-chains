use std::cell::Cell;

thread_local! {
    static SANDBOXED_CONSUMER: Cell<bool> = const { Cell::new(false) };
    static CLAUDE_UID: Cell<Option<u32>> = const { Cell::new(None) };
}

/// Marks the evaluation as serving a consumer whose commands run inside a sandbox the owner built
/// (the runner passes `hook grok --sandboxed`; the bare `hook grok` that `--setup` installs is not one).
/// Only `hook_cli` calls it. Only such a consumer may be told that a folder under `repository_roots` is safe
/// to open with git or jj: an unsandboxed one (Claude Code's hook, the plain CLI) would run the
/// repository's own configuration with the owner's rights. Off by default and restored on drop.
#[must_use]
#[doc(hidden)]
pub fn enter_sandboxed_consumer() -> SandboxedConsumerGuard {
    SandboxedConsumerGuard(SANDBOXED_CONSUMER.with(|c| c.replace(true)))
}

#[doc(hidden)]
pub struct SandboxedConsumerGuard(bool);

impl Drop for SandboxedConsumerGuard {
    fn drop(&mut self) {
        SANDBOXED_CONSUMER.with(|c| c.set(self.0));
    }
}

pub(crate) fn consumer_is_sandboxed() -> bool {
    SANDBOXED_CONSUMER.with(Cell::get)
}

/// Marks the evaluation as serving Claude Code, whose scratchpad is named by this process's uid and a
/// tag of the session id. Off by default, so no other harness gets that rule, and restored on drop.
#[must_use]
#[doc(hidden)]
pub fn enter_claude_harness() -> ClaudeHarnessGuard {
    enter_claude_harness_as(own_uid())
}

pub(crate) fn enter_claude_harness_as(uid: Option<u32>) -> ClaudeHarnessGuard {
    ClaudeHarnessGuard(CLAUDE_UID.with(|c| c.replace(uid)))
}

#[doc(hidden)]
pub struct ClaudeHarnessGuard(Option<u32>);

impl Drop for ClaudeHarnessGuard {
    fn drop(&mut self) {
        CLAUDE_UID.with(|c| c.set(self.0));
    }
}

pub(crate) fn claude_uid() -> Option<u32> {
    CLAUDE_UID.with(Cell::get)
}

#[cfg(unix)]
fn own_uid() -> Option<u32> {
    Some(rustix::process::getuid().as_raw())
}

#[cfg(not(unix))]
fn own_uid() -> Option<u32> {
    None
}
