# Unlatch 0.13.0 cleanup and recovery results

These Windows x64 tests ran against the optimized Rust test harness built from the release source. They use disposable folders and synthetic contents. The [published Windows build](https://github.com/MoncefAfif/Unlatch/releases/tag/v0.13.0) has SHA-256 `b2ef3541ac272d59d726cd4911700afea9211c1ba56e3f52d09a8dbd46d6a8a6`.

[Measurements](measurements.csv) · [Rust test code](../../../src/cleanup/accuracy.rs) · [Procedure for a separate study with real uninstallers](VM.md)

## Results

| Test | Result |
| --- | --- |
| 100 synthetic desktop registrations represented by in-memory app records | 200 target folders found, 0 missed, 0 unexpected matches |
| Similar directory names and unrelated publishers | 400 of 400 decoy markers unchanged |
| Folder recovery | 200 of 200 restored, 400 files checked byte for byte, 25,600 bytes verified |
| 74 documented Windows layouts recreated in temporary Local or Roaming AppData | 74 clean caches moved and restored, 878 bytes checked |
| Personal data and unrelated files | All 74 save files, 74 settings files and 74 neighboring decoys preserved |
| Independent permanent deletion test | 30 disposable apps, 60 MiB of test files removed, +62.74 MiB observed volume-wide free-space change |

**Interpreting disk space.** The test reads available space before and after deleting the test payload. Filesystem bookkeeping and concurrent writes across the drive can change this reading in either direction. Quarantining a folder keeps its bytes on disk.

## Reproduce the isolated tests

From the repository root on Windows x64 with the Rust MSVC toolchain and prerequisites in the [build guide](../../../README.md#build-from-source), run the following commands.

```powershell
cargo test --locked --release cleanup::accuracy:: -- --include-ignored --nocapture --test-threads=1
cargo test --locked --release deep::rules::
cargo test --locked --release deep::space::
```

The ordinary scan sees direct folders, publisher-nested folders and similarly named neighbors together. Only matches confirmed against the expected paths proceed to quarantine. Folder recovery compares every file with the original bytes. The [layout fixtures](../../../rules/layouts.json) use [documented folder locations](../../../rules/windows.md) and an artificial clean cache, a second cache containing a save file, settings and a nearby decoy. The test checks that the save-bearing cache cannot be moved in **Keep my data** mode.

These cases test specific layouts and expected exclusions. They do not estimate results for arbitrary software, identify every real-world dependency or demonstrate superiority over another product. No vendor uninstallers ran. The earlier Revo figures remain historical.

## Verification

382 development tests, 382 optimized tests and 375 preview tests passed. The UI tests use simulated interaction. Do not use the preview build for real uninstall operations.
