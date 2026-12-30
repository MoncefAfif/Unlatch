# Unlatch 0.11.1 and Revo Uninstaller Pro 5.5.6

Measured on 30 December 2026 on one Windows 11 Pro x64 PC, build 26300, Intel Core i5-12600KF with 16 logical processors and approximately 16 GiB of RAM. Results depend on caches, other applications, storage, Windows configuration and licensing screens. The installed Revo Pro trial and Unlatch's portable x64 release ran elevated to give both apps the same privilege level. Client areas in pixels were 1130 × 752 for Unlatch and 1920 × 1005 for Revo Pro. No third-party product was removed.

![Desktop startup, memory, CPU and registry-access results](../../assets/pro.svg)

[All measurements](raw.txt) · [Paired data](pairs.csv) · [Collector](Compare.cpp) · [Report generator](report.py)

Unlatch opened the 288 common registry entries in a median interval of **0.98 ms**, compared with **5.25 ms** for Revo Pro. The interval was **81.3% shorter** for Unlatch, which finished this part of the scan sooner in all six pairs.

Median startup time was **81.25 ms** for Unlatch and **1,725.52 ms** for Revo Pro. The [full inventory experiment](inventory.md) compares Unlatch 0.11.0 and 0.11.1 through metadata parsing and sorting.

| Median | Unlatch 0.11.1 | Revo Pro 5.5.6 trial | Pairs |
| --- | ---: | ---: | ---: |
| Startup to a responsive window | **81.25 ms** | 1,725.52 ms | 6 |
| Working set at five seconds | 42.15 MiB | **42.05 MiB** | 6 |
| Private commit at five seconds | **8.98 MiB** | 11.55 MiB | 6 |
| Share of system CPU over the first five seconds | **0.195%** | 1.631% | 6 |
| Launch to last common registry entry | **51.32 ms** | 1,434.20 ms | 6 |
| First to last common entry | **0.98 ms** | 5.25 ms | 6 |

[Separate cleanup accuracy test](../accuracy/README.md) · [First v0.11.1 run](https://github.com/MoncefAfif/Unlatch/tree/v0.11.1/benchmarks/pro) · [Archived v0.11.0 run](https://github.com/MoncefAfif/Unlatch/tree/v0.11.0/benchmarks/pro)

## How the two v0.11.1 runs compare

We repeated the launch test with the same two executables. We checked for compiler activity before starting and sampled it about every five seconds during the repeat. The first five checks found no build tools. The remaining 19 found build processes. Neither run represents a fully idle PC.

The desktop collector recorded a complete trace. The outer launcher reported a failure after the collector finished, before starting the separate inventory test. We verified the completion marker, all 12 measured launches, the trace validity flags and the executable hashes, then ran the inventory test separately.

| Median | First run, Unlatch | First run, Revo Pro | Repeat, Unlatch | Repeat, Revo Pro |
| --- | ---: | ---: | ---: | ---: |
| Registry opening interval | 2.33 ms | 8.97 ms | 0.98 ms | 5.25 ms |
| Startup | 118.81 ms | 2,255.16 ms | 81.25 ms | 1,725.52 ms |
| Working set | 42.03 MiB | 44.89 MiB | 42.15 MiB | 42.05 MiB |
| Private commit | 8.87 MiB | 11.98 MiB | 8.98 MiB | 11.55 MiB |
| CPU share | 0.234% | 1.963% | 0.195% | 1.631% |
| Launch to last common registry entry | 44.24 ms | 1,534.61 ms | 51.32 ms | 1,434.20 ms |

Unlatch had the shorter opening interval in all 12 pairs. The working set comparison changed direction, with only 0.10 MiB separating the reported medians in the repeat. The [first run’s chart and raw data](https://github.com/MoncefAfif/Unlatch/tree/v0.11.1/benchmarks/pro) remain available. We report the two sets separately because activity on the PC differed.

## What was timed

Each app had one warm-up, recorded as pair 0. Six measured pairs alternated launch order. The runner created the process, sampled the main process, then asked its own child windows to close. Both applications had identical timing logic. It sent no automated clicks and did not change the installed-app inventory.

- **Startup** starts immediately before CreateProcessW. The first visible, enabled, non-minimized window with a matching title, client area of at least 480 × 300 and a response to WM_NULL ends timing. This does not prove that the entire app is ready. Startup ranges were 69.53–89.90 ms for Unlatch and 1,552.20–2,281.77 ms for Revo Pro.
- **Working set and private commit** use process memory counters at the five-second sample. Working set counts resident pages. Private commit counts committed private memory. They overlap.
- **CPU** sums kernel and user CPU time since process creation, divides by actual elapsed time and 16 processors, then converts to percent. It covers the main process and excludes child processes. It is a startup average.
- **Five-second samples** are taken once the window responds and at least five seconds have elapsed. All six pairs met the 4.9–5.3 second window for CPU and memory measurements.
- **Program inventory** uses Windows Event Tracing for successful key opens under uninstall roots, with known subkeys containing a display name. Relative names require a recognized parent. The comparison uses the intersection of distinct leaf names opened by both applications in every measured run. Equal leaf names across hives count once. The intersection contained 288 of 288 indexed names across all six pairs. No key names or paths appear in the log.
- **Launch to last common registry entry** includes process startup. **First to last common entry** starts when the app first opens any of the common keys and ends when it first opens the last one. Reading values, verifying entries, sorting and rendering can continue after the last open. Neither interval measures full inventory completion, leftover detection or removal accuracy. Workload varies with the installed software, registry contents, cache state and background activity.
- A valid registry sample requires a matching window, at least 30 distinct entries, no trace error or loss, at least two seconds since the last matching open, and at least one second of low process activity. All measured registry samples met these checks. The plot uses a separate zero-based linear scale for each row. Colors identify apps.

## Reproduce

Use a Windows x64 test machine with the same builds. The collector includes SHA-256 pins for both applications. The trial is available from [Revo's official site](https://www.revouninstaller.com/products/revo-uninstaller-pro/). Complete setup and dismiss first-run prompts. Close both applications. Check the installed Revo executable path in the collector. Use a private test directory. Use the [tested Unlatch release](https://github.com/MoncefAfif/Unlatch/releases/tag/v0.11.1).

| File | SHA-256 |
| --- | --- |
| Unlatch.exe | `0363ce508184f14ec1addd451716cb9e414fca3759770831e124ab3069d73b4f` |
| RevoUninPro.exe | `0ee5956cdb6cd2560ee791389dfeb57043037e9545f1a4a922b12fa425cbb07e` |

Put Unlatch.exe next to the compiled runner. Build in an x64 MSVC Native Tools prompt. Replace the literal `UNLATCH_SHA256` in a private copy of Compare.cpp with the verified Unlatch digest above and compile with `cl /std:c++17 /EHsc /O2 /MT Compare.cpp`. Run `Compare.exe pair` in an elevated console. Elevation is required for registry tracing and Revo Pro. Close the trial reminder manually if it stays open. Inspect the generated launch log for errors and the final Complete marker. Keep new runs separate from the archived sample.

From the repository root, `python benchmarks/pro/report.py` regenerates the chart and CSV from raw.txt. RESOURCE records contain the pair, application, startup milliseconds, resident bytes, private bytes, CPU milliseconds, elapsed milliseconds, processor count, CPU percentage and client dimensions. DETAIL records include trace coverage, trace errors, lost events and quiet time. ACCESS records give the pair, application, common count, first open, last open and span in milliseconds followed by the validity flag.
