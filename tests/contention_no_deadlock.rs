use deloxide::{Mutex, RwLock, thread};
use std::sync::Arc;
use std::time::{Duration, Instant};
mod common;
use common::{NO_DEADLOCK_TIMEOUT, assert_no_deadlock, start_detector};

const THREADS: usize = 6;
const DURATION: Duration = Duration::from_secs(2);

/// Threads always take the locks in the same order, so they can never deadlock
#[test]
fn test_contention_is_not_reported_as_deadlock() {
    let harness = start_detector();

    let locks = Arc::new((RwLock::new(0u64), Mutex::new(0u64), RwLock::new(0u64)));
    let start = Instant::now();
    let workers: Vec<_> = (0..THREADS)
        .map(|index| {
            let locks = Arc::clone(&locks);
            thread::spawn(move || {
                let mut step = index;
                while start.elapsed() < DURATION {
                    step += 1;
                    match step % 5 {
                        0 => *locks.0.write() += 1,
                        1 => *locks.1.lock() += 1,
                        2 => {
                            let first = locks.0.read();
                            *locks.1.lock() += *first % 2;
                        }
                        3 => {
                            let mut second = locks.1.lock();
                            *second += *locks.2.read() % 2;
                        }
                        _ => {
                            let first = locks.0.read();
                            *locks.2.write() += *first % 2;
                        }
                    }
                }
            })
        })
        .collect();

    for worker in workers {
        worker.join().unwrap();
    }
    assert_no_deadlock(&harness, NO_DEADLOCK_TIMEOUT);
}
