# Lock-order analysis

A deadlock often needs an unlucky timing. Lock-order analysis finds the mistake earlier:
it remembers in which order your program takes its locks and tells you when two orders
don't fit together.

These reports have the source
[`LockOrderViolation`](https://docs.rs/deloxide/1.2.0/deloxide/enum.DeadlockSource.html#variant.LockOrderViolation).
They show a **possible** deadlock, not a blocked program. See
[Active and possible deadlocks](reports.md#active-and-possible-deadlocks).

## Turn it on

Add the feature:

```toml
[dependencies]
deloxide = { version = "1.2.0", features = ["lock-order-graph"] }
```

With this feature, [`Deloxide::new`](https://docs.rs/deloxide/1.2.0/deloxide/struct.Deloxide.html#method.new)
turns the checks on by default. You can also say it in the code with
[`with_lock_order_checking`](https://docs.rs/deloxide/1.2.0/deloxide/struct.Deloxide.html#method.with_lock_order_checking),
or turn it off with
[`no_lock_order_checking`](https://docs.rs/deloxide/1.2.0/deloxide/struct.Deloxide.html#method.no_lock_order_checking).
Without the feature these two methods don't exist, and only active deadlocks are found.

```rust,no_run
# extern crate deloxide;
use deloxide::{DeadlockSource, Deloxide};

Deloxide::new()
    .with_lock_order_checking()
    .callback(|info| match info.source {
        DeadlockSource::WaitForGraph => eprintln!("deadlock: {info:?}"),
        DeadlockSource::LockOrderViolation => eprintln!("possible deadlock: {info:?}"),
    })
    .start()
    .expect("start Deloxide");
```

## How it works

When a thread holds A and then takes B, the graph gets an edge `A -> B`. A report is sent
when the edges form a circle. The two locks don't have to be blocked at the same time.

```text
earlier:  hold A, then take B    adds A ──► B
later:    hold B, then take A    adds B ──► A

result:   A ──► B ──► A          possible deadlock
```

Only operations that can block add an edge. Taking A with `try_lock` while holding B is
safe, so it is not reported. A lock taken with `try_lock` is still held, so blocking on
another lock after it does add an edge.

The graph also knows how an `RwLock` was used. Two readers never form a cycle through the
same lock, but a reader and a writer do.

The edges stay after the locks are released. That is why it can find a mistake that never
caused a deadlock in this run. It also means that it can't tell if the two places ever
run at the same time.

## Using it in development and CI

1. Build your tests with `lock-order-graph` and save the whole report in the callback.
2. Run different parts of the program. Error handling, rollback and shutdown code are
   good places to look, because they often take locks in another order.
3. For each report, find the place in the code for every edge of `lock_order_cycle`. Lock
   IDs can change between runs, so use the log to find out which lock it is.
4. Check if these places can use the same locks at the same time. If yes, use one order
   everywhere or don't hold both locks. If no, write down why and keep a test for it.
5. Run the test again, maybe with [stress testing](stress-testing.md). If you get a
   `WaitForGraph` report, the deadlock is real.

To see what the checks cost, run once with `no_lock_order_checking()`.

## Triage rules

| What you see | What it means | What to do |
| --- | --- | --- |
| The same `lock_order_cycle` again and again | Your code really uses two different orders. | Find all edges in the code and fix the order, or write down why the places can't run together. |
| A cycle that appeared once, in a rare error or shutdown path | It is still possible. | Save the report and the log, and write a small test for it. |
| A `WaitForGraph` report too | The deadlock really happened. | Fix it now. See [Reading a report](reports.md). |
| Only `LockOrderViolation`, even with stress testing | The order is wrong, but the deadlock didn't happen in your runs. | Make the test smaller and keep trying, or just fix the order. |
