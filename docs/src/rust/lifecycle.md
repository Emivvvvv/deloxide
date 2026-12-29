# Lifecycle and callbacks

Start Deloxide once, at the beginning of `main`, before you create locks and threads.
There is one detector for the whole process.

```rust,no_run
# extern crate deloxide;
use deloxide::{DeadlockSource, Deloxide};

Deloxide::new()
    .callback(|report| match report.source {
        DeadlockSource::WaitForGraph => {
            eprintln!("deadlock: {:?}", report.thread_cycle);
        }
        DeadlockSource::LockOrderViolation => {
            eprintln!("possible deadlock: {:?}", report.lock_order_cycle);
        }
    })
    .start()
    .expect("start Deloxide");

// Create your locks and threads after this point.
```

[Reading a report](../diagnosis/reports.md) explains the two sources. For the exact API,
see [`Deloxide`](https://docs.rs/deloxide/1.2.0/deloxide/struct.Deloxide.html) and
[`DeadlockSource`](https://docs.rs/deloxide/1.2.0/deloxide/enum.DeadlockSource.html).

## Calling start more than once

You can't stop, reset or reconfigure a running detector. A second
[`start`](https://docs.rs/deloxide/1.2.0/deloxide/struct.Deloxide.html#method.start) also
returns `Ok(())`, but it changes only some of the settings:

| Setting | What a later `start` does |
| --- | --- |
| Callback | Nothing. The first callback stays. |
| Log file | Nothing. The first log file stays and the new one is not opened. If there is no logger yet, because the first start used `no_logging()` or could not open its file, a later start can still add one. |
| Lock-order graph | With checking enabled, it starts again with an empty graph. With checking disabled, an existing graph stays. |
| Stress mode and its configuration | Always replaced, also by the defaults. |
| Spin | Always replaced. Without `with_spin()` it is turned off. |

The locks and waits that are already tracked stay as they are. If the log file can't be
opened, `start` returns an error.

If you need another configuration, use another process. This matters for tests: put
tests with different configurations into different test files, because Cargo runs each
file in `tests/` as its own process. All tests in one file share the same callback.

## Tracked threads

[`deloxide::thread`](https://docs.rs/deloxide/1.2.0/deloxide/thread/index.html) has tracked
versions of:

- [`thread::spawn`](https://docs.rs/deloxide/1.2.0/deloxide/thread/fn.spawn.html);
- [`thread::Builder`](https://docs.rs/deloxide/1.2.0/deloxide/thread/struct.Builder.html)
  with `spawn`; and
- [`Builder::spawn_scoped`](https://docs.rs/deloxide/1.2.0/deloxide/thread/struct.Builder.html#method.spawn_scoped).

They tell the detector when a thread starts and exits. With logging, the log also shows
which thread created which. Other common items such as `JoinHandle`, `current`, `sleep`,
`park` and `yield_now` are the ones from `std::thread`.

```rust,no_run
# extern crate deloxide;
use deloxide::thread;

let named = thread::Builder::new()
    .name("indexer".to_owned())
    .spawn(|| 42)
    .expect("create thread");
assert_eq!(named.join().expect("thread result"), 42);

let value = 0;
thread::scope(|scope| {
    // `scope.spawn` is the one from std, so use the Builder here.
    thread::Builder::new()
        .spawn_scoped(scope, || assert_eq!(value, 0))
        .expect("create scoped thread")
        .join()
        .expect("scoped thread result");
});
```

[`thread::scope`](https://docs.rs/deloxide/1.2.0/deloxide/thread/fn.scope.html) gives you
the `Scope` of the standard library. So `scope.spawn(...)` works, but it doesn't record
when the thread starts and exits.

You don't have to use these functions. Deloxide locks also work in threads created with
`std::thread::spawn`, and their deadlocks are found. You only lose the start and exit
records.

## Writing a callback

Callbacks run one after another on their own thread, not on the thread that found the
deadlock. If a callback panics, the panic is printed to stderr and the next report still
arrives. The default callback panics with the report, so it prints the report but
doesn't stop your program. Set your own callback if you want something else.

Keep the callback short. If it does slow work, the next report waits. If it locks
something that is part of the deadlock, it blocks forever. The easiest way is to send
the report to another thread and do the work there:

```rust,no_run
# extern crate deloxide;
use deloxide::{DeadlockInfo, Deloxide};
use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
    mpsc,
};

let (reports_tx, reports_rx) = mpsc::sync_channel::<DeadlockInfo>(64);
let dropped = Arc::new(AtomicU64::new(0));
let callback_dropped = Arc::clone(&dropped);

Deloxide::new()
    .callback(move |report| {
        // Never blocks. A full or closed queue drops the report and counts it.
        if reports_tx.try_send(report).is_err() {
            callback_dropped.fetch_add(1, Ordering::Relaxed);
        }
    })
    .start()
    .expect("start Deloxide");

// Another thread reads reports_rx and saves the reports or sends an alert.
let _ = (reports_rx, dropped);
```

Choose a queue size that fits your program and look at the counter from time to time.

If the process exits or is killed first, a waiting callback or log write may never
finish. Save what you need before you exit the process.
