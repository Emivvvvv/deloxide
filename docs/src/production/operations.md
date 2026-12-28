# Using Deloxide in production

The default build is made to run in production. A few tips before you do that:

## Start small

1. **Replace the locks that belong together.** Deloxide only sees its own locks. Write
   down which ones you left as `std` or `parking_lot`, so you know what it can't see.
2. **Try the default build first.** Run it on one server or for a part of your users.
   Check that `start()` returns no error and that your program is still fast enough.
3. **Measure your own program.** The result depends on the number of threads, how many
   reads and writes you have, your CPU limits and the Cargo features. The numbers in
   [Performance and benchmarks](performance.md) are only a starting point.
4. **Add features one by one** and measure again after each one.

Use [stress testing](../diagnosis/stress-testing.md) only in tests.
[Lock-order analysis](../diagnosis/lock-order.md) fits best in development and CI.

## Handle the reports

Set your own callback and keep it short. Send the report to another thread, and save it or
send an alert from there. [Writing a callback](../rust/lifecycle.md#writing-a-callback) has
an example. Don't open the viewer in the callback.

Decide before you need it who gets the alert and what they should do. A `WaitForGraph`
report means that threads are blocked now, so you probably need to restart the process. A
`LockOrderViolation` can wait until somebody looks at the code. Test once that a report
really arrives, also when the process is stopped soon after.

## If you enable logging

- Give every process its own log file, for example with the process ID in the name. The
  `{timestamp}` in a path changes only once per second, so two processes can get the same
  name. An existing file is overwritten.
- Make sure that the process can write to the folder, that there is enough disk space, and
  that old logs are deleted at some point.
- Watch the memory under heavy load. The [log queue](../visualization.md#good-to-know) has
  no size limit.
- Call `flush_logs` before a normal exit, or the last records can be lost.
- Logs can contain names and IDs of your program, so limit who can read them. The viewer
  sends the log to a website, see [Logging and visualization](../visualization.md#good-to-know).

## If something goes wrong

Features are chosen at build time, so you need another build to remove one completely:

| Problem | What to do |
| --- | --- |
| Logging needs too much memory or disk | Build without `logging-and-visualization`, or call `no_logging()` before `start()`. |
| Too many lock-order reports | Build without `lock-order-graph`, or call `no_lock_order_checking()` before `start()`. |
| Stress testing makes it slow | Build without `stress-test`. |
| Deloxide itself is too slow for your program | Use it only in your test builds. |

Active deadlocks are still found in the first three cases. Calling `start()` again doesn't
remove these features from a running process. See
[Calling start more than once](../rust/lifecycle.md#calling-start-more-than-once).
