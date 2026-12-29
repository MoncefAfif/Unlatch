# Time to build the installed apps list

Unlatch 0.9.1 reduced the median time to build the complete visible program list by **39.5%** on the [Windows 11 test PC](README.md). The two packaged releases returned byte-for-byte identical JSON from `Unlatch.exe --list`. Each showed 136 apps. The separate verification test checked 361 registrations including hidden entries.

| Release | Median | Fastest | Slowest | Timed inventories |
| --- | ---: | ---: | ---: | ---: |
| [0.9.0](https://github.com/MoncefAfif/Unlatch/tree/v0.9.0) | 8.97 ms | 7.99 ms | 22.13 ms | 186 |
| [0.9.1](https://github.com/MoncefAfif/Unlatch/tree/v0.9.1) | **5.43 ms** | 4.84 ms | 8.92 ms | 186 |

The [raw samples](inventory.csv) are in microseconds. Medians before rounding were 8,968.5 and 5,427.5 microseconds. The median was lower for 0.9.1 in every pair.

## How to repeat it

1. Use separate checkouts of each tag on the same Windows x64 PC. Build with the same Rust MSVC toolchain, release profile and static CRT. Keep the installed software unchanged during the comparison.
2. Run the [catalog benchmark](../../src/metrics.rs) as a regular user, with Windows registry tracing off. Run both versions once per pair, beginning with 0.9.0 in odd pairs and 0.9.1 in even pairs. Repeat for six pairs.
3. Each invocation skips five warm-ups and records 31 timed reads. Gather only the `UNLATCH_BENCH,inventory` lines. Compare the median of all 186 values per version. Record the visible entry count and check both release exports locally. Installed software names and paths should stay private.

```powershell
$env:RUSTFLAGS = '-C target-feature=+crt-static'
cargo test --release --locked --target x86_64-pc-windows-msvc metrics::bench_catalog -- --exact --ignored --nocapture --test-threads=1
```

The timer wraps `inventory::list()` inside an already running process. It includes enumeration, metadata reads, filtering hidden items and sorting. The separate synthetic search test runs outside the inventory timer. Windows can cache registry data between runs. A cold boot, different hardware or a different mix of installed apps can change the outcome.

The [Revo Pro benchmark](README.md) traces desktop launches and records the first successful open of each common key. Unlatch now groups key opens before reading their metadata. The open interval alone cannot tell when the full list is ready. Only Unlatch has an internal timer in this test, so these numbers cannot be used to compare complete list construction across products.
