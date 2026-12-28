#![cfg(feature = "logging-and-visualization")]

use deloxide::{Deloxide, Mutex, flush_logs};
use tempfile::TempDir;

#[test]
fn test_logger_initialization() {
    let dir = TempDir::new().unwrap();
    let first = dir.path().join("first.log");
    let second = dir.path().join("second.log");

    // A directory can't be opened as a log file
    assert!(Deloxide::new().with_log(dir.path()).start().is_err());

    // Logging can still be started after an error
    Deloxide::new().with_log(&first).start().unwrap();
    drop(Mutex::new(()).lock());
    flush_logs().unwrap();
    let before = std::fs::read_to_string(&first).unwrap();
    assert!(before.contains("MutexAcquired"));

    // Later calls should not touch any log file
    Deloxide::new().with_log(&second).start().unwrap();
    Deloxide::new().with_log(&first).start().unwrap();
    drop(Mutex::new(()).lock());
    flush_logs().unwrap();
    assert!(!second.exists());
    let after = std::fs::read_to_string(&first).unwrap();
    assert!(after.starts_with(&before));
    assert!(after.len() > before.len());
}
