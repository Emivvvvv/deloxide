use deloxide::{Mutex, RwLock, thread};
use std::sync::{Arc, mpsc};
mod common;
use common::{NO_DEADLOCK_TIMEOUT, assert_no_deadlock, start_detector};

#[test]
fn test_rwlock_failed_try_read_is_not_a_wait() {
    let harness = start_detector();

    let mutex = Arc::new(Mutex::new(()));
    let rwlock = Arc::new(RwLock::new(()));
    let (tx, rx) = mpsc::channel();

    // Thread 1: holds the mutex and fails to read
    let writer = rwlock.write();
    let reader = {
        let (mutex, rwlock) = (Arc::clone(&mutex), Arc::clone(&rwlock));
        thread::spawn(move || {
            let _guard = mutex.lock();
            assert!(rwlock.try_read().is_none());
            tx.send(()).unwrap();
            std::thread::sleep(NO_DEADLOCK_TIMEOUT);
        })
    };

    // Main thread: holds the write lock and waits for the mutex
    rx.recv().unwrap();
    let _guard = mutex.lock();
    drop(writer);
    reader.join().unwrap();

    assert_no_deadlock(&harness, NO_DEADLOCK_TIMEOUT);
}
