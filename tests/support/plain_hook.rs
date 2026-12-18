//! `run_hook` for the test crates that spawn the hook from the test's own folder. Kept apart from
//! `hooks.rs` so a crate that only calls `run_hook_in` does not carry an unused helper.

pub fn run_hook(args: &[&str], stdin_payload: &str) -> (String, String, i32) {
    crate::hooks::run_hook_in(args, stdin_payload, None, None)
}
