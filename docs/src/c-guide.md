# C guide

C programs can use the same detector and locks through `include/deloxide.h`.

## Build and link

The C API is always part of the library, you don't need a feature for it:

```console
cargo build --release
```

Add other features when needed:

```console
cargo build --release --features \
  logging-and-visualization,stress-test
```

Include `include/deloxide.h` and link the produced static or dynamic `deloxide`
library. The file names depend on your platform. The smallest example is
[`c_examples/basic_mutex.c`](https://github.com/Emivvvvv/deloxide/blob/main/c_examples/basic_mutex.c).

## Initialization and callback

Initialize once before creating tracked objects:

```c
#include "deloxide.h"
#include <stdio.h>

static void on_deadlock(const char *json) {
    fprintf(stderr, "Deloxide report: %s\n", json);
}

int main(void) {
    int rc = deloxide_init(NULL, on_deadlock);
    if (rc != 0) {
        fprintf(stderr, "deloxide_init failed: %d\n", rc);
        return 1;
    }

    /* create locks and threads */
    return 0;
}
```

The callback receives the report as a JSON string. The string is only valid inside the
callback, so copy it if you need it later, and don't free it. Keep the callback short.

`deloxide_init` returns:

| Code | Meaning |
| ---: | --- |
| `0` | Success |
| `1` | Already initialized |
| `-1` | The log path is not valid UTF-8 |
| `-2` | The logger could not start |
| `-3` | You passed a log path, but the library was built without `logging-and-visualization` |

To turn on [the spin](rust/features.md#spinning-before-a-wait), call `deloxide_enable_spin`
before `deloxide_init`. It returns `0`, or `1` if Deloxide is already initialized.

## Mutex

```c
void *mutex = deloxide_create_mutex();
if (mutex == NULL) return 1;

if (deloxide_lock_mutex(mutex) != 0) return 1;
/* protected work */
if (deloxide_unlock_mutex(mutex) != 0) return 1;

deloxide_destroy_mutex(mutex);
```

`LOCK_MUTEX(mutex)` and `UNLOCK_MUTEX(mutex)` are shorter. They check the result and exit
the program on an error. Destroy a mutex only when no thread uses it anymore.

## RwLock

```c
void *state = deloxide_create_rwlock();
if (state == NULL) return 1;

if (deloxide_rw_lock_read(state) != 0) return 1;
/* read shared state */
if (deloxide_rw_unlock_read(state) != 0) return 1;

if (deloxide_rw_lock_write(state) != 0) return 1;
/* update shared state */
if (deloxide_rw_unlock_write(state) != 0) return 1;

deloxide_destroy_rwlock(state);
```

The `RWLOCK_READ`, `RWUNLOCK_READ`, `RWLOCK_WRITE`, and `RWUNLOCK_WRITE` macros
do the same for an RwLock. A thread can read more than one RwLock at the same time, but it
must unlock each of them.

## Condition variables

A Deloxide condition variable waits with a Deloxide mutex:

```c
void *mutex = deloxide_create_mutex();
void *ready = deloxide_create_condvar();

if (deloxide_lock_mutex(mutex) != 0) return 1;
while (!predicate_is_ready()) {
    int rc = deloxide_condvar_wait(ready, mutex);
    if (rc != 0) return 1;
}
if (deloxide_unlock_mutex(mutex) != 0) return 1;

deloxide_destroy_condvar(ready);
deloxide_destroy_mutex(mutex);
```

`deloxide_condvar_wait_timeout` returns `1` when the timeout expires and `0` when
notified. Negative values are errors, for example a wrong pointer or a mutex that the thread
doesn't hold. Wake up waiting threads with
`deloxide_condvar_notify_one` or `deloxide_condvar_notify_all`.

## Tracked threads

Deloxide locks work in every thread. If the log should also show which thread started
which, register the start and the exit:

```c
uintptr_t tid = deloxide_get_thread_id();
deloxide_register_thread_spawn(tid, parent_tid);

/* thread work */

deloxide_register_thread_exit(tid);
```

On POSIX, `DEFINE_TRACKED_THREAD(worker)` and
`CREATE_TRACKED_THREAD(thread, worker, arg)` do this for `pthread_create`.
Windows doesn't have these macros, so call the two functions at the start and the end of
your thread function.

## Logging, visualization, and stress

With `logging-and-visualization`, pass a log path to `deloxide_init`, flush it
with `deloxide_flush_logs`, and open it with `deloxide_showcase` or
`deloxide_showcase_current`.

With `stress-test`, call `deloxide_enable_random_stress` or
`deloxide_enable_component_stress` **before** `deloxide_init`.
`deloxide_disable_stress` turns it off again, also only before `deloxide_init`. After that
they all return `1` and change nothing. Without the feature they return `-1`. A build with
`stress-test` is slower even if you don't choose a mode.

Lock-order analysis is not available from C.

All functions and their return codes are in the
[header](https://github.com/Emivvvvv/deloxide/blob/main/include/deloxide.h).
