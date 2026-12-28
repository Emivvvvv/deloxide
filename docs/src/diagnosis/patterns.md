# Common hang patterns

This page shows the usual ways to block a program, what Deloxide reports, and how to fix
them. "Active" and "possible" are explained in [Reading a report](reports.md).

| Pattern | Report | Fix |
| --- | --- | --- |
| [Two-Mutex inversion](#two-mutex-inversion) | Active when both threads wait. Lock-order analysis can warn earlier. | Take both locks in the same order, or don't hold both. |
| [Three-lock cycle](#three-lock-cycle) | Active, with three threads. | Use one order for all three locks. |
| [Same-thread Mutex re-entry](#same-thread-mutex-re-entry) | Active, with one thread. | Drop the guard first, or pass the data to the function. |
| [RwLock read-to-write self-deadlock](#rwlock-read-to-write-self-deadlock) | Active, with one thread. | Drop the read guard before `write()`. |
| [Writer waiting for multiple readers](#writer-waiting-for-multiple-readers) | None if the readers finish. | Keep reads short. |
| [Condvar wait and Mutex reacquisition](#condvar-wait-and-mutex-reacquisition) | Active if the waiter can't get its mutex back. | Don't block on something the waiter holds. |
| [Notification without a deadlock](#notification-without-a-deadlock) | None. | Nothing to fix. |

## Two-Mutex inversion

```text
T1 holds A, waits for B ──► T2
T2 holds B, waits for A ──► T1
```

This is the classic deadlock. `thread_cycle` has both threads and
`thread_waiting_for_locks` shows the second lock of each. With `lock-order-graph` you get
a `LockOrderViolation` as soon as both orders were used once, even if nobody was blocked.

Take the locks in the same order in both threads, or change the code so that no thread
needs both.

## Three-lock cycle

```text
T1 holds A, waits B ──► T2 holds B, waits C ──► T3 holds C, waits A ──► T1
```

It is the same problem with one more lock. The report has the three threads in the order
of the waits. Lock-order analysis shows it as `Some([A, B, C, A])`. Choose one order for
all three locks and test the three paths together.

## Same-thread Mutex re-entry

```text
T1 holds M
T1 calls a helper that locks M again
T1 waits for T1
```

A `Mutex` can't be locked twice by the same thread. The report has only one thread in
`thread_cycle`. Drop the guard before you call the helper, or give the helper the data
instead of the lock.

## RwLock read-to-write self-deadlock

```text
T1 holds read(R)
T1 requests write(R)
write(R) waits for all readers, including T1
```

[`RwLock::write`](https://docs.rs/deloxide/1.2.0/deloxide/struct.RwLock.html#method.write)
waits for every reader, so the thread waits for itself. The report has one thread.

Drop the read guard first, then call `write()`. Another thread can change the data in
between, so check it again after you have the write guard.

## Writer waiting for multiple readers

```text
          ┌──► R1 (reads S)
W requests write(S)
          └──► R2 (reads S)
```

The writer waits for both readers. This is normal waiting. If the readers finish, the
writer continues and there is no report.

It becomes a deadlock if one of the readers waits for something that W holds. The report
then has only the threads in the cycle, not all readers.

## Condvar wait and Mutex reacquisition

[`Condvar::wait`](https://docs.rs/deloxide/1.2.0/deloxide/struct.Condvar.html#method.wait)
releases the mutex and needs it back before it returns. This can deadlock too:

```text
T1 holds A, sleeps in wait(M)     needs M to continue
T2 holds M, waits for A ──► T1
```

Deloxide reports this when T2 blocks, even if T1 is still asleep, because T1 can't
continue without M in any case. The thread that calls notify is not counted as an owner.

Change the condition while you hold the mutex, check it in a loop, and don't hold other
locks while you wait.

## Notification without a deadlock

A thread can call
[`notify_one`](https://docs.rs/deloxide/1.2.0/deloxide/struct.Condvar.html#method.notify_one)
while it still holds the mutex. The other thread wakes up and waits a moment for the
mutex. You can see this in the log, but it is not a deadlock and there is no report.

If a thread never wakes up, check that the condition is changed before the notify and
that the waiting thread checks it in a loop.

## Hangs that are not lock cycles

Deloxide doesn't report these, because no locks form a cycle:

| Problem | What happens | What to check first |
| --- | --- | --- |
| Starvation | A thread never gets its turn, but the others continue. | Measure how long threads wait for the lock. |
| Livelock | Threads run and retry, but nothing gets done. | Log the retries and state changes. |
| Missed notification | A thread sleeps because the condition or the notify never came. | Log the condition, the wait and the notify. Use a timeout in tests. |
| Blocking I/O | A thread waits for a file, a network call, a database or a channel. | Look at the stacks and add timeouts. |

See [Troubleshooting](troubleshooting.md) for more help.
