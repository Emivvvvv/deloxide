use deloxide::{Condvar, Mutex, thread};
use std::time::Duration;
mod common;
use common::{DEADLOCK_TIMEOUT, expect_deadlock, start_detector};

#[test]
fn test_mutex_self_deadlock() {
    let harness = start_detector();

    thread::spawn(|| {
        let lock = Mutex::new(0);
        let cv = Condvar::new();

        // Waiting on a condvar makes the detector track this guard globally
        let mut guard = lock.lock();
        assert!(cv.wait_timeout(&mut guard, Duration::ZERO));

        // Locking the same mutex again never returns
        let _again = lock.lock();
    });

    let info = expect_deadlock(&harness, DEADLOCK_TIMEOUT);
    assert_eq!(
        info.thread_cycle.len(),
        1,
        "Deadlock should involve 1 thread"
    );
    println!("✔ Detected mutex self deadlock: {:?}", info.thread_cycle);
}
