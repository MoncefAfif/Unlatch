# Unlatch 0.11.2 and Revo Uninstaller Pro 5.5.6

Measured on 30 December 2026 on one Windows 11 Pro x64 PC, build 26300, Intel Core i5-12600KF with 16 logical processors and approximately 16 GiB of RAM. Results depend on caches, other applications, storage, Windows configuration and licensing screens. The installed Revo Pro trial and Unlatch's portable x64 release ran elevated to give both apps the same privilege level. Client areas in pixels were 1130 × 752 for Unlatch and 1920 × 1005 for Revo Pro. No third-party product was removed.

![Desktop startup, memory, CPU and registry-access results](../../assets/pro.svg)

[All measurements](raw.txt) · [Paired data](pairs.csv) · [Collector](Compare.cpp) · [Report generator](report.py)

At five seconds, Unlatch used less RAM in all six pairs. Its median working set was **41.52 MiB**, compared with **42.09 MiB** for Revo Pro. That’s a small difference of **0.57 MiB (1.4%)**. Median private commit was **6.58 MiB** for Unlatch and **11.64 MiB** for Revo Pro.

The median interval between the first and last common registry key opens was **1.67 ms for Unlatch** and **6.08 ms for Revo Pro**. Unlatch had a **72.5% shorter** median interval. Unlatch had the shorter interval in all six pairs.

Median startup time was **87.52 ms** for Unlatch and **1,241.04 ms** for Revo Pro. The [full inventory experiment](inventory.md) compares Unlatch 0.11.1 and 0.11.2 through metadata parsing and sorting.

| Median | Unlatch 0.11.2 | Revo Pro 5.5.6 trial | Pairs |
| --- | ---: | ---: | ---: |
| Startup to a responsive window | **87.52 ms** | 1,241.04 ms | 6 |
| Working set at five seconds | **41.52 MiB** | 42.09 MiB | 6 |
| Private commit at five seconds | **6.58 MiB** | 11.64 MiB | 6 |
| Share of system CPU over the first five seconds | **0.186%** | 1.084% | 6 |
| Launch to last common registry entry | **25.13 ms** | 938.66 ms | 6 |
| First to last common entry | **1.67 ms** | 6.08 ms | 6 |

[Separate cleanup accuracy test](../accuracy/README.md) · [Low-activity v0.11.1 run](https://github.com/MoncefAfif/Unlatch/tree/8913a50eb032b7b8097aae4d751f61204f17b26b/benchmarks/pro) · [First v0.11.1 run](https://github.com/MoncefAfif/Unlatch/tree/v0.11.1/benchmarks/pro) · [Second v0.11.1 run](https://github.com/MoncefAfif/Unlatch/tree/3a2a54bda5d8bd709601c7996541287346c26359/benchmarks/pro) · [Archived v0.11.0 run](https://github.com/MoncefAfif/Unlatch/tree/v0.11.0/benchmarks/pro)

## System activity

We waited for a full minute with mean CPU and disk activity at or below 10%, no CPU sample above 20% and no monitored build processes. The [system samples](system-load.csv) use Windows performance counters for total processor time and physical disk activity. During the desktop test those readings include the apps under test, the benchmark and Windows services.

| Phase | Samples | Mean system CPU | Peak system CPU | Mean disk activity |
| --- | ---: | ---: | ---: | ---: |
| Before launch | 30 | 5.93% | 17.44% | 8.81% |
| Revo Pro comparison | 64 | 8.54% | 31.82% | 10.89% |
| Unlatch version comparison | 14 | 7.63% | 11.94% | 1.37% |

The monitor sampled about every two seconds before launch and during the Revo Pro comparison. It also checked before and after the inventory test and once per launch in the version comparison. It detected no active build tools, including Cargo, rustc, MSVC and linkers. Brief activity can occur between checks.

## Memory across Unlatch versions

In a second test we ran the two Unlatch releases at normal user privileges with registry tracing off. Unlatch 0.11.2 had a smaller working set and lower private commit in every pair. The medians below use this test alone. Elevation and tracing differed from the Revo Pro comparison.

| Median at five seconds | 0.11.1 | 0.11.2 | Reduction |
| --- | ---: | ---: | ---: |
| Working set | 40.26 MiB | 39.63 MiB | 1.6% |
| Private commit | 9.04 MiB | 6.64 MiB | 26.6% |

The [PowerShell runner](CompareUnlatch.ps1) verifies both executable hashes, warms up each version once, then alternates launch order over six pairs. It samples the main process five seconds after starting each launch and closes its own window normally. The [raw measurements](memory.csv) include sample times and byte counts. Pair 0 is the warm-up. Percentages use unrounded medians.

To repeat the test, download each version to a separate folder, close both apps and run the following from the repository root in a normal Windows PowerShell session.

```powershell
.\benchmarks\pro\CompareUnlatch.ps1 -PreviousExe .\v0.11.1\Unlatch.exe -CurrentExe .\v0.11.2\Unlatch.exe
```

## What was timed

Each app had one warm-up, recorded as pair 0. Six measured pairs alternated launch order. The runner created the process, sampled the main process, then asked its own child windows to close. Both applications had identical timing logic. It sent no automated clicks and did not change the installed-app inventory.

- **Startup** starts immediately before CreateProcessW. The first visible, enabled, non-minimized window with a matching title, client area of at least 480 × 300 and a response to WM_NULL ends timing. This does not prove that the entire app is ready. Startup ranges were 63.99–92.73 ms for Unlatch and 1,163.58–1,332.53 ms for Revo Pro.
- **Working set and private commit** use process memory counters at the five-second sample. Working set counts resident pages. Private commit counts committed private memory. They overlap.
- **CPU** sums kernel and user CPU time since process creation, divides by actual elapsed time and 16 processors, then converts to percent. It covers the main process and excludes child processes. It is a startup average.
- **Five-second samples** are taken once the window responds and at least five seconds have elapsed. All six pairs met the 4.9–5.3 second window for CPU and memory measurements.
- **Program inventory** uses Windows Event Tracing for successful key opens under uninstall roots, with known subkeys containing a display name. Relative names require a recognized parent. The comparison uses the intersection of distinct leaf names opened by both applications in every measured run. Equal leaf names across hives count once. The intersection contained 288 of 288 indexed names across all six pairs. No key names or paths appear in the log.
- **Launch to last common registry entry** includes process startup. **First to last common entry** starts when the app first opens any of the common keys and ends when it first opens the last one. Reading values, verifying entries, sorting and rendering can continue after the last open. Neither interval measures full inventory completion, leftover detection or removal accuracy. Workload varies with the installed software, registry contents, cache state and background activity.
- A valid registry sample requires a matching window, at least 30 distinct entries, no trace error or loss, at least two seconds since the last matching open, and at least one second of low process activity. All measured registry samples met these checks. The plot uses a separate zero-based linear scale for each row. Colors identify apps.

## Reproduce

Use a Windows x64 test machine with the same builds. The collector includes SHA-256 pins for both applications. The trial is available from [Revo's official site](https://www.revouninstaller.com/products/revo-uninstaller-pro/). Complete setup and dismiss first-run prompts. Close both applications. Check the installed Revo executable path in the collector. Use a private test directory. Use the [tested Unlatch release](https://github.com/MoncefAfif/Unlatch/releases/tag/v0.11.2).

| File | SHA-256 |
| --- | --- |
| Unlatch.exe | `08094b7e019f0cf702a4e8f6f7433265b07f7b2762ddb7c6b2462524d3fad014` |
| RevoUninPro.exe | `0ee5956cdb6cd2560ee791389dfeb57043037e9545f1a4a922b12fa425cbb07e` |

Put Unlatch.exe next to the compiled runner. Build in an x64 MSVC Native Tools prompt. Replace the literal `UNLATCH_SHA256` in a private copy of Compare.cpp with the verified Unlatch digest above and compile with `cl /std:c++17 /EHsc /O2 /MT Compare.cpp`. Run `Compare.exe pair` in an elevated console. Elevation is required for registry tracing and Revo Pro. Close the trial reminder manually if it stays open. Inspect the generated launch log for errors and the final Complete marker. Keep new runs separate from the archived sample.

From the repository root, `python benchmarks/pro/report.py` regenerates the chart and CSV from raw.txt. RESOURCE records contain the pair, application, startup milliseconds, resident bytes, private bytes, CPU milliseconds, elapsed milliseconds, processor count, CPU percentage and client dimensions. DETAIL records include trace coverage, trace errors, lost events and quiet time. ACCESS records give the pair, application, common count, first open, last open and span in milliseconds followed by the validity flag.
