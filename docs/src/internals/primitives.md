# Tracked Primitive Semantics

Trust a Deloxide report only to the extent that the synchronization involved uses
these wrappers. The physical behavior comes from `parking_lot`; Deloxide adds
ownership and wait tracking around it.

## Mutex

A Mutex has one exclusive physical owner and one per-lock atomic owner hint.
Eligible uncontended acquisition first succeeds physically, then publishes the
current thread with a release store. When contention requires global tracking,
`complete_acquire` records the same owner in the detector, clears the acquiring
thread's wait intent, and refreshes waiters for that lock.

Guard drop clears the atomic hint before the embedded physical guard releases. If
the guard was globally tracked or a slow waiter is visible, the detector removes
the matching owner and held-lock state and refreshes affected waiters. Otherwise
the normal default-feature release avoids the global detector.

A Mutex wait is incompatible only with the current Mutex owner. The wrapper's
atomic hint exists so a contended thread can publish an owner that acquired on the
local fast path; it is not permission to infer an owner from a failed try or a
Condvar notifier.

## RwLock

RwLock ownership has two different representations:

- `writer_owner` is a per-lock atomic hint for the one possible writer;
- `readers` is a per-lock list with the thread ID of every live read guard.

A write conflicts with the current writer and every reader. A successful read adds
its thread to the list of the lock and touches the detector only if a slow waiter is
visible. When a thread has to wait, the detector copies the list into its
`rwlock_readers` map. The waiter registers its contention before looking at the
list and readers do the opposite, so at least one of them always sees the other.

One thread can be listed several times. Only its final read release removes the
reader identity and its writer dependency.

A read conflicts with the current writer. It can also be blocked by a writer which is
still waiting, because `parking_lot` stops new readers to not starve writers. If
readers hold the lock and a read is still rejected, there must be such a writer, so
the detector makes the read wait for the waiting writers. This includes a thread that
reads the same lock again. A blocked reader repeats this check periodically because
a writer can arrive later.

A thread that holds a read guard and calls blocking `write()` remains among the
write's incompatible readers. The derived self-edge is a one-thread upgrade
cycle, which is reportable after active validation. There is no implicit upgrade
operation. The nonblocking `try_write()` simply returns `None` when physical write
acquisition fails.

RwLock writes use the same eligible exclusive fast path and slow-waiter handshake
as Mutex. Successful write ownership is published after physical acquisition.
Read and write releases update only the mode-specific owner state and derived
edges described in [Wait-For Graph](wait-for-graph.md).

## Condvar

`Condvar::wait` and `wait_timeout` use this order in
`src/core/locks/condvar.rs`:

1. Hold a Mutex slow-waiter token for the entire wait and possible reacquisition.
2. Clear the Mutex owner hint.
3. Add `(thread, mutex)` to the Condvar's detector queue and release the Mutex in
   the detector, in the same step.
4. Let `parking_lot::Condvar` atomically release the physical mutex and park.
5. On notification or timeout, return only after `parking_lot` has physically
   reacquired the mutex.
6. Publish the waiting thread as the actual Mutex owner, complete global Mutex
   acquisition, mark the existing guard globally tracked, and remove the exact
   Condvar wait record.
7. Drop the slow-waiter token after the sequence is complete.

The token in step 1 is essential: during the interval when another thread can own
the released Mutex, eligible fast-path owners observe contention and publish the
real owner globally.

A waiter can't continue without its Mutex, even if it is still asleep. So when the
owner of that Mutex is about to block, `link_condvar_waiters` adds a wait from each
such waiter to the owner. The links are removed when the Mutex is released. This
covers notifications, notifications sent without holding the Mutex, and timeouts in
the same way. Doing it only when the owner blocks keeps normal Mutex operations
cheap with many sleeping threads. `notify_one` and `notify_all` never make the
notifier the Mutex owner.

`parking_lot` panics if a Condvar is used with two different Mutexes at the same
time. The Mutex is still locked in that case, so Deloxide restores its ownership
state before the panic continues.

The boolean result of `wait_timeout` describes whether `parking_lot` timed out;
either way, the function returns with the Mutex guard reacquired.

## Nonblocking attempts leave no wait

Failure of `Mutex::try_lock`, `RwLock::try_read`, or `RwLock::try_write` returns
`None` without persisting a wait intent, adding a reverse waiter entry, or creating
a WFG dependency. They are not checked by the lock-order graph either.

Successful nonblocking exclusive attempts publish an owner and may become globally
tracked when slow waiters exist or the lock-order feature is compiled. They remain
acquisitions, not waits.

## Ordering protects metadata, not user data

Mutex owners and RwLock writer hints are stored with release ordering and loaded
with acquire ordering. Slow-waiter registration and token drop use acquire-release
read-modify-write operations; waiter observation uses an acquire load. Together
with the global detector mutex, those orderings publish the metadata used by the
contention handshake.

Blocking operations try a few more times before the slow path. This is bounded, and
an operation that still can't get the lock registers its wait as usual.

The exclusive fast path has no memory fence, so an owner and a waiter that arrive at
the same moment can miss each other. A waiter that sees no owner looks a few more
times before it blocks. This keeps the cost on the slow path.

The physical `parking_lot` guard still supplies synchronization for application
data. Do not infer that Deloxide's atomics extend the protected critical section
or make an untracked access safe.

The owner and slow-waiter fields remain separate. A packed owner/contention word
could provide a stronger single-state transition, but it would change the hottest
exclusive path and needs dedicated concurrency and performance evaluation. It is
explicitly deferred.

## Operation-shaped costs

| Operation shape | Detector work |
| --- | --- |
| Eligible uncontended Mutex/RwLock write | Constant local owner and contention atomics; no WFG allocation or traversal in the default build. |
| Uncontended RwLock read | One local update in the reader list on acquire and one on release; no detector access in the default build. |
| Contended wait | Slow-waiter atomics, detector-held physical recheck, intent/index updates, owner resolution, and zero or more graph path searches. |
| Ownership change | Mode-specific owner update and affected edge removal or refresh; cost depends on indexed waiters and incompatible owners. |
| Candidate validation | Every cycle edge plus mode-aware current-owner resolution; a write wait can enumerate all current readers. |

One novel direct edge can require a breadth-first search over the reachable WFG
component. A wait or refresh can process several owners and several waiters, so no
single constant or universal `O(V + E)` bound describes the entire operation.
Memory likewise follows live owner counts, reader recursion entries, intents,
waiter indexes, graph edges, and optional feature state. Measure the workload shape
you actually deploy.
