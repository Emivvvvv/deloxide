<p align="center">
  <img src="images/deloxide_logo_orange.png" alt="Deloxide" width="140">
</p>

<h1 align="center">Deloxide</h1>

<p align="center">
  Blazingly fast runtime deadlock detection for Rust.<br>
  Turn an unexplained hang into a concrete thread-and-lock cycle.
</p>

<p align="center">
  <a href="https://crates.io/crates/deloxide"><img src="https://img.shields.io/crates/v/deloxide.svg" alt="crates.io release"></a>
  <a href="https://docs.rs/deloxide"><img src="https://docs.rs/deloxide/badge.svg" alt="docs.rs"></a>
  <a href="https://www.rust-lang.org/"><img src="https://img.shields.io/badge/rust-edition%202024-black.svg" alt="Rust edition 2024"></a>
  <a href="https://github.com/Emivvvvv/deloxide/actions/workflows/ci.yml"><img src="https://github.com/Emivvvvv/deloxide/actions/workflows/ci.yml/badge.svg" alt="CI"></a>
  <a href="https://crates.io/crates/deloxide"><img src="https://img.shields.io/crates/d/deloxide.svg" alt="downloads"></a>
  <a href="LICENSE-MIT"><img src="https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-green.svg" alt="MIT or Apache-2.0"></a>
</p>

<p align="center">
  <a href="https://emivvvvv.github.io/deloxide/"><strong>Read the user manual »</strong></a>
  <br />
  <a href="https://docs.rs/deloxide">API reference</a>
  ·
  <a href="https://github.com/Emivvvvv/deloxide/tree/main/examples">Examples</a>
  ·
  <a href="https://github.com/Emivvvvv/deloxide/issues/new?labels=bug">Report a bug</a>
  ·
  <a href="https://github.com/Emivvvvv/deloxide/issues/new?labels=enhancement">Request a feature</a>
</p>

---

Deloxide detects active deadlocks and reports the exact thread-and-lock cycle.
Replace synchronization on the relevant path with its tracked `Mutex`, `RwLock`,
and `Condvar` wrappers, then initialize the detector once.

## Why Deloxide

- **Instant active detection:** validates wait-for cycles when they occur, without
  waiting for a polling interval.
- **Custom callbacks:** run your own application logic when a deadlock is found,
  such as recording diagnostics, notifying a supervisor, or sending an alert.
- **Interactive visualization:** inspect the event timeline and thread-lock graph
  in a browser.
- **Lock-order analysis:** find acquisition-order risks before they become active
  deadlocks.
- **Stress testing:** use random or component-based scheduling disturbance to
  reproduce timing-sensitive failures.
- **Low-overhead default path:** keeps eligible uncontended operations away from
  global graph work.
- **Rust first, C supported:** tracked Mutexes, RwLocks, condition variables, and
  thread registration are available through both interfaces.

![Deloxide visualization showing the event timeline and thread-lock cycle](docs/src/assets/visualization.png)

## Comparison

The Rust ecosystem's existing approaches make a difficult trade-off. Static
analysis can be noisy on complex paths. Passive monitors preserve performance but
do not force rare schedules and report only when polled. Synchronous graph
debuggers detect immediately but can make every lock operation expensive.

Deloxide bridges that gap: synchronous active detection with an Optimistic Fast
Path, plus lock-order analysis, stress testing, structured callbacks, and
interactive visualization in one toolkit.

| Feature | STD | PL+DD | ND | **DX** |
| :--- | :---: | :---: | :---: | :---: |
| **Detection method** | None | Async (poll) | Synchronous | **Synchronous (instant)** |
| **Lock-order analysis** | No | No | No | **Yes** |
| **Stress testing** | No | No | No | **Yes** |
| **Visualization** | No | No | Text dump | **Interactive URL** |

*STD = `std::sync`, PL+DD = `parking_lot` with `deadlock_detection`, ND =
`no_deadlocks`, DX = Deloxide. Detection modes are compared here; measured costs
depend on the workload.*

See [Why Deloxide](https://emivvvvv.github.io/deloxide/comparison.html) for the
detection-model differences behind the table.

## Quick start

```toml
[dependencies]
deloxide = "1.2"
```

Initialize once before the tracked workload:

```rust
use deloxide::{DeadlockSource, Deloxide};

Deloxide::new()
    .callback(|report| match report.source {
        DeadlockSource::WaitForGraph => {
            eprintln!("active cycle: {:?}", report.thread_cycle);
            eprintln!("waited locks: {:?}", report.thread_waiting_for_locks);
        }
        DeadlockSource::LockOrderViolation => {
            eprintln!("potential lock order: {:?}", report.lock_order_cycle);
        }
    })
    .start()
    .expect("start Deloxide");
```

The callback is application-controlled. It can record the report, export
telemetry, notify an incident system, capture additional diagnostics, or signal a
supervisor. Keep slow work outside the callback by handing the report to an
application-owned queue.

Then use Deloxide locks where the competing paths meet. An opposite-order cycle
produces evidence like:

```text
source: WaitForGraph
thread_cycle: [2, 3]
thread_waiting_for_locks: [(2, 7), (3, 4)]
```

Run the complete example:

```console
cargo run --example diagnose_deadlock
```

## Performance evaluation

These numbers come from the [Deloxide journal article](https://doi.org/10.1016/j.infsof.2026.108343).
They were measured with **Deloxide 1.0.0** on an Apple M1 Pro (8 cores, 16 GB RAM,
macOS). Later versions have not been measured with the full study yet.

| Measurement from the paper | PL+DD | Deloxide 1.0.0 |
| --- | ---: | ---: |
| Uncontended Mutex latency | 9.9 ns | 10.8 ns |
| Producer-consumer, 4 × 4 threads | 0.22 ms | 0.28 ms |
| Producer-consumer, 64 × 64 threads | 7.60 ms | 20.2 ms |
| Concurrent RwLock reads, 64 threads | 13.9 ms | 10.6 ms |
| 1080p ray tracer | 18.32 s | 16.67 s |

With component-based stress testing, 99.6% of the latent deadlocks showed up in
the study, compared to 62.5% for the baseline.

The [performance chapter](https://emivvvvv.github.io/deloxide/production/performance.html)
has the full tables and a later run with Deloxide 1.1.0.

## Features and modes

| Mode | Enable | Use it for |
| --- | --- | --- |
| Active wait-for detection | Default | Report a current validated cycle |
| Custom callback | Default | Run application-defined incident handling |
| Logging and visualization | `logging-and-visualization` | Reconstruct the tracked event timeline |
| Lock-order analysis | `lock-order-graph` | Find potential acquisition-order risks |
| Random stress | `stress-test` + `with_random_stress()` | Broad schedule perturbation |
| Component stress | `stress-test` + `with_component_stress()` | Targeted reproduction delays |

`WaitForGraph` is active evidence. `LockOrderViolation` is a potential historical
risk; it does not mean threads are blocked now.

## Rust first, C supported

Rust is the primary interface. Deloxide also builds a C library using
[`include/deloxide.h`](include/deloxide.h), with tracked mutexes, RwLocks,
condition variables, callbacks, and thread registration.

- [User manual](https://emivvvvv.github.io/deloxide/)
- [Rust API](https://docs.rs/deloxide)
- [Examples](examples)
- [C guide](https://emivvvvv.github.io/deloxide/c-guide.html)
- [Choosing Deloxide or another tool](https://emivvvvv.github.io/deloxide/comparison.html)
- [Contributing](CONTRIBUTING.md)
- [Changelog](CHANGELOG.md)

## License

Deloxide is available under the [MIT License](LICENSE-MIT) or
[Apache License 2.0](LICENSE-APACHE).
