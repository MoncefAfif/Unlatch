# Measurements for Unlatch 0.3.1

Recorded on 27 December 2026. The [head-to-head desktop tests](desktop/README.md) compare Unlatch 0.3.1 and Revo Uninstaller Free Portable 2.7.5 on the same Windows 11 machine. The package sizes and Unlatch component timings below are separate measurements.

[![Desktop benchmarks for Unlatch and Revo Free Portable](../assets/desktop.svg)](desktop/README.md)

## Portable package sizes

[Exact byte counts and SHA-256 digests](packages.csv) · [Chart generator](charts.py)

| Metric | Unlatch 0.3.1 | Revo Uninstaller Free Portable 2.7.5 |
| --- | ---: | ---: |
| Download | 4,318,720 B | 13,117,536 B |
| Sum of unpacked file lengths | 4,318,720 B | 48,646,235 B |
| Main x64 executable | 4,318,720 B | 22,113,592 B |
| Files in package | 1 | 56 |

The download comparison uses [Unlatch.exe](https://github.com/MoncefAfif/Unlatch/releases/download/v0.3.1/Unlatch.exe) and the [official Revo Free Portable download](https://www.revouninstaller.com/start-freeware-download-portable/). The [version history](https://www.revouninstaller.com/version-history/) identifies release 2.7.5. Use the pinned [Revo ZIP](https://revouninstaller.b-cdn.net/ruf275/RevoUninstaller_Portable.zip) for this measurement. Check the digests if the vendor replaces a download.

Unlatch is a portable x64 EXE with a statically linked C runtime. The Revo ZIP contains both x86 and x64 binaries, a launcher, helpers and resources. The x64 comparison uses the main application, excluding Revo's smaller launcher and helper programs. File lengths exclude filesystem allocation overhead and any data created at runtime. Each MiB equals 1,048,576 bytes. The relative reduction is `100 × (1 − Unlatch bytes / Revo bytes)`.

Save both downloads to the same directory. Python can check them without launching either program or extracting the ZIP.

```python
from hashlib import sha256
from pathlib import Path
from zipfile import ZipFile

for name in ["Unlatch.exe", "RevoUninstaller_Portable.zip"]:
    payload = Path(name).read_bytes()
    print(name, len(payload), sha256(payload).hexdigest())

with ZipFile("RevoUninstaller_Portable.zip") as archive:
    files = [entry for entry in archive.infolist() if not entry.is_dir()]
    print(len(files), sum(entry.file_size for entry in files))
    print(archive.getinfo("RevoUninstaller_Portable/x64/RevoUn.exe").file_size)
```

## Unlatch timings

![Median and 95th-percentile times for six Unlatch operations](../assets/timings.svg)

[Raw samples in microseconds](windows-x64.csv) · [Sample collector](collect.py)

| Operation | Median | 95th percentile | Work measured |
| --- | ---: | ---: | --- |
| Filter and sort | 1.970 ms | 2.340 ms | Search 10,000 synthetic entries by publisher, sort 400 matches and sum sizes |
| Read inventory | 12.234 ms | 13.815 ms | Read, filter and sort 135 Windows desktop registrations, excluding icon extraction |
| Quarantine folder | 8.858 ms | 14.435 ms | Recheck a folder, write and flush its manifest, then move it on the same volume |
| Delete quarantine copy | 17.270 ms | 29.413 ms | Validate the selected slot, preflight files and remove its payload and metadata |
| Back up and remove key | 17.311 ms | 19.227 ms | Re-read a fixture, protect and verify the backup, then remove the tree in a transaction |
| Restore registry key | 6.564 ms | 7.135 ms | Read, decrypt and validate the selected backup, recreate the tree and commit |

**Environment.** Windows 11 x64 26H2, build 26300, Intel Core i5-12600KF, Rust 1.100.0 MSVC. The timing harness uses Cargo’s release profile with default runtime linking. The distributed EXE uses the same profile with static C runtime linking and remapped build paths.

**Protocol.** Each operation runs five times to warm up, then 31 times on one machine. Each sample measures elapsed time with Rust’s `Instant`, truncated to whole microseconds. The median is sorted value 16. The nearest-rank 95th percentile is value 30. No outliers are discarded. The workloads run serially. Different cache states, antivirus, hardware and background activity can change results.

**Fixtures.** The [folder benchmark](../src/cleanup.rs) generates 32 files of 32 KiB each per iteration. The [registry benchmark](../src/registry.rs) uses a disposable current-user tree with three keys and four values, including binary and Unicode data. The [catalog benchmark](../src/metrics.rs) reads the local inventory and performs a separate synthetic search. Only aggregate inventory count and timings are reported. Fixture setup, UI drawing, confirmation time, the installed-app recheck, vendor uninstallers and computer restarts are outside the timed operations.

## Reproduce the timings

Run from the repository root on Windows. These opt-in tests create and remove temporary files and uniquely named test keys under `HKCU\Software`. They do not uninstall applications or operate on your recovery storage.

```powershell
cargo test --release --locked bench_ -- --ignored --nocapture --test-threads=1 |
    python benchmarks/collect.py |
    Set-Content -Encoding ascii local-results.csv
```

Run `python benchmarks/charts.py` to regenerate the two SVGs from the committed CSVs. When charting your own data, update the inventory count, axis bounds and machine details to match your run. The generator rejects results outside the plotted scale.

These component tests isolate specific operations. For launch and resource comparisons, use the separate [desktop benchmark](desktop/README.md). Neither test measures how many leftovers each product finds or how quickly a vendor uninstaller finishes.
