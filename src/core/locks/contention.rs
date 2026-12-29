use crate::ThreadId;
use parking_lot::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

/// How many times a waiter looks for the owner before it blocks
const OWNER_CHECKS: usize = 3;

/// How many times a blocking operation tries again before it uses the detector
const SPIN_ATTEMPTS: u32 = 10;
/// The first attempts only pause the CPU, the others let another thread run
const PAUSE_ATTEMPTS: u32 = 3;

static SPIN_ENABLED: AtomicBool = AtomicBool::new(false);

/// Choose if blocking operations try again before they use the detector
pub(crate) fn set_spin(enabled: bool) {
    SPIN_ENABLED.store(enabled, Ordering::Relaxed);
}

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

/// Try to acquire a lock, wait a little if it is not free and the spin is enabled
///
/// Most locks are held for a short time. Trying again is much cheaper than
/// registering a wait in the detector. Only blocking operations should use this.
///
/// # Arguments
/// * `try_acquire` - Function that tries to acquire the physical lock
#[inline]
pub(crate) fn try_with_spin<T>(try_acquire: impl Fn() -> Option<T>) -> Option<T> {
    try_acquire().or_else(|| {
        if SPIN_ENABLED.load(Ordering::Relaxed) {
            spin(try_acquire)
        } else {
            None
        }
    })
}

#[cold]
fn spin<T>(try_acquire: impl Fn() -> Option<T>) -> Option<T> {
    (1..=SPIN_ATTEMPTS).find_map(|attempt| {
        if attempt <= PAUSE_ATTEMPTS {
            for _ in 0..1 << attempt {
                std::hint::spin_loop();
            }
        } else {
            std::thread::yield_now();
        }
        try_acquire()
    })
}

/// How many readers of a lock can be tracked without a mutex
const READER_SLOTS: usize = 8;

/// Threads that currently read a lock
///
/// Every RwLock keeps its own readers so that reads of different locks don't wait
/// for each other. The detector takes a copy when somebody has to wait.
///
/// A waiter registers its contention first and then looks here, readers do the
/// opposite. Both sides use read-modify-write operations on the same slot, so at
/// least one of them always sees the other.
#[derive(Default)]
pub(crate) struct ActiveReaders {
    /// Thread ID of a read guard in each slot (0 if empty)
    slots: [AtomicUsize; READER_SLOTS],
    /// Used only if all slots are full
    overflow: Mutex<Vec<ThreadId>>,
}

impl ActiveReaders {
    /// Add a read guard of a thread
    ///
    /// # Returns
    /// Slot of the guard, must be given back to `remove`
    pub(crate) fn add(&self, thread_id: ThreadId) -> usize {
        // Threads start from different slots to not disturb each other
        for offset in 0..READER_SLOTS {
            let slot = (thread_id + offset) % READER_SLOTS;
            if self.slots[slot]
                .compare_exchange(0, thread_id, Ordering::AcqRel, Ordering::Relaxed)
                .is_ok()
            {
                return slot;
            }
        }
        self.overflow.lock().push(thread_id);
        READER_SLOTS
    }

    /// Remove a read guard of a thread
    pub(crate) fn remove(&self, thread_id: ThreadId, slot: usize) {
        if slot < READER_SLOTS {
            self.slots[slot].swap(0, Ordering::AcqRel);
            return;
        }

        let mut overflow = self.overflow.lock();
        if let Some(index) = overflow.iter().position(|&reader| reader == thread_id) {
            overflow.swap_remove(index);
        }
    }

    /// Get the thread of each read guard
    pub(crate) fn to_vec(&self) -> Vec<ThreadId> {
        self.slots
            .iter()
            .map(|slot| slot.fetch_add(0, Ordering::AcqRel))
            .filter(|&thread_id| thread_id != 0)
            .chain(self.overflow.lock().iter().copied())
            .collect()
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

/// Check if a lock has another owner than the one seen while registering the wait
///
/// The fast path has no memory fence, so the owner and the waiter can miss each
/// other if they arrive at the same time. The waiter looks again before it blocks
/// so that the fast path stays cheap.
///
/// # Arguments
/// * `owner` - Owner atomic of the lock (0 if there is no owner)
/// * `seen_owner` - Owner used to register the wait
///
/// # Returns
/// true if the detector must be updated
pub(crate) fn is_owner_changed(owner: &AtomicUsize, seen_owner: Option<ThreadId>) -> bool {
    if seen_owner.is_some() {
        return load_owner(owner) != seen_owner;
    }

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

    #[test]
    fn readers_are_listed_until_their_last_guard() {
        let readers = ActiveReaders::default();
        let first = readers.add(1);
        let second = readers.add(1);

        readers.remove(1, first);
        assert_eq!(readers.to_vec(), vec![1]);

        readers.remove(1, second);
        assert!(readers.to_vec().is_empty());
    }

    #[test]
    fn readers_are_tracked_after_slots_are_full() {
        let readers = ActiveReaders::default();
        let threads: Vec<_> = (1..=READER_SLOTS + 2).collect();
        let guards: Vec<_> = threads.iter().map(|&id| (id, readers.add(id))).collect();

        let mut listed = readers.to_vec();
        listed.sort_unstable();
        assert_eq!(listed, threads);

        for (thread_id, slot) in guards {
            readers.remove(thread_id, slot);
        }
        assert!(readers.to_vec().is_empty());
    }

    #[test]
    fn spin_stops_when_lock_is_acquired_or_attempts_are_over() {
        let attempts = std::cell::Cell::new(0);
        let acquire_at = |target| {
            attempts.set(0);
            spin(|| {
                attempts.set(attempts.get() + 1);
                (attempts.get() == target).then_some(())
            })
        };

        assert!(acquire_at(1).is_some());
        assert_eq!(attempts.get(), 1);
        assert!(acquire_at(5).is_some());
        assert_eq!(attempts.get(), 5);
        assert!(acquire_at(u32::MAX).is_none());
        assert_eq!(attempts.get(), SPIN_ATTEMPTS);
    }

    #[test]
    fn locks_are_tried_once_by_default() {
        let attempts = std::cell::Cell::new(0);
        let result: Option<()> = try_with_spin(|| {
            attempts.set(attempts.get() + 1);
            None
        });

        assert!(result.is_none());
        assert_eq!(attempts.get(), 1);
    }
}
