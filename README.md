<p align="center"><img src="assets/unlatch.svg" width="84" alt=""></p>

# Unlatch

**An open-source Windows uninstaller with encrypted registry backups and reversible folder cleanup.** Unlatch runs the vendor’s uninstaller, checks for leftover settings and lets you decide what to keep. Built with Rust and egui.

[**Download for Windows x64**](https://github.com/MoncefAfif/Unlatch/releases/latest/download/Unlatch.exe) · [Release notes and checksum](https://github.com/MoncefAfif/Unlatch/releases/latest) · [Benchmarks](benchmarks/README.md) · [MIT license](LICENSE)

<!-- unlatch:release-scan -->
[![VirusTotal for v0.13.0 (1/70 flagged)](https://img.shields.io/badge/VirusTotal-v0.13.0%201%2F70%20flagged-B45309?logo=virustotal&logoColor=white)](https://www.virustotal.com/gui/file/b2ef3541ac272d59d726cd4911700afea9211c1ba56e3f52d09a8dbd46d6a8a6/detection)

> [!WARNING]
> On 2027-01-01 UTC, **1 of 70 reporting engines** flagged this file (1 malicious, 0 suspicious).
>
> Engines reporting a finding include `SecureAge`. Keep any antivirus block in place and review the linked report.

<details>
<summary>Verify the v0.13.0 download in PowerShell</summary>

Compare the SHA-256 below with `Get-FileHash .\Unlatch.exe -Algorithm SHA256` in the download folder. A match confirms file identity only.

```text
b2ef3541ac272d59d726cd4911700afea9211c1ba56e3f52d09a8dbd46d6a8a6
```

</details>

<!-- unlatch:scan-history -->
<details>
<summary>Other releases and prereleases</summary>

These are dated snapshots. Open a report for its current results.

| Release | Scan date (UTC) | VirusTotal |
| --- | --- | --- |
| [v0.12.3](https://github.com/MoncefAfif/Unlatch/releases/tag/v0.12.3) | 2027-01-01 | [0/70 flagged](https://www.virustotal.com/gui/file/c92652b5eff41bc042bd1b02e2b6b4e305b312486be508530d8c7330acf89138/detection) |
| [v0.12.2](https://github.com/MoncefAfif/Unlatch/releases/tag/v0.12.2) | 2027-01-01 | [1/70 flagged](https://www.virustotal.com/gui/file/db9f8f02b1e4608973e7e617feab51100212200ec6ee0d66552445c1bb9013ae/detection) |
| [v0.12.1](https://github.com/MoncefAfif/Unlatch/releases/tag/v0.12.1) | 2027-01-01 | [1/70 flagged](https://www.virustotal.com/gui/file/9aa937db93fbee4f630e5259f55eefe4d0d8049174ea7048a4f2abc281f95b20/detection) |
| [v0.12.0](https://github.com/MoncefAfif/Unlatch/releases/tag/v0.12.0) | 2027-01-01 | [1/68 flagged](https://www.virustotal.com/gui/file/b0b25b79add6c1685b9ccfc34bdc440fc7612fd955d8a30ca67bc0c5169f885f/detection) |
| [v0.11.2](https://github.com/MoncefAfif/Unlatch/releases/tag/v0.11.2) | 2026-12-31 | [0/67 flagged](https://www.virustotal.com/gui/file/08094b7e019f0cf702a4e8f6f7433265b07f7b2762ddb7c6b2462524d3fad014/detection) |
| [v0.11.1](https://github.com/MoncefAfif/Unlatch/releases/tag/v0.11.1) | 2026-12-30 | [0/70 flagged](https://www.virustotal.com/gui/file/0363ce508184f14ec1addd451716cb9e414fca3759770831e124ab3069d73b4f/detection) |
| [v0.11.0](https://github.com/MoncefAfif/Unlatch/releases/tag/v0.11.0) | 2026-12-30 | [0/66 flagged](https://www.virustotal.com/gui/file/888b13ddbe75d6624f7ff44ad4a207f9260373dc320538ac35dc72c98dfe47d6/detection) |
| [v0.10.0](https://github.com/MoncefAfif/Unlatch/releases/tag/v0.10.0) | 2026-12-30 | [1/70 flagged](https://www.virustotal.com/gui/file/3dca177e3db7289e8d446eceaea77c633dc66142e03954a74938c892cc20aeab/detection) |
| [v0.9.1](https://github.com/MoncefAfif/Unlatch/releases/tag/v0.9.1) | 2026-12-29 | [0/63 flagged](https://www.virustotal.com/gui/file/4e9f8753eb7c3e3166fac4dec32f3fd969bc6c0e3c77b7bbcca8a8244a05b348/detection) |
| [v0.9.0](https://github.com/MoncefAfif/Unlatch/releases/tag/v0.9.0) | 2026-12-29 | [0/69 flagged](https://www.virustotal.com/gui/file/dcbec88bf3fb9a91506c66c8314ea29303e97e4adbd55457a5b848be2cb44849/detection) |
| [v0.8.0](https://github.com/MoncefAfif/Unlatch/releases/tag/v0.8.0) | 2026-12-28 | [0/69 flagged](https://www.virustotal.com/gui/file/6909500c0c2f6f00b4a92c8c46b18f389258802314ab6bc1729048de4c141a45/detection) |
| [v0.5.0](https://github.com/MoncefAfif/Unlatch/releases/tag/v0.5.0) | 2026-12-28 | [2/70 flagged](https://www.virustotal.com/gui/file/d9667b6e063b7cf5f5e63eed68b2126b0cc361698610dc5633ff3c42af93a558/detection) |
| [v0.4.2](https://github.com/MoncefAfif/Unlatch/releases/tag/v0.4.2) | 2026-12-28 | [1/69 flagged](https://www.virustotal.com/gui/file/263d5baaf8801e614dff643f77462cb207960e5debb7302e686f4f4e04bb8208/detection) |
| [v0.4.1](https://github.com/MoncefAfif/Unlatch/releases/tag/v0.4.1) | 2026-12-28 | [3/70 flagged](https://www.virustotal.com/gui/file/75b75c828154f2168fc346591377cfb128f679adbbc5e2274899a469127bc001/detection) |

</details>
<!-- /unlatch:release-scan -->

[![Join the Unlatch Discord](https://img.shields.io/badge/Discord-Join_the_community-5865F2?logo=discord&logoColor=white)](https://discord.gg/nwGXqeJ3NJ) [![Support on Ko-fi](https://img.shields.io/badge/Support_on_Ko--fi-FF5E5B?logo=kofi&logoColor=white)](https://ko-fi.com/unlatch/) [![Tip via PayPal.Me](https://img.shields.io/badge/PayPal.Me-003087?logo=paypal&logoColor=white)](https://paypal.me/moncefafif)

![Unlatch's installed apps list with icons, search, per-user and system-wide filters, and uninstall actions](assets/preview.png)

*Screenshots use fictional apps and sample paths.*

## What's new in 0.13.0

**Use a recording to review what changed.** Stop an installation recording, link the app and save it locally. Open **Installation evidence** in a later leftover scan to compare the events with the files you found. Every move still needs your approval.

| Where | What you can do |
| --- | --- |
| App details | Favorite an app with **Ctrl+D**, organize it into groups and see uninstall launches and cleanup history in a sidebar. |
| Disk usage | Compare measured folders with the installer’s estimate. Select a category to see which paths contain caches, settings or possible personal data. |
| Cleanup | Review recommendations and evidence from 591 app rules. Shared locations and possible personal files have distinct warnings. |
| Recovery | Use **Undo last cleanup**, check all selected backups for conflicts and choose an alternate folder when the original is occupied. |
| Batch uninstall | Preview changes before merging a queue. Compare versions, estimate eligible caches and resume skipped apps for manual review after a restart. |
| Settings | Choose a scale from 85% to 150%. Unlatch adapts it to fit your window. |

**Upgrading from 0.12.3** · Existing backups remain readable. Restore new backups with 0.13.0 or later. Undo applies to available backups. It cannot reinstall an app or recover permanently deleted files.

[Walkthrough](docs/0.13.0.md) · [Accuracy tests](benchmarks/accuracy/v0.13.0/README.md) · [Release notes](https://github.com/MoncefAfif/Unlatch/releases/tag/v0.13.0)

<details>
<summary>Earlier releases from 0.9.0 to 0.12.3</summary>

## What's new in 0.12.3

**See what you’re about to move.** Select folders in a leftover scan to see their combined size and how many may contain personal files. **Keep my data** counts eligible caches once. Moving files into Recovery keeps them on disk.

| Where | What changed |
| --- | --- |
| Installed apps | Open **Filters** to find large apps or missing details. Combine `scope:user` with `missing:publisher` to narrow the list. |
| Leftover scan | Preview a cleanup report with names, paths and details hidden by default. Copy and save use the same preview. |
| Recovery | Search across backups, then switch between **Folders** and **Registry**. Hidden selections drop out of the restore list. |
| Install monitor | Press **Ctrl+F** to find a phrase or filter by event type. CSV and JSON exports follow the filter and retain coverage warnings. |
| Settings | Paste quoted Explorer paths and Registry Editor keys into permanent exclusions. Search the list and confirm each removal. |

[Walkthrough](docs/0.12.3.md) · [Release notes](https://github.com/MoncefAfif/Unlatch/releases/tag/v0.12.3)

## What's new in 0.12.2

**Find a failed cleanup and see exactly what happened.** Open **History**, choose **Failed** and paste an app name or path. **Cleanup report** previews just those matches. It hides app names, paths and details by default.

| Where | What changed |
| --- | --- |
| History | Search localized action names and pasted Windows paths. Clearing the log stops if another window added an entry after your review. |
| Leftover scan and Deep scan | Choose between registrations that share a name. A failed scan or move invalidates old cleanup choices. |
| Deep scan | Use **Ctrl+F** to filter possible orphan folders and system references. Matching counts show how much of the result you’re seeing. |
| Explore | Combine search words and quoted phrases. Filter startup entries by status. An old result can no longer open details for an app that reused the registration. |
| Windows tools | Copy and search Store family IDs, filter locked apps, and search broken registrations and their backups. Refresh keeps your place in restore point review. |

[Search and recovery walkthrough](docs/0.12.2.md) · [Release notes](https://github.com/MoncefAfif/Unlatch/releases/tag/v0.12.2)

## What's new in 0.12.1

**Find large apps in seconds.** Type `size:>=1GB` in Installed apps, **Ctrl+K** or the Installed apps chart in Disk usage. Add a publisher or version to narrow the results. Use `size:unknown` to find apps that left their size blank.

| Where | What changed |
| --- | --- |
| Installed apps | Combine words, quoted phrases and field filters. Sort the grid by name, install date or size. Ctrl+K ranks exact app names before showing its first 25 matches. |
| Batch uninstall | Filter saved results by issues, leftovers or skipped apps. Refresh removes stale selections, and a failed save pauses the queue. Retrying the save never runs an uninstaller. |
| Recovery | Search pasted paths, sort files by path or size and see how much space the matches occupy. Grouped restores block overlapping destinations before confirmation. |
| Disk usage | Each tab keeps its own search. Choose a recovery bar to open that exact app group, even when several apps have similar names. |
| Install monitor | Keep the selected snapshot pair when switching pages. Filter additions, removals or changes and export the same selection to CSV or JSON. |

[Search examples and walkthrough](docs/0.12.1.md) · [Release notes](https://github.com/MoncefAfif/Unlatch/releases/tag/v0.12.1)

## What's new in 0.12.0

**Recover a single file without replacing a folder.** Open **Recovery → Recover a file**, search the verified backup, and review the destination. Unlatch copies the file into a new folder, verifies its contents and keeps the original backup. Older backups without a saved checksum still support whole-folder recovery.

| Workflow | What changed |
| --- | --- |
| Deep scan | See exact app registry keys one level below a publisher’s product family. Shared publisher keys stay protected. Nested matches are read-only. |
| System references | Inspect stopped services, scheduled tasks and saved environment paths that point to missing app files or folders. This optional check makes no changes. |
| Batch uninstall | Reopen the latest results after restarting Unlatch. Stored results cannot launch a command. Choose **Forget batch results** to clear them. |
| Install monitor | Keep up to eight follow-up readings alongside the original baseline in each of 12 named sessions. Compare two readings to see what changed between updates. |
| Disk usage | Select an app to review its quarantined folders. In the latest leftover scan, green segments show the cache portion of each folder’s size. |
| Navigation | Search by publisher or version with **Ctrl+K**. Use arrow keys and Enter to open a result. Reset filters from the empty list or grid. New controls are translated into French, Arabic, Spanish and German. |

[Step-by-step guide and limits](docs/0.12.0.md) · [Release notes](https://github.com/MoncefAfif/Unlatch/releases/tag/v0.12.0)

## What's new in 0.11.2

Unlatch now reads Windows fonts through shared, read-only file mappings. When a font cannot be mapped, it falls back to reading the file. Link-time optimization also reduced the Windows executable from 6,232,064 to 5,662,720 bytes.

In a [six-pair comparison with v0.11.1](benchmarks/pro/README.md#memory-across-unlatch-versions), the median working set fell **1.6%** and private commit fell **26.6%**. Both versions returned identical lists for all 127 visible apps on the test PC.

## What's new in 0.11.1

Two readers now collect names across the four Windows uninstall locations. Each opens up to 256 registrations at a time, then reads app details through those same handles. Both readers prepare their first group together so opening keys can proceed without waiting for another worker to start.

Refresh still reads live data. Cleanup still checks each registration separately, including hidden entries, and stops if it cannot verify the inventory.

## What's new in 0.11.0

**Review a whole batch in one place.** When a queue finishes or stops, see which uninstallers completed, which need attention and which were skipped. Expand an app to review its folders, registry matches and warnings. **Scan and review** checks the app again before you choose what to move.

| Where | What changed |
| --- | --- |
| **Recovery** | Preview the files and destination before restoring a folder. If a reinstall has recreated the original folder, choose **Restore to new folder** to keep both copies separate. |
| **Install monitor** | Keep up to 12 named sessions. Reopen a before-and-after comparison or export a stopped live recording as CSV or JSON. The timeline reports gaps and dropped events. |
| **History** | Search the log and preview just the matching rows. Use **Include all history** for the full retained log. Names, paths and details are hidden by default in History exports. |
| **Cleanup report** | See individual caches and their eligible size when **Keep my data** is on. Quarantine keeps those files on disk. |

Unlatch now retains the last successful monitor reading across interruptions. It rejects stale snapshot changes from another window, clears old signature and Deep scan results, and keeps the guided estimate when you visit Restore point. Failed launches and Windows tool errors identify the operation that failed.

Large registry views share metadata reads across workers. The final inventory check before cleanup remains sequential. Folder discovery collects cache and parent totals in one walk and checks the files again before moving them. [Full inventory results and method](benchmarks/pro/inventory.md)

[Changes in 0.10.0](https://github.com/MoncefAfif/Unlatch/releases/tag/v0.10.0) · [All releases](https://github.com/MoncefAfif/Unlatch/releases)

## Features introduced in 0.9.0

**Preview an uninstall before running it.** Open an app's details and choose **Guided uninstall**. Unlatch estimates the locations and size it can see. Use **Review uninstaller** to inspect the command. Only **Run uninstaller** launches the vendor wizard. When the wizard finishes, review the remaining matches and open **Cleanup report** to see what changed.

![Leftover scan keeps the app folder in place and offers a separate cache for review](assets/leftovers.png)

| I want to… | In Unlatch |
| --- | --- |
| Keep a folder or key | Pick **Always protect folder** or **Protect key** beside a scan result. Manage local paths and HKCU or HKLM keys in **Settings → Permanent exclusions**. Protecting a child also blocks cleanup of its parent. Registry exclusions cover both views. |
| Check a backup | **Recovery → Verify backups** reads saved folder contents and checks registry snapshots. Ordinary listing checks folder metadata. Older backups may lack a saved checksum. |
| Understand disk usage | **Cleanup report** lists the latest scan, warnings, protected matches and retained history for the app name. **History → Cleanup report** previews the filtered log or all retained actions. Copy or save a new text file. Quarantine keeps files on disk. New permanent deletion entries record the observed change in free space when available. |
| Report an issue | Choose **Report a bug** after a scan, or **Settings → Preview bug report**. Fill in the steps and expected and actual results. **Copy and open GitHub** opens the [bug form](https://github.com/MoncefAfif/Unlatch/issues/new?template=bug_report.yml). Review and paste the report yourself. You can also share it on [Discord](https://discord.gg/nwGXqeJ3NJ). |

Exclusions apply to Unlatch cleanup. Use full paths without wildcards. Other tools and vendor uninstallers have their own behavior. Reports may include private paths and earlier actions under the same app name. Review them before sharing. The pre-uninstall estimate covers a wider scan area, so subtracting the final scan size does not measure freed space.

**Seven fixes** address stale Deep scan results after removal, inconsistent save-file hints, quiet mode carrying into a new queue, missing monitor warnings, completed checkpoints staying pending, hidden Recovery selections and misleading job names after a failed restore.

**121 app rules** now cover 33 alternative display names and 128 folder names. See [references and test coverage](rules/evidence.md). The tests use disposable directories and name variants. A rule alone cannot authorize removal.

</details>

## Scanning and app management

**Want to keep your settings and saves?** Right-click an installed app and choose **Simulate cleanup** to review likely matches before running the uninstaller. After removal, leave **Keep my data** on in **Leftover scan** or **Deep scan**. In the regular scan, only direct `Cache`, `Code Cache`, `GPUCache` or `cache2` folders without signs of personal files can be selected. Review each path before confirming. Turn the option off only to consider moving whole app folders. Switching modes clears your selections. Registry keys have a separate review.

![Unlatch grid with application sizes, versions and publishers](assets/grid.png)

| Task | How to do it |
| --- | --- |
| Understand a match | In **Deep scan**, look for the reason, confidence and estimated bytes. **Privacy** groups likely personal data, caches and logs. **Dependencies** shows overlapping registrations. |
| Find old leftovers | **Orphan scan** finds candidates for manual inspection. Review possible shared data before choosing a folder. |
| Recover a broken install | If reinstalling is impractical, select the registered app in **Deep scan**. Forced removal can quarantine an eligible dedicated per-user install folder when its uninstaller is missing. Review stale entries separately in **Windows tools**. |
| Trace an installation | In **Install monitor**, choose a local folder and registry branch, start recording, then run the installer yourself. Stop recording and filter the timeline. |
| Manage startup and extensions | **Explore** lists startup entries and Chrome, Edge, Brave and Firefox extensions. Unknown means Unlatch could not establish the Windows startup status. Use Windows Settings or the browser's manager to change entries. |
| Find a program | Use **Explore → Hunter** and point at a window during the countdown. Browse a local directory for portable executable candidates, or check local WinGet, Chocolatey and Scoop records. |
| Return to a queue | In **Batch uninstall**, save the ordered selection. Use **Load saved queue** after reopening Unlatch. Review the current commands. Optional quiet mode applies only to matching MSI product codes. |
| Navigate faster | **Ctrl+K** searches pages, apps, publishers and versions. **Ctrl+1**, **Ctrl+2** and **Ctrl+3** switch between list, compact and grid views. Select a bar in **Disk usage** for app details. |

<details>
<summary>See Deep scan, Explore and the live installation timeline</summary>

![Deep scan preview and review-only locations](assets/deep.png)

![Explore shows enabled and disabled startup entries and a shortcut to Windows Startup settings](assets/explore.png)

![Install monitor comparison with CSV and JSON export controls](assets/monitor.png)

</details>

### What the new tools can verify

- Deep scan checks exact names and [591 bundled detection rules](rules/README.md). It checks AppData, trusted installation roots, ProgramData, temporary folders, shortcuts and direct or publisher-nested Software keys. Machine-wide matches, aliases, registry entries and shortcuts in this view are read-only. The dependency map uses registered paths and names. It cannot see every runtime dependency or unregistered application.
- **Keep my data** reduces the risk of moving personal files. A cache can still contain important data. Previews estimate current contents and cannot predict a vendor wizard's actions. Moving a folder to Recovery does not free space.
- The live timeline records Windows file notifications under the selected directory, registry activity in available branches, and roughly once-per-second comparisons of immediate subkeys and installed versions. It retains up to 2,048 events in memory. Fast changes may be missed or combined. Events can come from unrelated programs. No background service runs after exit.
- New folder backups include a SHA-256 content check for regular files' default data streams. Older copies can only be compared around restoration. Registry restores check the backed-up key tree and typed values. **Recovery** flags interrupted operations for review. Keep independent backups. Partial permanent deletions cannot be undone.
- Saved queues include names, publishers, registration IDs and the last known version when available. Loading skips missing, renamed or protected registrations. Unlatch reads current commands from Windows and asks you to review the queue.

### Everyday workflows

**Removing several apps?** Choose **Batch uninstall**, select apps in the order you want, then **Review queue**. Unlatch shows each vendor command before you start. It checks each registration again before opening its wizard and pauses if an app remains installed, a wizard fails or Windows needs to restart. **Cancel remaining** leaves the current wizard alone. After a restart, reopen Unlatch and choose **Pending scans → Resume scan**. Saved checkpoints can start a new scan only. Cleanup always requires your review. **View batch results** reopens the most recent queue from Installed apps or Leftovers even after restarting. Starting a new queue replaces these results. Choose **Forget batch results** to erase them.

| If you want to… | Start here |
| --- | --- |
| Identify an unfamiliar app | Drop a local EXE or shortcut onto Unlatch. Right-click a desktop app for its properties, installation folder, path or uninstaller signature. |
| Keep an app off the uninstall queue | Right-click it and select **Protect app**. Find saved locks in **Settings**. Locks apply inside Unlatch. |
| Inspect an install | Open **Install monitor**, name the session, take the first snapshot and run the installer yourself. **Compare now** saves another reading. Select **Before** and **After** to compare two retained readings. Changes from other programs can appear too. |
| Repair a stale listing | Under **Windows tools → Broken entries**, scan for eligible per-user entries with a missing uninstaller. Review and back up an entry before removing its listing. Restore it from the same screen. |
| Review personal data | Expand **File preview** in a scan to check a sample of filenames, sizes and potential saves before quarantining a folder. |
| Recover several items | Expand **Recovery → Restore by app** to review and restore selected folders and registry trees together. Each item can succeed or fail independently. |
| See where space went | Open **Disk usage** to compare reported installation sizes, listed recovery storage and measured free-space changes after permanent deletion. Other disk activity can affect that measurement. |

![Disk usage showing installed size estimates, recovery storage, measured gains and the largest apps](assets/dashboard.png)

### Windows tools

**Store apps** lists eligible packages for the current user. Review the package identity before removing it. Windows handles removal, which can delete local app data. System components, frameworks and protected packages are excluded. **Inspection** checks the registered uninstaller’s Authenticode signature, or the Windows Installer engine for MSI commands. A signature on the engine does not identify the package publisher.

**Restore point** asks Windows to create a system restore point and verifies that it exists. This is optional and depends on System Protection, permissions and Windows creation limits. The Store, signature and restore-point tools use Windows PowerShell on demand. Unlatch does not elevate itself.

![Windows tools showing a sample of removable Store apps](assets/windows-tools.png)

### Appearance and privacy

Use **Settings** to choose a light, dark or Windows theme and English, French, Arabic, German or Spanish labels. Some diagnostics, generated messages and command-line text remain in English. **Save portable settings** writes the theme and language to `Unlatch.settings.json` beside the executable. App protection, scan checkpoints, backup reminders and update preferences stay with your Windows account. Reminders never delete a backup.

Update checks are off by default. **Check now** or an optional check on startup requests public release metadata from GitHub. This unsigned build requires a manual download and installation. Automatic installation is reserved for future builds with a pinned, trusted Authenticode signer. See [update verification](docs/signing.md#automatic-updates). **Preview bug report** shows the version, Windows build, screen, last job and any available numeric Windows error code. Review the text and copy it yourself. Nothing is submitted automatically.

<details>
<summary>See the settings and install monitor screens</summary>

![Dark appearance, language options, backup reminders, update checks and exports](assets/settings.png)
![Install monitor before the baseline snapshot](assets/monitor.png)

</details>

### Inventory exports and command line

**Install monitor** stores up to 12 named sessions locally, encrypted for your Windows account, with a combined 32 MiB limit. **Compare now** keeps the baseline and up to eight subsequent readings per session. Export older comparisons before they roll off. A snapshot from an older version remains available separately. Reload if another window changes a session.

Choose **Export CSV** or **Export JSON** to preview a comparison. Stop a live recording to export the retained timeline separately. A persistent change observed after a gap can be reported, but the exact time and any temporary changes may be unknown. Names and event details are hidden by default. Review the preview before saving a new local file.

Export desktop registrations from **Settings** to a new CSV or JSON file. Exports include the app name, publisher, version, installation date, reported size, scope and registry view. Review the app names before sharing. The command line also supports read-only leftover scans, whose output can contain personal paths.

```powershell
.\Unlatch.exe --version | Out-Host
.\Unlatch.exe --list | ConvertFrom-Json
.\Unlatch.exe --export .\apps.csv | Out-Host
.\Unlatch.exe --export .\apps.json | Out-Host
.\Unlatch.exe --scan "Alpine Studio" | ConvertFrom-Json
.\Unlatch.exe --deep-scan "Alpine Studio" | ConvertFrom-Json
```

The read-only Deep scan command includes match reasons, byte estimates, incomplete locations, possible personal data and cache review eligibility. PowerShell waits for the portable GUI executable when you pipe its output. Choose a new filename for each export. The CLI has no uninstall, restore or cleanup command.

## Cleanup and recovery

- **Keep reviewing after a change.** Move a folder or remove a key and the original scan refreshes. Remaining items stay available, with fresh confirmations and details of any failures.
- **See what Unlatch skipped.** The scan explains why it skipped a folder or key. If Unlatch cannot verify installed programs, you can review results while cleanup stays disabled. Hidden registrations also protect files in use.
- **Stop waiting safely.** Leave a vendor wizard running and come back to the scan later. After two minutes, Unlatch offers to keep waiting or stop tracking the process. It never kills the uninstaller.
- **Find a backup.** Search Recovery by app or path and sort folders by date or size. A full check flags unreadable or changed backups. Read the status on each folder before restoring. Inspect the quarantine directory with **Open storage**. **Restore folder** previews an individual backup. If the original destination is occupied or unavailable, **Restore to new folder** moves the backup to a new directory under `%LOCALAPPDATA%\Unlatch\Restored`. Existing files stay in place. Group restores and registry restores still require the original destination.
- **Review local history.** Search the last 200 cleanup and recovery actions, including failures. Clearing the log leaves backups intact.

![Searchable cleanup history with completed actions and a failed restore](assets/history.png)

## Cleanup accuracy

In the [v0.13.0 isolated tests](benchmarks/accuracy/v0.13.0/README.md), Unlatch restored **200 of 200** target folders across 100 synthetic apps and left 400 decoy folders untouched. A separate run recreated **74 documented app layouts** with synthetic contents. All 74 selected caches were restored and all test saves, settings and neighboring folders were preserved. These tests did not run third-party uninstallers.

### Earlier test results

![Unlatch 0.12.0 synthetic tests. Each mode found 90 of 90 targets and left 90 decoys unreported. Recovery restored 120 files.](assets/cleanup-0120.svg)

In the **v0.12.0** test, each scan mode found all 90 expected locations across 30 synthetic app names. Neither reported a similarly named decoy. The folders and keys were created for this test. Real software can use less predictable layouts.

| Unlatch 0.12.0 | Target folders | Target keys | Unrelated folders reported | Unrelated keys reported |
| --- | ---: | ---: | ---: | ---: |
| Leftover scan | 60/60 | 30/30 | 0/60 | 0/30 |
| Deep scan | 60/60 | 30/30 | 0/60 | 0/30 |

A separate recovery test restored **60 of 60 folders** and verified all 120 files byte-for-byte. It left 120 decoy folders untouched. Permanent deletion of a different 60 MiB test payload produced a **60.02 MiB increase** in available space. This volume-wide reading includes filesystem overhead and other disk activity. [See the fixtures and raw results](benchmarks/accuracy/v0.12.0/README.md).

In a separate inventory check, all 500 temporary registrations appeared alongside the 129 existing apps. After removal, the count returned to 129. [Inventory check](benchmarks/accuracy/v0.12.0/README.md#expanded-inventory)

### Earlier comparison with Revo Pro · Unlatch 0.9.0

In one name-only test, **both products found the two target AppData folders and the registry key**. Neither listed a similarly named decoy. No removal was performed in this comparison. Revo's scan mode could not be confirmed.

| Same synthetic app | Targets found | Decoys reported |
| --- | ---: | ---: |
| Unlatch 0.9.0 · Leftover scan | 3 / 3 | 0 / 3 |
| Unlatch 0.9.0 · Deep scan | 3 / 3 | 0 / 3 |
| Revo Uninstaller Pro 5.5.6 · Forced Uninstall | 3 / 3 | 0 / 3 |

[See the original fixture, results and instructions](benchmarks/accuracy/README.md).

## Unlatch 0.11.2 vs Revo Uninstaller Pro 5.5.6

**Earlier performance comparison.** These measurements are from v0.11.2. The v0.12.x releases retain that comparison.

At five seconds, Unlatch used less RAM in all six pairs. Its median working set was **41.52 MiB**, compared with **42.09 MiB** for Revo Pro. That’s a small difference of **0.57 MiB (1.4%)**. Median private commit was **6.58 MiB** for Unlatch and **11.64 MiB** for Revo Pro.

On 30 December 2026 we timed six paired launches on one Windows 11 PC, alternating which app ran first. The test began after a minute of low CPU and disk activity. No build processes appeared in the [64 checks during the comparison](benchmarks/pro/system-load.csv). Results can vary with installed apps and background activity.

![Six paired launches on one Windows 11 PC, Unlatch in green and Revo Pro in red](assets/pro.svg)

| Median | Unlatch 0.11.2 | Revo Pro 5.5.6 trial | Pairs |
| --- | ---: | ---: | ---: |
| Startup to a responsive window | **87.52 ms** | 1,241.04 ms | 6 |
| Working set at five seconds | **41.52 MiB** | 42.09 MiB | 6 |
| Private commit at five seconds | **6.58 MiB** | 11.64 MiB | 6 |
| Share of system CPU over the first five seconds | **0.186%** | 1.084% | 6 |
| Launch to last common registry entry | **25.13 ms** | 938.66 ms | 6 |
| First to last common entry | **1.67 ms** | 6.08 ms | 6 |

All six pairs met the 4.9–5.3 second window for CPU and memory measurements. Working set counts resident memory. Private commit counts private allocations backed by Windows. The two measures overlap.

The median interval between the first and last common registry key opens was **1.67 ms for Unlatch** and **6.08 ms for Revo Pro**. Unlatch had a **72.5% shorter** median interval. Unlatch had the shorter interval in all six pairs. Both apps opened all 288 indexed uninstall entries in every measured run.

The registry interval ends when the last common key first opens. Reading app details and sorting the list can take longer. In a [separate full inventory test](benchmarks/pro/inventory.md), Unlatch 0.11.1 and 0.11.2 both took a median of **4.281 ms** to read and sort 127 visible apps. Neither test measures leftover detection.

[Method, collector and raw results](benchmarks/pro/README.md) · [Low-activity v0.11.1 run](https://github.com/MoncefAfif/Unlatch/tree/8913a50eb032b7b8097aae4d751f61204f17b26b/benchmarks/pro) · [First v0.11.1 run](https://github.com/MoncefAfif/Unlatch/tree/v0.11.1/benchmarks/pro) · [Second v0.11.1 run](https://github.com/MoncefAfif/Unlatch/tree/3a2a54bda5d8bd709601c7996541287346c26359/benchmarks/pro) · [Archived v0.11.0 run](https://github.com/MoncefAfif/Unlatch/tree/v0.11.0/benchmarks/pro)

## Previous comparison with Revo Free

The following measurements use **Unlatch 0.5.0**. The current release adds folder content verification and other features that can change timing and download size.

<details>
<summary>Unlatch 0.5.0 and Revo Uninstaller Free Portable 2.7.5</summary>

### Why choose Unlatch over Revo Uninstaller Free?

If you want a small portable app for Windows desktop programs, Unlatch gives you **one executable, the full Rust source and per-key registry recovery** in the same free release.

- **A 59.8% smaller portable download.** Unlatch 0.5.0 is a 5.03 MiB EXE. [Revo Uninstaller Free Portable 2.7.5](https://www.revouninstaller.com/start-freeware-download-portable/) was a 12.51 MiB ZIP containing x86 and x64 builds. Comparing only the main x64 executables, Unlatch measured 5.03 MiB and Revo measured 21.09 MiB.
- **Recover individual keys or folders.** Unlatch checks an encrypted backup before removing each selected key. You can restore a single tree from Recovery. Revo describes its [Backup Manager and automatic registry backups](https://www.revouninstaller.com/products/revo-uninstaller-free/) as features of its Pro product.
- **Inspect and change the cleanup rules.** The [registry safeguards](src/registry.rs), [folder checks](src/cleanup.rs) and [uninstaller launcher](src/inventory.rs) are available under the MIT license. You can audit the code, build your own copy and contribute fixes.

![Portable downloads of 5.03 and 12.51 MiB, extracted files of 5.03 and 46.39 MiB, and main x64 executables of 5.03 and 21.09 MiB for Unlatch and Revo respectively](assets/sizes.svg)

**Which tool fits your workflow?** [Revo Free](https://www.revouninstaller.com/products/revo-uninstaller-free/) includes Hunter Mode and additional cleaning utilities. Unlatch can identify an app from a dropped executable or shortcut, compare installation snapshots and review eligible Store apps. Exact-name scans can miss leftovers under unrelated names.

[Package measurements, SHA-256 digests and reproduction steps](benchmarks/README.md#portable-package-sizes) · [Revo version history](https://www.revouninstaller.com/version-history/)

### Unlatch 0.5.0 vs Revo Free Portable benchmarks

On this Windows 11 PC, Unlatch opened a responsive window sooner in all six pairs. At five seconds its median working set was **33.8% smaller**, and it used **17.7% less private committed memory**. We alternated which app started first after a warm-up for each. The [raw results](benchmarks/desktop/README.md) include every measured run.

![Median startup, CPU, working-set RAM, private committed memory and registry access timings](assets/desktop.svg)

| Median of six runs | Unlatch 0.5.0 | Revo Free Portable 2.7.5 |
| --- | ---: | ---: |
| Startup to a responsive window | 94 ms | 540 ms |
| RAM at 5 seconds (working set) | 25.5 MiB | 38.5 MiB |
| Private committed memory at 5 seconds | 8.0 MiB | 9.7 MiB |
| CPU over the first 5 seconds | 0.20% | 5.58% |
| Launch to opening all 296 uninstall entries | 64 ms | 8,229 ms |
| First to last distinct entry opened | 38.8 ms | 7,571.1 ms |

**Test conditions.** Both main executables ran elevated to match Revo’s requirements. Unlatch opened at 1130 × 752 and Revo at 1920 × 1005. Window size, hardware, caches and background activity can affect the results. See the [previous 0.3.1 run](https://github.com/MoncefAfif/Unlatch/tree/724903fbebc7dd6e9ad8a03eb1ba20656768d4f4/benchmarks/desktop) for historical measurements.

**How to read the memory figures.** Private commit measures memory Windows has committed to the process for its own use. The working set measures pages currently in RAM, including shared pages. The two overlap.

**Scan scope.** The last two rows measure registry access during a separate series of launches. Both apps opened the same 296 uninstall entries in every run and passed the final quiet checks. The timing cannot establish when the app list finished displaying or how quickly either product finds leftovers after uninstalling.

<details>
<summary>See every paired result and the scan timeline</summary>

![Six trials per metric including private memory and working set for both releases](assets/trials.svg)

![Time from the first registry entry to the last distinct entry for all six pairs](assets/inventory.svg)

</details>

[Method and raw logs](benchmarks/desktop/README.md) · [Launch and memory samples](benchmarks/desktop/desktop.csv) · [Scan samples](benchmarks/desktop/scan.csv)

### Unlatch 0.5.0 component timings

In a separate release-build test, Unlatch listed 135 desktop apps in **72.50 ms** and backed up and removed a small test registry tree in **27.74 ms** at the median. These component tests ran alongside other development checks. The head-to-head tests ran separately after the checks finished. The chart shows 31 measurements per operation after five warm-ups.

![Unlatch median and 95th percentile operation times in milliseconds, including registry backup and restore and folder quarantine and deletion](assets/timings.svg)

These timings cover individual Unlatch operations without the user interface or third-party uninstallers. The inventory test filters registrations and skips icon extraction. [See workloads, results and raw samples](benchmarks/README.md#unlatch-timings).

</details>

## Uninstall and review leftovers

1. Run `Unlatch.exe` as your regular Windows user. The portable build is unsigned, so Windows may show a publisher warning.
2. Press **Ctrl+F** to search by name, publisher or version. Click an app to see its details or choose **Uninstall** to review the command. Only run a command you trust.
3. Choose **Run uninstaller** and finish the vendor’s wizard. It can request administrator permission and remove files independently. Unlatch cannot undo changes made by that wizard.
4. After a successful exit, Unlatch refreshes the inventory and scans for leftovers. If you use **Stop waiting**, finish the wizard before choosing **Scan again**. After a requested Windows restart, reopen Unlatch and select **Resume scan** in **Installed apps**. **F5** repeats the scan or refreshes a list.

**A matching name does not prove ownership.** Check for profiles, saves and shared settings. Folder moves and key removals are independent. Each action requires confirmation.

| Action | What happens |
| --- | --- |
| **Move to recovery** | Moves selected folders on the same volume and keeps the data on disk. Preview the destination before restoring an individual folder. |
| **Review key** → **Back up and remove** | Saves an encrypted copy of the selected tree, reads it back and checks that the key still matches the scan. If verification fails, the key stays in place. |
| **Restore key** | Recreates the saved subkeys and typed values in the original registry view. It keeps the backup and refuses to overwrite an existing key. |
| **Delete permanently** | After a separate confirmation, removes one quarantined folder and its contents to free disk space. This skips the Recycle Bin and cannot be undone. It leaves registry backups and any files recreated at the original path alone. |

![Recovery showing a quarantined folder with Restore folder and Delete permanently actions, plus a separate encrypted registry backup](assets/recovery.png)

## Scope and recovery details

- **Inventory** includes per-user and machine desktop registrations, including the 32-bit registry view. Hidden system components, updates and non-removable entries are filtered out. Unlatch supports local Windows executables and common MSI product codes. Unsupported commands can be handled through Windows Settings.
- **Standard folder matching** checks Local and Roaming AppData for an app name or publisher and app name. It skips many shared names, links and paths in use. Scans stop at 64 levels or 100,000 entries per folder. Unlatch rechecks each quarantine slot before deletion and rejects changed folders, links and locked files. If Windows interrupts a deletion, some files may already be gone. Inspect the reported path.
- **Registry cleanup** is limited to a direct child of `HKCU\Software` or `HKLM\Software`, including both machine views. It excludes protected names and detected shared publishers. Cleanup requires Windows permissions and transaction support. No automatic elevation is requested. Tree limits are 24 levels, 1,024 keys, 4,096 values and 4 MiB of combined names and value data.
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

`cargo run --release --features preview` writes twelve sample screenshots to `assets/` and exits. This feature disables live jobs. Rebuild without it for everyday use.

The v0.13.0 executable is unsigned. Maintainers with a trusted certificate can follow the [optional release signing guide](docs/signing.md) before generating checksums for a future release.

The [additional Windows reference data](rules/windows.md) and layout fixtures are adapted from Winapp2 and distributed under CC BY-SA 4.0. The Rust source remains MIT licensed.

## Community and support

[Join the Unlatch Discord](https://discord.gg/nwGXqeJ3NJ) to follow releases, ask for help with a leftover or suggest an improvement. Keep registry exports, recovery files and personal paths out of public chat.

Help fund Windows testing and development through [Ko-fi](https://ko-fi.com/unlatch/) or [PayPal.Me](https://paypal.me/moncefafif). Unlatch stays free and open source for everyone. Testing a release, writing a guide or reporting a bug helps too.

## Share Unlatch

[Download the share card](assets/share.png) or link to the [latest Windows release](https://github.com/MoncefAfif/Unlatch/releases/latest). The screenshots show fictional entries so you can share them without exposing your installed apps.

## Contributing

Bug reports and pull requests are welcome. Include your Windows version and steps to reproduce. Redact names, paths, tokens and other personal data from screenshots and uninstall commands. Please add tests for changes to command handling or file moves and use disposable test folders.

Unlatch is an independent project released under the [MIT license](LICENSE).
