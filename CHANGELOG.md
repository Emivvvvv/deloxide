# Changelog

All notable user-visible changes are documented here.

## [1.2.0] - 2026-12-28

### Added

- `flush_logs` to write pending log entries before exiting the program.
- `with_spin` (`deloxide_enable_spin` in C) to try a lock a few more times before
  using the detector. It is off by default.

### Changed

- RwLock reads don't use the global detector unless a thread waits for the lock.
- With lock-order checking enabled, a blocked RwLock write can now produce both a
  `LockOrderViolation` and a `WaitForGraph` report.
- A deadlock that needs a sleeping Condvar waiter to get its mutex back is
  reported when the mutex owner blocks, without waiting for a notify.
- Lock-order checking includes RwLock reads that can block.
- Starting Deloxide again keeps the first log file and doesn't open another one.
- Flushing logs returns an error if any entry could not be written.

### Fixed

- Missed deadlocks when a read is blocked by a waiting writer.
- Missed deadlocks when an RwLock write starts waiting during a lock handoff.
- Missed deadlocks when a reader gets the lock before a waiting writer.
- Missed self deadlocks of a Mutex that is already tracked globally.
- Active deadlocks hidden by a lock order violation on RwLock writes.
- Missed Condvar deadlocks after a timeout or a notify without holding the mutex.
- Lost Mutex ownership after a caught Condvar panic.
- Read-to-write upgrades are always reported as same-thread deadlocks.
- A rare race that could hide a lock owner from a thread that starts to wait.
- Rare false deadlock reports when many threads use the same locks.
- False lock-order reports for `try_lock`, `try_write` and removed locks.
- Unlimited growth of the lock-order cache and component stress history.
- Log files truncated by a second start.
- `{timestamp}` in log directory names.
- Duplicate acquired events in logs.
- Stress testing yields after the lock is really released.
- Component stress merges connected components.

## [1.1.0] - 2026-07-29

### Added

- A complete mdBook user manual and focused microbenchmark harness.
- Mode-aware wait metadata and ownership-handoff edge refresh.

### Changed

- Active cycles validate every edge against current incompatible ownership.
- RwLock reader ownership is counted per thread.
- Blocking read-to-write upgrades are reported as same-thread deadlocks.

### Fixed

- Stale direct wait edges during ownership handoff.
- Fast-writer visibility, nonblocking read cleanup, and shared-read filtering.
- Condvar timeout cleanup and notification outside a mutex.
- Multiple simultaneous C RwLock guards on one thread.
- Callback dispatcher termination after a callback panic.

## [1.0.0]

- Initial Rust and C release with active wait-for detection, optional lock-order
  analysis, stress scheduling, logging, and visualization.
