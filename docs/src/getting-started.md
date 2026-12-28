# Your first diagnosis

This example creates a classic deadlock with two locks.

## 1. Start the detector

```rust,no_run
# extern crate deloxide;
use deloxide::{DeadlockInfo, Deloxide};

Deloxide::new()
    .callback(|report: DeadlockInfo| {
        eprintln!("source: {:?}", report.source);
        eprintln!("threads: {:?}", report.thread_cycle);
        eprintln!("waited locks: {:?}", report.thread_waiting_for_locks);
    })
    .start()
    .expect("start Deloxide");
```

Initialize Deloxide before creating the tracked locks and worker threads.

## 2. Create opposite lock order

```rust,no_run
# extern crate deloxide;
# use deloxide::{Mutex, thread};
# use std::sync::{Arc, Barrier};
# let left = Arc::new(Mutex::new(()));
# let right = Arc::new(Mutex::new(()));
# let barrier = Arc::new(Barrier::new(2));
# let left_a = Arc::clone(&left);
# let right_a = Arc::clone(&right);
# let barrier_a = Arc::clone(&barrier);
# let left_b = Arc::clone(&left);
# let right_b = Arc::clone(&right);
# let barrier_b = Arc::clone(&barrier);
let first = thread::spawn(move || {
    let _left = left_a.lock();
    barrier_a.wait();
    let _right = right_a.lock();
});

let second = thread::spawn(move || {
    let _right = right_b.lock();
    barrier_b.wait();
    let _left = left_b.lock();
});
# let _ = (first, second);
```

The barrier makes sure that both threads have their first lock before they ask for the
second. Now they wait for each other, and Deloxide calls the callback.

## 3. Read the result

```text
source: WaitForGraph
threads: [2, 3]
waited locks: [(2, 2), (3, 1)]
```

Thread 2 waits for lock 2 and thread 3 waits for lock 1. To fix it, take the locks in the
same order in both threads.

Run the complete example:

```console
cargo run --example diagnose_deadlock
```

Source: [`examples/diagnose_deadlock.rs`](https://github.com/Emivvvvv/deloxide/blob/main/examples/diagnose_deadlock.rs).
Continue with [Reading a report](diagnosis/reports.md) and
[Common hang patterns](diagnosis/patterns.md).
