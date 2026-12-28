# Introduction

Deloxide is a runtime deadlock detection and diagnosis toolkit for Rust, with a
secondary C interface. When your program hangs, it tells you which threads and locks
block each other. It also helps you reproduce, understand and prevent the problem.

The default detector follows waits between threads using Deloxide's `Mutex`,
`RwLock`, and `Condvar`. When the current waits form a cycle, the callback receives
the participating thread IDs and the lock each thread is trying to acquire.

```text
2 waits for 7, owned by 3
3 waits for 4, owned by 2
```

That is a `WaitForGraph` report: these threads are blocked now. Deloxide also provides:

- an optional lock-order graph that finds risky acquisition patterns before they
  become an active deadlock;
- random and component-based stress modes that make rare schedules easier to
  reproduce;
- custom callbacks, so you decide what happens with a report;
- asynchronous event logging and an interactive visualization; and
- C bindings for the same tracked primitives.

## Typical workflow

1. Replace the locks around the problem.
2. Reproduce the hang and read the report.
3. Add visualization if the IDs are not enough.
4. Use lock-order analysis to find wrong lock orders earlier.
5. Use stress testing if the deadlock happens rarely.
6. Keep the default detector in production if your program is still fast enough.

Most lock operations don't have to wait. For these, Deloxide uses a fast path that doesn't
touch the global detector. The evaluation and comparisons are in the
[Deloxide journal article](https://doi.org/10.1016/j.infsof.2026.108343)
and the [performance chapter](production/performance.md).

## Custom callbacks

The callback works without logging. You can save the report, send an alert or tell another
part of your program. Keep it short and do slow work in another thread.

The [lifecycle and callbacks](rust/lifecycle.md) chapter has examples.

## What Deloxide can observe

Deloxide sees only its own locks. It can't follow other locks, channels, I/O or other
processes. So replace every lock that can be part of the problem, not only the one where
your program hangs. See [Coverage and limitations](production/limitations.md).

This manual complements [docs.rs](https://docs.rs/deloxide). Look there for the exact types and methods.

Continue with [Installation](installation.md), then run
[Your first diagnosis](getting-started.md).
