use deloxide::{Condvar, Mutex, thread};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, Barrier, mpsc};
use std::time::Duration;
mod common;
use common::{DEADLOCK_TIMEOUT, expect_deadlock, start_detector};

#[test]
fn test_deadlock_after_caught_condvar_panic() {
    let harness = start_detector();

    let cv = Arc::new(Condvar::new());
    let m_a = Arc::new(Mutex::new(()));
    let m_b = Arc::new(Mutex::new(()));
    let barrier = Arc::new(Barrier::new(2));

    // Keep a thread waiting on the condvar with another mutex
    let other = Arc::new(Mutex::new(()));
    let (ready_tx, ready_rx) = mpsc::channel();
    {
        let (cv, other) = (cv.clone(), other.clone());
        thread::spawn(move || {
            let mut guard = other.lock();
            ready_tx.send(()).unwrap();
            cv.wait(&mut guard);
        });
    }
    ready_rx.recv().unwrap();
    drop(other.lock()); // the waiter is asleep now

    // Thread 1: waiting with a second mutex panics but A stays locked
    {
        let (m_a, m_b, barrier) = (m_a.clone(), m_b.clone(), barrier.clone());
        thread::spawn(move || {
            let mut guard_a = m_a.lock();
            let result = catch_unwind(AssertUnwindSafe(|| {
                cv.wait_timeout(&mut guard_a, Duration::ZERO);
            }));
            assert!(result.is_err());
            barrier.wait();
            let _guard_b = m_b.lock();
        });
    }

    // Thread 2: classic cycle
    thread::spawn(move || {
        let _guard_b = m_b.lock();
        barrier.wait();
        let _guard_a = m_a.lock();
    });

    let info = expect_deadlock(&harness, DEADLOCK_TIMEOUT);
    assert_eq!(
        info.thread_cycle.len(),
        2,
        "Deadlock should involve 2 threads"
    );
}
