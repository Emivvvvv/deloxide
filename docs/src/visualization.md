# Logging and visualization

A report tells you which threads and locks are in the deadlock. The log shows how they got
there: thread starts and exits, lock attempts, locks taken and released, condition
variable events, and the deadlock itself.

## Enable logging

```toml
[dependencies]
deloxide = { version = "1.2", features = ["logging-and-visualization"] }
```

Choose a file when you start Deloxide:

```rust,no_run
# extern crate deloxide;
use deloxide::Deloxide;

Deloxide::new()
    .with_log("logs/deloxide_{timestamp}.log")
    .callback(|report| eprintln!("{report:#?}"))
    .start()
    .expect("start Deloxide");
```

Without `with_log`, the file is `deloxide.log`. Missing folders are created and an existing
file is overwritten. `{timestamp}` also works in folder names. The first log file is used
until the process exits.

A background thread writes the records. Call `flush_logs` before the process exits
or before another program reads the file:

```rust,no_run
# extern crate deloxide;
use deloxide::flush_logs;

flush_logs().expect("write pending logs");
```

It returns an error if any record could not be written since the start, because the
log is incomplete then. After a successful flush the operating system has the records.
They can still be lost if the computer loses power.

## Open the viewer

Open a finished log file with `showcase`:

```rust,no_run
# extern crate deloxide;
use deloxide::showcase;

showcase("logs/deloxide_20260729_120000.log")
    .expect("open visualization");
```

`showcase_this()` opens the log of the running program. It writes the pending records
first. You can also open a file from the command line:

```console
cargo run --features logging-and-visualization --bin deloxide -- \
  logs/deloxide_20260729_120000.log
```

![Deloxide timeline and thread-lock graph](assets/visualization.png)

The timeline shows the events before the deadlock. In the graph you can follow each thread
to the lock it waits for and to the thread that holds it. The IDs are the same as in the
report.

The log has one JSON record in each line, so you can also read it with your own tools.

## Good to know

- The viewer puts the log into a link and opens `https://deloxide.vercel.app/` in your
  browser. Check the log for private names or IDs before you open it.
- The log queue has no size limit. If your program creates events faster than the disk can
  write them, it uses more and more memory. Watch the memory and the file size in long runs.
- `{timestamp}` changes once per second. Add the process ID if you start many processes.
- Don't open the viewer in the deadlock callback. Opening a browser can be slow or fail.
  Save the report there and open the log later.
