# Choosing a mode

Start with the default detector. Add another feature when you have a question that it
can't answer.

| Mode | Question | Enable | Best place |
| --- | --- | --- | --- |
| Active deadlock detection | Which threads are blocked on each other now? | Default | Tests and production |
| Logging and visualization | How did the threads get there? | `logging-and-visualization` | Looking into a deadlock |
| Lock-order analysis | Do we take locks in a risky order? | `lock-order-graph` | Development and CI |
| Random stress | Does the deadlock appear with another timing? | `stress-test` + `with_random_stress()` | Tests |
| Component stress | Can we make this deadlock happen more often? | `stress-test` + `with_component_stress()` | Tests |

The default detector reports deadlocks that are happening now. Lock-order analysis warns
about deadlocks that could happen.
[Reading a report](diagnosis/reports.md#active-and-possible-deadlocks) explains the
difference.

## Step by step

1. Try to see the deadlock with the default detector.
2. Add logging if the IDs in the report are not enough.
3. Add lock-order analysis in development or CI to find wrong orders earlier.
4. Add stress testing if the deadlock happens rarely.
5. Measure your program with the features that you want to keep.

Every feature costs some time or memory, so don't enable all of them without a reason.
