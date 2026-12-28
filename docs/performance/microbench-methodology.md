# Microbenchmark notes

`benches/fast_path.rs` measures single lock operations. It is a quick check after a change,
not a replacement for measuring a real program.

```sh
cargo bench --bench fast_path
```

## What is measured

- Free Mutex lock and unlock
- Free Mutex lock and unlock without reading the data
- `parking_lot::Mutex::lock` for comparison
- `parking_lot::Mutex::try_lock` for comparison
- Free RwLock read
- Free RwLock write
- Two threads that share a Mutex

## How to compare two versions

Use the same benchmark, Rust version, build settings, features and computer for both.

Criterion takes 30 short samples and shows an interval. If the result changes by more than
3%, run it again. If it stays above 5%, look for the reason in the code. Write down both the
percentage and the time, because a few percent of a nanosecond is very little.

Other programs, the temperature and the clock speed of the CPU can change the result. One run
is not enough to say that something is faster or slower.
