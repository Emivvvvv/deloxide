#![cfg(feature = "lock-order-graph")]

use deloxide::{DeadlockInfo, DeadlockSource, Deloxide, Mutex, RwLock};
use std::sync::mpsc;
use std::time::Duration;

fn expect_violation(rx: &mpsc::Receiver<DeadlockInfo>) {
    let info = rx
        .recv_timeout(Duration::from_secs(1))
        .expect("Lock order violation should be reported");
    assert_eq!(info.source, DeadlockSource::LockOrderViolation);
}

fn expect_no_violation(rx: &mpsc::Receiver<DeadlockInfo>) {
    assert!(
        rx.recv_timeout(Duration::from_millis(200)).is_err(),
        "Safe order should not be reported"
    );
}

#[test]
fn test_lock_order_modes() {
    let (tx, rx) = mpsc::channel();
    let detector = Deloxide::new().callback(move |info| {
        let _ = tx.send(info);
    });
    #[cfg(feature = "logging-and-visualization")]
    let detector = detector.no_logging();
    detector.start().expect("Failed to initialize detector");

    // try_lock in reverse order can't block
    let a = Mutex::new(());
    let b = Mutex::new(());
    {
        let _a = a.lock();
        let _b = b.lock();
    }
    {
        let _b = b.lock();
        let _a = a.try_lock().unwrap();
    }
    expect_no_violation(&rx);

    // But locks taken with try_lock are still held while we wait for others
    let c = Mutex::new(());
    {
        let _a = a.try_lock().unwrap();
        let _c = c.lock();
    }
    {
        let _c = c.lock();
        let _a = a.lock();
    }
    expect_violation(&rx);

    // try_write in reverse order can't block
    let m = Mutex::new(());
    let rw = RwLock::new(());
    {
        let _w = rw.write();
        let _m = m.lock();
    }
    {
        let _m = m.lock();
        let _w = rw.try_write().unwrap();
    }
    {
        let _m = m.lock();
        let _r = rw.try_read().unwrap();
    }
    expect_no_violation(&rx);

    // A reader waits for the writer
    {
        let _m = m.lock();
        let _r = rw.read();
    }
    expect_violation(&rx);

    // Readers don't wait for each other
    let m = Mutex::new(());
    let rw = RwLock::new(());
    {
        let _r = rw.read();
        let _m = m.lock();
    }
    {
        let _m = m.lock();
        let _r = rw.read();
    }
    expect_no_violation(&rx);

    // A writer waits for the reader
    {
        let _m = m.lock();
        let _w = rw.write();
    }
    expect_violation(&rx);
}
