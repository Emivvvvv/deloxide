//! Condvar Tracking and Integration with Deloxide Detector
//!
//! This module defines all the Condvar-related hooks and Detector methods needed for
//! deadlock detection and logging of Condvar operations (wait, notify). It bridges
//! condvar operations with mutex operations to ensure correct cycle detection.

use crate::core::detector::GLOBAL_DETECTOR;
use crate::core::detector::deadlock_handling;
#[cfg(feature = "lock-order-graph")]
use crate::core::graph::LockMode;
use crate::core::logger;
use crate::core::types::{CondvarId, DeadlockInfo, LockId, ThreadId};
use crate::core::{Detector, Events, get_current_thread_id};
use std::collections::VecDeque;

impl Detector {
    /// Register a condvar creation
    ///
    /// # Arguments
    /// * `condvar_id` - ID of the created condition variable
    pub fn create_condvar(&mut self, condvar_id: CondvarId) {
        // Initialize the wait queue for this condvar
        self.cv_waiters.insert(condvar_id, VecDeque::new());

        logger::log_lock_event(
            condvar_id,
            Some(get_current_thread_id()),
            Events::CondvarSpawn,
        );
    }

    /// Register condvar destruction
    ///
    /// # Arguments
    /// * `condvar_id` - ID of the condition variable being destroyed
    pub fn destroy_condvar(&mut self, condvar_id: CondvarId) {
        // Clear wait queue
        self.cv_waiters.remove(&condvar_id);

        // Clear any thread wait mappings for this condvar
        self.thread_wait_cv
            .retain(|_, &mut (cv_id, _)| cv_id != condvar_id);

        logger::log_lock_event(condvar_id, None, Events::CondvarExit);
    }

    /// Register the beginning of a condvar wait operation
    ///
    /// This method is called when a thread begins waiting on a condition variable.
    /// It releases the mutex and tracks which threads are waiting on which condvars
    /// and which mutex they will need to reacquire.
    ///
    /// # Arguments
    /// * `thread_id` - ID of the thread beginning to wait
    /// * `condvar_id` - ID of the condition variable being waited on
    /// * `mutex_id` - ID of the mutex that will be reacquired after the wait
    pub fn begin_wait(&mut self, thread_id: ThreadId, condvar_id: CondvarId, mutex_id: LockId) {
        // Add thread to the wait queue for this condvar
        if let Some(queue) = self.cv_waiters.get_mut(&condvar_id) {
            queue.push_back((thread_id, mutex_id));
        } else {
            self.cv_waiters
                .insert(condvar_id, VecDeque::from([(thread_id, mutex_id)]));
        }

        // Track what this thread is waiting for
        self.thread_wait_cv
            .insert(thread_id, (condvar_id, mutex_id));

        logger::log_interaction_event(thread_id, condvar_id, Events::CondvarWaitBegin);

        // The mutex is released while sleeping, but we may still hold other
        // mutexes that sleeping threads need back
        self.release_mutex(thread_id, mutex_id);
        self.link_condvar_waiters(thread_id);
    }

    /// Register a condvar notify_one operation
    ///
    /// This method is called when a thread calls notify_one on a condition variable.
    ///
    /// # Arguments
    /// * `condvar_id` - ID of the condition variable being notified
    /// * `notifier_id` - ID of the thread performing the notification
    pub fn notify_one(
        &mut self,
        condvar_id: CondvarId,
        notifier_id: ThreadId,
    ) -> Vec<DeadlockInfo> {
        // Wake one waiter if any exist
        let (woken_thread_info, deadlocks) = if let Some(queue) =
            self.cv_waiters.get_mut(&condvar_id)
            && let Some((waiter_thread, mutex_id)) = queue.pop_front()
        {
            // Mark as woken (for diagnostics)
            self.cv_woken.insert(waiter_thread);
            let deadlocks = self.check_reacquire_order(waiter_thread, mutex_id);
            (
                Some((waiter_thread, mutex_id)),
                deadlocks.into_iter().collect(),
            )
        } else {
            (None, Vec::new())
        };

        let woken_thread_id = woken_thread_info.map(|(t, _)| t);

        // Log the notify event with woken thread information
        logger::log_condvar_notify_event(
            notifier_id,
            condvar_id,
            Events::CondvarNotifyOne,
            woken_thread_id,
        );

        // Log the synthetic mutex attempt for the woken thread
        if let Some((thread_id, mutex_id)) = woken_thread_info {
            logger::log_interaction_event(thread_id, mutex_id, Events::MutexAttempt);
        }

        deadlocks
    }

    /// Register a condvar notify_all operation
    ///
    /// This method is called when a thread calls notify_all on a condition variable.
    ///
    /// # Arguments
    /// * `condvar_id` - ID of the condition variable being notified
    /// * `notifier_id` - ID of the thread performing the notification
    pub fn notify_all(
        &mut self,
        condvar_id: CondvarId,
        notifier_id: ThreadId,
    ) -> Vec<DeadlockInfo> {
        // Wake all waiters and collect their IDs
        let waiters_to_wake: Vec<(ThreadId, LockId)> =
            if let Some(queue) = self.cv_waiters.get_mut(&condvar_id) {
                queue.drain(..).collect()
            } else {
                Vec::new()
            };

        let woken_threads: Vec<ThreadId> = waiters_to_wake.iter().map(|(t, _)| *t).collect();
        let mut all_deadlocks = Vec::new();

        for (waiter_thread, mutex_id) in &waiters_to_wake {
            // Mark as woken (for diagnostics)
            self.cv_woken.insert(*waiter_thread);
            all_deadlocks.extend(self.check_reacquire_order(*waiter_thread, *mutex_id));
        }

        // Log the notify event - for notify_all, we log the first woken thread (if any)
        // The visualization can show all woken threads were affected by this sequence number
        logger::log_condvar_notify_event(
            notifier_id,
            condvar_id,
            Events::CondvarNotifyAll,
            woken_threads.first().copied(),
        );

        // Log the synthetic mutex attempt for all woken threads
        for (waiter_thread, mutex_id) in waiters_to_wake {
            logger::log_interaction_event(waiter_thread, mutex_id, Events::MutexAttempt);
        }

        all_deadlocks
    }

    /// Register the end of a condvar wait operation
    ///
    /// This method is called when a thread's wait operation completes (mutex reacquired).
    /// It cleans up the wait tracking.
    ///
    /// # Arguments
    /// * `thread_id` - ID of the thread whose wait is ending
    /// * `condvar_id` - ID of the condition variable that was waited on
    /// * `mutex_id` - ID of the mutex that was reacquired
    pub fn end_wait(&mut self, thread_id: ThreadId, condvar_id: CondvarId, mutex_id: LockId) {
        if let Some(waiters) = self.cv_waiters.get_mut(&condvar_id) {
            waiters.retain(|(waiter, lock)| *waiter != thread_id || *lock != mutex_id);
        }

        // Remove from thread wait tracking
        self.thread_wait_cv.remove(&thread_id);

        // Remove from woken set if present
        self.cv_woken.remove(&thread_id);
        self.clear_wait_intent(thread_id);

        // Note: CondvarWaitEnd is now logged at a higher level after MutexAcquired
    }

    /// Check lock order for the mutex a woken thread is going to reacquire
    ///
    /// Wait-for edges are not created here, `link_condvar_waiters` handles them
    /// when the owner of the mutex blocks.
    ///
    /// # Arguments
    /// * `thread_id` - ID of the woken thread
    /// * `lock_id` - ID of the mutex being reacquired
    #[cfg_attr(not(feature = "lock-order-graph"), allow(unused_variables))]
    fn check_reacquire_order(
        &mut self,
        thread_id: ThreadId,
        lock_id: LockId,
    ) -> Option<DeadlockInfo> {
        #[cfg(feature = "lock-order-graph")]
        if let Some(lock_cycle) =
            self.check_lock_order_violation(thread_id, lock_id, LockMode::Exclusive)
        {
            return Some(self.extract_lock_order_violation_info(thread_id, lock_id, lock_cycle));
        }
        None
    }
}

/// Register a condvar creation with the global detector
///
/// # Arguments
/// * `condvar_id` - ID of the created condition variable
pub fn create_condvar(condvar_id: CondvarId) {
    let mut detector = GLOBAL_DETECTOR.lock();
    detector.create_condvar(condvar_id);
}

/// Register condvar destruction with the global detector
///
/// # Arguments
/// * `condvar_id` - ID of the condition variable being destroyed
pub fn destroy_condvar(condvar_id: CondvarId) {
    let mut detector = GLOBAL_DETECTOR.lock();
    detector.destroy_condvar(condvar_id);
}

/// Register the beginning of a condvar wait with the global detector
///
/// # Arguments
/// * `thread_id` - ID of the thread beginning to wait
/// * `condvar_id` - ID of the condition variable being waited on
/// * `mutex_id` - ID of the mutex that will be reacquired after the wait
pub fn begin_wait(thread_id: ThreadId, condvar_id: CondvarId, mutex_id: LockId) {
    let mut detector = GLOBAL_DETECTOR.lock();
    detector.begin_wait(thread_id, condvar_id, mutex_id);
}

/// Register a condvar notify_one with the global detector
///
/// # Arguments
/// * `condvar_id` - ID of the condition variable being notified
/// * `notifier_id` - ID of the thread performing the notification
pub fn notify_one(condvar_id: CondvarId, notifier_id: ThreadId) {
    let deadlocks = {
        let mut detector = GLOBAL_DETECTOR.lock();
        detector.notify_one(condvar_id, notifier_id)
    };

    for info in deadlocks {
        deadlock_handling::process_deadlock(info);
    }
}

/// Register a condvar notify_all with the global detector
///
/// # Arguments
/// * `condvar_id` - ID of the condition variable being notified
/// * `notifier_id` - ID of the thread performing the notification
pub fn notify_all(condvar_id: CondvarId, notifier_id: ThreadId) {
    let deadlocks = {
        let mut detector = GLOBAL_DETECTOR.lock();
        detector.notify_all(condvar_id, notifier_id)
    };

    for info in deadlocks {
        deadlock_handling::process_deadlock(info);
    }
}

/// Register the end of a condvar wait with the global detector
///
/// # Arguments
/// * `thread_id` - ID of the thread whose wait is ending
/// * `condvar_id` - ID of the condition variable that was waited on
/// * `mutex_id` - ID of the mutex that was reacquired
pub fn end_wait(thread_id: ThreadId, condvar_id: CondvarId, mutex_id: LockId) {
    let mut detector = GLOBAL_DETECTOR.lock();
    detector.end_wait(thread_id, condvar_id, mutex_id);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn end_wait_removes_exact_condvar_waiter() {
        let mut detector = Detector::new();
        detector.create_condvar(20);
        detector.begin_wait(1, 20, 10);

        detector.end_wait(1, 20, 10);

        assert!(detector.cv_waiters[&20].is_empty());
        assert!(!detector.thread_wait_cv.contains_key(&1));
        assert!(!detector.cv_woken.contains(&1));
    }

    #[test]
    fn unlocked_notify_keeps_waiter_dependency() {
        let mut detector = Detector::new();
        detector.create_condvar(20);
        detector.complete_acquire(1, 30);
        detector.begin_wait(1, 20, 10);

        // Nobody holds the mutex here, the notifier locks it later
        detector.notify_one(20, 2);
        detector.complete_acquire(2, 10);

        assert!(detector.acquire_slow(2, 30, Some(1)).is_some());
    }

    #[test]
    fn sleeping_waiter_is_linked_only_while_mutex_owner_is_blocked() {
        let mut detector = Detector::new();
        detector.create_condvar(20);
        detector.begin_wait(1, 20, 10);

        detector.complete_acquire(2, 10);
        assert!(detector.wait_for_graph.outgoing(1).is_empty());

        detector.complete_acquire(3, 30);
        assert!(detector.acquire_slow(2, 30, Some(3)).is_none());
        assert_eq!(detector.wait_for_graph.outgoing(1), vec![2]);

        detector.release_mutex(3, 30);
        detector.complete_acquire(2, 30);
        detector.release_mutex(2, 10);
        assert!(!detector.thread_waits_for.contains_key(&1));
    }

    #[test]
    fn chained_condvar_waiters_are_reported() {
        let mut detector = Detector::new();
        detector.create_condvar(20);
        detector.create_condvar(21);

        // T1 holds 30 and needs 10 back, T2 holds 10 and needs 11 back
        detector.complete_acquire(1, 30);
        detector.begin_wait(1, 20, 10);
        detector.complete_acquire(2, 10);
        detector.begin_wait(2, 21, 11);

        // T3 owns 11 and closes the cycle
        detector.complete_acquire(3, 11);
        let cycle = detector.acquire_slow(3, 30, Some(1)).expect("cycle");
        assert_eq!(cycle.len(), 3);
        assert!(detector.validated_deadlock_info(cycle).is_some());
    }

    #[test]
    fn notify_without_mutex_owner_does_not_invent_dependency() {
        let mut detector = Detector::new();
        detector.create_condvar(20);
        detector.begin_wait(1, 20, 10);

        let deadlocks = detector.notify_one(20, 9);

        assert!(deadlocks.is_empty());
        assert!(!detector.thread_waits_for.contains_key(&1));
    }
}
