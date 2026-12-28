# Why Deloxide

The Rust ecosystem offers several approaches to concurrency safety, each with
different trade-offs. Deloxide is built to bridge the gap between lightweight
but passive monitoring and heavyweight synchronous debugging.

## The landscape

**Static analysis** checks code before it runs. It can find useful ordering
problems early, but complex path and concurrency assumptions can produce noisy
results. It also cannot reconstruct the runtime schedule that produced an
incident.

**Passive dynamic detection**, such as a periodic `parking_lot` deadlock check,
keeps normal lock operations fast. Because observation happens later and the
detector does not perturb scheduling, timing-sensitive bugs may fail to manifest
or may only be reported at the next polling interval.

**Synchronous graph analysis**, such as
`no_deadlocks`, updates a global model around lock operations and finds cycles
immediately. This makes every lock operation much slower.

**Deloxide** combines synchronous active detection with an Optimistic Fast Path.
Eligible uncontended Mutex and exclusive RwLock operations avoid global graph
work, while contended operations publish the evidence needed for a current
wait-for cycle. Optional features add predictive lock-order analysis, schedule
stress, logging, and visualization only when the investigation needs them.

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

Deloxide covers the full lifecycle of a concurrency defect:

- **Development:** lock-order analysis finds dangerous inversions before they
  block a run.
- **Testing:** random and component-based stress modes make rare schedules
  substantially easier to manifest.
- **Diagnosis:** active WFG reports identify the participating threads and waited
  locks immediately.
- **Response:** custom callbacks can record evidence, send alerts, export
  telemetry, or notify an application supervisor.
- **Investigation:** structured logs become an interactive execution timeline and
  dependency graph.
- **Production:** the Optimistic Fast Path avoids global graph work on eligible
  uncontended exclusive operations; measure application impact before rollout.
- **Integration:** Rust applications get guard-based wrappers and C applications
  use the same detector through the shipped header.

That combination is Deloxide's selling point. It is not only another lock
implementation and not only a post-hoc deadlock check; it is one toolkit for
finding, reproducing, explaining, and monitoring the bug.

The detailed results are in
[Performance and benchmarks](production/performance.md) and the
[Deloxide journal article](https://doi.org/10.1016/j.infsof.2026.108343).
