use crate::core::Detector;
use crate::core::detector::{GLOBAL_DETECTOR, deadlock_handling};
use crate::{LockId, ThreadId};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum WaitMode {
    Mutex,
    RwRead,
    RwWrite,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct WaitIntent {
    pub(crate) lock_id: LockId,
    pub(crate) mode: WaitMode,
}

impl WaitIntent {
    pub(crate) const fn new(lock_id: LockId, mode: WaitMode) -> Self {
        Self { lock_id, mode }
    }
}

impl Detector {
    pub(crate) fn set_wait_intent(&mut self, thread_id: ThreadId, intent: WaitIntent) {
        self.clear_wait_intent(thread_id);
        self.thread_waits_for.insert(thread_id, intent);
        self.lock_waiters
            .entry(intent.lock_id)
            .or_default()
            .insert(thread_id);
    }

    pub(crate) fn clear_wait_intent(&mut self, thread_id: ThreadId) {
        let Some(intent) = self.thread_waits_for.remove(&thread_id) else {
            self.wait_for_graph.clear_wait_edges(thread_id);
            return;
        };

        if let Some(waiters) = self.lock_waiters.get_mut(&intent.lock_id) {
            waiters.remove(&thread_id);
            if waiters.is_empty() {
                self.lock_waiters.remove(&intent.lock_id);
            }
        }
        self.wait_for_graph.clear_wait_edges(thread_id);
    }

    pub(crate) fn register_wait(
        &mut self,
        thread_id: ThreadId,
        intent: WaitIntent,
    ) -> Option<Vec<ThreadId>> {
        self.link_condvar_waiters(thread_id);
        self.set_wait_intent(thread_id, intent);
        let owners = self.incompatible_owners(thread_id, intent);
        let mut detected_cycle = None;
        for owner in owners {
            if let Some(cycle) = self.wait_for_graph.add_edge(thread_id, owner)
                && detected_cycle.is_none()
            {
                detected_cycle = Some(cycle);
            }
        }
        detected_cycle
    }

    /// Link condvar waiters to the thread that owns their mutex
    ///
    /// A condvar waiter can't continue without getting its mutex back, even if
    /// it is still asleep. So when the owner of that mutex blocks, the waiter is
    /// blocked by it too. We only do this when the owner blocks to keep lock
    /// operations cheap when there are many sleeping threads.
    ///
    /// # Arguments
    /// * `owner_id` - ID of the thread that is about to block
    pub(crate) fn link_condvar_waiters(&mut self, owner_id: ThreadId) {
        if !self.thread_holds.contains_key(&owner_id) {
            return;
        }

        let waiters: Vec<_> = self
            .thread_wait_cv
            .iter()
            .filter(|&(&waiter, (_, mutex_id))| {
                waiter != owner_id && self.mutex_owners.get(mutex_id) == Some(&owner_id)
            })
            .map(|(&waiter, &(_, mutex_id))| (waiter, mutex_id))
            .collect();

        for (waiter, mutex_id) in waiters {
            self.set_wait_intent(waiter, WaitIntent::new(mutex_id, WaitMode::Mutex));
            // Owner has no outgoing edges yet, so this can't create a cycle
            self.wait_for_graph.add_edge(waiter, owner_id);
        }
    }

    /// Remove the links created by `link_condvar_waiters` for a released mutex
    ///
    /// # Arguments
    /// * `mutex_id` - ID of the released mutex
    pub(crate) fn unlink_condvar_waiters(&mut self, mutex_id: LockId) {
        let Some(waiters) = self.lock_waiters.get(&mutex_id) else {
            return;
        };

        let sleeping: Vec<_> = waiters
            .iter()
            .copied()
            .filter(|waiter| self.thread_wait_cv.contains_key(waiter))
            .collect();
        for waiter in sleeping {
            self.clear_wait_intent(waiter);
        }
    }

    pub(crate) fn refresh_waiters_for_lock(&mut self, lock_id: LockId) -> Option<Vec<ThreadId>> {
        let waiters: Vec<_> = self
            .lock_waiters
            .get(&lock_id)
            .into_iter()
            .flat_map(|waiters| waiters.iter().copied())
            .collect();

        let mut detected_cycle = None;
        for waiter in waiters {
            let Some(intent) = self.thread_waits_for.get(&waiter).copied() else {
                continue;
            };
            self.wait_for_graph.clear_wait_edges(waiter);
            for owner in self.incompatible_owners(waiter, intent) {
                if let Some(cycle) = self.wait_for_graph.add_edge(waiter, owner)
                    && detected_cycle.is_none()
                {
                    detected_cycle = Some(cycle);
                }
            }
        }
        detected_cycle
    }

    /// Update the wait of a thread that is still blocked
    ///
    /// The owner may not be visible when the wait is registered, or readers can
    /// become blocked by a waiting writer later. Only new dependencies are checked
    /// so a deadlock reported by another thread is not reported again.
    ///
    /// # Arguments
    /// * `thread_id` - ID of the blocked thread
    /// * `owner` - Current owner of the lock (if visible)
    /// * `still_blocked` - Whether the lock still can't be acquired
    ///
    /// # Returns
    /// Deadlock information if one of the new dependencies completes a cycle
    pub(crate) fn recheck_wait(
        &mut self,
        thread_id: ThreadId,
        owner: Option<ThreadId>,
        still_blocked: bool,
    ) -> Option<crate::DeadlockInfo> {
        let intent = self.thread_waits_for.get(&thread_id).copied()?;
        if let Some(owner) = owner {
            let owners = match intent.mode {
                WaitMode::Mutex => &mut self.mutex_owners,
                WaitMode::RwRead | WaitMode::RwWrite => &mut self.rwlock_writer,
            };
            owners.insert(intent.lock_id, owner);
        }
        if intent.mode == WaitMode::RwRead && still_blocked {
            self.mark_blocked_by_queue(intent.lock_id);
        }

        let known = self.wait_for_graph.outgoing(thread_id);
        let mut detected_cycle = None;
        for owner in self.incompatible_owners(thread_id, intent) {
            if !known.contains(&owner)
                && let Some(cycle) = self.wait_for_graph.add_edge(thread_id, owner)
            {
                detected_cycle.get_or_insert(cycle);
            }
        }
        self.validated_deadlock_info(detected_cycle?)
    }

    /// Mark a lock that can't be read although only readers hold it
    ///
    /// Readers don't block each other, so there must be a writer waiting for them.
    ///
    /// # Arguments
    /// * `lock_id` - ID of the RwLock which rejected a reader
    pub(crate) fn mark_blocked_by_queue(&mut self, lock_id: LockId) {
        if self.rwlock_readers.contains_key(&lock_id) {
            self.rwlock_writer.remove(&lock_id);
            self.rwlock_blocked_by_queue.insert(lock_id);
        }
    }

    pub(crate) fn validate_wait_cycle(&self, cycle: &[ThreadId]) -> bool {
        !cycle.is_empty()
            && cycle.iter().enumerate().all(|(index, source)| {
                let target = cycle[(index + 1) % cycle.len()];
                self.thread_waits_for
                    .get(source)
                    .map(|intent| self.incompatible_owners(*source, *intent).contains(&target))
                    .unwrap_or(false)
            })
    }

    pub(crate) fn validated_deadlock_info(
        &mut self,
        cycle: Vec<ThreadId>,
    ) -> Option<crate::DeadlockInfo> {
        if self.validate_wait_cycle(&cycle) {
            return Some(self.extract_deadlock_info(cycle));
        }

        let mut locks: Vec<_> = cycle
            .iter()
            .filter_map(|thread| {
                self.thread_waits_for
                    .get(thread)
                    .map(|intent| intent.lock_id)
            })
            .collect();
        locks.sort_unstable();
        locks.dedup();
        let mut refreshed_cycle = None;
        for lock_id in locks {
            if let Some(cycle) = self.refresh_waiters_for_lock(lock_id)
                && refreshed_cycle.is_none()
            {
                refreshed_cycle = Some(cycle);
            }
        }
        refreshed_cycle.and_then(|cycle| {
            self.validate_wait_cycle(&cycle)
                .then(|| self.extract_deadlock_info(cycle))
        })
    }

    /// Get the threads waiting for write access to a lock
    fn waiting_writers(&self, lock_id: LockId) -> Vec<ThreadId> {
        self.lock_waiters
            .get(&lock_id)
            .into_iter()
            .flatten()
            .copied()
            .filter(|waiter| {
                self.thread_waits_for
                    .get(waiter)
                    .is_some_and(|intent| intent.mode == WaitMode::RwWrite)
            })
            .collect()
    }

    pub(crate) fn incompatible_owners(
        &self,
        waiting_thread: ThreadId,
        intent: WaitIntent,
    ) -> Vec<ThreadId> {
        match intent.mode {
            WaitMode::Mutex => self
                .mutex_owners
                .get(&intent.lock_id)
                .copied()
                .into_iter()
                .collect(),
            WaitMode::RwRead => {
                if let Some(writer) = self.rwlock_writer.get(&intent.lock_id).copied() {
                    return vec![writer];
                }
                // No active writer, but a waiting one can block us too
                if self.rwlock_blocked_by_queue.contains(&intent.lock_id) {
                    return self.waiting_writers(intent.lock_id);
                }
                Vec::new()
            }
            WaitMode::RwWrite => {
                let mut owners: Vec<_> = self
                    .rwlock_readers
                    .get(&intent.lock_id)
                    .into_iter()
                    .flat_map(|readers| readers.keys().copied())
                    .collect();
                if let Some(writer) = self.rwlock_writer.get(&intent.lock_id).copied()
                    && !owners.contains(&writer)
                {
                    owners.push(writer);
                }
                // Waiting for our own read lock is a deadlock by itself, check it first
                if let Some(index) = owners.iter().position(|&owner| owner == waiting_thread) {
                    owners.swap(0, index);
                }
                owners
            }
        }
    }
}

/// Update the wait of a blocked thread with the global detector
///
/// # Arguments
/// * `thread_id` - ID of the blocked thread
/// * `owner_hint` - Function that returns the visible owner of the lock
/// * `still_blocked` - Function that checks if the lock still can't be acquired
///
/// # Returns
/// true if a deadlock is reported
pub(crate) fn recheck_wait(
    thread_id: ThreadId,
    owner_hint: impl FnOnce() -> Option<ThreadId>,
    still_blocked: impl FnOnce() -> bool,
) -> bool {
    let deadlock_info = {
        let mut detector = GLOBAL_DETECTOR.lock();
        detector.recheck_wait(thread_id, owner_hint(), still_blocked())
    };

    let is_deadlocked = deadlock_info.is_some();
    if let Some(info) = deadlock_info {
        deadlock_handling::process_deadlock(info);
    }
    is_deadlocked
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mutex_wait_resolves_current_owner() {
        let mut detector = Detector::new();
        detector.mutex_owners.insert(10, 2);

        let intent = WaitIntent::new(10, WaitMode::Mutex);

        assert_eq!(detector.incompatible_owners(1, intent), vec![2]);
    }

    #[test]
    fn read_wait_resolves_only_writer() {
        let mut detector = Detector::new();
        detector.rwlock_readers.entry(10).or_default().insert(3, 1);
        detector.rwlock_writer.insert(10, 2);

        let intent = WaitIntent::new(10, WaitMode::RwRead);

        assert_eq!(detector.incompatible_owners(1, intent), vec![2]);
    }

    #[test]
    fn write_wait_resolves_all_readers_including_self() {
        let mut detector = Detector::new();
        detector.rwlock_readers.entry(10).or_default().insert(1, 1);
        detector.rwlock_readers.entry(10).or_default().insert(3, 2);

        let intent = WaitIntent::new(10, WaitMode::RwWrite);
        let mut owners = detector.incompatible_owners(1, intent);
        assert_eq!(owners[0], 1);
        owners.sort_unstable();

        assert_eq!(owners, vec![1, 3]);
    }

    #[test]
    fn read_wait_resolves_waiting_writer_only_while_readers_hold_the_lock() {
        let mut detector = Detector::new();
        detector.complete_read(1, 10);
        detector.register_wait(2, WaitIntent::new(10, WaitMode::RwWrite));
        detector.rwlock_blocked_by_queue.insert(10);

        let intent = WaitIntent::new(10, WaitMode::RwRead);
        assert_eq!(detector.incompatible_owners(3, intent), vec![2]);

        detector.release_read(1, 10);
        assert!(detector.incompatible_owners(3, intent).is_empty());
    }

    #[test]
    fn recheck_reports_owner_that_becomes_visible_later() {
        let mut detector = Detector::new();
        detector.mutex_owners.insert(20, 1);
        detector.register_wait(2, WaitIntent::new(20, WaitMode::Mutex));

        // Owner of the first lock was not visible yet
        detector.register_wait(1, WaitIntent::new(10, WaitMode::Mutex));
        assert!(detector.recheck_wait(1, None, true).is_none());
        assert!(detector.recheck_wait(1, Some(2), true).is_some());
        // Other side of the deadlock has nothing new to report
        assert!(detector.recheck_wait(2, Some(1), true).is_none());
    }

    #[test]
    fn wait_intent_updates_forward_and_reverse_indexes() {
        let mut detector = Detector::new();
        let intent = WaitIntent::new(10, WaitMode::Mutex);

        detector.set_wait_intent(1, intent);

        assert_eq!(detector.thread_waits_for.get(&1), Some(&intent));
        assert!(detector.lock_waiters.get(&10).unwrap().contains(&1));

        detector.clear_wait_intent(1);

        assert!(!detector.thread_waits_for.contains_key(&1));
        assert!(!detector.lock_waiters.contains_key(&10));
    }

    #[test]
    fn refresh_retargets_waiter_after_owner_handoff() {
        let mut detector = Detector::new();
        detector.mutex_owners.insert(10, 2);
        detector.register_wait(1, WaitIntent::new(10, WaitMode::Mutex));
        assert_eq!(detector.wait_for_graph.outgoing(1), vec![2]);

        detector.mutex_owners.insert(10, 3);
        detector.refresh_waiters_for_lock(10);

        assert_eq!(detector.wait_for_graph.outgoing(1), vec![3]);
    }

    #[test]
    fn complete_cycle_validation_rejects_stale_older_edge() {
        let mut detector = Detector::new();
        detector.mutex_owners.insert(10, 2);
        detector.mutex_owners.insert(20, 1);
        detector.register_wait(1, WaitIntent::new(10, WaitMode::Mutex));
        detector.register_wait(2, WaitIntent::new(20, WaitMode::Mutex));

        assert!(detector.validate_wait_cycle(&[1, 2]));

        detector.mutex_owners.insert(10, 3);

        assert!(!detector.validate_wait_cycle(&[1, 2]));
    }

    #[test]
    fn stale_cycle_is_not_converted_to_deadlock_report() {
        let mut detector = Detector::new();
        detector.mutex_owners.insert(10, 2);
        detector.mutex_owners.insert(20, 1);
        detector.register_wait(1, WaitIntent::new(10, WaitMode::Mutex));
        let cycle = detector
            .register_wait(2, WaitIntent::new(20, WaitMode::Mutex))
            .expect("cycle");

        detector.mutex_owners.insert(10, 3);

        assert!(detector.validated_deadlock_info(cycle).is_none());
    }
    #[test]
    fn register_wait_records_every_incompatible_owner_after_finding_cycle() {
        let mut detector = Detector::new();
        for owner in [2, 3, 4] {
            detector
                .rwlock_readers
                .entry(10)
                .or_default()
                .insert(owner, 1);
        }
        let intent = WaitIntent::new(10, WaitMode::RwWrite);
        let cycle_owner = detector.incompatible_owners(1, intent)[0];
        let dependency_lock = 20 + cycle_owner;
        detector.mutex_owners.insert(dependency_lock, 1);
        detector.register_wait(
            cycle_owner,
            WaitIntent::new(dependency_lock, WaitMode::Mutex),
        );

        assert!(detector.register_wait(1, intent).is_some());

        let mut expected = vec![2, 3, 4];
        expected.retain(|owner| *owner != cycle_owner);
        assert_eq!(detector.wait_for_graph.outgoing(1), expected);
    }

    #[test]
    fn refresh_updates_every_waiter_after_finding_cycle() {
        let mut detector = Detector::new();
        detector.mutex_owners.insert(10, 2);
        for waiter in [1, 3, 4] {
            detector.set_wait_intent(waiter, WaitIntent::new(10, WaitMode::Mutex));
            detector.wait_for_graph.add_edge(waiter, 99);
        }

        let cycle_waiter = *detector.lock_waiters[&10].iter().next().unwrap();
        detector.mutex_owners.insert(20, cycle_waiter);
        detector.register_wait(2, WaitIntent::new(20, WaitMode::Mutex));

        assert!(detector.refresh_waiters_for_lock(10).is_some());

        for waiter in [1, 3, 4] {
            let expected = if waiter == cycle_waiter {
                Vec::new()
            } else {
                vec![2]
            };
            assert_eq!(detector.wait_for_graph.outgoing(waiter), expected);
        }
    }

    #[test]
    fn stale_candidate_returns_valid_cycle_found_during_refresh() {
        let mut detector = Detector::new();
        detector.mutex_owners.insert(10, 2);
        detector.mutex_owners.insert(20, 1);
        detector.set_wait_intent(1, WaitIntent::new(10, WaitMode::Mutex));
        detector.set_wait_intent(2, WaitIntent::new(20, WaitMode::Mutex));
        detector.wait_for_graph.add_edge(1, 3);
        detector.wait_for_graph.add_edge(2, 1);

        let info = detector
            .validated_deadlock_info(vec![1, 3])
            .expect("refresh should recover the current cycle");

        let mut cycle = info.thread_cycle;
        cycle.sort_unstable();
        assert_eq!(cycle, vec![1, 2]);
    }

    #[test]
    fn contended_mutex_acquisition_refreshes_existing_waiters() {
        let mut detector = Detector::new();
        detector.mutex_owners.insert(10, 2);
        detector.register_wait(1, WaitIntent::new(10, WaitMode::Mutex));
        assert_eq!(detector.wait_for_graph.outgoing(1), vec![2]);

        detector.complete_acquire(3, 10);

        assert_eq!(detector.wait_for_graph.outgoing(1), vec![3]);
    }
}
