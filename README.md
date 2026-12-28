<p align="center"><img src="assets/unlatch.svg" width="84" alt=""></p>

# Unlatch

**An open-source Windows uninstaller with encrypted registry backups and reversible folder cleanup.** Unlatch runs the vendor’s uninstaller, checks for leftover settings and lets you decide what to keep. Built with Rust and egui.

[**Download for Windows x64**](https://github.com/MoncefAfif/Unlatch/releases/latest/download/Unlatch.exe) · [Release notes and checksum](https://github.com/MoncefAfif/Unlatch/releases/latest) · [Benchmarks](benchmarks/README.md) · [MIT license](LICENSE)

<!-- unlatch:release-scan -->
[![VirusTotal for v0.4.2 (1/69 flagged)](https://img.shields.io/badge/VirusTotal-v0.4.2%201%2F69%20flagged-B45309?logo=virustotal&logoColor=white)](https://www.virustotal.com/gui/file/263d5baaf8801e614dff643f77462cb207960e5debb7302e686f4f4e04bb8208/detection)

> [!WARNING]
> On 2026-12-28 UTC, **1 of 69 reporting engines** flagged this file (1 malicious, 0 suspicious).
>
> Engines reporting a finding include `SecureAge`. Keep any antivirus block in place and review the linked report.

<details>
<summary>Verify the v0.4.2 download in PowerShell</summary>

Compare the SHA-256 below with `Get-FileHash .\Unlatch.exe -Algorithm SHA256` in the download folder. A match confirms file identity only.

```text
263d5baaf8801e614dff643f77462cb207960e5debb7302e686f4f4e04bb8208
```

</details>

<!-- unlatch:scan-history -->
<details>
<summary>Other releases and prereleases</summary>

These are dated snapshots. Open a report for its current results.

| Release | Scan date (UTC) | VirusTotal |
| --- | --- | --- |
| [v0.4.1](https://github.com/MoncefAfif/Unlatch/releases/tag/v0.4.1) | 2026-12-28 | [3/70 flagged](https://www.virustotal.com/gui/file/75b75c828154f2168fc346591377cfb128f679adbbc5e2274899a469127bc001/detection) |

</details>
<!-- /unlatch:release-scan -->

[![Join the Unlatch Discord](https://img.shields.io/badge/Discord-Join_the_community-5865F2?logo=discord&logoColor=white)](https://discord.gg/nwGXqeJ3NJ) [![Support on Ko-fi](https://img.shields.io/badge/Support_on_Ko--fi-FF5E5B?logo=kofi&logoColor=white)](https://ko-fi.com/unlatch/) [![Tip via PayPal.Me](https://img.shields.io/badge/PayPal.Me-003087?logo=paypal&logoColor=white)](https://paypal.me/moncefafif)

![Unlatch's installed apps list with icons, search, per-user and system-wide filters, and uninstall actions](assets/preview.png)

*Screenshots use fictional apps and sample paths.*

## What's new in 0.4.2

- **Clearer recovery after a failed move.** Unlatch checks the destination drive first. If a move fails, it removes its own temporary records only when it can verify the folder stayed in place. Recovery labels interrupted moves separately.
- **High-DPI display support.** The window fits the available desktop when opened or moved between monitors. Long paths scroll inside confirmation dialogs so the buttons stay reachable.
- **Partial app lists are labeled.** If Windows cannot read some registrations, choose **Show details** to see what failed or **Retry** to refresh. Cleanup still requires a complete verification.
- **Readable history stays visible.** If Windows refuses to clear the log, you keep your current entries and search filter.
- **Specific registry backup errors.** Recovery shows the affected filename and reason. Select **Open registry backups** to inspect the folder.
- **Accurate install dates.** Impossible dates, including February 29 in a non-leap year, appear as unknown.

## Cleanup and recovery

- **Keep reviewing after a change.** Move a folder or remove a key and the original scan refreshes. Remaining items stay available, with fresh confirmations and details of any failures.
- **See what Unlatch skipped.** The scan explains why it skipped a folder or key. If Unlatch cannot verify installed programs, you can review results while cleanup stays disabled. Hidden registrations also protect files in use.
- **Stop waiting safely.** Leave a vendor wizard running and come back to the scan later. After two minutes, Unlatch offers to keep waiting or stop tracking the process. It never kills the uninstaller.
- **Find a backup.** Search Recovery by app or path and sort folders by date or size. Unverified backups are flagged and excluded from the verified total. Inspect the quarantine directory with **Open storage**.
- **Review local history.** Search the last 200 cleanup and recovery actions, including failures. Clearing the log leaves backups intact.

![Searchable cleanup history with completed actions and a failed restore](assets/history.png)

## Why choose Unlatch over Revo Uninstaller Free?

If you want a small portable app for Windows desktop programs, Unlatch gives you **one executable, the full Rust source and per-key registry recovery** in the same free release.

- **A 67.1% smaller download in the 0.3.1 comparison.** Unlatch 0.3.1 was a 4.12 MiB EXE. [Revo Uninstaller Free Portable 2.7.5](https://www.revouninstaller.com/start-freeware-download-portable/) was a 12.51 MiB ZIP that included both x86 and x64 builds. The main x64 executables measured 4.12 MiB and 21.09 MiB respectively.
- **Recover individual keys or folders.** Unlatch checks an encrypted backup before removing each selected key. You can restore a single tree from Recovery. Revo describes its [Backup Manager and automatic registry backups](https://www.revouninstaller.com/products/revo-uninstaller-free/) as features of its Pro product.
- **Inspect and change the cleanup rules.** The [registry safeguards](src/registry.rs), [folder checks](src/cleanup.rs) and [uninstaller launcher](src/inventory.rs) are available under the MIT license. You can audit the code, build your own copy and contribute fixes.

![Portable downloads are 4.12 versus 12.51 MiB, unpacked files 4.12 versus 46.39 MiB, and main x64 executables 4.12 versus 21.09 MiB](assets/sizes.svg)

**When Revo is a better fit.** [Revo Free](https://www.revouninstaller.com/products/revo-uninstaller-free/) includes Windows Apps removal, Hunter Mode and extra cleaning utilities. Unlatch focuses on registered desktop programs and exact-name matches. It can miss leftovers stored under unrelated names.

[Package measurements, SHA-256 digests and reproduction steps](benchmarks/README.md#portable-package-sizes) · [Revo version history](https://www.revouninstaller.com/version-history/)

## Unlatch 0.3.1 vs Revo Free Portable benchmarks

These measurements and the component timings below predate the 0.4.0 release. They describe the tested builds only.

**Unlatch used 20.7% less private committed memory** at five seconds on this Windows 11 PC. It also had a smaller working set and reached a responsive window sooner in all six pairs. Each x64 app had one warm-up before measurement.

![Median startup, CPU, working-set RAM, private committed memory and registry access timings](assets/desktop.svg)

| Median of six runs | Unlatch 0.3.1 | Revo Free Portable 2.7.5 |
| --- | ---: | ---: |
| Startup to a responsive window | 268 ms | 2,902 ms |
| RAM at 5 seconds (working set) | 23.3 MiB | 37.2 MiB |
| Private committed memory at 5 seconds | 7.3 MiB | 9.2 MiB |
| CPU over the first 5 seconds | 0.16% | 2.71% |
| Launch to opening all 296 uninstall entries | 334 ms | 18,038 ms |
| First to last distinct entry opened | 42.2 ms | 16,111.2 ms |

**What changed in 0.3.1.** Unlatch draws the window 64 rows at a time, shares the font files across text styles and rasterizes glyphs on demand. Its median private commit fell from 14.49 MiB in the [previous session](https://github.com/MoncefAfif/Unlatch/tree/d1ddd4fa2a17e8a0d71520f6b68e478a3742f2ad/benchmarks/desktop) to 7.31 MiB here. Both apps started more slowly in this session. Results vary with hardware and background activity.

**How to read the memory figures.** Private commit measures memory Windows has committed to the process for its own use. The working set measures pages currently in RAM, including shared pages. The two overlap.

**Scan scope.** The last two rows measure registry access during a separate series of launches. Both apps opened the same 296 uninstall entries in every run and passed the final quiet checks. The timing cannot establish when the app list finished displaying or how quickly either product finds leftovers after uninstalling.

<details>
<summary>See every paired result and the scan timeline</summary>

![Six trials per metric including private memory and working set for both releases](assets/trials.svg)

![Time from the first registry entry to the last distinct entry for all six pairs](assets/inventory.svg)

</details>

[Method and raw logs](benchmarks/desktop/README.md) · [Launch and memory samples](benchmarks/desktop/desktop.csv) · [Scan samples](benchmarks/desktop/scan.csv)

## Unlatch component timings

On one Windows 11 PC, Unlatch listed 135 registered apps in **12.23 ms** and backed up and removed a small test registry tree in **17.31 ms** at the median. The chart shows 31 measurements per operation after five warmups.

![Unlatch median and 95th percentile operation times in milliseconds, including registry backup and restore and folder quarantine and deletion](assets/timings.svg)

These timings cover individual Unlatch operations without the user interface or third-party uninstallers. The inventory test filters registrations and skips icon extraction. [See workloads, results and raw samples](benchmarks/README.md#unlatch-timings).

## Uninstall and review leftovers

1. Run `Unlatch.exe` as your regular Windows user. The portable build is unsigned, so Windows may show a publisher warning.
2. Press **Ctrl+F** to search by name, publisher or version. Click an app to see its details or choose **Uninstall** to review the command. Only run a command you trust.
3. Choose **Run uninstaller** and finish the vendor’s wizard. It can request administrator permission and remove files independently. Unlatch cannot undo changes made by that wizard.
4. After a successful exit, Unlatch refreshes the inventory and scans for leftovers. If you use **Stop waiting**, finish the wizard before choosing **Scan again**. If the wizard requests a restart, restart Windows first, then enter the exact app name in **Leftover scan**. **F5** repeats the scan or refreshes a list.

![Leftover scan showing a matching AppData folder, its size and a registry key ready for review](assets/leftovers.png)

**A matching name does not prove ownership.** Check for profiles, saves and shared settings. Folder moves and key removals are independent. Each action requires confirmation.

| Action | What happens |
| --- | --- |
| **Move to recovery** | Moves selected folders on the same volume. You can restore them while their original paths are free. This keeps the data on disk. |
| **Review key** → **Back up and remove** | Saves an encrypted copy of the selected tree, reads it back and checks that the key still matches the scan. If verification fails, the key stays in place. |
| **Restore key** | Recreates the saved subkeys and typed values in the original registry view. It keeps the backup and refuses to overwrite an existing key. |
| **Delete permanently** | After a separate confirmation, removes one quarantined folder and its contents to free disk space. This skips the Recycle Bin and cannot be undone. It leaves registry backups and any files recreated at the original path alone. |

![Recovery showing a quarantined folder with Restore folder and Delete permanently actions, plus a separate encrypted registry backup](assets/recovery.png)

## Scope and recovery details

- **Inventory** includes per-user and machine desktop registrations, including the 32-bit registry view. Hidden system components, updates and non-removable entries are filtered out. Unlatch supports local Windows executables and common MSI product codes. Unsupported commands can be handled through Windows Settings.
- **Folder matching** checks Local and Roaming AppData for an app name or publisher and app name. It skips many shared names, links and paths in use. Scans stop at 64 levels or 100,000 entries per folder. Unlatch rechecks each quarantine slot before deletion and rejects changed folders, links and locked files. If Windows interrupts a deletion, some files may already be gone. Inspect the reported path.
- **Registry matching** is limited to a direct child of `HKCU\Software` or `HKLM\Software`, including both machine views. It excludes protected names and detected shared publishers. Cleanup requires Windows permissions and transaction support. No automatic elevation is requested. Tree limits are 24 levels, 1,024 keys, 4,096 values and 4 MiB of combined names and value data.
- **Backup scope** covers subkeys and raw typed values. Restored keys inherit permissions from their parent. Original custom access controls and timestamps are outside the snapshot. Registry backups are protected with Windows DPAPI for the current user. Keep the original Windows profile available for recovery.

Quarantined files live under `%LOCALAPPDATA%\Unlatch\Quarantine`. Encrypted registry snapshots use `%LOCALAPPDATA%\Unlatch\RegistryBackups`. Neither expires automatically. Unlatch has no telemetry, resident service or online account.

**History and privacy.** Windows DPAPI encrypts `%LOCALAPPDATA%\Unlatch\history.dat` for the current user. Entries include the app, action, time, path, outcome and any error summary. The log excludes registry value contents and uninstall commands. Use **History → Clear history** to erase the log. If history cannot be saved, check the current scan or Recovery before retrying an action.

## Build from source

Use a Windows x64 machine with a current stable Rust MSVC toolchain, Visual Studio C++ Build Tools and the Windows SDK. The desktop UI uses egui, winit and a software renderer that presents frames through Windows GDI.

```powershell
git clone https://github.com/MoncefAfif/Unlatch.git
cd Unlatch
cargo build --release --locked
.\target\release\unlatch.exe
```

### Development checks

```powershell
cargo fmt --all -- --check
cargo clippy --locked --all-targets --all-features -- -D warnings
cargo test --locked
# Include live read-only inventory checks, disposable workflow tests and timings
cargo test --release --locked -- --include-ignored --test-threads=1
```

Tests exercise command parsing, a harmless launch of the test executable, read-only Windows inventory, native icon handling, simulated UI clicks, disposable registry keys and isolated recovery folders. They never invoke a registered uninstaller.

`cargo run --release --features preview` writes the four sample screenshots to `assets/` and exits. This feature disables live jobs. Rebuild without it for everyday use.

## Community and support

[Join the Unlatch Discord](https://discord.gg/nwGXqeJ3NJ) to follow releases, ask for help with a leftover or suggest an improvement. Keep registry exports, recovery files and personal paths out of public chat.

Help fund Windows testing and development through [Ko-fi](https://ko-fi.com/unlatch/) or [PayPal.Me](https://paypal.me/moncefafif). Unlatch stays free and open source for everyone. Testing a release, writing a guide or reporting a bug helps too.

## Share Unlatch

[Download the share card](assets/share.png) or link to the [latest Windows release](https://github.com/MoncefAfif/Unlatch/releases/latest). The screenshots show fictional entries so you can share them without exposing your installed apps.

## Contributing

Bug reports and pull requests are welcome. Include your Windows version and steps to reproduce. Redact names, paths, tokens and other personal data from screenshots and uninstall commands. Please add tests for changes to command handling or file moves and use disposable test folders.

Unlatch is an independent project released under the [MIT license](LICENSE).
