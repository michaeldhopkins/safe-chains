//! How deep `fd -x` may hold another `fd -x`.
//!
//! Each level reads the command below it several times (once per search path, once per stand-in),
//! so the work multiplies with depth and only the classification budget ended it: seconds of
//! hook time for a line of a few hundred bytes. Nobody nests fd this far on purpose.

use std::cell::Cell;

const DEEPEST: u32 = 3;

thread_local! {
    static DEPTH: Cell<u32> = const { Cell::new(0) };
}

pub(super) struct Level;

/// `None` when the command is already as deep as one may be, and the caller must refuse.
pub(super) fn enter() -> Option<Level> {
    DEPTH.with(|depth| {
        (depth.get() < DEEPEST).then(|| {
            depth.set(depth.get() + 1);
            Level
        })
    })
}

impl Drop for Level {
    fn drop(&mut self) {
        DEPTH.with(|depth| depth.set(depth.get() - 1));
    }
}
