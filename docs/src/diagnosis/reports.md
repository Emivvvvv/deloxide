# Reading a report

Your callback receives a
[`DeadlockInfo`](https://docs.rs/deloxide/1.2.0/deloxide/struct.DeadlockInfo.html). Look at
[`source`](https://docs.rs/deloxide/1.2.0/deloxide/struct.DeadlockInfo.html#structfield.source)
first. It tells you which kind of report you have.

## Active and possible deadlocks

- [`WaitForGraph`](https://docs.rs/deloxide/1.2.0/deloxide/enum.DeadlockSource.html#variant.WaitForGraph)
  is an **active deadlock**. The threads in the report are blocked right now and wait for
  each other. Deloxide checks the whole cycle again before it sends the report.
- [`LockOrderViolation`](https://docs.rs/deloxide/1.2.0/deloxide/enum.DeadlockSource.html#variant.LockOrderViolation)
  is a **possible deadlock**. Your program took the same locks in different orders. No
  thread has to be blocked, but it can happen with another timing. You only get this
  report with the [`lock-order-graph`](lock-order.md) feature.

## Fields

| Field | What it contains | How to use it |
| --- | --- | --- |
| [`source`](https://docs.rs/deloxide/1.2.0/deloxide/struct.DeadlockInfo.html#structfield.source) | `WaitForGraph` or `LockOrderViolation` | Read it first. |
| [`thread_cycle`](https://docs.rs/deloxide/1.2.0/deloxide/struct.DeadlockInfo.html#structfield.thread_cycle) | Thread IDs. In an active deadlock each thread waits for the next one, and the last one waits for the first. In a lock-order report it is only the thread that took the last lock. | Find these threads in your logs and stack traces. |
| [`thread_waiting_for_locks`](https://docs.rs/deloxide/1.2.0/deloxide/struct.DeadlockInfo.html#structfield.thread_waiting_for_locks) | Pairs of `(thread_id, lock_id)`: which thread wanted which lock | Find these locks in your code and check who still holds a guard. |
| [`lock_order_cycle`](https://docs.rs/deloxide/1.2.0/deloxide/struct.DeadlockInfo.html#structfield.lock_order_cycle) | `None` for an active deadlock. For a lock-order report, the locks in a circle. | Read `A, B, C, A` as "A was held before B, B before C, and C before A". These locks don't have to be blocked now. |
| [`timestamp`](https://docs.rs/deloxide/1.2.0/deloxide/struct.DeadlockInfo.html#structfield.timestamp) | When Deloxide found it, in ISO 8601 | Compare it with your other logs. The threads can be blocked a bit longer than that. |
| [`verification_request`](https://docs.rs/deloxide/1.2.0/deloxide/struct.DeadlockInfo.html#structfield.verification_request) | An optional `(lock_id, thread_id)` | Normally `None`. You don't need it to read a report. |

The IDs in `thread_cycle` are in the order of the waits, not sorted. If many threads read
the same `RwLock`, only the ones in the cycle are listed.

## Example: active deadlock

```text
source: WaitForGraph
thread_cycle: [101, 202]
thread_waiting_for_locks: [(101, 17), (202, 42)]
lock_order_cycle: None
timestamp: "2026-07-29T09:41:12.807Z"
verification_request: None
```

Thread 101 waits for lock 17, which thread 202 holds. Thread 202 waits for lock 42, which
thread 101 holds.

Look at the stacks of both threads. If logging is enabled, the log shows where locks 17
and 42 were used. To fix it, take the two locks in the same order everywhere, or don't
hold both at the same time. See [two-Mutex inversion](patterns.md#two-mutex-inversion).

## Example: possible deadlock

```text
source: LockOrderViolation
thread_cycle: [202]
thread_waiting_for_locks: [(202, 17)]
lock_order_cycle: Some([17, 42, 17])
timestamp: "2026-07-29T09:48:33.042Z"
verification_request: None
```

Earlier, a thread took 42 while it held 17. Now thread 202 holds 42 and wants 17. Thread
202 is not necessarily blocked.

Find both places in the code and check if they can run at the same time. The
[lock-order page](lock-order.md) has the steps. You can also try
[stress testing](stress-testing.md) to make the real deadlock happen. If it doesn't
happen, the order can still be wrong.

## What to do in the callback

Print or save the report, or send it to another thread. Don't do slow work and don't take
locks of your program there. [Writing a callback](../rust/lifecycle.md#writing-a-callback)
has an example.

If logging is enabled, you can also open the [timeline](../visualization.md) to see how
the threads got there.
