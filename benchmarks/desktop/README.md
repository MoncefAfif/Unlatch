# Unlatch and Revo Free Portable on Windows 11

The desktop tests used the x64 releases of [Unlatch 0.2.0](https://github.com/MoncefAfif/Unlatch/releases/tag/v0.2.0) and [Revo Uninstaller Free Portable 2.7.5](https://www.revouninstaller.com/start-freeware-download-portable/). Measurements were taken on 27 December 2026 on one Windows 11 26H2 PC, build 26300, with a Core i5-12600KF, 16 logical processors and a 1920 × 1080 display.

![Median measurements for each application](../../assets/desktop.svg)

## Results

Each cell shows the median followed by the minimum and maximum of six measured runs. The median is the mean of the two middle observations. All measured runs count.

| Measurement | Unlatch 0.2.0 | Revo Free Portable 2.7.5 |
| --- | ---: | ---: |
| Responsive window, ms | 698 (589–1,226) | 648 (564–1,138) |
| Working set at 5 s, MiB | 106.6 (48.9–110.0) | 38.0 (36.9–40.2) |
| Mean CPU in first 5 s, % of machine | 1.50 (1.15–1.72) | 5.59 (3.55–6.45) |

![All six paired observations for each metric, with Unlatch running first in odd pairs and Revo first in even pairs](../../assets/trials.svg)

### Startup and resource use

[Original log](raw.txt) · [Twelve measured launches](desktop.csv) · [Windows collector](Measure.cpp)

The runner opened one app at a time. Pair 0 warmed the caches and was excluded. Each measured pair used fresh processes, with Unlatch first in odd pairs and Revo first in even pairs. Both apps ran elevated to match Revo's permissions. The runner started the main EXEs directly, excluding portable launchers and UAC time. The observed client areas were 1130 × 752 for Unlatch and 1920 × 1005 for Revo. Window size and graphics initialization can affect results.

- **Startup** starts just before `CreateProcessW`. The runner looks for a visible, enabled, non-minimized window in the launched process with the app title, a client area at least 480 × 300 and a response to `WM_NULL` within 100 ms. Windows performance counters time the first successful check. The app can still be loading its list. The 50 ms difference between medians was small relative to the variation between runs.
- **RAM** is `WorkingSetSize` at approximately five seconds divided by 1,048,576. It includes shared resident pages. The CSV also records private committed bytes separately. This single snapshot cannot establish peak or steady-state usage.
- **CPU** is the main process's user plus kernel time from `GetProcessTimes`, divided by the measured interval from launch to the sample and the number of logical processors, multiplied by 100. Both startup and background work count. The difference in medians was 4.09 percentage points. The figures exclude helper processes and do not describe idle usage or energy consumption.

The `SCAN` lines in the resource log are diagnostics taken **after** each resource sample. Activity in that 2.5-second interval could still be part of startup. In a separate check after the apps settled, a posted F5 produced no observed registry opens in Revo during seven 15-second windows. We excluded every F5 timing for both products.

## Reproduce the charts

From the repository root, use Python 3.10 or newer. The scripts need only the standard library. [analyze.py](analyze.py) validates the logs and rebuilds the CSV file. [charts.py](charts.py) reads the same logs and redraws both SVGs.

```powershell
python benchmarks/desktop/analyze.py
python benchmarks/desktop/charts.py
```

## Collect a new run

Use an isolated Windows x64 desktop with a representative inventory. Review the collectors and verify the [download hashes](../packages.csv) before running anything elevated. The runners require the exact pinned builds and use the main executables directly. Neither product is bundled here.

1. Copy the collector sources to a separate, trusted directory. Place [Unlatch.exe](https://github.com/MoncefAfif/Unlatch/releases/download/v0.2.0/Unlatch.exe) next to them. Extract the [Revo 2.7.5 ZIP](https://revouninstaller.b-cdn.net/ruf275/RevoUninstaller_Portable.zip) there, keeping the path `RevoUninstaller_Portable\x64\RevoUn.exe` and its support files intact.
2. Build the runners in an x64 Native Tools Command Prompt for Visual Studio with the Windows SDK installed.

   ```bat
   cl /nologo /std:c++17 /EHsc /O2 /MT /W4 Measure.cpp
   ```

3. Close other instances of both apps. In an elevated terminal in that directory, run each test once and let it finish. Leave the windows alone. The runners check SHA-256 digests, open and close the apps, and measure the processes. The resource runner also posts F5 to its own test windows. No uninstaller, backup or deletion action is selected.

   ```powershell
   .\Measure.exe pair
   ```

4. Use the completed `trial-*.txt` log in a separate copy of this benchmark directory as `raw.txt`. Regenerate the CSV and charts there. Adjust the graph bounds if necessary. Different hardware, caching, security software, registry contents, window sizes and background tasks can produce very different results.

For the excluded refresh diagnostic, [ListScan.cpp](ListScan.cpp) builds separately with the same compiler flags. Its [log](refresh-check.txt) records aggregate counts only. It is optional and does not contribute to the charts.
