# Unlatch 0.8.0 and Revo Uninstaller Pro 5.5.6

Measured on 28 December 2026 on one Windows 11 Pro x64 PC, build 26300, Intel Core i5-12600KF with 16 logical processors and approximately 16 GiB of RAM. Results depend on caches, other applications, storage, Windows configuration and licensing screens. The installed Revo Pro trial and Unlatch's portable x64 release ran elevated to give both apps the same privilege level. Client areas were 1920 × 1005 and 1130 × 752 respectively. No third-party product was removed.

![Desktop startup, memory, CPU and registry-access results](../../assets/pro.svg)

[All measurements](raw.txt) · [Paired data](pairs.csv) · [Collector](Compare.cpp) · [Report generator](report.py)

## What was timed

Each app had one warm-up, recorded as pair 0. Six measured pairs alternated launch order. The runner created the process, sampled the main process, then asked its own child windows to close. Both applications had identical timing logic. It sent no automated clicks and did not change the installed-app inventory.

- **Startup** starts immediately before CreateProcessW. The first visible, enabled, non-minimized window with a matching title, client area of at least 480 × 300 and a response to WM_NULL ends timing. This does not prove that the entire app is ready. Median startup was 111.86 ms for Unlatch and 2,740.43 ms for Revo Pro. Ranges were 86.65–621.93 ms and 1,998.38–6,110.81 ms.
- **Working set and private commit** use process memory counters at the five-second sample. Working set counts resident pages. Private commit counts committed private memory. They overlap.
- **CPU** sums kernel and user CPU time since process creation, divides by actual elapsed time and 16 processors, then converts to percent. It covers the main process and excludes child processes. It is a startup average.
- **Five-second samples** require both apps in a pair to be measured between 4.9 and 5.3 seconds. The collector waits for a responsive window before sampling. In pair 1 Revo was ready at 6,110.808 ms. We applied the paired filter during analysis after observing the delayed sample. Both readings remain in the CSV. Only pairs 2–6 contribute to memory and CPU medians. All six pairs contribute to the startup and registry metrics.
- **Program inventory** uses Windows Event Tracing for successful key opens under uninstall roots, with known subkeys containing a display name. Relative names require a recognized parent. The comparison uses the intersection of distinct leaf names opened by both applications in every measured run. Equal leaf names across hives count once. Both processes opened all 297 indexed names in all six pairs. No key names or paths appear in the log.
- **Time to last common entry** includes launch overhead. **First to last common entry** isolates the interval between the earliest and latest first opens. Revo started opening the entries later but completed this interval sooner. These metrics exclude leftover scans, deletion accuracy, rendered list completion and user interaction time.
- A valid registry sample requires a matching window, at least 30 distinct entries, no trace error or loss, at least two seconds since the last matching open, and at least one second of low process activity. All measured registry samples met these checks. The plot uses a separate zero-based linear scale for each row. Colors identify apps.

## Reproduce

Use a Windows x64 test machine with the same builds. The collector includes SHA-256 pins for both applications. The trial is available from [Revo's official site](https://www.revouninstaller.com/products/revo-uninstaller-pro/). Complete setup and dismiss first-run prompts. Close both applications. Check the installed Revo executable path in the collector. Use a private test directory and a trusted [Unlatch release](https://github.com/MoncefAfif/Unlatch/releases/tag/v0.8.0).

| File | SHA-256 |
| --- | --- |
| Unlatch.exe | `6909500c0c2f6f00b4a92c8c46b18f389258802314ab6bc1729048de4c141a45` |
| RevoUninPro.exe | `0ee5956cdb6cd2560ee791389dfeb57043037e9545f1a4a922b12fa425cbb07e` |

Put Unlatch.exe next to the compiled runner. Build in an x64 MSVC Native Tools prompt. Replace the literal `UNLATCH_SHA256` in a private copy of Compare.cpp with the verified Unlatch digest above and compile with `cl /std:c++17 /EHsc /O2 /MT Compare.cpp`. Run `Compare.exe pair` in an elevated console. Elevation is required for registry tracing and Revo Pro. Close the trial reminder manually if it stays open. Inspect the generated launch log for errors and the final Complete marker. Keep new runs separate from the archived sample.

From the repository root, `python benchmarks/pro/report.py` regenerates the chart and CSV from raw.txt. RESOURCE records contain the pair, application, startup milliseconds, resident bytes, private bytes, CPU milliseconds, elapsed milliseconds, processor count, CPU percentage and client dimensions. DETAIL records include trace coverage, trace errors, lost events and quiet time. ACCESS records give the pair, application, common count, first open, last open and span in milliseconds followed by the validity flag.
