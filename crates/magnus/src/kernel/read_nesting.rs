//! Test only: counts a `Kernel::read` taken while the same thread already
//! holds one. std's lock queues new readers behind a waiting writer, so a
//! nested read deadlocks the server as soon as a commit waits between the
//! two (the 2026-12-01 outage, in `follow_up_due`).

use std::cell::Cell;

thread_local! {
    static DEPTH: Cell<u32> = const { Cell::new(0) };
    static NESTED: Cell<u32> = const { Cell::new(0) };
}

/// One read held by this thread, let go when dropped.
pub(crate) struct Held;

impl Held {
    pub(crate) fn enter() -> Self {
        DEPTH.with(|d| {
            if d.get() > 0 {
                NESTED.with(|n| n.set(n.get() + 1));
                panic!("nested Kernel::read on the same thread (AB-BA deadlock hazard with std::sync::RwLock)");
            }
            d.set(d.get() + 1);
        });
        Held
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        DEPTH.with(|d| d.set(d.get().saturating_sub(1)));
    }
}

/// The nested reads this thread took since it last asked.
pub(crate) fn take_nested() -> u32 {
    NESTED.with(|n| n.replace(0))
}
