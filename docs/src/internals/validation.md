# Validation

A cycle in the graph is only a candidate. Deloxide checks it before you get a report, while
it holds the detector mutex:

```text
cycle found
  -> read the current owners again
  -> check every edge
  -> if an edge is old, update the graph and look again
  -> report only a cycle that is still there
```

The checks are in `src/core/detector/wait.rs`. The report is created in
`deadlock_handling.rs`.

## Checking the cycle

First the detector reads the owner of every lock in the cycle again. A thread that released
its lock without seeing a waiter doesn't tell the detector, so the stored owner can be old.

Then it looks at every thread in the cycle and the next one. The edge is correct if the thread
still waits for a lock, and the next thread still blocks this wait.

All edges must be correct. One old edge is enough to drop the cycle.

What blocks a wait depends on the mode. A read is blocked by the writer, or by a waiting
writer that stops new readers. A write is blocked by the writer and by every reader, also by
its own thread. Two readers never block each other.

## If an edge is old

`validated_deadlock_info` then updates the waiters of every lock in the cycle. For each waiter
it removes the old edges, finds who blocks it now and adds the new edges. If this shows
another cycle, that one is checked in the same way. Only then the `DeadlockInfo` is created.

So an old cycle is dropped, and a real one that appears instead is still found. If there are
many cycles at the same time, not all of them are reported.

## Cases that could look like a deadlock

### Threads that share a read lock

If all threads of a cycle hold the same exclusive lock, the cycle is impossible, because only
one thread can hold it. Such a cycle is dropped. Many threads can hold the same read lock, so
read locks don't count for this rule.

### A lock that moved to another thread

The edge of a waiting thread can point to the old owner. What the thread waits for is always
right, so the edge is made again from the current owner or readers.

### More than one cycle

Adding a wait and updating a lock can both find a cycle in the middle of the work. They
remember the first one and still finish, so no old edge is left behind.

### Notify from another thread

A notify wakes up a thread, but the thread that called it doesn't own the Mutex because of
that. A sleeping thread waits for the real owner of its Mutex, and only while that owner is
blocked. When it gets the Mutex back, it becomes the owner itself.

## Limits of validation

The owner and the number of slow waiters of a lock are two separate atomics, so the detector
can't read both in one step. It reads the owners again before a report instead. Threads in a
real deadlock are blocked, so their locks can't change during this check.

Locks and threads that don't use Deloxide are not part of the check. See
[Coverage and limitations](../production/limitations.md).

When a thread exits, its edges are removed, but some Condvar and wait records can stay in the
detector.

Lock-order reports don't use these checks, because no thread has to be blocked for them. See
[Active and possible deadlocks](../diagnosis/reports.md#active-and-possible-deadlocks).

## How this is tested

Tests for active deadlocks only accept a `WaitForGraph` report. Programs without a deadlock
must finish and must not produce a report.

`tests/random_programs.rs` runs small random programs with fixed seeds. Every program must
either finish or be reported as an active deadlock, but not both.
`tests/contention_no_deadlock.rs` checks for false reports when many threads use the same
locks.

CI runs the tests for every feature combination on Linux, and for the default and all-feature
builds on macOS and Windows.
