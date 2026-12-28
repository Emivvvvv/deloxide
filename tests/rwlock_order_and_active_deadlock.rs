#![cfg(feature = "lock-order-graph")]
use deloxide::{DeadlockSource, Deloxide, Mutex, RwLock, thread};
use std::sync::{Arc, Barrier, mpsc};
use std::time::Duration;

#[test]
fn test_order_violation_does_not_hide_active_deadlock() {
    let (tx, rx) = mpsc::channel();
    Deloxide::new()
        .callback(move |info| {
            let _ = tx.send(info.source);
        })
        .start()
        .expect("Failed to initialize detector");

    let mutex = Arc::new(Mutex::new(0));
    let rwlock = Arc::new(RwLock::new(0));

    // Teach the lock order graph: rwlock -> mutex
    {
        let _w = rwlock.write();
        let _m = mutex.lock();
    }

    let barrier = Arc::new(Barrier::new(2));
    {
        let (mutex, rwlock, barrier) = (mutex.clone(), rwlock.clone(), barrier.clone());
        thread::spawn(move || {
            let _r = rwlock.read();
            barrier.wait();
            let _m = mutex.lock();
        });
    }
    thread::spawn(move || {
        let _m = mutex.lock();
        barrier.wait();
        // Violates the learned order and also closes a real cycle
        let _w = rwlock.write();
    });

    let mut sources = Vec::new();
    while let Ok(source) = rx.recv_timeout(Duration::from_secs(1)) {
        sources.push(source);
    }
    assert!(sources.contains(&DeadlockSource::LockOrderViolation));
    assert!(
        sources.contains(&DeadlockSource::WaitForGraph),
        "Active deadlock should be reported too, got {sources:?}"
    );
}
