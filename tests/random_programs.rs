use deloxide::{Mutex, MutexGuard, RwLock, RwLockReadGuard, RwLockWriteGuard, thread};
use rand::rngs::StdRng;
use rand::{Rng, SeedableRng};
use std::collections::HashSet;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};
mod common;
use common::start_detector;

const PROGRAMS: u64 = 150;
const STEPS: usize = 30;
/// A program that neither finishes nor gets reported until then is a missed deadlock
const PROGRAM_TIMEOUT: Duration = Duration::from_secs(10);

enum Lock {
    Mutex(Mutex<()>),
    RwLock(RwLock<()>),
}

#[allow(dead_code)]
enum Guard<'a> {
    Mutex(MutexGuard<'a, ()>),
    Read(RwLockReadGuard<'a, ()>),
    Write(RwLockWriteGuard<'a, ()>),
}

/// Randomly take and release locks, a thread never takes a lock it already holds
fn run_thread(locks: &[Lock], mut rng: StdRng) {
    let mut guards: Vec<(usize, Guard)> = Vec::new();
    for _ in 0..STEPS {
        if !guards.is_empty() && (guards.len() == locks.len() || rng.random_bool(0.4)) {
            guards.swap_remove(rng.random_range(0..guards.len()));
        } else {
            let index = rng.random_range(0..locks.len());
            if guards.iter().any(|(held, _)| *held == index) {
                continue;
            }
            let guard = match &locks[index] {
                Lock::Mutex(lock) => Guard::Mutex(lock.lock()),
                Lock::RwLock(lock) if rng.random_bool(0.5) => Guard::Read(lock.read()),
                Lock::RwLock(lock) => Guard::Write(lock.write()),
            };
            guards.push((index, guard));
        }
        if rng.random_bool(0.3) {
            std::thread::sleep(Duration::from_micros(rng.random_range(0..60)));
        }
    }
}

/// A program must either finish or be reported as a deadlock, but not both
#[test]
fn test_random_programs() {
    let harness = start_detector();
    let mut deadlocks = 0;

    for seed in 0..PROGRAMS {
        let mut rng = StdRng::seed_from_u64(seed);
        let locks: Arc<Vec<Lock>> = Arc::new(
            (0..rng.random_range(2..5))
                .map(|_| match rng.random_bool(0.4) {
                    true => Lock::Mutex(Mutex::new(())),
                    false => Lock::RwLock(RwLock::new(())),
                })
                .collect(),
        );
        let lock_ids: HashSet<_> = locks
            .iter()
            .map(|lock| match lock {
                Lock::Mutex(lock) => lock.id(),
                Lock::RwLock(lock) => lock.id(),
            })
            .collect();

        let thread_count = rng.random_range(2..5);
        let finished = Arc::new(AtomicUsize::new(0));
        for _ in 0..thread_count {
            let (locks, finished) = (Arc::clone(&locks), Arc::clone(&finished));
            let rng = StdRng::seed_from_u64(rng.random());
            thread::spawn(move || {
                run_thread(&locks, rng);
                finished.fetch_add(1, Ordering::SeqCst);
            });
        }

        let is_finished = || finished.load(Ordering::SeqCst) == thread_count;
        let is_reported = |timeout| {
            harness.rx.recv_timeout(timeout).is_ok_and(|info| {
                // Deadlocked threads of older programs are still alive
                info.thread_waiting_for_locks
                    .iter()
                    .any(|(_, lock_id)| lock_ids.contains(lock_id))
            })
        };

        let start = Instant::now();
        let mut reported = false;
        while !reported && !is_finished() {
            assert!(
                start.elapsed() < PROGRAM_TIMEOUT,
                "Program {seed} is blocked but no deadlock is reported"
            );
            reported = is_reported(Duration::from_millis(1));
        }

        // Reports are sent by another thread, give it some time
        reported |= is_reported(Duration::from_millis(5));
        assert!(
            !(reported && is_finished()),
            "Program {seed} finished but a deadlock is reported"
        );
        deadlocks += usize::from(reported);
    }

    println!("✔ {deadlocks} of {PROGRAMS} random programs deadlocked and all were reported");
    assert!(deadlocks > 0, "Programs should have some deadlocks");
}
