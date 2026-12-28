# Performance and benchmarks

This page has two sets of measurements, both from an Apple M1 Pro with 16 GB RAM:

- the [journal article](#article-results-deloxide-100), with Deloxide 1.0.0; and
- a [smaller run from July 2026](#july-2026-results-deloxide-110), with Deloxide 1.1.0
  and its raw data.

They were not measured under the same conditions, so don't compare a number from one set
with a number from the other. 1.2.0 has not been measured this way yet.

Abbreviations: **STD** = `std::sync`; **PL+DD** = `parking_lot` with
`deadlock_detection`; **ND** = `no_deadlocks`; **DX** = Deloxide default;
**DX (LOG)** = logging and visualization; **DX (COMP)** = component stress.

## Article results (Deloxide 1.0.0)

These numbers are from
[“Deloxide: Low-overhead real-time deadlock detection and visualization framework for Rust”](https://doi.org/10.1016/j.infsof.2026.108343).

### Single lock operations

| Metric | STD | PL+DD | **DX** | DX (LOG) | DX (COMP) | ND |
| :--- | ---: | ---: | ---: | ---: | ---: | ---: |
| **Mutex lock** | 8.7 ns | 9.9 ns | **10.8 ns** | 58.1 ns | 229.4 ns | 10,527 ns |
| **RwLock write** | 10.1 ns | 12.8 ns | **13.9 ns** | 57.7 ns | 234.1 ns | 10,797 ns |
| **RwLock read** | 13.9 ns | 16.1 ns | **62.4 ns** | 85.5 ns | 222.5 ns | 10,895 ns |
| **Condvar** | 17.1 µs | 17.2 µs | **19.6 µs** | 17.4 µs | 20.3 µs | 2,100 µs |

The Mutex row is in the article. The other rows were measured in this repository
with the same version.

Uncontended Mutex and RwLock write operations don't use the global detector, so they
stay close to `parking_lot`. RwLock reads cost more because Deloxide must know which
threads are reading. In 1.0.0 every read used the global detector. Since 1.2.0 each
RwLock tracks its own readers.

Logging adds an event for each operation. Component stress adds delays on purpose, so
its numbers are not the cost of running Deloxide in production.

### Many threads on the same locks

| Producer-consumer | PL+DD | **DX** | DX (COMP) | ND |
| :--- | ---: | ---: | ---: | ---: |
| 4x4 threads | 0.22 ms | **0.28 ms** | 29.7 ms | 98,000 ms |
| 16x16 threads | 1.25 ms | **1.81 ms** | 122.0 ms | Timeout |
| 64x64 threads | 7.60 ms | **20.2 ms** | 488.6 ms | Timeout |

| Concurrent reads | PL+DD | **DX** | DX (COMP) | ND |
| :--- | ---: | ---: | ---: | ---: |
| 4 threads | 0.33 ms | **0.37 ms** | 10.7 ms | 25.1 ms |
| 16 threads | 3.2 ms | **1.6 ms** | 87.1 ms | Timeout |
| 64 threads | 13.9 ms | **10.6 ms** | 356.6 ms | Timeout |

"Timeout" means that the run was skipped because it would take too long.

Deloxide is close to PL+DD with a few threads. It is slower with 64x64 threads that
mostly write, and faster with 16 or more threads that mostly read.

### Ray tracer

Eight threads render a scene and write the result to a shared framebuffer. A 1080p
frame takes 129,600 lock acquisitions.

| Configuration | 426×240 | 854×480 | 1280×720 | 1920×1080 |
| :--- | ---: | ---: | ---: | ---: |
| **STD** | 0.81 s ± 0.03 | 3.41 s ± 0.15 | 7.33 s ± 0.31 | 17.22 s ± 0.65 |
| **PL+DD** | 0.81 s ± 0.00 | 3.26 s ± 0.02 | 7.19 s ± 0.03 | 18.32 s ± 0.06 |
| **DX (default)** | **0.80 s ± 0.00** | **3.18 s ± 0.01** | **7.09 s ± 0.03** | **16.67 s ± 0.09** |
| **ND** | 33.0 s ± 31.4 | 220.9 s ± 182 | 192.9 s ± 281 | 329.1 s ± 554 |

Deloxide is about 9% faster than PL+DD at 1080p here. The
[July run](#ray-tracer-1080p) gave a different result.

### Finding deadlocks with stress testing

Some deadlocks only happen with an unlucky timing. This table shows how often each
deadlock really happened when the same program ran many times:

| Scenario | PL+DD | ND | DX passive | **DX component** |
| :--- | ---: | ---: | ---: | ---: |
| Two-lock cycle | 25% | 74% | 17% | **99%** |
| Three-lock cycle | 77% | 99% | 88% | **100%** |
| Five-lock cycle | 100% | 99% | 100% | **100%** |
| Dining philosophers | 54% | 76% | 40% | **99%** |
| RwLock cycle | 60% | 100% | 41% | **100%** |
| **Average** | **63.2%** | **89.6%** | **57.2%** | **99.6%** |

Component stress makes these deadlocks happen almost every time. See
[Stress testing](../diagnosis/stress-testing.md) to use it in your tests.

### Programs without a deadlock

Nine programs that look risky but can't deadlock were used to check for false reports:

| Category | Scenario | What it checks |
| --- | --- | --- |
| Architectural | `gate_guarded_fp` | Hold-and-wait avoided by a coordinator |
| Architectural | `producer_consumer_fp` | Unidirectional shared-queue flow |
| Temporal | `lock_free_interval_fp` | Long lock-free intervals and stale state |
| Temporal | `lock_order_inversion_fp` | Inversion serialized by an atomic signal |
| Hierarchy | `four_hier_fp` | Strict global lock ordering |
| Hierarchy | `thread_local_hierarchy_fp` | Disjoint per-group hierarchies |
| Hierarchy | `complex_lock_order_fp` | Cyclic history serialized by phase barriers |
| Semantics | `read_dominated_fp` | Safe shared-read cycles |
| Semantics | `conditional_locking_fp` | Common coordinator lock |

Deloxide reported no active deadlock in any of them. Lock-order analysis warned about
two of them, because it looks at the order of past acquisitions and not at blocked
threads.

Five of these programs were also timed:

| Scenario | PL+DD | **DX** | ND |
| --- | ---: | ---: | ---: |
| Conditional locking | 24.46 s | **24.86 s** | 654.32 s |
| Thread-local hierarchy | 23.39 s | **24.15 s** | 318.44 s |
| Read dominated | 1.69 s | **1.82 s** | 19.30 s |
| Producer-consumer | 0.57 s | **0.62 s** | 14.09 s |
| Four hierarchy | 0.62 s | **0.61 s** | 11.73 s |

## July 2026 results (Deloxide 1.1.0)

Measured on July 29, 2026 with Rust 1.90.0-nightly on macOS. The
[measurement record](https://github.com/Emivvvvv/deloxide/blob/main/docs/performance/evaluation-2026-07-29.md) has the
exact commands and environment.

### Uncontended operations

| Operation | Median | 95% interval |
| --- | ---: | ---: |
| Deloxide Mutex | 9.12 ns | 9.07 to 9.22 ns |
| `parking_lot` Mutex | 10.28 ns | 9.95 to 10.50 ns |
| Deloxide RwLock write | 9.17 ns | 9.08 to 9.21 ns |
| Deloxide RwLock read | 58.07 ns | 54.06 to 62.78 ns |
| Two threads sharing a Deloxide Mutex | 37.89 µs | 37.12 to 39.03 µs |

![Mutex latency medians from July 2026](../assets/mutex-latency.svg)

`parking_lot` was measured without its deadlock detection. The last row is the time to
create two threads, lock 32 times in each and join them.
[Raw data](https://github.com/Emivvvvv/deloxide/blob/main/docs/performance/results/2026-07-29-fast-path.csv)

### Ray tracer, 1080p

Ten runs for each configuration:

| Configuration | Mean | Fastest | Slowest |
| --- | ---: | ---: | ---: |
| STD | 23.48 s | 17.65 s | 33.83 s |
| PL+DD | 21.63 s | 18.94 s | 24.24 s |
| Deloxide | 23.75 s | 20.94 s | 26.97 s |

The Deloxide mean is about 9.8% higher than PL+DD. The runs varied a lot, STD alone
ranges from 17.7 to 33.8 seconds, so this is weak evidence for a real difference.
[Raw data](https://github.com/Emivvvvv/deloxide/blob/main/docs/performance/results/2026-07-29-raytracer.csv)

### Stress testing

Each deadlock ran 1,000 times in each mode. The table shows how often it happened:

| Scenario | Default | Random | Aggressive | Component |
| --- | ---: | ---: | ---: | ---: |
| Two locks | 17.0% | 59.1% | 83.7% | 99.9% |
| Three-lock cycle | 80.2% | 97.9% | 99.8% | 100.0% |
| Dining philosophers | 36.3% | 69.0% | 86.9% | 99.9% |
| RwLock cycle | 33.6% | 70.8% | 87.3% | 100.0% |
| Five-lock cycle | 100.0% | 100.0% | 100.0% | 100.0% |
| **Average** | **53.4%** | **79.4%** | **91.5%** | **99.96%** |

[Raw data](https://github.com/Emivvvvv/deloxide/blob/main/docs/performance/results/2026-07-29-manifestation.csv)

## Measure your own program

The cost depends on your locks, threads and enabled features. Compare your program with
and without Deloxide before you use it in production.

Optional features can add cost even if you don't turn them on at runtime. See
[Features and configuration](../rust/features.md).

To run the lock benchmarks of this repository:

```sh
cargo bench --bench fast_path
```
