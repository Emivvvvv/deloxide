#![cfg(feature = "logging-and-visualization")]

use deloxide::{Deloxide, LockId, Mutex, RwLock, flush_logs};
use tempfile::TempDir;

#[test]
fn test_log_has_one_event_per_acquisition() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("events.log");
    Deloxide::new().with_log(&path).start().unwrap();

    let locks = [Mutex::new(()), Mutex::new(())];
    let rwlocks = [
        RwLock::new(()),
        RwLock::new(()),
        RwLock::new(()),
        RwLock::new(()),
    ];
    drop(locks[0].lock());
    drop(locks[1].try_lock().unwrap());
    drop(rwlocks[0].write());
    drop(rwlocks[1].try_write().unwrap());
    drop(rwlocks[2].read());
    drop(rwlocks[3].try_read().unwrap());

    flush_logs().unwrap();
    let log = std::fs::read_to_string(&path).unwrap();
    let count = |lock_id: LockId, suffix: &str| {
        log.lines()
            .filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok())
            .filter(|entry| {
                entry["lock_id"] == lock_id && entry["event"].as_str().unwrap().ends_with(suffix)
            })
            .count()
    };

    let ids = locks
        .iter()
        .map(Mutex::id)
        .chain(rwlocks.iter().map(RwLock::id));
    for id in ids {
        for suffix in ["Attempt", "Acquired", "Released"] {
            assert_eq!(count(id, suffix), 1, "{suffix} events of lock {id}");
        }
    }
}
