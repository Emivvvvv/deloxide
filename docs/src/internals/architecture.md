# Architecture and fast path

Deloxide locks are wrappers around `parking_lot` locks. The `parking_lot` lock protects
your data. Deloxide only keeps track of who holds it and who waits for it.

![Deloxide runtime architecture: solid default paths and dashed optional feature paths](../assets/architecture.svg)

Solid arrows are the default build. Dashed arrows need a feature: the lock-order graph
(LOG), stress testing, and logging with visualization.

## The parts

| Part | What it does | Source |
| --- | --- | --- |
| Rust and C locks | Wrap the `parking_lot` locks | `src/core/locks/`, `src/ffi/` |
| Data in each lock | The owner of a Mutex or the writer of an RwLock, the readers of an RwLock, and the number of slow waiters | `src/core/locks/mutex.rs`, `rwlock.rs` and `contention.rs` |
| Global detector | Who holds and who waits, for the locks that somebody waits for. Protected by one mutex. | `src/core/detector/mod.rs` and `wait.rs` |
| Wait-for graph | Edges from thread to thread, and the search for cycles | `src/core/graph/wait_for_graph.rs` |
| Reports | Create the `DeadlockInfo` and send it to the callback thread | `src/core/detector/deadlock_handling.rs` and `mod.rs` |

The owner in the lock is only a hint for the detector. It is needed because a thread that
took a free lock doesn't tell the detector. [Direct wait-for graph](wait-for-graph.md)
explains what the detector does with it.

## The fast path

A Mutex lock or an RwLock write first tries to take the lock without the detector:

1. Try the `parking_lot` lock. If it is not free and
   [the spin](../rust/features.md#spinning-before-a-wait) is on, try a few more times.
2. If it worked, store our thread ID in the lock as the owner.
3. Look at the number of slow waiters. If it is zero, we are done. No global mutex, no
   allocation, no graph.
4. On release, clear the owner and then release the `parking_lot` lock. If somebody waits
   or the detector knows about this lock, tell the detector too.

`try_lock` and `try_write` store the owner in the same way when they succeed.

With the `stress-test` feature, blocking locks and writes skip the fast path. With
`lock-order-graph`, every acquisition also goes to the detector. If logging is on, a fast
operation is written to the log, but it doesn't touch the graph.

RwLock reads work a bit differently, because a writer has to wait for every reader. Each
RwLock has its own list of the threads that read it. A read adds its thread to the list
and removes it on release. It uses the global detector only if there is a slow waiter or
the `lock-order-graph` feature is compiled.

## When the lock is not free

The thread registers itself as a `SlowWaiter` of this lock, takes the detector mutex, and
tries the lock again:

- If it works now, the detector stores the thread as the owner. There is no wait.
- If not, the detector reads the owner from the lock, stores `Thread -> (Lock, Mode)`, adds
  the edges to the owners and looks for a cycle.

Then the thread leaves the detector and blocks in `parking_lot`. When it gets the lock, it
stores itself as the owner, tells the detector and removes the `SlowWaiter`.

While there is a `SlowWaiter`, all new owners of this lock tell the detector about
themselves. `Condvar` uses this too: it stays registered while the thread sleeps and until
it has the mutex back.

The owner and the number of slow waiters are two separate atomics, so an owner can change
while a waiter registers. Trying again, storing the owner and updating the waiters handle
this. The detector also reads the owners again before it reports a deadlock.

## When the owner changes

When a waiting thread gets a Mutex or a write lock, the detector stores it as the owner,
removes its wait and updates all other waiters of this lock. A Mutex release updates all
waiters too. For an RwLock, a new read updates the waiters if there are any, and the last
read release or a write release removes the edges to that thread.

The update always starts from what a thread waits for, not from its old edge. If lock L goes
from T1 to T3 while T2 waits, the edge changes from `T2 -> T1` to `T2 -> T3`. The update
always finishes for all owners and waiters, even if it finds a cycle on the way.

## Optional features

- `lock-order-graph` remembers the order of locks as `Lock -> Lock` edges. The graph exists
  only if the checks are turned on, but the feature sends every acquisition to the detector
  either way.
- `stress-test` can add a delay before a lock and a yield after a release.
- `logging-and-visualization` writes the events. Without it, the log functions do nothing.

The callback thread is always there. Reports are sent to it after the detector mutex is
released. If a callback panics, the thread continues with the next report.

## Cost

- A free Mutex or RwLock write: one try on the lock and a few atomics.
- A free RwLock read: also an update of the reader list of that lock.
- Waiting in `parking_lot` and in the operating system comes on top and doesn't depend on
  Deloxide.

A search for a cycle is a breadth-first search: `O(V + E)` for the threads and edges it can
reach. One wait can add many edges, because a write waits for every reader, and one release
can update many waiters. So the full cost also depends on the number of readers and waiters.
The check before a report depends on the length of the cycle.

Memory grows with the number of held locks, waits, edges and cached buffers. The lock-order
graph and the log queue need extra memory. There is no fixed limit.
