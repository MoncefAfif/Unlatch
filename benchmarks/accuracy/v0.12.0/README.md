# Unlatch 0.12.0 cleanup and recovery

We tested the Windows x64 build on 1 January 2027. These are functional checks with disposable data. They do not measure elapsed time.

![Per-mode detection, decoys, and verified file recovery](../../../assets/cleanup-0120.svg)

| Operation | Unlatch 0.12.0 | Revo Pro |
| --- | ---: | ---: |
| Files restored byte-for-byte | 120/120 | Unmeasured |
| Change in available space after deleting a separate 60 MiB payload | +60.02 MiB | Unmeasured |

Revo Pro was not run against this fixture. [Earlier paired startup and memory measurements](../../pro/README.md) used Unlatch 0.11.2.

## Exact-name discovery

[The fixture](../suite.py) created 30 artificial app names at once. Each had a Local AppData folder, a Roaming AppData folder and a current-user Software key. A sibling with the suffix Plus stood beside each target. Each root held a small marker. We supplied the exact name alone to each read-only scan. The results count roots, regardless of the number of files beneath each.

| Mode | Target folders | Target keys | Unrelated folders reported | Unrelated keys reported |
| --- | ---: | ---: | ---: | ---: |
| Leftover scan | 60/60 | 30/30 | 0/60 | 0/30 |
| Deep scan | 60/60 | 30/30 | 0/60 | 0/30 |

Each of the [60 individual results](scans.csv) contained three unique expected paths. There were no extra rows, missing entries, incomplete readings or warnings. We verified every marker before cleanup. Matching exact names in this layout is a narrow test. It does not establish accuracy for arbitrary real installations or nested keys.

To repeat, use a disposable Windows account. From the repository root run `python -B benchmarks/accuracy/suite.py create`, then use `score C:\Test\Unlatch.exe`, `verify` and `cleanup` with the same script. Use only the published executable after verifying its checksum. If a marker has changed, inspect the test account before proceeding.

## Expanded inventory

The [inventory fixture](../../pro/scale.py) added 500 temporary current-user listings with no working uninstallers. Unlatch's JSON inventory grew from 129 to 629 apps. The test checked every expected name, removed only the temporary entries and verified a return to 129 apps. This confirms inventory coverage. Startup, RAM, CPU and registry timing were not measured in this run.

To reproduce on a Windows test profile, run `python -B benchmarks/pro/scale.py --exe C:\Test\Unlatch.exe`. Press Enter at the prompt to remove the entries and verify the final count.

## Folder restoration and disk space

The [separate recovery test](../../../src/cleanup/accuracy.rs) used 30 different names including architecture suffixes, punctuation and non-ASCII text. One folder per app was under a publisher. The other sat directly under an AppData root. The test restored all **60 folders** and checked **120 files** against their original bytes. All **120 decoy folders** kept their original content.

A separate test wrote 30 files of 2 MiB each, quarantined their folders and called permanent deletion on those verified test copies. The system reported a net change in available space of **+60.02 MiB** for the 60 MiB payload. This measures a shared volume. Metadata and other disk activity can change the result. Moving files to quarantine keeps them on disk. We did not attempt to restore permanently deleted files.

[Release test results](recovery.json) · [Earlier comparison with Revo Pro](../README.md)

Reproduce with `cargo test --release --locked cleanup::accuracy:: -- --include-ignored --nocapture --test-threads=1` on Windows. The tests use temporary profiles and never launch an installed app’s uninstaller.
