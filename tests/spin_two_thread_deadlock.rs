use deloxide::{Deloxide, Mutex, RwLock, thread};
use std::sync::{Arc, Barrier, mpsc};
use std::time::Duration;

const DEADLOCK_TIMEOUT: Duration = Duration::from_secs(3);
const THREADS: usize = 4;
const STEPS: usize = 20_000;

#[test]
fn test_spin_keeps_counts_and_finds_deadlock() {
    let (tx, rx) = mpsc::channel();
    let builder = Deloxide::new().with_spin().callback(move |info| {
        let _ = tx.send(info);
    });
    #[cfg(feature = "lock-order-graph")]
    let builder = builder.no_lock_order_checking();
    #[cfg(feature = "logging-and-visualization")]
    let builder = builder.no_logging();
    builder.start().expect("Failed to initialize detector");

    let locks = Arc::new((Mutex::new(0), RwLock::new(0)));
    let workers: Vec<_> = (0..THREADS)
        .map(|_| {
            let locks = Arc::clone(&locks);
            thread::spawn(move || {
                for step in 0..STEPS {
                    *locks.0.lock() += 1;
                    if step % 2 == 0 {
                        *locks.1.write() += 1;
                    } else {
                        assert!(*locks.1.read() > 0);
                    }
                }
            })
        })
        .collect();
    for worker in workers {
        worker.join().unwrap();
    }
    assert_eq!(*locks.0.lock(), THREADS * STEPS);
    assert_eq!(*locks.1.read(), THREADS * STEPS / 2);
    assert!(rx.try_recv().is_err(), "Unexpected deadlock detected");

    // One thread holds the Mutex and wants the RwLock, the other does the opposite
    let barrier = Arc::new(Barrier::new(2));
    let (first, first_barrier) = (Arc::clone(&locks), Arc::clone(&barrier));
    thread::spawn(move || {
        let _mutex = first.0.lock();
        first_barrier.wait();
        let _write = first.1.write();
    });
    thread::spawn(move || {
        let _read = locks.1.read();
        barrier.wait();
        let _mutex = locks.0.lock();
    });

    let info = rx
        .recv_timeout(DEADLOCK_TIMEOUT)
        .expect("No deadlock detected with the spin enabled");
    assert_eq!(info.thread_cycle.len(), 2);
}
