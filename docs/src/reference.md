# Reference

A short overview of the words, features and defaults used in this book.

## Terminology

| Term | Meaning |
| --- | --- |
| Tracked lock | A Deloxide `Mutex` or `RwLock`, from Rust or C. A Deloxide `Condvar` is tracked too. |
| Wait-for graph | Shows which thread waits for which other thread right now. |
| Active deadlock | A cycle in the wait-for graph, reported as `WaitForGraph`. |
| Lock-order graph | Remembers which lock was taken while another one was held. Optional. |
| Possible deadlock | A cycle in the lock-order graph, reported as `LockOrderViolation`. It may never block your program. |
| Callback | Your function that receives the reports. |

## Features

| Feature | In the default build | What it adds | From C |
| --- | --- | --- | --- |
| Active deadlock detection | Yes | Reports threads that block each other | Yes |
| `logging-and-visualization` | No | A log of all events and a viewer | Build the library with it and pass a log path to `deloxide_init` |
| `lock-order-graph` | No | Reports risky lock orders | Not available |
| `stress-test` | No | Delays that make deadlocks happen more often | Call the stress functions before `deloxide_init`. They return `-1` without the feature. |

## Report fields

| Field | Contents |
| --- | --- |
| `source` | `WaitForGraph` or `LockOrderViolation` |
| `thread_cycle` | Thread IDs in the order of the waits. Only one thread for a lock-order report. |
| `thread_waiting_for_locks` | `(thread_id, lock_id)`: which thread wanted which lock |
| `lock_order_cycle` | The locks in a circle for a lock-order report, otherwise empty |
| `timestamp` | When it was found, in ISO 8601 |
| `verification_request` | Optional `(lock_id, thread_id)`, normally empty |

[Reading a report](diagnosis/reports.md) explains them with examples. A Rust callback
receives this as a struct. A C callback receives it as a JSON string that is only valid
inside the callback, see the [C guide](c-guide.md#initialization-and-callback).

## Defaults

| Setting | Default |
| --- | --- |
| Detector | One for the whole process. Start it before you create locks. A second `deloxide_init` in C returns `1`. For Rust, see [Calling start more than once](rust/lifecycle.md#calling-start-more-than-once). |
| Active deadlock detection | Always on |
| Lock-order checking | On in Rust if the feature is compiled, always off in C |
| Logging | On in Rust if the feature is compiled, writes to `deloxide.log`. In C you pass a path, or `NULL` for no log. |
| Stress testing | Off |
| Spin | Off. See [Spinning before a wait](rust/features.md#spinning-before-a-wait). |
| Callback | Rust: panics on the callback thread. C: you can pass `NULL` for no callback. |

The detector runs until the process exits. In C, destroy a lock only when no thread uses
it anymore.

## Supported platforms

The Rust crate is tested on Linux, macOS and Windows. The C interface is tested on Linux.

There are no prebuilt C libraries, so build the C library from source. The macros for
tracked threads need `pthread`. On Windows, register threads yourself as shown in the
[C guide](c-guide.md#tracked-threads).

## Compared with other ways

| Way | What it looks at | What a report means |
| --- | --- | --- |
| Deloxide, default | Which thread waits for which now | A real deadlock |
| Deloxide, lock-order graph | The order of earlier locks | A possible deadlock |
| Timeout or watchdog | Time without progress | Something is stuck, but not why |
| Static analysis | The code | A possible problem, depends on the analysis |

[Why Deloxide](comparison.md) has more about this.

## Links

- [Rust API on docs.rs](https://docs.rs/deloxide/1.2.0/deloxide/)
- [C header](https://github.com/Emivvvvv/deloxide/blob/main/include/deloxide.h)
- [Source code and issues](https://github.com/Emivvvvv/deloxide)
- [July 2026 measurements](https://github.com/Emivvvvv/deloxide/blob/main/docs/performance/evaluation-2026-07-29.md)
- [Microbenchmark notes](https://github.com/Emivvvvv/deloxide/blob/main/docs/performance/microbench-methodology.md)
- [Releases](https://github.com/Emivvvvv/deloxide/releases)
- [Changelog](https://github.com/Emivvvvv/deloxide/blob/main/CHANGELOG.md)
- [Contributing guide](https://github.com/Emivvvvv/deloxide/blob/main/CONTRIBUTING.md)
