// src/core/stress.rs
// This module provides stress testing functionality for Deloxide
// It's only compiled when the "stress-test" feature is enabled
#![allow(dead_code)]

use crate::core::types::{LockId, ThreadId};
use fxhash::FxHashMap;
use parking_lot::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::Duration;

use rand::{Rng, rng};

/// Stress testing modes available in Deloxide
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum StressMode {
    /// No stress testing (default)
    #[default]
    None,
    /// Random preemption at lock acquisition points
    RandomPreemption,
    /// Component-based delays using lock acquisition patterns
    ComponentBased,
}

/// Configuration options for stress testing
#[derive(Debug, Clone)]
pub struct StressConfig {
    /// Probability of preemption (0.0-1.0)
    pub preemption_probability: f64,
    /// Minimum delay in microseconds
    pub min_delay_us: u64,
    /// Maximum delay in microseconds
    pub max_delay_us: u64,
    /// Whether to preempt after lock releases
    pub preempt_after_release: bool,
}

impl Default for StressConfig {
    fn default() -> Self {
        StressConfig {
            preemption_probability: 0.5,
            min_delay_us: 250,  // 250us
            max_delay_us: 2000, // 2ms
            preempt_after_release: true,
        }
    }
}

impl StressConfig {
    /// Aggressive configuration (high delay and high probability)
    pub fn aggressive() -> Self {
        Self {
            preemption_probability: 0.8,
            min_delay_us: 500,
            max_delay_us: 5000,
            preempt_after_release: true,
        }
    }

    /// Gentle configuration (low delay and low probability)
    pub fn gentle() -> Self {
        Self {
            preemption_probability: 0.2,
            min_delay_us: 20,
            max_delay_us: 100,
            preempt_after_release: false,
        }
    }
}

/// State for tracking lock relationships
#[derive(Default)]
struct ComponentTracker {
    /// Maps locks to their component IDs (ID of a lock which was in the component)
    components: FxHashMap<LockId, LockId>,
}

impl ComponentTracker {
    /// Put two locks into the same component
    ///
    /// If they already belong to different components, these components are merged.
    fn record_acquisition(&mut self, from_lock: LockId, to_lock: LockId) {
        let from_comp = *self.components.entry(from_lock).or_insert(from_lock);
        let to_comp = *self.components.entry(to_lock).or_insert(from_comp);

        if from_comp != to_comp {
            for component in self.components.values_mut() {
                if *component == to_comp {
                    *component = from_comp;
                }
            }
        }
    }

    /// Check if two locks are in the same component (potential cycle)
    fn should_delay(&self, from_lock: LockId, to_lock: LockId) -> bool {
        self.components
            .get(&from_lock)
            .is_some_and(|component| self.components.get(&to_lock) == Some(component))
    }

    /// Forget a destroyed lock
    fn remove_lock(&mut self, lock_id: LockId) {
        self.components.remove(&lock_id);
    }
}

lazy_static::lazy_static! {
    static ref COMPONENTS: Mutex<ComponentTracker> = Mutex::new(ComponentTracker::default());
}

/// Forget a destroyed lock in component-based stress testing
///
/// # Arguments
/// * `lock_id` - ID of the destroyed lock
pub fn remove_lock(lock_id: LockId) {
    COMPONENTS.lock().remove_lock(lock_id);
}

/// Whether to yield after lock releases
static YIELD_AFTER_RELEASE: AtomicBool = AtomicBool::new(false);

/// Enable or disable yielding after lock releases
pub fn set_yield_after_release(is_enabled: bool) {
    YIELD_AFTER_RELEASE.store(is_enabled, Ordering::Relaxed);
}

/// Yields when a lock guard is dropped if stress testing wants it
///
/// This must be the last field of a guard. Fields are dropped in order, so the lock
/// is already free here and other threads can take it.
pub(crate) struct ReleaseYield;

#[cfg(feature = "stress-test")]
impl Drop for ReleaseYield {
    fn drop(&mut self) {
        if YIELD_AFTER_RELEASE.load(Ordering::Relaxed) {
            #[cfg(test)]
            tests::ON_YIELD.with_borrow(|hook| hook.iter().for_each(|hook| hook()));
            thread::yield_now();
        }
    }
}

/// Apply a delay to the current thread
pub fn apply_delay(min_us: u64, max_us: u64) {
    let mut rng = rng();
    let delay_us = if min_us == max_us {
        min_us
    } else {
        rng.random_range(min_us..=max_us)
    };
    thread::sleep(Duration::from_micros(delay_us));
}

/// Perform a random preemption if probability check passes
#[allow(unused_variables)]
pub fn try_random_preemption(
    thread_id: ThreadId,
    lock_id: LockId,
    held_locks: &[LockId],
    config: &StressConfig,
) -> Option<u64> {
    // Only apply random preemption if the thread already holds locks.
    // This prevents "random backoff" which can desynchronize threads and prevent deadlocks.
    if held_locks.is_empty() {
        return None;
    }

    let prob_int = (config.preemption_probability * 1_000_000.0) as u64;
    if prob_int == 0 {
        return None;
    }

    let mut rng = rng();

    if rng.random_range(0..1_000_000) < prob_int {
        // Calculate delay
        let min_us = config.min_delay_us;
        let max_us = config.max_delay_us;

        let delay_us = if min_us == max_us {
            min_us
        } else {
            rng.random_range(min_us..=max_us)
        };
        Some(delay_us)
    } else {
        None
    }
}

/// Apply component-based delay strategy
#[allow(unused_variables)]
pub fn apply_component_delay(
    thread_id: ThreadId,
    lock_id: LockId,
    held_locks: &[LockId],
    config: &StressConfig,
) -> Option<u64> {
    if held_locks.is_empty() {
        return None;
    }

    let mut should_delay = false;

    // Check relationships with held locks
    let mut components = COMPONENTS.lock();
    for &held_lock in held_locks {
        // Record the acquisition pattern for future analysis
        components.record_acquisition(held_lock, lock_id);

        // Check if this acquisition pattern should be delayed
        should_delay |= components.should_delay(held_lock, lock_id);
    }
    drop(components); // Release lock before returning

    if should_delay {
        // Calculate delay
        let min_us = config.min_delay_us;
        let max_us = config.max_delay_us;

        let mut rng = rng();
        let delay_us = if min_us == max_us {
            min_us
        } else {
            rng.random_range(min_us..=max_us)
        };
        Some(delay_us)
    } else {
        None
    }
}

/// Apply stress testing before lock acquisition
pub fn calculate_stress_delay(
    mode: StressMode,
    thread_id: ThreadId,
    lock_id: LockId,
    held_locks: &[LockId],
    config: &StressConfig,
) -> Option<u64> {
    match mode {
        StressMode::None => None,

        StressMode::RandomPreemption => {
            try_random_preemption(thread_id, lock_id, held_locks, config)
        }

        StressMode::ComponentBased => apply_component_delay(thread_id, lock_id, held_locks, config),
    }
}

#[cfg(all(test, feature = "stress-test"))]
mod tests {
    use super::*;
    use crate::core::detector::GLOBAL_DETECTOR;
    use std::cell::RefCell;
    use std::sync::Arc;

    thread_local! {
        /// Called by `ReleaseYield` just before it yields
        pub(super) static ON_YIELD: RefCell<Option<Box<dyn Fn()>>> = const { RefCell::new(None) };
    }

    #[test]
    fn components_are_merged_and_removed() {
        let mut tracker = ComponentTracker::default();
        tracker.record_acquisition(1, 2);
        tracker.record_acquisition(3, 4);
        assert!(!tracker.should_delay(1, 4));

        for _ in 0..1000 {
            tracker.record_acquisition(2, 3);
        }
        assert!(tracker.should_delay(1, 4));
        assert_eq!(tracker.components.len(), 4);

        for lock in 1..=4 {
            tracker.remove_lock(lock);
        }
        assert!(tracker.components.is_empty());
    }

    #[test]
    fn locks_are_free_when_yielding_after_release() {
        let mutex = Arc::new(crate::Mutex::new(()));
        let rwlock = Arc::new(crate::RwLock::new(()));
        let yields = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        set_yield_after_release(true);

        let hook = {
            let (mutex, rwlock, yields) = (mutex.clone(), rwlock.clone(), yields.clone());
            move || {
                assert!(
                    GLOBAL_DETECTOR
                        .try_lock_for(Duration::from_secs(1))
                        .is_some()
                );
                assert!(mutex.is_free() && rwlock.is_free());
                yields.fetch_add(1, Ordering::Relaxed);
            }
        };
        ON_YIELD.set(Some(Box::new(hook)));

        drop(mutex.lock());
        drop(rwlock.write());
        drop(rwlock.read());

        ON_YIELD.set(None);
        set_yield_after_release(false);
        assert_eq!(yields.load(Ordering::Relaxed), 3);
    }
}
