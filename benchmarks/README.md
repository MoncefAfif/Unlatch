# Windows performance measurements

[Unlatch 0.12.0 cleanup, recovery and inventory checks](accuracy/v0.12.0/README.md) · [Revo Pro measurements from 0.11.2](pro/README.md) · [Earlier cleanup comparison](accuracy/README.md)

[Full inventory timings for v0.11.1 and v0.11.2](pro/inventory.md) · [Memory across Unlatch versions](pro/README.md#memory-across-unlatch-versions) · [Archived v0.11.1 comparison](https://github.com/MoncefAfif/Unlatch/tree/8913a50eb032b7b8097aae4d751f61204f17b26b/benchmarks/pro) · [Archived v0.11.0 comparison](https://github.com/MoncefAfif/Unlatch/tree/v0.11.0/benchmarks/pro) · [Archived v0.10.0 comparison](https://github.com/MoncefAfif/Unlatch/tree/v0.10.0/benchmarks/pro) · [Archived v0.9.1 comparison](https://github.com/MoncefAfif/Unlatch/tree/v0.9.1/benchmarks/pro) · [Archived v0.9.0 comparison](https://github.com/MoncefAfif/Unlatch/tree/v0.9.0/benchmarks/pro) · [Archived v0.8.0 comparison](https://github.com/MoncefAfif/Unlatch/tree/v0.8.0/benchmarks/pro)

## Archived measurements for Unlatch 0.5.0

Recorded on 28 December 2026. The [head-to-head desktop tests](desktop/README.md) compare Unlatch 0.5.0 and Revo Uninstaller Free Portable 2.7.5 on the same Windows 11 machine. The package sizes and Unlatch component timings below are separate measurements.

[![Desktop benchmarks for Unlatch and Revo Free Portable](../assets/desktop.svg)](desktop/README.md)

## Portable package sizes

[Exact byte counts and SHA-256 digests](packages.csv) · [Chart generator](charts.py)

| Metric | Unlatch 0.5.0 | Revo Uninstaller Free Portable 2.7.5 |
| --- | ---: | ---: |
| Download | 5,273,088 B | 13,117,536 B |
| Sum of unpacked file lengths | 5,273,088 B | 48,646,235 B |
| Main x64 executable | 5,273,088 B | 22,113,592 B |
| Files in package | 1 | 56 |

The download comparison uses [Unlatch.exe](https://github.com/MoncefAfif/Unlatch/releases/download/v0.5.0/Unlatch.exe) and the [official Revo Free Portable download](https://www.revouninstaller.com/start-freeware-download-portable/). The [version history](https://www.revouninstaller.com/version-history/) identifies release 2.7.5. Use the pinned [Revo ZIP](https://revouninstaller.b-cdn.net/ruf275/RevoUninstaller_Portable.zip) for this measurement. Check the digests if the vendor replaces a download.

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
| Filter and sort | 6.373 ms | 11.998 ms | Search 10,000 synthetic entries by publisher, sort 400 matches and sum sizes |
| Read inventory | 72.496 ms | 97.999 ms | Read, filter and sort 135 Windows desktop registrations, excluding icon extraction |
| Quarantine folder | 33.656 ms | 58.490 ms | Recheck a folder, write and flush its manifest, then move it on the same volume |
| Delete quarantine copy | 58.423 ms | 97.913 ms | Validate the selected slot, preflight files and remove its payload and metadata |
| Back up and remove key | 27.744 ms | 45.301 ms | Re-read a fixture, protect and verify the backup, then remove the tree in a transaction |
| Restore registry key | 20.836 ms | 43.941 ms | Read, decrypt and validate the selected backup, recreate the tree and commit |

**Environment.** Windows 11 x64 26H2, build 26300, Intel Core i5-12600KF, Rust 1.100.0 MSVC. The test harness and portable executable use Cargo’s release profile, a statically linked C runtime and remapped build paths.

**Protocol.** Each operation runs five times to warm up, then 31 times on one machine. Each sample measures elapsed time with Rust’s `Instant`, truncated to whole microseconds. The median is sorted value 16. The nearest-rank 95th percentile is value 30. No outliers are discarded. The six component workloads ran serially. Other development tests and Clippy ran concurrently on the PC during this part of the test, which may have increased these timings. The paired desktop measurements ran separately after those jobs finished. Different cache states, antivirus, hardware and background activity can change results.

**Fixtures.** The [folder benchmark](../src/cleanup.rs) generates 32 files of 32 KiB each per iteration. The [registry benchmark](../src/registry.rs) uses a disposable current-user tree with three keys and four values, including binary and Unicode data. The [catalog benchmark](../src/metrics.rs) reads the local inventory and performs a separate synthetic search. Only aggregate inventory count and timings are reported. Fixture setup, UI drawing, confirmation time, history writes, disk-space measurements, the installed-app recheck, vendor uninstallers and computer restarts are outside the timed operations.

## Reproduce the timings

Run from the repository root on Windows. These opt-in tests create and remove temporary files and uniquely named test keys under `HKCU\Software`. They do not uninstall applications or operate on your recovery storage.

```powershell
$env:RUSTFLAGS = "-C target-feature=+crt-static"
cargo test --release --locked --target x86_64-pc-windows-msvc bench_ -- --ignored --nocapture --test-threads=1 |
    python benchmarks/collect.py |
    Set-Content -Encoding ascii local-results.csv
```

Run `python benchmarks/charts.py` to regenerate the two SVGs from the committed CSVs. When charting your own data, update the inventory count, axis bounds and machine details to match your run. The generator rejects results outside the plotted scale.

These component tests isolate specific operations. For launch and resource comparisons, use the separate [desktop benchmark](desktop/README.md). Neither test measures how many leftovers each product finds or how quickly a vendor uninstaller finishes.
