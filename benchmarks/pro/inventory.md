# Time to build the installed apps list

On 30 December 2026, Unlatch 0.11.1 read and sorted **127 visible apps in 4.12 ms** on this Windows 11 PC. That was 0.34 ms (8.9%) longer than 0.11.0. Both packaged executables produced byte-for-byte identical JSON from `Unlatch.exe --list`.

| Release | Median | Fastest | Slowest | Timed inventories |
| --- | ---: | ---: | ---: | ---: |
| [0.11.0](https://github.com/MoncefAfif/Unlatch/tree/v0.11.0) | 3.784 ms | 3.599 ms | 4.394 ms | 186 |
| [0.11.1](https://github.com/MoncefAfif/Unlatch/tree/v0.11.1) | 4.1225 ms | 3.939 ms | 5.043 ms | 186 |

The timer covers all work from enumerating registrations through sorting. In 0.11.1 two readers prepare names across four registry views. Each opens up to 256 keys in a group and reads app details through those handles. Coordinating the readers reduces gaps between opens but adds work to the full inventory. Cleanup verification still checks each registration individually, including hidden entries.

This test ran after the [desktop comparison](README.md), with registry tracing off. No compiler or build process was detected in the [checks before and after the inventory test](system-load.csv). The [raw samples](inventory.csv) contain timings and counts only.

## Earlier runs

The [first v0.11.1 run](https://github.com/MoncefAfif/Unlatch/blob/v0.11.1/benchmarks/pro/inventory.md) and [second run](https://github.com/MoncefAfif/Unlatch/blob/3a2a54bda5d8bd709601c7996541287346c26359/benchmarks/pro/inventory.md) used the same packaged executables under different background conditions. Compare versions within each run. The [0.10.0 and 0.11.0 comparison](https://github.com/MoncefAfif/Unlatch/blob/v0.11.0/benchmarks/pro/inventory.md) includes the [older background compilation data](inventory-background.csv).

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
