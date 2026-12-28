use deloxide::{RwLock, thread};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::time::Duration;
mod common;
use common::{assert_no_deadlock, start_detector};

const WRITERS: usize = 6;
const HOLD_TIME: Duration = Duration::from_millis(250);

#[test]
fn test_reader_gets_its_turn_between_busy_writers() {
    let harness = start_detector();
    let lock = Arc::new(RwLock::new(0));
    let stop = Arc::new(AtomicBool::new(false));

    // The lock is never free, a writer gets it back after all others had it
    let writers: Vec<_> = (0..WRITERS)
        .map(|_| {
            let lock = Arc::clone(&lock);
            let stop = Arc::clone(&stop);
            thread::spawn(move || {
                while !stop.load(Ordering::Relaxed) {
                    let _guard = lock.write();
                    thread::sleep(HOLD_TIME);
                }
            })
        })
        .collect();
    while lock.try_read().is_some() {
        thread::yield_now();
    }

    let (tx, rx) = mpsc::channel();
    let reader = thread::spawn(move || {
        let value = *lock.read();
        tx.send(value).unwrap();
    });
    let result = rx.recv_timeout(Duration::from_secs(15));

    stop.store(true, Ordering::Relaxed);
    for writer in writers {
        writer.join().unwrap();
    }
    reader.join().unwrap();
    assert!(result.is_ok(), "the writers never let the reader in");
    assert_no_deadlock(&harness, Duration::from_millis(50));
}
