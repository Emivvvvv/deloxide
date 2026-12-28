//! RwLock tracking and integration with the Deloxide detector
//!
//! This module defines all the RwLock-related hooks and Detector methods needed for
//! deadlock detection and logging of RwLock operations (read and write).

use crate::core::detector::GLOBAL_DETECTOR;
use crate::core::detector::deadlock_handling;
#[cfg(feature = "lock-order-graph")]
use crate::core::graph::LockMode;
use crate::core::logger;
#[cfg(feature = "stress-test")]
use crate::core::stress::{self, StressMode};
use crate::core::types::DeadlockInfo;
use crate::core::{Detector, Events, WaitIntent, WaitMode, get_current_thread_id};
use crate::{LockId, ThreadId};
use std::sync::atomic::AtomicUsize;
#[cfg(feature = "stress-test")]
use std::thread;
impl Detector {
    /// Register an RwLock creation
    ///
    /// # Arguments
    /// * `lock_id` - ID of the created RwLock
    /// * `creator_id` - Optional ID of the thread that created this RwLock
    pub fn create_rwlock(&mut self, lock_id: LockId, creator_id: Option<ThreadId>) {
        let creator = creator_id.unwrap_or_else(get_current_thread_id);
        logger::log_lock_event(lock_id, Some(creator), Events::RwSpawn);
    }

    /// Register RwLock destruction
    ///
    /// # Arguments
    /// * `lock_id` - ID of the RwLock being destroyed
    pub fn destroy_rwlock(&mut self, lock_id: LockId) {
        // Remove ownership (both read and write)
        self.rwlock_writer.remove(&lock_id);
        self.rwlock_readers.remove(&lock_id);
        self.rwlock_blocked_by_queue.remove(&lock_id);

        // Remove from all held-lock sets
        for holds in self.thread_holds.values_mut() {
            holds.remove(&lock_id);
        }

        // Remove from lock order graph if it exists
        #[cfg(feature = "lock-order-graph")]
        if let Some(graph) = &mut self.lock_order_graph {
            graph.remove_lock(lock_id);
        }

        // Remove from lock waiters
        for waiter in self.lock_waiters.remove(&lock_id).unwrap_or_default() {
            self.clear_wait_intent(waiter);
        }

        #[cfg(feature = "stress-test")]
        if self.stress_mode == StressMode::ComponentBased {
            stress::remove_lock(lock_id);
        }
        logger::log_lock_event(lock_id, None, Events::RwExit);
    }

    /// Check lock order for a read that can block
    ///
    /// # Arguments
    /// * `thread_id` - ID of the thread attempting to acquire the read lock
    /// * `lock_id` - ID of the RwLock
    #[cfg(feature = "lock-order-graph")]
    fn check_read_order(&mut self, thread_id: ThreadId, lock_id: LockId) -> Option<DeadlockInfo> {
        // Nobody can hold it exclusively if we are already a reader
        let is_reader = self
            .rwlock_readers
            .get(&lock_id)
            .is_some_and(|readers| readers.contains_key(&thread_id));
        if is_reader {
            return None;
        }

        self.check_lock_order_violation(thread_id, lock_id, LockMode::Shared)
            .map(|cycle| self.extract_lock_order_violation_info(thread_id, lock_id, cycle))
    }

    /// Copy the current readers of a lock from its wrapper
    ///
    /// Reads that nobody waits for are only known by the wrapper. So this must be
    /// called before using the readers of a lock.
    ///
    /// # Arguments
    /// * `lock_id` - ID of the RwLock
    /// * `readers` - Thread of each read guard
    pub(crate) fn sync_readers(&mut self, lock_id: LockId, readers: &[ThreadId]) {
        if readers.is_empty() {
            self.rwlock_readers.remove(&lock_id);
            // The waiting writer gets the lock now
            self.rwlock_blocked_by_queue.remove(&lock_id);
            return;
        }

        let counts = self.rwlock_readers.entry(lock_id).or_default();
        counts.clear();
        for &reader in readers {
            *counts.entry(reader).or_insert(0) += 1;
        }
    }

    /// Update detector state after read lock acquisition
    ///
    /// # Arguments
    /// * `thread_id` - ID of the thread that acquired the read lock
    /// * `lock_id` - ID of the RwLock
    /// * `readers` - Current readers of the lock
    pub fn complete_read(&mut self, thread_id: ThreadId, lock_id: LockId, readers: &[ThreadId]) {
        self.sync_readers(lock_id, readers);
        #[cfg(feature = "lock-order-graph")]
        self.thread_holds
            .entry(thread_id)
            .or_default()
            .insert(lock_id);

        self.clear_wait_intent(thread_id);

        // Writers waiting for this lock now also wait for us
        self.refresh_waiters_for_lock(lock_id);

        // Log acquisition
        logger::log_interaction_event(thread_id, lock_id, Events::RwReadAcquired);
    }

    /// Register a read lock release by a thread
    ///
    /// # Arguments
    /// * `thread_id` - ID of the thread releasing the read lock
    /// * `lock_id` - ID of the RwLock being released
    /// * `readers` - Remaining readers of the lock
    pub fn release_read(&mut self, thread_id: ThreadId, lock_id: LockId, readers: &[ThreadId]) {
        logger::log_interaction_event(thread_id, lock_id, Events::RwReadReleased);
        self.sync_readers(lock_id, readers);
        let still_holds_read = readers.contains(&thread_id);

        #[cfg(feature = "lock-order-graph")]
        if !still_holds_read && let Some(holds) = self.thread_holds.get_mut(&thread_id) {
            holds.remove(&lock_id);
            if holds.is_empty() {
                self.thread_holds.remove(&thread_id);
            }
        }

        // Remove stale edges for all threads waiting on this lock
        // (e.g. writers waiting for this reader)
        if !still_holds_read && let Some(waiters) = self.lock_waiters.get(&lock_id) {
            for &waiter in waiters {
                self.wait_for_graph.remove_edge(waiter, thread_id);
            }
        }
    }

    /// Register a write lock release by a thread
    ///
    /// # Arguments
    /// * `thread_id` - ID of the thread releasing the write lock
    /// * `lock_id` - ID of the RwLock being released
    pub fn release_write(&mut self, thread_id: ThreadId, lock_id: LockId) {
        logger::log_interaction_event(thread_id, lock_id, Events::RwWriteReleased);
        if self.rwlock_writer.get(&lock_id) == Some(&thread_id) {
            self.rwlock_writer.remove(&lock_id);
        }
        if let Some(holds) = self.thread_holds.get_mut(&thread_id) {
            holds.remove(&lock_id);
            if holds.is_empty() {
                self.thread_holds.remove(&thread_id);
            }
        }

        // Remove stale edges for all threads waiting on this lock
        if let Some(waiters) = self.lock_waiters.get(&lock_id) {
            for &waiter in waiters {
                self.wait_for_graph.remove_edge(waiter, thread_id);
            }
        }
    }

    /// Register a slow-path write lock acquisition attempt (Optimized)
    ///
    /// This method should be called by the RwLock wrapper only when the optimistic
    /// `try_write` has failed. It uses the `potential_writer` hint to detect
    /// deadlocks even if the current writer is using the Fast Path.
    ///
    /// # Arguments
    /// * `thread_id` - ID of the thread attempting to acquire the write lock
    /// * `lock_id` - ID of the RwLock being attempted
    /// * `potential_writer` - The thread ID observed holding the write lock (if any)
    pub fn acquire_write_slow(
        &mut self,
        thread_id: ThreadId,
        lock_id: LockId,
        potential_writer: Option<ThreadId>,
    ) -> Option<Vec<ThreadId>> {
        // Log the attempt
        logger::log_interaction_event(thread_id, lock_id, Events::RwWriteAttempt);

        let intent = WaitIntent::new(lock_id, WaitMode::RwWrite);
        self.sync_owner(intent, potential_writer);

        // Always register the wait, the next owner will refresh our edges
        self.register_wait(thread_id, intent)
    }

    /// Update detector state after blocking write lock acquisition
    ///
    /// # Arguments
    /// * `thread_id` - ID of the thread that acquired the write lock
    /// * `lock_id` - ID of the RwLock
    pub fn complete_write(&mut self, thread_id: ThreadId, lock_id: LockId) -> Option<DeadlockInfo> {
        #[cfg(feature = "lock-order-graph")]
        let order_violation = self
            .check_lock_order_violation(thread_id, lock_id, LockMode::Exclusive)
            .map(|cycle| self.extract_lock_order_violation_info(thread_id, lock_id, cycle));
        #[cfg(not(feature = "lock-order-graph"))]
        let order_violation = None;

        self.record_write(thread_id, lock_id).or(order_violation)
    }

    /// Record the new writer of an RwLock without checking the lock order
    ///
    /// Used directly for `try_write` because it can't block, and after a blocking
    /// write because the order is already checked before blocking.
    ///
    /// # Arguments
    /// * `thread_id` - ID of the thread that acquired the write lock
    /// * `lock_id` - ID of the RwLock
    pub fn record_write(&mut self, thread_id: ThreadId, lock_id: LockId) -> Option<DeadlockInfo> {
        self.rwlock_writer.insert(lock_id, thread_id);

        self.thread_holds
            .entry(thread_id)
            .or_default()
            .insert(lock_id);

        // Clear wait-for edges
        self.clear_wait_intent(thread_id);
        let deadlock_info = self
            .refresh_waiters_for_lock(lock_id)
            .and_then(|cycle| self.validated_deadlock_info(cycle));

        // Log acquisition
        logger::log_interaction_event(thread_id, lock_id, Events::RwWriteAcquired);

        deadlock_info
    }
}

/// Register an RwLock creation with the global detector
pub fn create_rwlock(lock_id: LockId, creator_id: Option<ThreadId>) {
    let mut detector = GLOBAL_DETECTOR.lock();
    detector.create_rwlock(lock_id, creator_id);
}

/// Register RwLock destruction with the global detector
pub fn destroy_rwlock(lock_id: LockId) {
    let mut detector = GLOBAL_DETECTOR.lock();
    detector.destroy_rwlock(lock_id);
}

/// Register an RwLock read release with the global detector
///
/// # Arguments
/// * `thread_id` - ID of the thread releasing the read lock
/// * `lock_id` - ID of the RwLock being released
/// * `readers` - Function that returns the remaining readers of the lock
pub fn release_read(thread_id: ThreadId, lock_id: LockId, readers: impl FnOnce() -> Vec<ThreadId>) {
    let mut detector = GLOBAL_DETECTOR.lock();
    detector.release_read(thread_id, lock_id, &readers());
}

/// Register a RwLock write release with the global detector
pub fn release_write(thread_id: ThreadId, lock_id: LockId) {
    let mut detector = GLOBAL_DETECTOR.lock();
    detector.release_write(thread_id, lock_id);
}

/// Check lock order for a read that can block
///
/// # Arguments
/// * `thread_id` - ID of the thread attempting to acquire the read lock
/// * `lock_id` - ID of the RwLock
#[cfg(feature = "lock-order-graph")]
pub fn check_read_order(thread_id: ThreadId, lock_id: LockId) {
    let deadlock_info = {
        let mut detector = GLOBAL_DETECTOR.lock();
        detector.check_read_order(thread_id, lock_id)
    };

    if let Some(info) = deadlock_info {
        deadlock_handling::process_deadlock(info);
    }
}

pub fn acquire_read_slow_with_recheck<T, F, R, H>(
    thread_id: ThreadId,
    lock_id: LockId,
    try_acquire: F,
    readers: R,
    writer_hint: H,
    owner: &AtomicUsize,
) -> (Option<T>, Option<DeadlockInfo>)
where
    F: FnOnce() -> Option<T>,
    R: Fn() -> Vec<ThreadId>,
    H: FnOnce() -> Option<ThreadId>,
{
    let mut detector = GLOBAL_DETECTOR.lock();
    // These readers can't release the lock before we release the detector. So look
    // at them first to be sure that they still hold it if we can't acquire it.
    detector.sync_readers(lock_id, &readers());
    if let Some(acquired) = try_acquire() {
        detector.complete_read(thread_id, lock_id, &readers());
        return (Some(acquired), None);
    }

    let intent = WaitIntent::new(lock_id, WaitMode::RwRead);
    detector.sync_owner(intent, writer_hint());
    detector.mark_blocked_by_queue(lock_id);
    let cycle = detector.register_wait(thread_id, intent);
    // Safety: The waiting thread borrows the lock until its wait is cleared
    unsafe { detector.watch_owner(thread_id, owner) };
    let info = cycle.and_then(|cycle| detector.validated_deadlock_info(cycle));
    (None, info)
}

/// Update the detector about what blocks a waiting reader
///
/// # Arguments
/// * `thread_id` - ID of the blocked thread
/// * `lock_id` - ID of the RwLock
/// * `still_blocked` - Function that checks if the lock still can't be read
/// * `readers` - Function that returns the current readers of the lock
/// * `writer_hint` - Function that returns the visible writer of the lock
///
/// # Returns
/// true if a deadlock is reported
pub fn recheck_read(
    thread_id: ThreadId,
    lock_id: LockId,
    still_blocked: impl FnOnce() -> bool,
    readers: impl FnOnce() -> Vec<ThreadId>,
    writer_hint: impl FnOnce() -> Option<ThreadId>,
) -> bool {
    let deadlock_info = {
        let mut detector = GLOBAL_DETECTOR.lock();
        detector.sync_readers(lock_id, &readers());
        if still_blocked() {
            detector.mark_blocked_by_queue(lock_id);
        }
        detector.recheck_wait(thread_id, writer_hint())
    };

    let is_deadlocked = deadlock_info.is_some();
    if let Some(info) = deadlock_info {
        deadlock_handling::process_deadlock(info);
    }
    is_deadlocked
}

/// Complete read lock acquisition
///
/// # Arguments
/// * `thread_id` - ID of the thread that acquired the read lock
/// * `lock_id` - ID of the RwLock
/// * `readers` - Function that returns the current readers of the lock
pub fn complete_read(
    thread_id: ThreadId,
    lock_id: LockId,
    readers: impl FnOnce() -> Vec<ThreadId>,
) {
    let mut detector = GLOBAL_DETECTOR.lock();
    detector.complete_read(thread_id, lock_id, &readers());
}

pub fn acquire_write_slow_with_recheck<T, F, R, H>(
    thread_id: ThreadId,
    lock_id: LockId,
    try_acquire: F,
    readers: R,
    writer_hint: H,
    owner: &AtomicUsize,
) -> (Option<T>, Vec<DeadlockInfo>)
where
    F: FnOnce() -> Option<T>,
    R: FnOnce() -> Vec<ThreadId>,
    H: FnOnce() -> Option<ThreadId>,
{
    #[cfg(feature = "stress-test")]
    {
        let delay = {
            let detector = GLOBAL_DETECTOR.lock();
            detector.calculate_stress_delay(thread_id, lock_id)
        };
        if let Some(duration) = delay {
            thread::sleep(duration);
        }
    }

    let mut detector = GLOBAL_DETECTOR.lock();
    if let Some(acquired) = try_acquire() {
        logger::log_interaction_event(thread_id, lock_id, Events::RwWriteAttempt);
        let info = detector.complete_write(thread_id, lock_id);
        return (Some(acquired), info.into_iter().collect());
    }

    detector.sync_readers(lock_id, &readers());
    let mut deadlocks = Vec::new();

    // A lock order violation must not hide an active deadlock, report both
    #[cfg(feature = "lock-order-graph")]
    if let Some(lock_cycle) =
        detector.check_lock_order_violation(thread_id, lock_id, LockMode::Exclusive)
    {
        deadlocks.push(detector.extract_lock_order_violation_info(thread_id, lock_id, lock_cycle));
    }

    let cycle = detector.acquire_write_slow(thread_id, lock_id, writer_hint());
    // Safety: The waiting thread borrows the lock until its wait is cleared
    unsafe { detector.watch_owner(thread_id, owner) };
    deadlocks.extend(cycle.and_then(|cycle| detector.validated_deadlock_info(cycle)));
    (None, deadlocks)
}

/// Record a write lock acquired by `try_write` or after blocking
///
/// # Arguments
/// * `thread_id` - ID of the thread that acquired the write lock
/// * `lock_id` - ID of the RwLock
/// * `publish_owner` - Function that makes us visible as the owner. A waiter must
///   do it here, so nobody sees it as the owner while it still looks blocked
pub fn record_write(thread_id: ThreadId, lock_id: LockId, publish_owner: impl FnOnce()) {
    let deadlock_info = {
        let mut detector = GLOBAL_DETECTOR.lock();
        publish_owner();
        detector.record_write(thread_id, lock_id)
    };

    if let Some(info) = deadlock_info {
        deadlock_handling::process_deadlock(info);
    }
}

/// Complete write lock acquisition of the fast path
///
/// # Arguments
/// * `thread_id` - ID of the thread that acquired the write lock
/// * `lock_id` - ID of the RwLock
#[cfg(not(feature = "stress-test"))]
pub fn complete_write(thread_id: ThreadId, lock_id: LockId) {
    let deadlock_info = {
        let mut detector = GLOBAL_DETECTOR.lock();
        detector.complete_write(thread_id, lock_id)
    };

    if let Some(info) = deadlock_info {
        deadlock_handling::process_deadlock(info);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocking_upgrade_registers_self_cycle() {
        let mut detector = Detector::new();
        detector.rwlock_readers.entry(10).or_default().insert(1, 1);

        let info = detector
            .acquire_write_slow(1, 10, None)
            .and_then(|cycle| detector.validated_deadlock_info(cycle))
            .expect("blocking upgrade must be reported");

        assert_eq!(info.thread_cycle, vec![1]);
        assert_eq!(info.thread_waiting_for_locks, vec![(1, 10)]);
    }

    #[test]
    fn write_wait_is_registered_without_visible_owner() {
        let mut detector = Detector::new();
        detector.complete_write(1, 20);

        // Old owner is gone from the detector but still holds the physical lock
        assert!(detector.acquire_write_slow(1, 10, None).is_none());
        detector.complete_write(2, 10);
        assert_eq!(detector.wait_for_graph.outgoing(1), vec![2]);

        let info = detector
            .acquire_write_slow(2, 20, Some(1))
            .and_then(|cycle| detector.validated_deadlock_info(cycle))
            .expect("write/write cycle must be reported");
        let mut cycle = info.thread_cycle;
        cycle.sort_unstable();
        assert_eq!(cycle, vec![1, 2]);
    }

    #[test]
    fn blocking_read_refreshes_waiting_writer() {
        let mut detector = Detector::new();
        detector.complete_acquire(2, 20);

        // Writer waits for the old writer, then the reader gets the lock first
        detector.complete_write(3, 10);
        assert!(detector.acquire_write_slow(2, 10, None).is_none());
        detector.release_write(3, 10);
        detector.complete_read(1, 10, &[1]);
        assert_eq!(detector.wait_for_graph.outgoing(2), vec![1]);

        // Reader now wants the mutex held by the writer
        assert!(detector.acquire_slow(1, 20, Some(2)).is_some());
    }

    #[test]
    fn recursive_read_release_preserves_remaining_hold() {
        let mut detector = Detector::new();
        detector.rwlock_readers.entry(10).or_default().insert(1, 2);

        detector.release_read(1, 10, &[1]);
        assert_eq!(detector.rwlock_readers[&10][&1], 1);

        detector.release_read(1, 10, &[]);
        assert!(!detector.rwlock_readers.contains_key(&10));
    }

    #[test]
    #[cfg(feature = "lock-order-graph")]
    fn recursive_read_release_preserves_lock_order_hold_until_last_guard() {
        let mut detector = Detector::new();
        detector.complete_read(1, 10, &[1]);
        detector.complete_read(1, 10, &[1, 1]);
        detector.register_wait(2, WaitIntent::new(10, WaitMode::RwWrite));
        assert_eq!(detector.wait_for_graph.outgoing(2), vec![1]);

        detector.release_read(1, 10, &[1]);

        assert_eq!(detector.rwlock_readers[&10][&1], 1);
        assert!(detector.thread_holds[&1].contains(&10));
        assert_eq!(detector.wait_for_graph.outgoing(2), vec![1]);

        detector.release_read(1, 10, &[]);

        assert!(!detector.rwlock_readers.contains_key(&10));
        assert!(!detector.thread_holds.contains_key(&1));
        assert!(detector.wait_for_graph.outgoing(2).is_empty());
    }
}
