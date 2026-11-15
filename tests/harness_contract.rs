#[allow(dead_code)]
mod common;

use common::{DetectorHarness, expect_deadlock};
use deloxide::{DeadlockInfo, DeadlockSource};
use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;

fn harness_with_report(source: DeadlockSource) -> DetectorHarness {
    let (tx, rx) = mpsc::channel();
    tx.send(DeadlockInfo {
        source,
        thread_cycle: vec![7, 9],
        thread_waiting_for_locks: vec![(7, 11), (9, 13)],
        lock_order_cycle: (source == DeadlockSource::LockOrderViolation)
            .then_some(vec![11, 13, 11]),
        timestamp: String::new(),
        verification_request: None,
    })
    .unwrap();

    DetectorHarness {
        rx,
        detected: Arc::new(Mutex::new(true)),
    }
}

#[test]
fn expect_deadlock_accepts_active_report() {
    let harness = harness_with_report(DeadlockSource::WaitForGraph);
    let report = expect_deadlock(&harness, Duration::from_secs(1));

    assert_eq!(report.source, DeadlockSource::WaitForGraph);
    assert_eq!(report.thread_cycle, vec![7, 9]);
    assert_eq!(report.thread_waiting_for_locks, vec![(7, 11), (9, 13)]);
}

#[test]
#[should_panic(expected = "expected WaitForGraph")]
fn expect_deadlock_rejects_order_warning() {
    let harness = harness_with_report(DeadlockSource::LockOrderViolation);
    expect_deadlock(&harness, Duration::from_secs(1));
}
