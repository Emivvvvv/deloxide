# Tracked primitives

Deloxide only sees its own locks. Start Deloxide, then replace the locks in the part of
your program that you want to check. You use them like the locks you already know.

```rust,no_run
# extern crate deloxide;
use deloxide::{Condvar, Deloxide, Mutex, RwLock};

Deloxide::new()
    .callback(|report| eprintln!("deadlock report: {report:?}"))
    .start()
    .expect("start Deloxide");

let counter = Mutex::new(0);
*counter.lock() += 1;

let settings = RwLock::new(String::from("ready"));
assert_eq!(settings.read().as_str(), "ready");
settings.write().push_str(" for work");

let ready = Condvar::new();
let _ = ready;
```

All methods are on docs.rs: [`Mutex`](https://docs.rs/deloxide/1.2.0/deloxide/struct.Mutex.html),
[`RwLock`](https://docs.rs/deloxide/1.2.0/deloxide/struct.RwLock.html),
[`Condvar`](https://docs.rs/deloxide/1.2.0/deloxide/struct.Condvar.html) and
[`Deloxide::start`](https://docs.rs/deloxide/1.2.0/deloxide/struct.Deloxide.html#method.start).

## Change the imports

```text
// Before: use std::sync::{Condvar, Mutex, RwLock};
// Before: use parking_lot::{Condvar, Mutex, RwLock};
use deloxide::{Condvar, Mutex, RwLock};
```

You can run these examples from the repository:
[`basic_mutex`](https://github.com/Emivvvvv/deloxide/blob/main/examples/basic_mutex.rs),
[`rwlock`](https://github.com/Emivvvvv/deloxide/blob/main/examples/rwlock.rs) and
[`condvar`](https://github.com/Emivvvvv/deloxide/blob/main/examples/condvar.rs).

`Mutex::lock`, `RwLock::read` and `RwLock::write` return the guard directly. The lock is
released when the guard is dropped, so keep guards in small scopes or call `drop(guard)`.

If you come from `std::sync`, remove the `.unwrap()` after `lock()`. Deloxide uses
`parking_lot` inside, so there is no `LockResult` and no poisoning:

```rust,no_run
# extern crate deloxide;
use deloxide::Mutex;

let jobs = Mutex::new(Vec::<String>::new());
jobs.lock().push("index".to_owned()); // Nothing to unwrap.
assert_eq!(jobs.lock().len(), 1);
```

If your program uses poisoning to notice that a thread panicked, you need another way to
do that.

## Mutex, RwLock and Condvar

`Mutex` lets one thread in at a time. `RwLock` lets many threads read at the same time,
but only one write.

`Condvar` works with a **Deloxide `MutexGuard`**, not with a guard from `std` or
`parking_lot`. It releases the mutex while it waits and takes it back before it returns.

```rust,no_run
# extern crate deloxide;
use deloxide::{Condvar, Mutex};
use std::sync::Arc;

let state = Arc::new((Mutex::new(false), Condvar::new()));
let (lock, wake) = &*state;
let mut started = lock.lock();
while !*started {
    // We hold the mutex again when `wait` returns.
    wake.wait(&mut started);
}
```

Always wait in a loop, because a thread can wake up before the condition is true. There
are also [`wait_timeout`](https://docs.rs/deloxide/1.2.0/deloxide/struct.Condvar.html#method.wait_timeout),
[`wait_while`](https://docs.rs/deloxide/1.2.0/deloxide/struct.Condvar.html#method.wait_while)
and [`wait_timeout_while`](https://docs.rs/deloxide/1.2.0/deloxide/struct.Condvar.html#method.wait_timeout_while).

These methods take `&mut guard` and don't return the guard like `std::sync::Condvar` does.
The two methods with a timeout return `true` if the time is over.

You can't turn a read guard into a write guard. Drop the read guard first. A thread that
calls `write()` while it still reads the same lock waits for itself:

```rust,no_run
# extern crate deloxide;
use deloxide::RwLock;

let cache = RwLock::new(vec![1, 2]);
{
    let read = cache.read();
    assert_eq!(read.len(), 2);
} // The read guard is dropped here.
cache.write().push(3);
```

## Trying without waiting

[`Mutex::try_lock`](https://docs.rs/deloxide/1.2.0/deloxide/struct.Mutex.html#method.try_lock),
[`RwLock::try_read`](https://docs.rs/deloxide/1.2.0/deloxide/struct.RwLock.html#method.try_read)
and [`RwLock::try_write`](https://docs.rs/deloxide/1.2.0/deloxide/struct.RwLock.html#method.try_write)
never wait. They return `Some(guard)`, or `None` if the lock is not free right now. There
is no `TryLockError`.

```rust,no_run
# extern crate deloxide;
use deloxide::{Mutex, RwLock};

let mutex = Mutex::new(1);
if let Some(mut value) = mutex.try_lock() {
    *value += 1;
}

let config = RwLock::new(10);
let snapshot = config.try_read().map(|value| *value);
if let Some(mut value) = config.try_write() {
    *value += 1;
}
assert!(snapshot.is_some());
```

## Moving an existing program

1. Start Deloxide at the beginning of the program.
2. Replace all locks and condition variables that are used together in one part of the
   program.
3. Create the threads of that part with
   [`deloxide::thread`](https://docs.rs/deloxide/1.2.0/deloxide/thread/index.html) if you
   want to see them in the log.
4. Run it, then continue with the next part.

Replace all locks that can be part of the same deadlock. If one of them stays a `std` or
`parking_lot` lock, Deloxide sees only a part of the cycle and can't report it. See
[Coverage and limitations](../production/limitations.md).

Next, read [Lifecycle and callbacks](lifecycle.md) to handle the reports.
