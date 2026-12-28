# Direct wait-for graph

To find a deadlock, Deloxide keeps a graph of threads:

```text
waiting thread  ──►  thread that blocks it
```

For each waiting thread it also stores what the thread wants:

```text
Thread  ──►  (Lock, Mode)
```

This second part is called the wait intent. It is not another graph to search in. The
detector uses it to find the right thread again when the owner of a lock changes, and to
check a cycle before reporting it.

## Who blocks a thread

`WaitMode` in `src/core/detector/wait.rs` decides who blocks a wait:

| Wait | Blocked by | Edges |
| --- | --- | --- |
| `Mutex` | The owner of the Mutex | At most one |
| `RwRead` | The writer. If readers hold the lock and new reads are still rejected, the waiting writers. | Other readers don't block a read, so there is no edge to them. |
| `RwWrite` | The writer and all readers | One for each of them. If the thread reads the same lock itself, also one to itself. |

A thread that has two read guards is still one reader. The edge to it stays until its last
read guard is dropped.

## Adding a wait

The locks in `src/core/locks/mutex.rs` and `rwlock.rs` first try to take the lock. If that
fails, they register a slow waiter. Then `src/core/detector/mutex.rs` and `rwlock.rs` take
the detector mutex and try again. Only if this fails too, the wait is stored.

The owner always comes from the lock itself. Deloxide never guesses it, for example from
the thread that called notify.

`set_wait_intent` stores a wait in two maps:

- `thread_waits_for`: from the thread to its `(lock, mode)`;
- `lock_waiters`: from the lock to all threads that wait for it.

A thread can wait for only one lock. When its wait changes or ends, its edges are removed.
With `lock_waiters`, the detector only has to update the waiters of one lock and not look at
all threads.

## Finding a cycle

Before it adds a new edge `A -> B`, the graph searches for a path from B to A with a
breadth-first search:

```text
existing path:  B -> ... -> A
new edge:       A -> B
cycle:          B -> ... -> A -> B
```

The search returns the path without repeating the first thread. This is a candidate, which
is [checked](validation.md) before it is reported. The edge that closes the cycle is not
added to the graph. A thread that waits for itself, like a read-to-write upgrade, is a cycle
with one thread.

A write can add edges to many readers. The detector keeps the first candidate but still adds
the other edges. Updating the waiters of a lock works in the same way. So if there are many
cycles at once, not all of them are reported.

The graph also stores the edges backwards. This makes it fast to remove a thread that exits,
or a single edge.

## When a lock moves to another thread

T2 waits for Mutex L, and T1 owns it:

```text
wait: T2 -> (L, Mutex)
edge: T2 -> T1
```

If T3 becomes the owner, `refresh_waiters_for_lock` removes the old edge of T2, looks up what
T2 waits for, and adds `T2 -> T3`.

This is done when a Mutex gets a new owner or is released. An RwLock does only what is needed:

- a new read updates the waiters, so waiting writers also wait for this reader;
- the last read release removes the edges from writers to that reader;
- a new writer removes its own wait and updates the other waiters;
- a write release removes the edges to that writer.

A thread in `Condvar::wait` gets an edge to the owner of its Mutex when that owner blocks.
The edge is removed when the Mutex is released.

## Why threads and not locks

The cycles, the search and the reports are all about threads, so the graph has only threads.
The lock is stored in the wait intent. This is enough to handle many readers, many waiters
and a changing owner.

The graph can be a little behind the real locks for a short time, because fast operations
don't tell the detector. This is why every cycle is checked again. See
[Validation](validation.md).
