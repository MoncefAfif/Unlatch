# Time to build the installed apps list

On 30 December 2026, both releases took a median of **4.281 ms** to read and sort 127 visible apps across 186 reads per version. The packaged executables also returned byte-for-byte identical JSON from `Unlatch.exe --list`.

| Release | Median | Fastest | Slowest | Timed inventories |
| --- | ---: | ---: | ---: | ---: |
| [0.11.1](https://github.com/MoncefAfif/Unlatch/tree/v0.11.1) | 4.281 ms | 4.047 ms | 4.882 ms | 186 |
| [0.11.2](https://github.com/MoncefAfif/Unlatch/tree/v0.11.2) | 4.281 ms | 3.985 ms | 4.871 ms | 186 |

The [raw samples](inventory.csv) include counts and timings from six alternating pairs. The timer starts before enumeration and stops after reading metadata, filtering and sorting. This is a separate test from the [desktop comparison](README.md). The [system activity log](system-load.csv) documents the test conditions.

## Earlier runs

Compare versions within each run because system conditions can change. The [previous low-activity comparison](https://github.com/MoncefAfif/Unlatch/blob/8913a50eb032b7b8097aae4d751f61204f17b26b/benchmarks/pro/inventory.md), [first v0.11.1 test](https://github.com/MoncefAfif/Unlatch/blob/v0.11.1/benchmarks/pro/inventory.md) and [second v0.11.1 test](https://github.com/MoncefAfif/Unlatch/blob/3a2a54bda5d8bd709601c7996541287346c26359/benchmarks/pro/inventory.md) measured 0.11.0 and 0.11.1. The [0.10.0 and 0.11.0 comparison](https://github.com/MoncefAfif/Unlatch/blob/v0.11.0/benchmarks/pro/inventory.md) includes the [older background compilation data](inventory-background.csv).

## How to repeat it

1. Use separate checkouts of each tag on the same Windows x64 PC. Build with the same Rust MSVC toolchain, release profile and static CRT. Keep the installed software unchanged during the comparison.
2. Run the [catalog benchmark](../../src/metrics.rs) as a regular user, with Windows registry tracing off. Run both versions once per pair, beginning with 0.11.1 in odd pairs and 0.11.2 in even pairs. Repeat for six pairs.
3. Each invocation skips five warm-ups and records 31 timed reads. Gather only the `UNLATCH_BENCH,inventory` lines. Compare the median of all 186 values per version. Record the visible entry count and check both release exports locally. Installed software names and paths should stay private.

```powershell
$env:RUSTFLAGS = '-C target-feature=+crt-static'
cargo test --release --locked --target x86_64-pc-windows-msvc metrics::bench_catalog -- --exact --ignored --nocapture --test-threads=1
```

The timer wraps `inventory::list()` inside an already running process. It includes enumeration, metadata reads, filtering hidden items and sorting. The separate synthetic search test runs outside the inventory timer. Windows can cache registry data between runs. A cold boot, different hardware or a different mix of installed apps can change the outcome.

The [Revo Pro benchmark](README.md) traces desktop launches and records the first successful open of each common key. Unlatch groups key opens before reading their metadata. The open interval alone cannot tell when the full list is ready. Only Unlatch has an internal timer in this test, so these numbers cannot be used to compare complete list construction across products.
