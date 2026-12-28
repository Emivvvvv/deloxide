use deloxide::{Condvar, Mutex, thread};
use std::sync::{Arc, Barrier};
use std::time::Duration;
mod common;
use common::{DEADLOCK_TIMEOUT, expect_deadlock, start_detector};

#[test]
fn test_condvar_timeout_deadlock() {
    let harness = start_detector();

    let m_a = Arc::new(Mutex::new(()));
    let m_b = Arc::new(Mutex::new(()));
    let barrier = Arc::new(Barrier::new(2));

    // Thread 1: holds A, sleeps on the condvar and needs B back after the timeout
    {
        let (m_a, m_b, barrier) = (m_a.clone(), m_b.clone(), barrier.clone());
        thread::spawn(move || {
            let cv = Condvar::new();
            let _guard_a = m_a.lock();
            let mut guard_b = m_b.lock();
            barrier.wait();
            cv.wait_timeout(&mut guard_b, Duration::from_millis(100));
        });
    }

    // Thread 2: gets B while thread 1 sleeps, then needs A
    thread::spawn(move || {
        barrier.wait();
        let _guard_b = m_b.lock();
        let _guard_a = m_a.lock();
    });

    // Nobody calls notify, the timeout alone must be enough
    let info = expect_deadlock(&harness, DEADLOCK_TIMEOUT);
    assert_eq!(
        info.thread_cycle.len(),
        2,
        "Deadlock should involve 2 threads"
    );
    println!(
        "✔ Detected condvar timeout deadlock: {:?}",
        info.thread_cycle
    );
}
