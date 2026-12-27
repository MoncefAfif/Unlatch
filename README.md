<p align="center"><img src="assets/unlatch.svg" width="84" alt=""></p>

# Unlatch

A Windows desktop uninstaller built with Rust and egui. Find an installed app, review its uninstall command, then check for leftover folders. You decide which folders to move and can restore them later.

[**Download Unlatch for Windows x64**](https://github.com/MoncefAfif/Unlatch/releases/latest/download/Unlatch.exe) · [Releases and checksums](https://github.com/MoncefAfif/Unlatch/releases) · [MIT license](LICENSE)

![Unlatch showing installed apps, search, scope filters and uninstall controls with fictional sample entries](assets/preview.png)

*The screenshot uses sample data. Unlatch reads your local Windows registrations when you launch the normal build.*

## Get started

1. Download `Unlatch.exe` and run it as your regular Windows user. The portable executable is unsigned. Windows may show a publisher warning.
2. Search by name, publisher or version with **Ctrl+F**. Filter by installation scope or sort by application, installation date or reported size. Click a row for details.
3. Choose **Uninstall** and check the executable and arguments before choosing **Run uninstaller**. Only run commands you trust. The vendor’s tool may prompt for administrator permission or remove personal data.
4. Finish the vendor’s wizard. After a successful exit, Unlatch refreshes the inventory and checks for leftovers. If a launcher exits early, wait for the actual uninstall to finish and choose **Scan again**.
5. Check each path before selecting any folders. **Move to recovery** asks for a second confirmation. **Recovery** lets you put a folder back if its original location is free.

To check an app removed earlier, enter its exact name under **Leftover scan**. Press **F5** to refresh the current list or repeat a scan.

## What gets scanned

- **Desktop apps** come from Windows uninstall registrations for your account and the machine, including the 32-bit registry view. Hidden components, updates and entries marked as non-removable are filtered out. Windows Store packages without desktop registrations, portable programs and other users’ private installations are outside this inventory.
- **Uninstall commands** support local Windows executables and standard MSI product codes. Unlatch converts supported MSI maintenance commands to interactive removal and checks that the registration still matches the preview before starting it. Some installers have unsupported commands. Use Windows Settings for those entries.
- **Folders** must match the application name directly under Local or Roaming AppData, or inside a matching publisher folder. Common architecture suffixes are stripped. Unlatch skips many shared names, links, unreadable trees and paths referenced by installed apps. Scans stop at a depth of 64 or 100,000 entries per folder. An empty result does not guarantee the app left no files behind.
- **Registry results** show exact top-level matches under `HKCU\Software` or `HKLM\Software`. They are read-only. There is no automatic registry cleaner, forced removal, service removal or system-wide file deletion.

A matching name alone cannot establish ownership. Check especially for profiles, saves and files used by other applications. A vendor uninstaller runs independently of Unlatch. Recovery cannot undo changes made by that uninstaller.

## Recovery and disk usage

Selected folders move to `%LOCALAPPDATA%\Unlatch\Quarantine\<id>\data`. Each neighboring `manifest.json` records the original path and directory identity. Recovery uses same-volume moves, checks the folder again, and refuses to overwrite existing files. Changed, locked or redirected folders may require manual recovery.

**Moving folders to Recovery does not reclaim disk space.** Backups do not expire. Use **Open storage** to inspect them in File Explorer. If you choose to discard a backup manually, first verify its manifest and contents. Removing the backup removes your ability to restore it through Unlatch.

The app has no telemetry, background service or online account. Its inventory and recovery records stay on your computer. External links and vendor uninstallers have their own behavior.

## Build from source

Use a Windows x64 machine with a current stable Rust MSVC toolchain, Visual Studio C++ Build Tools and the Windows SDK. The desktop renderer uses OpenGL.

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
```

Tests exercise command parsing, a harmless launch of the test executable, read-only Windows inventory, native icon handling, simulated UI clicks and isolated recovery fixtures. They never invoke a registered uninstaller.

`cargo run --release --features preview` writes a sample screenshot to `assets/preview.png` and exits. This feature disables live jobs. Rebuild without it for everyday use.

## Contributing

Bug reports and pull requests are welcome. Include your Windows version and steps to reproduce. Redact names, paths, tokens and other personal data from screenshots and uninstall commands. Please add tests for changes to command handling or file moves and use disposable test folders.

Unlatch is an independent project released under the [MIT license](LICENSE).
