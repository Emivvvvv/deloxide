//! A tracked reader-writer lock for deadlock detection
//!
//! This RwLock provides the same interface as a standard reader-writer lock
//! but augments all lock/unlock operations with tracking for deadlock detection.
//! It is a drop-in replacement for std::sync::RwLock that enables advanced deadlock analysis.
//! # Example
//!
//! ```rust
//! use deloxide::RwLock;
//! use std::sync::Arc;
//! use std::thread;
//!
//! let lock = Arc::new(RwLock::new(10));
//! let lock_clone = Arc::clone(&lock);
//!
//! thread::spawn(move || {
//!     let data = lock_clone.read();
//!     println!("Read: {}", *data);
//! });
//!
//! let mut data = lock.write();
//! *data += 1;
//! ```

use crate::core::detector;
use crate::core::locks::{
    NEXT_LOCK_ID,
    contention::{ActiveReaders, ContentionState, is_owner_changed, load_owner, try_with_spin},
};

use crate::core::stress::ReleaseYield;
use crate::core::types::{LockId, ThreadId, get_current_thread_id};
#[cfg(feature = "logging-and-visualization")]
use crate::core::{Events, logger};
use parking_lot::{
    RwLock as ParkingLotRwLock, RwLockReadGuard as ParkingLotReadGuard,
    RwLockWriteGuard as ParkingLotWriteGuard,
};
use std::ops::{Deref, DerefMut};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

/// First and longest interval between the checks of a blocked reader
///
/// The longest one is only for a lock that stays with the same owner.
const FIRST_READ_RECHECK: Duration = Duration::from_millis(10);
const MAX_READ_RECHECK: Duration = Duration::from_secs(1);
/// How much longer we wait after each check that sees another writer
const READ_RECHECK_GROWTH: u32 = 4;

/// A wrapper around a reader-writer lock that tracks operations for deadlock detection
///
/// The RwLock provides the same API as a standard reader-writer lock
/// but also notifies the detector on lock/unlock operations.
///
pub struct RwLock<T> {
    /// Unique identifier for this lock
    id: LockId,
    /// The wrapped RwLock
    inner: ParkingLotRwLock<T>,
    /// Thread that created this lock
    creator_thread_id: ThreadId,
    /// Tracks the thread ID of a WRITER using AtomicUsize. 0 if no writer.
    writer_owner: AtomicUsize,
    /// Threads that hold a read guard of this lock
    readers: ActiveReaders,
    /// Number of blocking slow-path operations that may depend on this lock.
    contention: ContentionState,
}

/// Guard for a shared (read) lock, reports release when dropped
pub struct RwLockReadGuard<'a, T> {
    thread_id: ThreadId,
    lock_id: LockId,
    guard: ParkingLotReadGuard<'a, T>,
    /// Readers of the lock, we remove ourselves on drop
    readers: &'a ActiveReaders,
    /// Our slot in the readers
    reader_slot: usize,
    /// Whether this lock acquisition was tracked by the global detector
    tracked_globally: bool,
    contention: &'a ContentionState,
    /// Yields after the release in stress testing, must be the last field
    _release_yield: ReleaseYield,
}

/// Guard for an exclusive (write) lock, reports release when dropped
pub struct RwLockWriteGuard<'a, T> {
    thread_id: ThreadId,
    lock_id: LockId,
    guard: ParkingLotWriteGuard<'a, T>,
    /// Reference to the owner atomic to clear it on drop
    owner_atomic: &'a AtomicUsize,
    /// Whether this lock acquisition was tracked by the global detector
    tracked_globally: bool,
    contention: &'a ContentionState,
    /// Yields after the release in stress testing, must be the last field
    _release_yield: ReleaseYield,
}

impl<T> RwLock<T> {
    /// Create a new tracked RwLock with a unique ID
    ///
    /// # Arguments
    /// * `value` - The initial value to store in the lock
    ///
    /// # Returns
    /// A new RwLock wrapping the provided value
    ///
    /// # Example
    ///
    /// ```rust
    /// use deloxide::RwLock;
    /// let lock = RwLock::new(42);
    /// ```
    pub fn new(value: T) -> Self {
        let id = NEXT_LOCK_ID.fetch_add(1, Ordering::SeqCst);
        let creator_thread_id = get_current_thread_id();
        detector::rwlock::create_rwlock(id, Some(creator_thread_id));
        RwLock {
            id,
            inner: ParkingLotRwLock::new(value),
            creator_thread_id,
            writer_owner: AtomicUsize::new(0),
            readers: ActiveReaders::default(),
            contention: ContentionState::new(),
        }
    }

    /// Get the unique ID of this lock
    pub fn id(&self) -> LockId {
        self.id
    }

    /// Get the creator thread ID
    pub fn creator_thread_id(&self) -> ThreadId {
        self.creator_thread_id
    }

    /// Acquire a shared (read) lock, tracking the attempt and acquisition
    ///
    /// Uses a contention handshake and physical recheck to narrow races between
    /// detector updates and physical acquisition.
    ///
    /// # Returns
    /// A guard which releases the lock when dropped
    pub fn read(&self) -> RwLockReadGuard<'_, T> {
        let thread_id = get_current_thread_id();

        #[cfg(feature = "lock-order-graph")]
        detector::rwlock::check_read_order(thread_id, self.id);

        if let Some(guard) =
            self.try_acquire_read(thread_id, || try_with_spin(|| self.inner.try_read()))
        {
            return guard;
        }

        let slow_waiter = self.contention.register();
        let mut owner_hint = None;
        let (rechecked_guard, deadlock_info) = detector::rwlock::acquire_read_slow_with_recheck(
            thread_id,
            self.id,
            || {
                let guard = self.inner.try_read()?;
                Some((guard, self.readers.add(thread_id)))
            },
            || self.readers.to_vec(),
            || {
                owner_hint = load_owner(&self.writer_owner);
                owner_hint
            },
            &self.writer_owner,
        );
        let mut is_deadlocked = deadlock_info.is_some();
        if let Some(info) = deadlock_info {
            detector::deadlock_handling::process_deadlock(info);
        }
        let (guard, reader_slot) = if let Some(acquired) = rechecked_guard {
            acquired
        } else {
            if is_owner_changed(&self.writer_owner, owner_hint) {
                is_deadlocked |= self.recheck_read(thread_id);
            }
            let guard = self.block_on_read(thread_id, is_deadlocked);
            let mut reader_slot = 0;
            // Nobody should see us as a reader while we still look blocked
            detector::rwlock::complete_read(thread_id, self.id, || {
                reader_slot = self.readers.add(thread_id);
                self.readers.to_vec()
            });
            (guard, reader_slot)
        };
        drop(slow_waiter);

        self.read_guard(thread_id, guard, reader_slot, true)
    }

    /// Try to take the read lock and add us to its readers
    ///
    /// The detector is only used when somebody waits for this lock.
    ///
    /// # Arguments
    /// * `thread_id` - ID of the thread attempting to acquire the read lock
    /// * `try_read` - Function that tries to acquire the physical lock
    fn try_acquire_read<'a>(
        &'a self,
        thread_id: ThreadId,
        try_read: impl FnOnce() -> Option<ParkingLotReadGuard<'a, T>>,
    ) -> Option<RwLockReadGuard<'a, T>> {
        #[cfg(feature = "logging-and-visualization")]
        if logger::LOGGING_ENABLED.load(Ordering::Relaxed) {
            logger::log_interaction_event(thread_id, self.id, Events::RwReadAttempt);
        }

        let guard = try_read()?;
        let reader_slot = self.readers.add(thread_id);
        let tracked_globally = cfg!(feature = "lock-order-graph") || self.contention.has_waiters();

        if tracked_globally {
            detector::rwlock::complete_read(thread_id, self.id, || self.readers.to_vec());
        } else {
            #[cfg(feature = "logging-and-visualization")]
            if logger::LOGGING_ENABLED.load(Ordering::Relaxed) {
                logger::log_interaction_event(thread_id, self.id, Events::RwReadAcquired);
            }
        }

        Some(self.read_guard(thread_id, guard, reader_slot, tracked_globally))
    }

    /// Create the guard of an acquired read lock
    fn read_guard<'a>(
        &'a self,
        thread_id: ThreadId,
        guard: ParkingLotReadGuard<'a, T>,
        reader_slot: usize,
        tracked_globally: bool,
    ) -> RwLockReadGuard<'a, T> {
        RwLockReadGuard {
            thread_id,
            lock_id: self.id,
            guard,
            readers: &self.readers,
            reader_slot,
            tracked_globally,
            contention: &self.contention,
            _release_yield: ReleaseYield,
        }
    }

    /// Block until the read lock is acquired
    ///
    /// A waiting writer can block us without being the owner and nobody tells us
    /// when that happens. So we check it ourselves until a deadlock is reported.
    ///
    /// Each check moves us to the end of the lock's queue. If the writers keep
    /// changing, we wait longer before the next one, otherwise our turn never comes.
    fn block_on_read(
        &self,
        thread_id: ThreadId,
        mut is_deadlocked: bool,
    ) -> ParkingLotReadGuard<'_, T> {
        let mut interval = FIRST_READ_RECHECK;
        let mut last_writer = load_owner(&self.writer_owner);
        while !is_deadlocked {
            if let Some(guard) = self.inner.try_read_for(interval) {
                return guard;
            }
            is_deadlocked = self.recheck_read(thread_id);

            let writer = load_owner(&self.writer_owner);
            if writer != last_writer {
                interval *= READ_RECHECK_GROWTH;
                last_writer = writer;
            } else if interval < MAX_READ_RECHECK {
                interval = (interval * 2).min(MAX_READ_RECHECK);
            }
        }
        self.inner.read()
    }

    /// Update the detector about what blocks our read
    fn recheck_read(&self, thread_id: ThreadId) -> bool {
        detector::rwlock::recheck_read(
            thread_id,
            self.id,
            || self.inner.try_read().is_none(),
            || self.readers.to_vec(),
            || load_owner(&self.writer_owner),
        )
    }

    /// Acquire an exclusive (write) lock, tracking the attempt and acquisition
    ///
    /// Uses a contention handshake and physical recheck to narrow races between
    /// detector updates and physical acquisition.
    ///
    /// # Returns
    /// A guard which releases the lock when dropped
    pub fn write(&self) -> RwLockWriteGuard<'_, T> {
        let thread_id = get_current_thread_id();
        let tid_usize = thread_id as usize;

        // Optimistic Fast Path (Writer) - Disabled during stress testing
        #[cfg(not(feature = "stress-test"))]
        if let Some(guard) = try_with_spin(|| self.inner.try_write()) {
            self.writer_owner.store(tid_usize, Ordering::Release);
            let tracked_globally =
                cfg!(feature = "lock-order-graph") || self.contention.has_waiters();

            #[cfg(feature = "logging-and-visualization")]
            {
                if logger::LOGGING_ENABLED.load(Ordering::Relaxed) {
                    logger::log_interaction_event(thread_id, self.id, Events::RwWriteAttempt);
                }
            }

            if tracked_globally {
                detector::rwlock::complete_write(thread_id, self.id);
            }

            // Detector already logs the acquisitions it tracks
            #[cfg(feature = "logging-and-visualization")]
            {
                if !tracked_globally && logger::LOGGING_ENABLED.load(Ordering::Relaxed) {
                    logger::log_interaction_event(thread_id, self.id, Events::RwWriteAcquired);
                }
            }

            return RwLockWriteGuard {
                thread_id,
                lock_id: self.id,
                guard,
                owner_atomic: &self.writer_owner,
                tracked_globally,
                contention: &self.contention,
                _release_yield: ReleaseYield,
            };
        }

        let slow_waiter = self.contention.register();
        let mut owner_hint = None;
        let (rechecked_guard, deadlocks) = detector::rwlock::acquire_write_slow_with_recheck(
            thread_id,
            self.id,
            || {
                // Must be visible before other waiters can look for the owner
                let guard = self.inner.try_write()?;
                self.writer_owner.store(tid_usize, Ordering::Release);
                Some(guard)
            },
            || self.readers.to_vec(),
            || {
                owner_hint = load_owner(&self.writer_owner);
                owner_hint
            },
            &self.writer_owner,
        );

        for info in deadlocks {
            detector::deadlock_handling::process_deadlock(info);
        }

        if let Some(guard) = rechecked_guard {
            drop(slow_waiter);
            return RwLockWriteGuard {
                thread_id,
                lock_id: self.id,
                guard,
                owner_atomic: &self.writer_owner,
                tracked_globally: true,
                contention: &self.contention,
                _release_yield: ReleaseYield,
            };
        }

        if is_owner_changed(&self.writer_owner, owner_hint) {
            detector::recheck_wait(thread_id, || load_owner(&self.writer_owner));
        }

        let guard = self.inner.write();
        detector::rwlock::record_write(thread_id, self.id, || {
            self.writer_owner.store(tid_usize, Ordering::Release);
        });
        drop(slow_waiter);

        RwLockWriteGuard {
            thread_id,
            lock_id: self.id,
            guard,
            owner_atomic: &self.writer_owner,
            tracked_globally: true,
            contention: &self.contention,
            _release_yield: ReleaseYield,
        }
    }

    /// Try to acquire a shared (read) lock, tracking the attempt
    pub fn try_read(&self) -> Option<RwLockReadGuard<'_, T>> {
        self.try_acquire_read(get_current_thread_id(), || self.inner.try_read())
    }

    /// Try to acquire an exclusive (write) lock, tracking the attempt
    ///
    /// Uses atomic detection to ensure deadlock detection and acquisition
    /// happen together.
    pub fn try_write(&self) -> Option<RwLockWriteGuard<'_, T>> {
        let thread_id = get_current_thread_id();

        if let Some(guard) = self.inner.try_write() {
            self.writer_owner
                .store(thread_id as usize, Ordering::Release);
            let tracked_globally =
                cfg!(feature = "lock-order-graph") || self.contention.has_waiters();

            #[cfg(feature = "logging-and-visualization")]
            {
                if logger::LOGGING_ENABLED.load(Ordering::Relaxed) {
                    logger::log_interaction_event(thread_id, self.id, Events::RwWriteAttempt);
                }
            }

            if tracked_globally {
                detector::rwlock::record_write(thread_id, self.id, || {});
            }

            // Detector already logs the acquisitions it tracks
            #[cfg(feature = "logging-and-visualization")]
            {
                if !tracked_globally && logger::LOGGING_ENABLED.load(Ordering::Relaxed) {
                    logger::log_interaction_event(thread_id, self.id, Events::RwWriteAcquired);
                }
            }

            Some(RwLockWriteGuard {
                thread_id,
                lock_id: self.id,
                guard,
                owner_atomic: &self.writer_owner,
                tracked_globally,
                contention: &self.contention,
                _release_yield: ReleaseYield,
            })
        } else {
            None
        }
    }

    /// Check the physical lock without changing the detector state
    #[cfg(all(test, feature = "stress-test"))]
    pub(crate) fn is_free(&self) -> bool {
        self.inner.try_write().is_some()
    }

    /// Consumes this RwLock, returning the underlying data
    ///
    /// # Example
    ///
    /// ```rust
    /// use deloxide::RwLock;
    ///
    /// let lock = RwLock::new(String::from("hello"));
    /// let s = lock.into_inner();
    /// assert_eq!(s, "hello");
    /// ```
    pub fn into_inner(self) -> T
    where
        T: Sized,
    {
        // We need to prevent Drop from running since we're manually extracting the value
        // First, manually drop the detector tracking
        detector::rwlock::destroy_rwlock(self.id);

        // Use ManuallyDrop to prevent the automatic Drop implementation
        let rwlock = std::mem::ManuallyDrop::new(self);

        // Safety: We're taking ownership and preventing double-drop
        drop(unsafe { std::ptr::read(&rwlock.readers) });
        unsafe { std::ptr::read(&rwlock.inner) }.into_inner()
    }

    /// Returns a mutable reference to the underlying data
    ///
    /// Since this call borrows the RwLock mutably, no actual locking needs to
    /// take place – the mutable borrow statically guarantees no locks exist.
    ///
    /// # Example
    ///
    /// ```rust
    /// use deloxide::RwLock;
    ///
    /// let mut lock = RwLock::new(0);
    /// *lock.get_mut() = 10;
    /// assert_eq!(*lock.read(), 10);
    /// ```
    pub fn get_mut(&mut self) -> &mut T {
        self.inner.get_mut()
    }
}

impl<T> Drop for RwLock<T> {
    fn drop(&mut self) {
        detector::rwlock::destroy_rwlock(self.id);
    }
}

// --- Guard Implementations ---

impl<'a, T> Deref for RwLockReadGuard<'a, T> {
    type Target = T;
    fn deref(&self) -> &Self::Target {
        self.guard.deref()
    }
}
impl<'a, T> Drop for RwLockReadGuard<'a, T> {
    fn drop(&mut self) {
        // 1. Remove us from the readers
        self.readers.remove(self.thread_id, self.reader_slot);

        // 2. Report release (detector and/or logger)
        if self.tracked_globally || self.contention.has_waiters() {
            detector::rwlock::release_read(self.thread_id, self.lock_id, || self.readers.to_vec());
        } else {
            #[cfg(feature = "logging-and-visualization")]
            if logger::LOGGING_ENABLED.load(Ordering::Relaxed) {
                logger::log_interaction_event(self.thread_id, self.lock_id, Events::RwReadReleased);
            }
        }
    }
}

impl<'a, T> Deref for RwLockWriteGuard<'a, T> {
    type Target = T;
    fn deref(&self) -> &Self::Target {
        self.guard.deref()
    }
}
impl<'a, T> DerefMut for RwLockWriteGuard<'a, T> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        self.guard.deref_mut()
    }
}
impl<'a, T> Drop for RwLockWriteGuard<'a, T> {
    fn drop(&mut self) {
        // 1. Clear local ownership
        self.owner_atomic.store(0, Ordering::Release);

        // 2. Report release (detector and/or logger)
        if self.tracked_globally || self.contention.has_waiters() {
            detector::rwlock::release_write(self.thread_id, self.lock_id);
        } else {
            #[cfg(feature = "logging-and-visualization")]
            if logger::LOGGING_ENABLED.load(Ordering::Relaxed) {
                logger::log_interaction_event(
                    self.thread_id,
                    self.lock_id,
                    Events::RwWriteReleased,
                );
            }
        }
    }
}

// Trait implementations for better compatibility with std

impl<T: Default> Default for RwLock<T> {
    /// Creates a new `RwLock<T>`, with the Default value for T
    fn default() -> RwLock<T> {
        RwLock::new(Default::default())
    }
}

impl<T> From<T> for RwLock<T> {
    /// Creates a new instance of an `RwLock<T>` which is unlocked
    /// This is equivalent to RwLock::new
    fn from(t: T) -> Self {
        RwLock::new(t)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, mpsc};
    use std::time::{Duration, Instant};

    #[test]
    fn blocking_reader_wait_is_visible_while_fast_writer_holds_lock() {
        let lock = Arc::new(RwLock::new(()));
        let writer = lock.write();
        let reader_lock = Arc::clone(&lock);
        let (acquired_tx, acquired_rx) = mpsc::channel();

        let reader = std::thread::spawn(move || {
            let _guard = reader_lock.read();
            acquired_tx.send(()).unwrap();
        });

        let deadline = Instant::now() + Duration::from_secs(1);
        while !lock.contention.has_waiters() && Instant::now() < deadline {
            std::thread::yield_now();
        }
        assert!(lock.contention.has_waiters());

        drop(writer);
        acquired_rx.recv_timeout(Duration::from_secs(1)).unwrap();
        reader.join().unwrap();
        assert!(!lock.contention.has_waiters());
    }
}
