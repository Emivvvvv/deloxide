# Features and configuration

Deloxide's features are Cargo features, so you choose them when you build your program.
Start with the default build and add a feature when you need it.

These are always available:
[`Deloxide`](https://docs.rs/deloxide/1.2.0/deloxide/struct.Deloxide.html),
[`Mutex`](https://docs.rs/deloxide/1.2.0/deloxide/struct.Mutex.html),
[`RwLock`](https://docs.rs/deloxide/1.2.0/deloxide/struct.RwLock.html),
[`Condvar`](https://docs.rs/deloxide/1.2.0/deloxide/struct.Condvar.html),
[`DeadlockInfo`](https://docs.rs/deloxide/1.2.0/deloxide/struct.DeadlockInfo.html)
and [`thread`](https://docs.rs/deloxide/1.2.0/deloxide/thread/index.html).

| Feature | What you get | What it costs | Good for |
| --- | --- | --- | --- |
| Default | Deadlock detection and callbacks | Tracking of locks and waits | Tests and production |
| `logging-and-visualization` | [`with_log`](https://docs.rs/deloxide/1.2.0/deloxide/struct.Deloxide.html#method.with_log), [`no_logging`](https://docs.rs/deloxide/1.2.0/deloxide/struct.Deloxide.html#method.no_logging), [`flush_logs`](https://docs.rs/deloxide/1.2.0/deloxide/fn.flush_logs.html), [`showcase`](https://docs.rs/deloxide/1.2.0/deloxide/fn.showcase.html), [`showcase_this`](https://docs.rs/deloxide/1.2.0/deloxide/fn.showcase_this.html) | An event for each operation, written to a file by a background thread | Seeing how a deadlock happened |
| `lock-order-graph` | [`with_lock_order_checking`](https://docs.rs/deloxide/1.2.0/deloxide/struct.Deloxide.html#method.with_lock_order_checking), [`no_lock_order_checking`](https://docs.rs/deloxide/1.2.0/deloxide/struct.Deloxide.html#method.no_lock_order_checking) | A graph of lock orders, checked for cycles | Development and CI |
| `stress-test` | [`StressConfig`](https://docs.rs/deloxide/1.2.0/deloxide/struct.StressConfig.html), [`StressMode`](https://docs.rs/deloxide/1.2.0/deloxide/enum.StressMode.html), [`with_random_stress`](https://docs.rs/deloxide/1.2.0/deloxide/struct.Deloxide.html#method.with_random_stress), [`with_component_stress`](https://docs.rs/deloxide/1.2.0/deloxide/struct.Deloxide.html#method.with_component_stress), [`with_stress_config`](https://docs.rs/deloxide/1.2.0/deloxide/struct.Deloxide.html#method.with_stress_config) | Delays around lock operations | Tests that look for a deadlock |

Choose one of these lines for your `Cargo.toml`:

```toml
deloxide = "1.2.0"
deloxide = { version = "1.2.0", features = ["logging-and-visualization"] }
deloxide = { version = "1.2.0", features = ["lock-order-graph"] }
deloxide = { version = "1.2.0", features = ["stress-test"] }
deloxide = { version = "1.2.0", features = ["logging-and-visualization", "lock-order-graph", "stress-test"] }
```

## Defaults

[`Deloxide::new`](https://docs.rs/deloxide/1.2.0/deloxide/struct.Deloxide.html#method.new)
uses these settings:

- **Callback:** panics with the report. Set your own with
  [`callback`](https://docs.rs/deloxide/1.2.0/deloxide/struct.Deloxide.html#method.callback).
- **Logging:** on if the feature is compiled, and writes to `deloxide.log`. Change the
  path with `with_log` or turn it off with `no_logging`.
- **Lock-order checking:** on if the feature is compiled. Turn it off with
  `no_lock_order_checking`.
- **Stress testing:** off, even if the feature is compiled. Choose random or component
  stress to turn it on.
- **Spin:** off. See [Spinning before a wait](#spinning-before-a-wait).

Turning a feature off in the code doesn't remove its whole cost. With `stress-test`
compiled, blocking Mutex locks and RwLock writes don't use the fast path. With
`lock-order-graph` compiled, every lock operation uses the detector. For the best speed,
build without these features.

```rust,no_run
# extern crate deloxide;
#[cfg(feature = "logging-and-visualization")]
{
    use deloxide::Deloxide;

    Deloxide::new()
        .with_log("logs/deloxide_{timestamp}.log")
        .callback(|report| eprintln!("{report:?}"))
        .start()
        .expect("start Deloxide with logging");
}
# #[cfg(not(feature = "logging-and-visualization"))]
# {
#     let _ = "this configuration needs the logging-and-visualization feature";
# }
```

```rust,no_run
# extern crate deloxide;
#[cfg(feature = "lock-order-graph")]
{
    use deloxide::{DeadlockSource, Deloxide};

    Deloxide::new()
        .with_lock_order_checking()
        .callback(|report| match report.source {
            DeadlockSource::WaitForGraph => eprintln!("deadlock"),
            DeadlockSource::LockOrderViolation => eprintln!("possible deadlock"),
        })
        .start()
        .expect("start Deloxide with lock-order checking");
}
# #[cfg(not(feature = "lock-order-graph"))]
# {
#     let _ = "this configuration needs the lock-order-graph feature";
# }
```

Methods of a feature don't exist without that feature. Put them behind `#[cfg(...)]` as
above. A normal `if` is not enough, the program would not compile.

## Spinning before a wait

When a lock is taken, Deloxide normally goes to the detector right away. With
[`with_spin`](https://docs.rs/deloxide/1.2.0/deloxide/struct.Deloxide.html#method.with_spin)
a blocking operation first tries the lock a few more times, for a very short time. You
don't need a Cargo feature for it:

```rust,no_run
# extern crate deloxide;
use deloxide::Deloxide;

Deloxide::new().with_spin().start().expect("start Deloxide");
```

- **It can help** when many threads want the same lock and hold it for a very short time,
  for example to change a counter.
- **It doesn't help** when your locks are usually free, or when they are held for a long
  time.
- **It can hurt** when other work already uses all CPU cores, or when you care about the
  slowest waits more than the average.

Deadlocks are found with and without it. Measure your own program with both and keep
the faster one.

## Next steps

- [Choosing a mode](../choosing-a-mode.md) helps you pick a feature.
- [Lock-order analysis](../diagnosis/lock-order.md) and
  [Stress testing](../diagnosis/stress-testing.md) explain two of them in detail.
- [Lifecycle and callbacks](lifecycle.md) explains what happens if you call `start` more
  than once.
