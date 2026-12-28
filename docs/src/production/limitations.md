# Coverage and limitations

Deloxide finds deadlocks between its own `Mutex`, `RwLock` and `Condvar`, from Rust and
from C, in any thread of your process.

It can't see:

- `std::sync` and `parking_lot` locks used directly, and locks of other libraries;
- channels, `join`, I/O and custom spin locks; and
- other processes and machines.

If one of these is part of a deadlock, it may not be reported. So use Deloxide locks for
all locks that belong together.

Good to know:

- **No report doesn't prove that there is no deadlock.** It may need another timing, or
  include something from the list above. If your program hangs without a report, see
  [Troubleshooting](../diagnosis/troubleshooting.md).
- **A `WaitForGraph` report is checked again before it is sent.** We test for false
  reports, but there is no formal proof that one can never happen.
- **Some reports can come up to about a second late.** This happens when a read is blocked
  by a writer that is still waiting, and it can take longer if other writers keep taking
  the lock. [Tracked primitives](../internals/primitives.md#rwlock) explains why.
- **Deloxide only reports.** It doesn't unlock anything, and it doesn't look for data
  races, starvation or livelocks.
