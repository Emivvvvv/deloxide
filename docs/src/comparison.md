# Why Deloxide

There are a few ways to find deadlocks in Rust. Each of them is good at something else.

## The options

**Static analysis** checks the code without running it. It can find problems early, but it
can also warn about code that is fine. It can't tell you what happened in a program that
hangs now.

**Periodic checks**, like the deadlock detection of `parking_lot`, keep locks fast. They
look for deadlocks from time to time, so you get the report later. They also don't help you
to make a rare deadlock happen.

**Checking on every operation**, like `no_deadlocks` does, finds a deadlock immediately.
This makes every lock operation much slower.

**Deloxide** also finds a deadlock when it happens, but it does the expensive work only when a
thread has to wait. A free Mutex or RwLock takes the fast path. Lock-order analysis,
stress testing, logging and visualization are there when you need them.

## Feature matrix

| Feature | STD | PL+DD | ND | **DX** |
| :--- | :---: | :---: | :---: | :---: |
| **Detection method** | None | Async (poll) | Synchronous | **Synchronous (instant)** |
| **Lock-order analysis** | No | No | No | **Yes** |
| **Stress testing** | No | No | No | **Yes** |
| **Visualization** | No | No | Text dump | **Interactive URL** |

*STD = `std::sync`, PL+DD = `parking_lot` with `deadlock_detection`, ND =
`no_deadlocks`, DX = Deloxide.*

## Performance

In the journal article, an uncontended Mutex took 10.8 ns with Deloxide 1.0.0 and 9.9 ns
with `parking_lot` and its deadlock detection. `no_deadlocks` took 10,527 ns. The
[performance chapter](production/performance.md) has all the results, including the cases
where Deloxide is slower, and the raw data of a later run with Deloxide 1.1.0.

## What Deloxide adds

- **While you develop:** lock-order analysis finds risky orders before they block a run.
- **In tests:** stress testing makes rare deadlocks happen more often.
- **When it hangs:** the report shows the threads and the locks they wait for.
- **After that:** your callback can save the report, send an alert or tell another part of
  your program.
- **To understand it:** the log becomes a timeline and a graph that you can click through.
- **In production:** the fast path keeps the cost low. Measure it with your own program.
- **In C:** the same detector works through a header file.

So Deloxide is more than a lock or a check that runs after the hang. It helps you to find,
reproduce, understand and watch for deadlocks.

The detailed results are in
[Performance and benchmarks](production/performance.md) and the
[Deloxide journal article](https://doi.org/10.1016/j.infsof.2026.108343).
