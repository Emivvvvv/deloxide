# Tracked primitive semantics

This page explains what Deloxide does for each kind of lock. The locking itself is done by
`parking_lot`.

## Mutex

A Mutex has one owner, stored in an atomic inside the lock. A thread that takes a free Mutex
stores its ID there after it has the lock. If somebody waits, `complete_acquire` also stores
the owner in the detector, removes the wait of this thread and updates the other waiters.

When the guard is dropped, the owner is cleared before the `parking_lot` lock is released.
If somebody waits or the detector knows about the lock, the detector also removes the owner
and updates the waiters. Otherwise the release doesn't use the detector.

A thread that waits for a Mutex waits only for its owner.

## RwLock

An RwLock stores two things:

- `writer_owner`: an atomic with the thread that writes;
- `readers`: a list with the thread ID of every read guard.

A write waits for the writer and for all readers. A new read adds its thread to the list and
uses the detector only if there is a slow waiter. When a thread has to wait, the detector
copies the list into its `rwlock_readers` map. A waiter first registers itself and then looks
at the list. A reader first adds itself and then looks for waiters. So at least one of them
always sees the other.

A thread can be in the list more than once. It counts as a reader until its last read guard
is dropped.

A read waits for the writer. It can also be blocked by a writer that is still waiting, because
`parking_lot` stops new readers so that writers get their turn. If readers hold the lock and
a read is still rejected, there must be such a writer. The detector then makes the read wait
for the waiting writers. This includes a thread that reads the same lock again.

Such a writer can also come later, and nobody tells the blocked reader. So the reader checks
again after 10 ms, and then less often, up to once per second. Each check puts it at the end of
the queue of `parking_lot`. If it sees another writer at every check, it waits longer and
longer between them, so that it gets its turn. A deadlock found by such a check is reported
that much later.

A thread that calls `write()` while it reads the same lock waits for itself. This is a cycle
with one thread. There is no upgrade operation. `try_write()` just returns `None` in this
case.

Writes use the same fast path as a Mutex. [Direct wait-for graph](wait-for-graph.md) shows
which edges change when a read or a write ends.

## Condvar

`Condvar::wait` and `wait_timeout` do this in `src/core/locks/condvar.rs`:

1. Register as a slow waiter of the Mutex. This stays until the end.
2. Clear the owner of the Mutex.
3. In the detector, add `(thread, mutex)` to the queue of the Condvar and release the Mutex,
   in one step.
4. Let `parking_lot` release the Mutex and sleep.
5. After a notify or a timeout, `parking_lot` takes the Mutex again before it returns.
6. Store the thread as the owner again, in the lock and in the detector, and remove it from
   the queue of the Condvar.
7. Remove the slow waiter.

Because of step 1, every thread that takes the Mutex in the meantime tells the detector.

A thread that sleeps here can't continue without its Mutex. So when the owner of the Mutex
is about to block, `link_condvar_waiters` adds a wait from each sleeping thread to the owner.
These waits are removed when the Mutex is released. It works the same after a notify, after a
notify without holding the Mutex, and after a timeout. It is only done when the owner blocks,
so a Mutex with many sleeping threads stays fast. `notify_one` and `notify_all` never make the
calling thread an owner.

`parking_lot` panics if one Condvar is used with two different Mutexes at the same time. The
Mutex is still locked then, so Deloxide restores its owner before the panic continues.

`wait_timeout` returns `true` if the time is over. The thread has the Mutex back in both cases.

## Trying without waiting

If `Mutex::try_lock`, `RwLock::try_read` or `RwLock::try_write` fails, it returns `None` and
the detector doesn't store anything. The lock-order graph doesn't check these operations
either.

If it succeeds, the thread is stored as the owner or a reader. If somebody waits or the
`lock-order-graph` feature is compiled, the detector is told too.

## Memory ordering

The owner of a lock is stored with `Release` and read with `Acquire`. Adding and removing a
slow waiter use `AcqRel`, and reading their number uses `Acquire`. Together with the detector
mutex this is enough for the data of the detector.

The fast path has no memory fence, so an owner and a waiter that come at the same moment can
miss each other. A waiter that sees no owner looks a few more times before it blocks. This
keeps the fast path cheap.

With [`with_spin`](../rust/features.md#spinning-before-a-wait), a blocking operation tries the
lock a few more times before it uses the detector. The number of tries is fixed. If it still
doesn't get the lock, it registers its wait as usual.

Your own data is protected by the `parking_lot` lock, not by these atomics.

## Cost of each operation

| Operation | Work in the default build |
| --- | --- |
| Free Mutex or RwLock write | A few atomics in the lock |
| Free RwLock read | One update of the reader list, and one more on release |
| Lock that is not free | Atomics, the detector mutex, another try, storing the wait, and a search for each new edge |
| Owner changes while somebody waits | Update or remove the edges. Depends on the number of waiters and owners. |
| Check before a report | Every edge of the cycle, with all readers for a write |

See [Architecture and fast path](architecture.md#cost) for the search and the memory.
