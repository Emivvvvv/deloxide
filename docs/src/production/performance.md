# Performance and benchmarks

Separate the historical study from the committed July 29, 2026 re-evaluation.
The journal article,
[“Deloxide: Low-overhead real-time deadlock detection and visualization framework for Rust”](https://doi.org/10.1016/j.infsof.2026.108343),
describes the design and broader study of v1.0.0. The historical Mutex,
contended-workload, raytracer, and safe-pattern tables and manifestation values
below were checked against the published PDF (Tables 2-5 and Figure 4).
Additional primitive measurements remain older repository aggregates. These
historical results are not measurements of the current checkout.

The July re-evaluation used runtime commit `baa9e89` on an Apple M1 Pro with
Rust 1.90.0-nightly. Its
[evaluation record](https://github.com/Emivvvvv/deloxide/blob/main/docs/performance/evaluation-2026-07-29.md)
records the exact toolchain, commands, dependency resolution, and finite controls.
It reran selected workloads, not the full cross-tool suite. Neither dataset
establishes a universal speedup, an absence of false positives, or a matched
before/after regression boundary for later changes.

## Committed July microbenchmarks

The default-feature Criterion run used 30 samples, a one-second warmup, and a
two-second measurement window. The
[summary CSV](https://github.com/Emivvvvv/deloxide/blob/main/docs/performance/results/2026-07-29-fast-path.csv)
contains medians and 95% bootstrap intervals:

| Operation | Median | 95% interval |
| --- | ---: | ---: |
| Deloxide Mutex, uncontended | 9.12 ns | 9.07 to 9.22 ns |
| Plain `parking_lot` Mutex, uncontended | 10.28 ns | 9.95 to 10.50 ns |
| Deloxide RwLock write, uncontended | 9.17 ns | 9.08 to 9.21 ns |
| Deloxide RwLock read, uncontended | 58.07 ns | 54.06 to 62.78 ns |
| Deloxide two-thread scoped workload | 37.89 µs | 37.12 to 39.03 µs |

![Focused July Mutex latency medians](../assets/mutex-latency.svg)

The Mutex control is plain `parking_lot`, without its `deadlock_detection`
feature. This short run does not establish a general performance ranking or
prove that correctness changes have no material cost against an earlier release.
The benchmark named `mutex/two_thread_handoff` includes creating and joining two
OS threads, each performing 32 lock acquisitions. It does not force alternating
ownership, so the reported time is a complete scoped workload rather than an
isolated handoff latency.

## Committed July application comparison

The raytracer used one generated 1920×1080 scene, 128 samples per pixel, depth
50, and 129,600 lock acquisitions per run. The
[raw per-run CSV](https://github.com/Emivvvvv/deloxide/blob/main/docs/performance/results/2026-07-29-raytracer.csv)
contains ten runs for each configuration:

| Configuration | Mean frame time |
| --- | ---: |
| `std::sync` | 23.48 s |
| `parking_lot` with deadlock detection | 21.63 s |
| Deloxide default | 23.75 s |

Deloxide's observed mean was about 9.8% higher than the `parking_lot`
configuration. The runs were grouped by configuration on one machine, with
substantial run-to-run variation; these figures do not establish a stable
ranking on other schedules or hardware. `no_deadlocks` and stress modes were
not rerun here.

## Committed July manifestation and correctness controls

The
[manifestation summary CSV](https://github.com/Emivvvvv/deloxide/blob/main/docs/performance/results/2026-07-29-manifestation.csv)
contains 1,000 attempts for each of five scenarios and four Deloxide modes.
The same harness seed was paired across all 20 combinations per iteration;
Deloxide's internal stress RNG itself has no public seed-setting API.

| Scenario | Default | Random | Aggressive | Component |
| --- | ---: | ---: | ---: | ---: |
| Two locks | 17.0% | 59.1% | 83.7% | 99.9% |
| Three-lock cycle | 80.2% | 97.9% | 99.8% | 100.0% |
| Dining philosophers | 36.3% | 69.0% | 86.9% | 99.9% |
| RwLock cycle | 33.6% | 70.8% | 87.3% | 100.0% |
| Five-lock cycle | 100.0% | 100.0% | 100.0% | 100.0% |
| Mean across these scenarios | 53.42% | 79.36% | 91.54% | 99.96% |

These are schedule-manifestation rates, not sensitivity measurements for every
possible deadlock. The separate guaranteed tests recorded ten active detections
for each of five scenarios. Only six distinct safe-pattern samples completed
before that portion of the re-evaluation was stopped; no active flags were
observed in those six. The older nine-pattern claim below was not fully rerun.

## Historical full-study repository aggregates

The following tables retain the earlier cross-tool evaluation as historical
context. Its complete per-run data and exact runtime provenance are not included
in the July CSVs. Do not combine these numbers with the newer measurements or
present them as the current release's measured performance.

Abbreviations: **STD** = `std::sync`; **PL+DD** = `parking_lot` with
`deadlock_detection`; **ND** = `no_deadlocks`; **DX** = Deloxide default;
**DX (LOG)** = logging/visualization; **DX (COMP)** = component stress.

### Historical evaluation scope

The evaluation separates five questions:

1. **Primitive cost:** how much latency does tracking add to an isolated lock
   operation?
2. **Contended throughput:** how do the implementations behave from 4 to 64
   competing threads?
3. **Correctness:** do deterministic cycles produce reports, and do nine complex
   safe patterns remain free of active WFG reports?
4. **Manifestation:** how often does each scheduling strategy make a
   timing-sensitive deadlock occur?
5. **Application impact:** what happens in a raytracer with 8 workers and 129,600
   critical sections per 1080p frame?

These measurements should not be collapsed into one number. Stress mode is
supposed to slow and perturb a test. The production-oriented comparison is the
default fast path.

### Historical lock microbenchmarks

| Metric | STD | PL+DD | **DX** | DX (LOG) | DX (COMP) | ND |
| :--- | ---: | ---: | ---: | ---: | ---: | ---: |
| **Mutex lock** | 8.7 ns | 9.9 ns | **10.8 ns** | 58.1 ns | 229.4 ns | 10,527 ns |
| **RwLock write** | 10.1 ns | 12.8 ns | **13.9 ns** | 57.7 ns | 234.1 ns | 10,797 ns |
| **RwLock read** | 13.9 ns | 16.1 ns | **62.4 ns** | 85.5 ns | 222.5 ns | 10,895 ns |
| **Condvar** | 17.1 µs | 17.2 µs | **19.6 µs** | 17.4 µs | 20.3 µs | 2,100 µs |

Default Deloxide stays close to the primitive baselines in the focused Mutex,
write-lock, and Condvar cases. RwLock reads cost more because Deloxide must know
live readers for later writer dependencies. The versions measured here used the
global detector for every read; since 1.2.0 each RwLock tracks its own readers.
Logging adds event construction and
queueing. Component stress adds intentional delay and should never be interpreted
as production overhead.

### Historical contended workloads

The macrobenchmarks measure complete workloads rather than one lock operation.
The producer-consumer test is write-heavy; the concurrent-read test exercises
shared RwLock access.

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

The published Table 3 footnote identifies its "Timeout" entries as scenarios
skipped as infeasible because of runtime cost; they are not measured timeout
durations.

The default path follows PL+DD closely at low contention. It costs more in the
write-heavy 64x64 case and is faster in the read-heavy 16-thread and 64-thread
cases. These results describe the tested workloads, not a universal ranking.

### Historical raytracing workload

The application benchmark uses a shared, tile-based framebuffer. At 1920×1080,
workers perform 129,600 lock acquisitions per frame while tracing a scene with a
maximum recursion depth of 50.

| Configuration | 426×240 | 854×480 | 1280×720 | 1920×1080 |
| :--- | ---: | ---: | ---: | ---: |
| **STD** | 0.81 s ± 0.03 | 3.41 s ± 0.15 | 7.33 s ± 0.31 | 17.22 s ± 0.65 |
| **PL+DD** | 0.81 s ± 0.00 | 3.26 s ± 0.02 | 7.19 s ± 0.03 | 18.32 s ± 0.06 |
| **DX (default)** | **0.80 s ± 0.00** | **3.18 s ± 0.01** | **7.09 s ± 0.03** | **16.67 s ± 0.09** |
| **ND** | 33.0 s ± 31.4 | 220.9 s ± 182 | 192.9 s ± 281 | 329.1 s ± 554 |

These older aggregates imply a 9% lower Deloxide mean at 1080p. The July
re-evaluation above found a higher Deloxide mean instead. The old result must not
be used as the current application-performance claim.

### Historical stress manifestation

Each method ran the same deliberately deadlocking scenarios repeatedly without
barriers. This measures whether the schedule forms the deadlock, not whether a
detector can recognize a cycle that already exists.

| Scenario | PL+DD | ND | DX passive | **DX component** |
| :--- | ---: | ---: | ---: | ---: |
| Two-lock cycle | 25% | 74% | 17% | **99%** |
| Three-lock cycle | 77% | 99% | 88% | **100%** |
| Five-lock cycle | 100% | 99% | 100% | **100%** |
| Dining philosophers | 54% | 76% | 40% | **99%** |
| RwLock cycle | 60% | 100% | 41% | **100%** |
| **Average** | **63.2%** | **89.6%** | **57.2%** | **99.6%** |

The component strategy's purpose is to make latent schedules appear during
testing. These percentages are manifestation rates for the evaluated scenarios,
not a claim that every real-world deadlock will reproduce.

### Historical correctness controls

With barriers enabled, Deloxide, PL+DD, and ND detected every deterministic
ground-truth cycle in the evaluated suite. A separate set of nine deadlock-free
programs checked whether the runtime WFG confused safe synchronization with an
active cycle.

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

The active WFG produced zero reports across these nine safe patterns. The
predictive lock-order graph flagged two patterns as potential risks, which is
expected because it analyzes acquisition history rather than current waits.
These are empirical results for the tested patterns, not a proof about every
possible program.

Five representative safe-pattern workloads were also timed:

| Scenario | PL+DD | **DX** | ND |
| --- | ---: | ---: | ---: |
| Conditional locking | 24.46 s | **24.86 s** | 654.32 s |
| Thread-local hierarchy | 23.39 s | **24.15 s** | 318.44 s |
| Read dominated | 1.69 s | **1.82 s** | 19.30 s |
| Producer-consumer | 0.57 s | **0.62 s** | 14.09 s |
| Four hierarchy | 0.62 s | **0.61 s** | 11.73 s |

## Reproducing and extending the evidence

Use the
[evaluation record](https://github.com/Emivvvvv/deloxide/blob/main/docs/performance/evaluation-2026-07-29.md)
and [focused methodology](https://github.com/Emivvvvv/deloxide/blob/main/docs/performance/microbench-methodology.md)
for the recorded procedures. The CSVs preserve summaries and per-run application
measurements, not every Criterion sample or the per-attempt seed records.

Benchmark the hardware, feature set, contention topology, and workload you plan
to ship. A new default-path regression claim requires matched revisions and
repeated measurements. Compile-time optional features can change the path even
when their runtime mode is disabled; see [Features and configuration](../rust/features.md).
