# Coverage and Limitations

Deloxide finds deadlocks between the locks it tracks. This page explains what it can
see, what it can't see, and how to read its reports.

## Two kinds of reports

`DeadlockSource::WaitForGraph` is an **active deadlock**. The threads in the report are
blocked and wait for each other. Before sending the report, Deloxide checks every wait
in the cycle again with the current lock owners. The tests look for false reports, but
this is not a formal proof that one can never happen.

`DeadlockSource::LockOrderViolation` is a **possible deadlock**. It comes from the
optional lock-order graph and means that locks were taken in a conflicting order at
some point. No thread has to be blocked. Check if those paths can run at the same time.

[Reading a report](../diagnosis/reports.md) explains what to do with each of them.

## Only Deloxide locks are tracked

Deloxide tracks its own `Mutex`, `RwLock` and `Condvar`, from Rust or C. You can use them
in any thread. Threads created with `deloxide::thread` also add spawn and exit events
to the log.

Deloxide can't see:

- `std::sync` and `parking_lot` locks used directly;
- locks of other libraries, and custom spin locks;
- channels, I/O and `join`; and
- other processes and remote services.

A deadlock that includes one of these may not be reported. Use Deloxide locks for every
lock that can be part of the problem.

## RwLock

Many threads can hold a read lock at the same time, and they don't block each other. A
write waits for the current writer and for all readers.

A read waits for the current writer. It can also be blocked by a writer that is still
waiting. Nothing notifies the detector when that happens, so a blocked reader checks its
own wait after 10 ms, and then less often, up to once per second. A deadlock like this can
be reported later than the others.

A thread that calls `write()` while it holds a read guard of the same lock blocks itself.
This is reported as a deadlock with one thread. There is no upgrade operation.

## Condvar

A thread that waits on a `Condvar` needs its `Mutex` back before it can continue. If the
owner of that `Mutex` blocks, Deloxide counts the sleeping thread as waiting for it, even
before a notification or a timeout.

A `Condvar` that nobody notifies is not reported, because no thread holds what the waiter
needs. See [Tracked primitive semantics](../internals/primitives.md) for the details.

## If there is no report

A missing report doesn't mean that your program can't deadlock. The deadlock may not have
happened in that run, or it may include something that Deloxide can't see. If a program
hangs without a report, look at its thread stacks and check for untracked locks. A
[watchdog](../diagnosis/troubleshooting.md) helps to notice such hangs.

## When reports arrive

The timestamp in a report is the time of the detection. The threads can be blocked for
some time before that.

Callbacks run one after another on their own thread. A slow callback delays the next
report. If the process exits first, a callback or a log write may not finish, so keep the
callback short and call `flush_logs` before exiting.

## What Deloxide doesn't do

- It doesn't prove that a program has no deadlocks.
- It doesn't find data races, starvation or livelocks.
- It doesn't find deadlocks between processes or machines.
- It doesn't resolve a deadlock. It reports it, and your callback decides what to do.
