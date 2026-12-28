# Unlatch and Revo Free Portable on Windows 11

The desktop tests used the x64 releases of [Unlatch 0.5.0](https://github.com/MoncefAfif/Unlatch/releases/tag/v0.5.0) and [Revo Uninstaller Free Portable 2.7.5](https://www.revouninstaller.com/start-freeware-download-portable/). Measurements were taken on 28 December 2026 on one Windows 11 26H2 PC, build 26300, with a Core i5-12600KF, 16 logical processors and a 1920 × 1080 display.

![Median measurements for each application](../../assets/desktop.svg)

## Results

Each cell shows the median followed by the minimum and maximum of six measured runs. The median is the mean of the two middle observations. All measured runs count.

| Measurement | Unlatch 0.5.0 | Revo Free Portable 2.7.5 |
| --- | ---: | ---: |
| Responsive window, ms | 94 (86–270) | 540 (517–555) |
| Working set at 5 s, MiB | 25.5 (25.2–25.7) | 38.5 (38.4–38.6) |
| Private commit at 5 s, MiB | 8.0 (7.5–8.1) | 9.7 (9.6–9.8) |
| Mean CPU in first 5 s, % of machine | 0.20 (0.12–0.21) | 5.58 (4.86–6.25) |
| Launch to all 296 uninstall entries, ms | 64 (52–66) | 8,229 (8,062–8,691) |
| First to last distinct entry, ms | 38.8 (27.4–41.3) | 7,571.1 (7,411.1–8,048.0) |

![All six paired observations for each metric, with Unlatch running first in odd pairs and Revo first in even pairs](../../assets/trials.svg)

The [0.3.1 results](https://github.com/MoncefAfif/Unlatch/tree/724903fbebc7dd6e9ad8a03eb1ba20656768d4f4/benchmarks/desktop) are available separately. The paired results above come from one test session. Inventory, background activity and caching can change between sessions.

### Startup and resource use

[Original log](raw.txt) · [Twelve measured launches](desktop.csv) · [Windows collector](Measure.cpp)

The runner opened one app at a time. Pair 0 warmed the caches and was excluded. Each measured pair used fresh processes, with Unlatch first in odd pairs and Revo first in even pairs. Both apps ran elevated to match Revo's permissions. The runner started the main EXEs directly, excluding portable launchers and UAC time. The observed client areas were 1130 × 752 for Unlatch and 1920 × 1005 for Revo. Window size and graphics initialization can affect results.

- **Startup** starts just before `CreateProcessW`. The runner looks for a visible, enabled, non-minimized window in the launched process with the app title, a client area at least 480 × 300 and a response to `WM_NULL` within 100 ms. Windows performance counters time the first successful check. The app can still be loading its list. We kept the slower starts as well as the faster ones.
- **Working set** is the main process’s `WorkingSetSize` at about five seconds. It covers resident private and shared pages. One MiB is 1,048,576 bytes.
- **Private committed memory** is `PROCESS_MEMORY_COUNTERS_EX.PrivateUsage` from the same call to `GetProcessMemoryInfo`. The CSV records it as `private_bytes`. This includes private commitments that may be outside physical RAM. It overlaps with the working set. Neither figure represents peak, idle or process-tree memory. Percentages use the unrounded medians.
- **CPU** is the main process's user plus kernel time from `GetProcessTimes`, divided by the measured interval from launch to the sample and the number of logical processors, multiplied by 100. Both startup and background work count. The figures exclude helper processes and do not describe idle usage or energy consumption.

The `SCAN` lines in the resource log are diagnostics taken **after** each resource sample. Activity in that 2.5-second interval could still be part of startup. In an earlier test with Unlatch 0.2.0 after the apps settled, a posted F5 produced no observed registry opens in Revo during seven 15-second windows. We excluded every F5 timing for both products.

### Initial installed-program scan

[Original trace summary](launch.txt) · [Six measured pairs](scan.csv) · [Windows collector](LaunchScan.cpp)

![Time from the first to the last distinct registry entry for both apps in each pair](../../assets/inventory.svg)

The scan test used fresh processes in a separate series, with the same elevation and alternating order as the resource test. Pair 0 was a warm-up. A Windows Event Tracing (ETW) session started before each launch. The collector filtered events by process ID, recorded successful registry key opens and used the event timestamps for timing. It saved counts and timings only. No app names from the inventory, registry paths, values or screenshots are in the logs.

**What counted.** Before launch, the collector indexed 296 distinct uninstall subkey names with a string `DisplayName` longer than the terminator. It checked both current-user and machine registrations, including 32-bit views. Identical names across views counted once. The count includes registrations an app may hide. A visible app count can be lower than the number of indexed registrations.

An event qualified if it gave a path under an uninstall root or a relative name with an observed uninstall root as its parent. Every measured process opened all 296 indexed names with zero reported trace loss. Reopening a name did not advance the count.

- **Launch to all entries** (`covered_ms`) starts immediately before process creation and ends when the app first opens the last distinct indexed entry. Unlatch can access the registry before its window responds. Revo can keep reading after its window responds.
- **First to last distinct entry** (`span_ms`) uses the same endpoint and starts with the first matching open (`first_ms`). This elapsed time includes any intervening work. The two measurements overlap.
- **Scope.** Opening a key does not prove the app read every value or displayed the entry. The timings cannot tell us when the full list was ready, whether the apps performed equal work or how quickly they could find leftovers after an uninstall.

**Quiet-period check.** The runner waited for the full index and allowed 3.2 seconds after the last observed matching open for trace delivery, with at least one second of low CPU activity. After flushing pending events it checked for a two-second interval since the last matching open. Each process could be observed for up to 60 seconds. The reported times stop at the last distinct entry, before this extra wait.

All twelve measured processes opened every indexed entry and passed both quiet checks. No events were reported lost. Other work during startup and the order of reads can affect these times. They do not measure the speed of a single registry call.

## Reproduce the charts

From the repository root, use Python 3.10 or newer. The scripts need only the standard library. [analyze.py](analyze.py) validates the logs and rebuilds the CSVs. [charts.py](charts.py) reads the same logs and redraws all three SVGs.

```powershell
python benchmarks/desktop/analyze.py
python benchmarks/desktop/charts.py
```

## Collect a new run

Use an isolated Windows x64 desktop with a representative inventory. Review the collectors and verify the [download hashes](../packages.csv) before running anything elevated. The runners require the exact pinned builds and use the main executables directly. Neither product is bundled here.

1. Copy [Measure.cpp](Measure.cpp), [LaunchScan.cpp](LaunchScan.cpp) and [build_combined.py](build_combined.py) to a separate, trusted directory. Place [Unlatch.exe](https://github.com/MoncefAfif/Unlatch/releases/download/v0.5.0/Unlatch.exe) next to them. Extract the [Revo 2.7.5 ZIP](https://revouninstaller.b-cdn.net/ruf275/RevoUninstaller_Portable.zip) there, keeping the path `RevoUninstaller_Portable\x64\RevoUn.exe` and its support files intact. Before collecting timings, finish any first-run setup and close both applications. The published run used the existing Revo portable settings from the previous session.
2. Use Python 3.10 or newer in an x64 Native Tools Command Prompt for Visual Studio with the Windows SDK installed. The script checks the Unlatch file against the pinned release digest and compiles both collectors into one runner.

   ```bat
   python build_combined.py d9667b6e063b7cf5f5e63eed68b2126b0cc361698610dc5633ff3c42af93a558
   ```

3. Close other instances of both apps. From an elevated terminal in the same directory, run the command below and leave the windows alone. The runner checks the release hashes, runs the resource test and then the scan test, and closes the test windows. The resource test posts F5 after sampling. Neither test selects any uninstall, backup or deletion action.

   ```powershell
   .\Combined.exe pair
   ```

4. Use the completed `trial-*.txt` and `launch-*.txt` logs in a separate copy of this benchmark directory as `raw.txt` and `launch.txt`. Regenerate the CSVs and charts there. The graph scales adapt to the observations. Different hardware, caching, security software, registry contents, window sizes and background tasks can produce very different results.

[ListScan.cpp](ListScan.cpp) and [its log](refresh-check.txt) document the earlier excluded F5 experiment with Unlatch 0.2.0. They retain the old digest. The current charts use only the new launch and resource measurements.
