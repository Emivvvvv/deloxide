# Stress testing

Some deadlocks happen only with an unlucky timing. The `stress-test` feature adds small
delays around lock operations, so that this timing happens more often. Use it in tests,
not in production, because it makes your program slower.

## How it helps

Without delays, one thread often takes A and B before the other thread starts with B and
A. Both finish and you never see the problem.

With component stress, the first thread waits a little while it holds A and is about to
take B. The second thread has time to take B and ask for A. Now both wait for each other:

<div style="background: #fff; padding: 1rem;">
  <img src="../assets/stress-testing.png" alt="Two lock acquisition schedules: normal timing completes successfully, while a targeted delay allows opposite lock orders to form a deadlock">
</div>

The delay doesn't create a new problem. The same timing can also happen without it, only
less often. When the deadlock happens, you get a normal `WaitForGraph` report.

```toml
[dependencies]
deloxide = { version = "1.2.0", features = ["stress-test"] }
```

## Choose a stress mode

**Random** mode sometimes waits before a thread takes a lock while it already holds
another one:

```rust,no_run
# extern crate deloxide;
use deloxide::Deloxide;

Deloxide::new()
    .with_random_stress()
    .start()
    .expect("detector initialization");
```

**Component** mode learns which locks are held together and waits before a thread takes
another lock of the same group. When a thread connects two groups, they become one:

```rust,no_run
# extern crate deloxide;
use deloxide::Deloxide;

Deloxide::new()
    .with_component_stress()
    .start()
    .expect("detector initialization");
```

Both [`with_random_stress`](https://docs.rs/deloxide/1.2.0/deloxide/struct.Deloxide.html#method.with_random_stress) and
[`with_component_stress`](https://docs.rs/deloxide/1.2.0/deloxide/struct.Deloxide.html#method.with_component_stress)
use the default [`StressConfig`](https://docs.rs/deloxide/1.2.0/deloxide/struct.StressConfig.html).

## Configure the delays

```rust,no_run
# extern crate deloxide;
use deloxide::{Deloxide, StressConfig};

Deloxide::new()
    .with_random_stress()
    .with_stress_config(StressConfig {
        preemption_probability: 0.7,
        min_delay_us: 200,
        max_delay_us: 1_500,
        preempt_after_release: true,
    })
    .start()
    .expect("detector initialization");
```

| Setting | What it does |
| --- | --- |
| [`preemption_probability`](https://docs.rs/deloxide/1.2.0/deloxide/struct.StressConfig.html#structfield.preemption_probability) | How often random mode waits before a lock, from 0.0 to 1.0 |
| [`min_delay_us`](https://docs.rs/deloxide/1.2.0/deloxide/struct.StressConfig.html#structfield.min_delay_us), [`max_delay_us`](https://docs.rs/deloxide/1.2.0/deloxide/struct.StressConfig.html#structfield.max_delay_us) | Shortest and longest delay in microseconds |
| [`preempt_after_release`](https://docs.rs/deloxide/1.2.0/deloxide/struct.StressConfig.html#structfield.preempt_after_release) | Lets other threads run after a lock is released. It is a yield, not a delay. |

[`with_stress_config`](https://docs.rs/deloxide/1.2.0/deloxide/struct.Deloxide.html#method.with_stress_config)
alone doesn't turn stress testing on. Choose a mode too. `min_delay_us` must not be larger
than `max_delay_us`.

There are two ready configurations.
[`gentle`](https://docs.rs/deloxide/1.2.0/deloxide/struct.StressConfig.html#method.gentle) has shorter
and fewer delays, [`aggressive`](https://docs.rs/deloxide/1.2.0/deloxide/struct.StressConfig.html#method.aggressive)
has longer and more. Start with gentle ones to keep your tests fast:

```rust,no_run
# extern crate deloxide;
use deloxide::{Deloxide, StressConfig};

let gentle = Deloxide::new()
    .with_random_stress()
    .with_stress_config(StressConfig::gentle());

let aggressive = Deloxide::new()
    .with_component_stress()
    .with_stress_config(StressConfig::aggressive());

let _ = (gentle, aggressive); // call start() on one of them
```

## Writing a good stress test

1. Use a barrier or a channel to bring the threads to the interesting place at the same
   time. Don't use `sleep` for this.
2. Run the test in its own process. A deadlock blocks its threads forever, and there is
   only one detector for each process.
3. Stop the process after a timeout. Save the report, the log and the thread stacks first.
4. Run it many times and count how often you get a `WaitForGraph` report. Runs without a
   report and runs that hit the timeout without one count as "not found". Don't count
   `LockOrderViolation`, and don't count runs that failed for another reason, like a
   process that could not start.
5. Write down the `StressConfig`, the features, the platform and the seed of your test.
   Deloxide has no setting for its own random seed, so two runs are never exactly the
   same.

In the Deloxide article, component stress made 99.6% of the tested deadlocks happen. See
the [results for each scenario](../production/performance.md#finding-deadlocks-with-stress-testing).
This chart shows the July 2026 run with Deloxide 1.1.0, 1,000 runs for each bar:

![How often each deadlock happened in each stress mode](../assets/manifestation-rate.svg)

Your program can behave differently. If nothing is found, it doesn't mean that there is no
deadlock. After you fix one, also write a normal test for it that doesn't depend on
timing.
