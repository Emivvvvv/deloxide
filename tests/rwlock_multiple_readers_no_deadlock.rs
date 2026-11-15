use deloxide::{RwLock, thread};
use std::sync::{Arc, mpsc};
mod common;
use common::{DEADLOCK_TIMEOUT, NO_DEADLOCK_TIMEOUT, assert_no_deadlock, start_detector};

#[test]
fn test_rwlock_multiple_readers_no_deadlock() {
    let harness = start_detector();

    let lock = Arc::new(RwLock::new(42));
    let mut handles = Vec::new();
    let mut releases = Vec::new();
    let (ready_tx, ready_rx) = mpsc::channel();
    let (completed_tx, completed_rx) = mpsc::channel();

    for _ in 0..4 {
        let lock = Arc::clone(&lock);
        let ready_tx = ready_tx.clone();
        let completed_tx = completed_tx.clone();
        let (release_tx, release_rx) = mpsc::channel();
        releases.push(release_tx);
        handles.push(thread::spawn(move || {
            let g = lock.read();
            assert_eq!(*g, 42);
            ready_tx.send(()).unwrap();
            release_rx.recv_timeout(DEADLOCK_TIMEOUT).unwrap();
            drop(g);
            completed_tx.send(()).unwrap();
        }));
    }
    drop(ready_tx);
    drop(completed_tx);

    for _ in 0..4 {
        ready_rx
            .recv_timeout(DEADLOCK_TIMEOUT)
            .expect("all four readers must hold the lock concurrently");
    }
    for release in releases {
        release.send(()).unwrap();
    }
    for _ in 0..4 {
        completed_rx
            .recv_timeout(DEADLOCK_TIMEOUT)
            .expect("all readers must complete");
    }
    for handle in handles {
        handle.join().unwrap();
    }

    assert_no_deadlock(&harness, NO_DEADLOCK_TIMEOUT);
}
