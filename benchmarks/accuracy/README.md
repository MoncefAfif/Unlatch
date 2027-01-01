# Cleanup accuracy · Unlatch 0.9.0

See the [expanded 30-app tests in 0.12.0](v0.12.0/README.md) for the current results. This page records the original 0.9.0 measurements.

Measured on 29 December 2026 under Windows 11 x64. This page separates the same-machine detection comparison from the larger Unlatch recovery test. [Startup and resource measurements](../pro/README.md) use a different workload.

## Same six locations, two apps

| Product and workflow | Local AppData | Roaming AppData | User registry key | Similar names reported |
| --- | :---: | :---: | :---: | :---: |
| Unlatch 0.9.0 · Leftover scan | Found | Found | Found | 0 of 3 |
| Unlatch 0.9.0 · Deep scan | Found | Found | Found | 0 of 3 |
| Revo Uninstaller Pro 5.5.6 trial · Forced Uninstall | Found | Found | Found | 0 of 3 |

**Result** — Both products found all three target roots and skipped all three decoys in one name-only scan scenario. The Revo operator could not confirm the scan mode. Different modes and application layouts may give different results. A sample this small cannot establish a general detection rate or overall winner.

The [fixture](fixture.ps1) created two folders named `ZefiraCanvas090` under Local and Roaming AppData plus a key of the same name under `HKCU\Software`. Each parent also held a separate `ZefiraCanvas090Plus` decoy. The Local target included a cache and a game save. The Roaming target held preferences. Each registry key contained a single synthetic string. No installer or uninstaller was registered.

We entered only the exact name in [Revo's Forced Uninstall dialog](https://www.revouninstaller.com/how-to/use-forced-uninstall/). We inspected both results pages and left every checkbox clear. The registry page showed one key and one value. The file page showed both target roots, two child folders and three files. We counted each top-level location once to avoid favoring tools that enumerate children individually. We ran Unlatch under the regular Windows account using its read-only CLI, then retested the final build on a fresh copy of the same fixture. Synthetic ownership tokens change each run. The final build produced the same counts. Revo ran elevated. The script verified the fixture before and after testing, then removed its own artifacts.

Deep scan identified possible personal data in both folders and offered only the individual cache for review with **Keep my data** enabled. No product was asked to delete or restore data in this comparison. The [observations](observations.json) contain aggregate results only.

### Repeat the comparison

1. Use a disposable Windows account with local NTFS AppData, Windows PowerShell x64, a verified Unlatch release and the same Revo Pro build. From this directory run `.\fixture.ps1 create`. It stops on a conflicting name.
2. Use the exact name above in Revo, with no folder or vendor command. Record the selected mode. Count the two registry and four AppData roots against the target list. Advance with no items selected. Never click Delete.
3. Run `.\fixture.ps1 score -Exe C:\Test\Unlatch.exe` followed by `.\fixture.ps1 verify`. The script scores `--scan` and `--deep-scan` independently.
4. Run `.\fixture.ps1 cleanup`. If the ownership or content checks fail, inspect the difference before taking any further action.

## Unlatch folder recovery test

The [original Rust test](https://github.com/MoncefAfif/Unlatch/blob/v0.9.0/src/cleanup/accuracy.rs) creates an isolated profile with 12 fictional display names, 24 target folders and 48 decoys. It includes architecture suffixes, punctuation and a non-ASCII name. Expected paths are defined separately from the scanner. The test checks folder selection, moves, verification, restoration, file contents and untouched neighbors.

| Release-build measurement | Observed |
| --- | ---: |
| Expected folders found | 24 / 24 |
| Unrelated folders matched | 0 / 48 |
| Missed targets | 0 |
| Folders restored | 24 / 24 |
| Files matching original bytes | 48 / 48 |
| Bytes checked | 3,072 |

Run from the repository root with `cargo test --release --locked cleanup::accuracy::synthetic_folder_precision_and_restore -- --exact --nocapture`. This tests the standard folder engine. It covers neither third-party installer behavior nor Revo recovery. The [121 detection rules](../../rules/evidence.md) have separate synthetic mapping and discovery tests.
