use crate::ThreadId;
use std::sync::atomic::{AtomicUsize, Ordering};

/// How many times a waiter looks for the owner before it blocks
const OWNER_CHECKS: usize = 3;

pub(crate) struct ContentionState {
    slow_waiters: AtomicUsize,
}

pub(crate) struct SlowWaiter<'a> {
    state: &'a ContentionState,
}

impl ContentionState {
    pub(crate) const fn new() -> Self {
        Self {
            slow_waiters: AtomicUsize::new(0),
        }
    }

    pub(crate) fn register(&self) -> SlowWaiter<'_> {
        self.slow_waiters.fetch_add(1, Ordering::AcqRel);
        SlowWaiter { state: self }
    }

    pub(crate) fn has_waiters(&self) -> bool {
        self.slow_waiters.load(Ordering::Acquire) != 0
    }

    #[cfg(test)]
    pub(crate) fn waiter_count(&self) -> usize {
        self.slow_waiters.load(Ordering::Acquire)
    }
}

/// Read the current owner of a lock
///
/// # Arguments
/// * `owner` - Owner atomic of the lock (0 if there is no owner)
pub(crate) fn load_owner(owner: &AtomicUsize) -> Option<ThreadId> {
    let thread_id = owner.load(Ordering::Acquire);
    (thread_id != 0).then_some(thread_id as ThreadId)
}

/// Give a fast path owner some time to become visible
///
/// The fast path has no memory fence, so the owner and the waiter can miss each
/// other if they arrive at the same time. The waiter looks again before it blocks
/// so that the fast path stays cheap.
///
/// # Arguments
/// * `owner` - Owner atomic of the lock (0 if there is no owner)
///
/// # Returns
/// true if the owner is visible
pub(crate) fn wait_for_owner(owner: &AtomicUsize) -> bool {
    for _ in 0..OWNER_CHECKS {
        std::thread::yield_now();
        if load_owner(owner).is_some() {
            return true;
        }
    }
    false
}

impl Drop for SlowWaiter<'_> {
    fn drop(&mut self) {
        self.state.slow_waiters.fetch_sub(1, Ordering::AcqRel);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn waiter_token_balances_count() {
        let state = ContentionState::new();
        assert!(!state.has_waiters());

        {
            let _waiter = state.register();
            assert!(state.has_waiters());
            assert_eq!(state.waiter_count(), 1);
        }

        assert!(!state.has_waiters());
    }
}
