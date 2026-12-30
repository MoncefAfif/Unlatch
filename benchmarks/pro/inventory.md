# Time to build the installed apps list

On 30 December 2026, the median time to read and sort the full visible inventory was **4.587 ms** for Unlatch 0.11.0 and **5.691 ms** for 0.10.0. That is **19.4% less time** on this Windows 11 PC. Both packaged versions produced byte-for-byte identical JSON from `Unlatch.exe --list` for 126 apps.

| Release | Median | Fastest | Slowest | Timed inventories |
| --- | ---: | ---: | ---: | ---: |
| [0.10.0](https://github.com/MoncefAfif/Unlatch/tree/v0.10.0) | 5.691 ms | 4.650 ms | 100.801 ms | 186 |
| [0.11.0](https://github.com/MoncefAfif/Unlatch/tree/v0.11.0) | 4.587 ms | 3.808 ms | 127.497 ms | 186 |

The [raw samples](inventory.csv) contain elapsed microseconds and aggregate counts only. The reader now requests value access for individual registrations and splits larger batches of metadata reads between workers. Warnings and entries retain registry order. The final cleanup check still verifies registrations one at a time, including hidden entries.

[Earlier experiment with 0.9.0 and 0.9.1](https://github.com/MoncefAfif/Unlatch/blob/v0.10.0/benchmarks/pro/inventory.md)

The primary measurements were taken after compiler processes exited. A separate [earlier run with background compilation](inventory-background.csv) used the same six pairs and returned the same inventory. Its medians were 29.943 ms for 0.10.0 and 25.623 ms for 0.11.0. The differences between runs show how strongly other workloads can affect timings.

## How to repeat it

1. Use separate checkouts of each tag on the same Windows x64 PC. Build with the same Rust MSVC toolchain, release profile and static CRT. Keep the installed software unchanged during the comparison.
2. Run the [catalog benchmark](../../src/metrics.rs) as a regular user, with Windows registry tracing off. Run both versions once per pair, beginning with 0.10.0 in odd pairs and 0.11.0 in even pairs. Repeat for six pairs.
3. Each invocation skips five warm-ups and records 31 timed reads. Gather only the `UNLATCH_BENCH,inventory` lines. Compare the median of all 186 values per version. Record the visible entry count and check both release exports locally. Installed software names and paths should stay private.

```powershell
$env:RUSTFLAGS = '-C target-feature=+crt-static'
cargo test --release --locked --target x86_64-pc-windows-msvc metrics::bench_catalog -- --exact --ignored --nocapture --test-threads=1
```

The timer wraps `inventory::list()` inside an already running process. It includes enumeration, metadata reads, filtering hidden items and sorting. The separate synthetic search test runs outside the inventory timer. Windows can cache registry data between runs. A cold boot, different hardware or a different mix of installed apps can change the outcome.

The [Revo Pro benchmark](README.md) traces desktop launches and records the first successful open of each common key. Unlatch now groups key opens before reading their metadata. The open interval alone cannot tell when the full list is ready. Only Unlatch has an internal timer in this test, so these numbers cannot be used to compare complete list construction across products.
