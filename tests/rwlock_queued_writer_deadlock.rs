use deloxide::{RwLock, thread};
use std::sync::{Arc, mpsc};
mod common;
use common::{DEADLOCK_TIMEOUT, expect_deadlock, start_detector};

#[test]
fn test_rwlock_queued_writer_deadlock() {
    let harness = start_detector();

    let lock = Arc::new(RwLock::new(0));
    let (ready_tx, ready_rx) = mpsc::channel();

    // Thread 1: reads the same lock again while a writer is waiting
    {
        let lock = Arc::clone(&lock);
        thread::spawn(move || {
            let _first = lock.read();
            ready_tx.send(()).unwrap();
            // New readers are blocked as soon as the writer starts waiting
            while lock.try_read().is_some() {
                std::thread::yield_now();
            }
            let _second = lock.read();
        });
    }

    // Thread 2: waits for the first read guard
    ready_rx.recv().unwrap();
    thread::spawn(move || {
        let _w = lock.write();
    });

    let info = expect_deadlock(&harness, DEADLOCK_TIMEOUT);
    assert_eq!(
        info.thread_cycle.len(),
        2,
        "Deadlock should involve the reader and the waiting writer"
    );

    // Blocked reader checks its wait periodically but must report only once
    assert!(
        harness
            .rx
            .recv_timeout(std::time::Duration::from_millis(300))
            .is_err(),
        "Same deadlock should not be reported again"
    );
    println!("✔ Detected queued writer deadlock: {:?}", info.thread_cycle);
}
