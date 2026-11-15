use deloxide::{Condvar, Mutex as DMutex, thread};
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
    mpsc,
};
mod common;
use common::{DEADLOCK_TIMEOUT, NO_DEADLOCK_TIMEOUT, assert_no_deadlock, start_detector};

#[test]
fn test_condvar_spurious_wakeup_no_deadlock() {
    let harness = start_detector();

    let m = Arc::new(DMutex::new(false));
    let cv = Arc::new(Condvar::new());
    let notify_count = Arc::new(AtomicUsize::new(0));
    let (waiting_tx, waiting_rx) = mpsc::channel();
    let (completed_tx, completed_rx) = mpsc::channel();

    let waiter = {
        let m = Arc::clone(&m);
        let cv = Arc::clone(&cv);
        let notify_count = Arc::clone(&notify_count);
        let completed_tx = completed_tx.clone();
        thread::spawn(move || {
            let mut g = m.lock();
            while !*g {
                waiting_tx.send(()).unwrap();
                cv.wait(&mut g);
            }
            drop(g);
            notify_count.fetch_add(1, Ordering::SeqCst);
            completed_tx.send(()).unwrap();
        })
    };

    let notifier = thread::spawn(move || {
        for _ in 0..3 {
            waiting_rx.recv_timeout(DEADLOCK_TIMEOUT).unwrap();
            // Taking the mutex after readiness ensures the waiter has released
            // it through wait before this notification.
            let g = m.lock();
            assert!(!*g);
            cv.notify_one();
            drop(g);
        }

        waiting_rx.recv_timeout(DEADLOCK_TIMEOUT).unwrap();
        let mut g = m.lock();
        *g = true;
        cv.notify_one();
        drop(g);
        completed_tx.send(()).unwrap();
    });

    for _ in 0..2 {
        completed_rx
            .recv_timeout(DEADLOCK_TIMEOUT)
            .expect("Condvar workers must complete");
    }
    waiter.join().unwrap();
    notifier.join().unwrap();
    assert_eq!(notify_count.load(Ordering::SeqCst), 1);
    assert_no_deadlock(&harness, NO_DEADLOCK_TIMEOUT);
}
