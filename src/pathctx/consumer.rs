use std::cell::Cell;

thread_local! {
    static SANDBOXED_CONSUMER: Cell<bool> = const { Cell::new(false) };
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
