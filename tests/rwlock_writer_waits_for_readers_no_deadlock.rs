use deloxide::{RwLock, thread};
use std::sync::{Arc, mpsc};
mod common;
use common::{DEADLOCK_TIMEOUT, NO_DEADLOCK_TIMEOUT, assert_no_deadlock, start_detector};

#[test]
fn test_rwlock_writer_waits_for_readers_no_deadlock() {
    let harness = start_detector();

    let lock = Arc::new(RwLock::new(42));
    let writer_lock = Arc::clone(&lock);
    let (attempt_tx, attempt_rx) = mpsc::channel();
    let (completed_tx, completed_rx) = mpsc::channel();
    let reader = lock.read();

    let writer = thread::spawn(move || {
        assert!(writer_lock.try_write().is_none());
        attempt_tx.send(()).unwrap();
        let mut g = writer_lock.write();
        *g = 43;
        drop(g);
        completed_tx.send(()).unwrap();
    });

    attempt_rx
        .recv_timeout(DEADLOCK_TIMEOUT)
        .expect("writer must observe the existing reader");
    assert!(completed_rx.try_recv().is_err());
    drop(reader);
    completed_rx
        .recv_timeout(DEADLOCK_TIMEOUT)
        .expect("writer must complete after the reader releases");
    writer.join().unwrap();
    assert_eq!(*lock.read(), 43);

    assert_no_deadlock(&harness, NO_DEADLOCK_TIMEOUT);
}
