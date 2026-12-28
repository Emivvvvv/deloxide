# Troubleshooting

| Problem | Why it can happen | What to do |
| --- | --- | --- |
| The program hangs but there is no report | There is no lock cycle, one of the locks is not a Deloxide lock, or the test never reached the lock. | Look at the thread stacks. Check that every lock there is a Deloxide lock. Use a barrier in the test so that both threads take their first lock. See [hangs that are not lock cycles](patterns.md#hangs-that-are-not-lock-cycles). |
| The program doesn't stop when a deadlock is found | The default [`callback`](https://docs.rs/deloxide/1.2.0/deloxide/struct.Deloxide.html#method.callback) prints the report and panics, but only on its own thread. | Set your own callback and exit the process there if you want to. |
| There is a report but no log | The `logging-and-visualization` feature is missing, logging is off, or the file can't be written. | Check the feature and the [`with_log`](https://docs.rs/deloxide/1.2.0/deloxide/struct.Deloxide.html#method.with_log) path. |
| The viewer shows an empty or old log | It is the wrong file, or the last records are not written yet. | Use [`showcase_this`](https://docs.rs/deloxide/1.2.0/deloxide/fn.showcase_this.html) for the running program. It writes the pending records first. Use [`showcase`](https://docs.rs/deloxide/1.2.0/deloxide/fn.showcase.html) for a finished file. |
| I only get `LockOrderViolation` | Two lock orders don't fit together, but the deadlock didn't happen in this run. | Follow the [triage rules](lock-order.md#triage-rules). Try [stress testing](stress-testing.md) to make it happen. |
| The report has the same thread as waiter and owner | The thread locked a `Mutex` twice, or called `write()` while it still reads the same `RwLock`. | Drop the first guard. See [read-to-write self-deadlock](patterns.md#rwlock-read-to-write-self-deadlock). |
| A Condvar test hangs without a report | The notify was missed, the condition is still false, or the thread waits for something else. | Log the condition, the wait and the notify. See [Condvar wait](patterns.md#condvar-wait-and-mutex-reacquisition). |
| My program is slower than expected | A feature is compiled in. Even when it is turned off, it can cost time. | Print your Cargo features. Compare with the default build. See [Features](../rust/features.md#defaults). |
| My second `start()` does nothing | The first callback and log file stay for the whole process. In C, `deloxide_init` returns `1`. | Start once, before the threads. See [Calling start more than once](../rust/lifecycle.md#calling-start-more-than-once). |
| Threads have no parent in the log (C) | The threads are not registered. | Use `DEFINE_TRACKED_THREAD` and `CREATE_TRACKED_THREAD`, or call `deloxide_register_thread_spawn` and `deloxide_register_thread_exit`. Do it before the thread uses a lock. See the [C guide](../c-guide.md#tracked-threads). |

## A watchdog for tests

Deloxide can't report a hang without a lock cycle. If a test can hang, run it in its own
process and stop it after a timeout. Save the thread stacks before you stop it.

## Asking for help

If you open an issue, please add the whole report, your Cargo features, the command you
ran, the thread stacks and the log file if you have one.
