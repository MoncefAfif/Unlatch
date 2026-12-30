# Time to build the installed apps list

On 30 December 2026, the median time to read and sort all 127 visible apps was **6.601 ms** for Unlatch 0.11.1 and **5.960 ms** for 0.11.0. The median was **10.8% longer** in this run on one Windows 11 PC. Both packaged versions produced byte-for-byte identical JSON from `Unlatch.exe --list`.

| Release | Median | Fastest | Slowest | Timed inventories |
| --- | ---: | ---: | ---: | ---: |
| [0.11.0](https://github.com/MoncefAfif/Unlatch/tree/v0.11.0) | 5.960 ms | 4.634 ms | 8.953 ms | 186 |
| [0.11.1](https://github.com/MoncefAfif/Unlatch/tree/v0.11.1) | 6.601 ms | 5.053 ms | 11.174 ms | 186 |

The [raw samples](inventory.csv) contain elapsed microseconds and aggregate counts only. In 0.11.1 two readers prepare names across four registry views. Each opens up to 256 keys in a group and then reads metadata through those same handles. Preparing both groups before the first opens reduces gaps between them. Coordination and metadata reads also take time, so a shorter opening interval need not mean that the sorted list is ready sooner. Cleanup verification still reads registrations one at a time, including hidden entries.

The [previous comparison](https://github.com/MoncefAfif/Unlatch/blob/v0.11.0/benchmarks/pro/inventory.md) covers 0.10.0 and 0.11.0, including the [older run under background compilation](inventory-background.csv). Background activity, caching and the set of installed apps can change between experiments. Compare the versions within each run.

Unrelated compilation was active during this run. Each median uses the same number of samples with alternating run order. No quiet run was included.

## How to repeat it

1. Use separate checkouts of each tag on the same Windows x64 PC. Build with the same Rust MSVC toolchain, release profile and static CRT. Keep the installed software unchanged during the comparison.
2. Run the [catalog benchmark](../../src/metrics.rs) as a regular user, with Windows registry tracing off. Run both versions once per pair, beginning with 0.11.0 in odd pairs and 0.11.1 in even pairs. Repeat for six pairs.
3. Each invocation skips five warm-ups and records 31 timed reads. Gather only the `UNLATCH_BENCH,inventory` lines. Compare the median of all 186 values per version. Record the visible entry count and check both release exports locally. Installed software names and paths should stay private.

```powershell
$env:RUSTFLAGS = '-C target-feature=+crt-static'
cargo test --release --locked --target x86_64-pc-windows-msvc metrics::bench_catalog -- --exact --ignored --nocapture --test-threads=1
```

The timer wraps `inventory::list()` inside an already running process. It includes enumeration, metadata reads, filtering hidden items and sorting. The separate synthetic search test runs outside the inventory timer. Windows can cache registry data between runs. A cold boot, different hardware or a different mix of installed apps can change the outcome.

The [Revo Pro benchmark](README.md) traces desktop launches and records the first successful open of each common key. Unlatch now groups key opens before reading their metadata. The open interval alone cannot tell when the full list is ready. Only Unlatch has an internal timer in this test, so these numbers cannot be used to compare complete list construction across products.
