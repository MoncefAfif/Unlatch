//! Windows desktop registrations and interactive, user-confirmed uninstall.
use std::io;
use std::os::windows::fs::MetadataExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::Path;
use std::ptr;
use std::sync::atomic::{AtomicBool, Ordering};

use windows_sys::Win32::{
    Foundation::{ERROR_CANCELLED, WAIT_OBJECT_0, WAIT_TIMEOUT},
    Storage::FileSystem::{FILE_ATTRIBUTE_REPARSE_POINT, GetBinaryTypeW, GetDriveTypeW},
    System::{
        Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize},
        Environment::ExpandEnvironmentStringsW,
        SystemInformation::GetSystemDirectoryW,
        Threading::{GetExitCodeProcess, WaitForSingleObject},
        WindowsProgramming::{DRIVE_FIXED, SCS_32BIT_BINARY, SCS_64BIT_BINARY},
    },
    UI::{
        Shell::{
            SEE_MASK_FLAG_NO_UI, SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW,
            ShellExecuteExW,
        },
        WindowsAndMessaging::SW_SHOWNORMAL,
    },
};
use winreg::{
    RegKey,
    enums::{
        HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_32KEY, KEY_WOW64_64KEY,
        REG_EXPAND_SZ, REG_SZ,
    },
};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Program {
    pub id: String,
    pub name: String,
    pub publisher: String,
    pub version: String,
    pub installed: String,
    pub size_kb: u64,
    pub location: String,
    pub command: String,
    pub icon: String,
    pub per_user: bool,
    /// Registry view. Some installers register multiple architectures together.
    pub is_32bit: bool,
    /// Protect hidden registrations during cleanup without offering them for removal.
    pub hidden: bool,
}

const UNINSTALL: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall";
const WOW_UNINSTALL: &str = r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall";

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

fn expand(s: String) -> io::Result<String> {
    if !s.contains('%') {
        return Ok(s);
    }
    let input = wide(&s);
    let mut buf = vec![0; 32768];
    // SAFETY: input is NUL-terminated and buf holds the requested number of UTF-16 units.
    let len =
        unsafe { ExpandEnvironmentStringsW(input.as_ptr(), buf.as_mut_ptr(), buf.len() as u32) }
            as usize;
    if len == 0 || len > buf.len() {
        return Err(io::Error::other("Cannot expand a registered path."));
    }
    String::from_utf16(&buf[..len - 1]).map_err(io::Error::other)
}

// Missing optional roots (for example, HKCU's explicit WOW6432Node) and
// absent values are normal. A key that vanished *during* enumeration is not.
fn optional<T>(result: io::Result<T>) -> io::Result<Option<T>> {
    match result {
        Ok(value) => Ok(Some(value)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

// Read paths and commands strictly. Never substitute replacement characters into
// an executable path or let an embedded NUL hide arguments in the confirmation.
fn string_value(key: &RegKey, name: &str) -> io::Result<String> {
    let Some(raw) = optional(key.get_raw_value(name))? else {
        return Ok(String::new());
    };
    if !matches!(raw.vtype, REG_SZ | REG_EXPAND_SZ)
        || raw.bytes.len() % 2 != 0
        || raw.bytes.len() > 65536
    {
        return Err(io::Error::other("Invalid registry string type or length."));
    }
    let words: Vec<_> = raw
        .bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|b| u16::from_le_bytes([b[0], b[1]]))
        .collect();
    let value = String::from_utf16(&words).map_err(io::Error::other)?;
    let value = value.trim_end_matches('\0').trim();
    if value.contains('\0') {
        return Err(io::Error::other("Embedded NUL in a registry string."));
    }
    if raw.vtype == REG_EXPAND_SZ || matches!(name, "InstallLocation" | "DisplayIcon") {
        expand(value.to_owned())
    } else {
        Ok(value.to_owned())
    }
}

fn install_date(raw: &str) -> String {
    // Windows Installer uses eight decimal digits. Reject a leading sign,
    // which the integer parser would otherwise accept.
    if raw.len() != 8 || !raw.as_bytes()[0].is_ascii_digit() {
        return String::new();
    }
    let Ok(date) = raw.parse::<u32>() else {
        return String::new();
    };
    let year = date / 10000;
    let month = date / 100 % 100;
    let day = date % 100;
    let last_day = match month {
        2 if year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400)) => {
            29
        }
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        _ => return String::new(),
    };
    if year == 0 || day == 0 || day > last_day {
        return String::new();
    }
    format!("{year:04}-{month:02}-{day:02}")
}

enum Purpose<'a> {
    Browse(&'a mut Vec<String>),
    Verify,
}

impl Purpose<'_> {
    // A partial list is useful for browsing, but unsafe for inferring that an
    // app is gone. Avoid formatting paths on the startup hot path.
    fn read<T>(
        &mut self,
        result: io::Result<T>,
        describe: impl FnOnce(io::Error) -> String,
    ) -> Result<Option<T>, String> {
        match result {
            Ok(value) => Ok(Some(value)),
            Err(e) => match self {
                Self::Browse(warnings) => {
                    warnings.push(describe(e));
                    Ok(None)
                }
                Self::Verify => Err(describe(e)),
            },
        }
    }

    fn enumerate(
        &mut self,
        keys: impl Iterator<Item = io::Result<String>>,
        prefix: &str,
        physical: &str,
        mut visit: impl FnMut(&mut Self, String) -> Result<(), String>,
    ) -> Result<(), String> {
        for result in keys {
            let Some(subkey) = self.read(result, |e| {
                format!(r"Cannot enumerate {prefix}\{physical}. {e}")
            })?
            else {
                // A persistent enumeration error may recur for every index.
                break;
            };
            visit(self, subkey)?;
        }
        Ok(())
    }
}

fn entry(
    key: &RegKey,
    id: String,
    per_user: bool,
    is_32bit: bool,
    purpose: &mut Purpose<'_>,
) -> Result<Option<Program>, String> {
    // The name, publisher and each path participate in cleanup decisions.
    // Missing or malformed cosmetic fields do not affect those checks.
    let browsing = matches!(purpose, Purpose::Browse(_));
    let mut protected = |name: &str| {
        purpose
            .read(string_value(key, name), |e| {
                format!(r"Cannot read {id}\{name}. {e}")
            })
            .map(Option::unwrap_or_default)
    };
    let text = |name| string_value(key, name).unwrap_or_default();
    let number = |name| key.get_value::<u32, _>(name).unwrap_or_default();
    let mut name = protected("DisplayName")?;
    let hidden = name.is_empty()
        || number("SystemComponent") != 0
        || number("NoRemove") != 0
        || !text("ParentKeyName").is_empty()
        || matches!(
            text("ReleaseType").to_ascii_lowercase().as_str(),
            "hotfix" | "security update" | "update" | "update rollup" | "service pack"
        );
    if hidden && browsing {
        return Ok(None);
    }
    if name.is_empty() {
        name = id.rsplit('\\').next().unwrap_or_default().to_owned();
    }
    Ok(Some(Program {
        name,
        publisher: protected("Publisher")?,
        version: text("DisplayVersion"),
        installed: install_date(&text("InstallDate")),
        size_kb: u64::from(number("EstimatedSize")),
        location: protected("InstallLocation")?.trim_matches('"').to_owned(),
        command: protected("UninstallString")?,
        icon: protected("DisplayIcon")?,
        id,
        per_user,
        is_32bit,
        hidden,
    }))
}

pub fn visible(program: &Program) -> bool {
    !program.hidden
}

pub fn list() -> Result<Vec<Program>, String> {
    list_with_warnings().map(|(programs, _)| programs)
}

/// Return the visible programs and any registry reads that were skipped.
pub fn list_with_warnings() -> Result<(Vec<Program>, Vec<String>), String> {
    let mut warnings = Vec::new();
    let programs = registrations(Purpose::Browse(&mut warnings))?;
    Ok((programs, warnings))
}

/// A complete inventory for cleanup. Keep hidden components in safety checks,
/// then retain only visible entries before presenting the Installed page.
pub fn checked_list() -> Result<Vec<Program>, String> {
    registrations(Purpose::Verify)
}

fn registrations(mut purpose: Purpose<'_>) -> Result<Vec<Program>, String> {
    let mut programs = Vec::new();
    let mut opened = false;
    for per_user in [false, true] {
        let (hive, prefix) = if per_user {
            (HKEY_CURRENT_USER, "HKCU")
        } else {
            (HKEY_LOCAL_MACHINE, "HKLM")
        };
        for is_32bit in [false, true] {
            // HKCU\Software is shared between views. Some applications explicitly
            // write HKCU\Software\WOW6432Node, so check that path separately.
            let physical = if is_32bit { WOW_UNINSTALL } else { UNINSTALL };
            let (path, view) = if is_32bit && !per_user {
                (UNINSTALL, KEY_WOW64_32KEY)
            } else {
                (physical, KEY_WOW64_64KEY)
            };
            let root = RegKey::predef(hive).open_subkey_with_flags(path, KEY_READ | view);
            let Some(Some(root)) = purpose.read(optional(root), |e| {
                format!(r"Cannot read {prefix}\{physical}. {e}")
            })?
            else {
                continue;
            };
            opened = true;
            purpose.enumerate(root.enum_keys(), prefix, physical, |purpose, subkey| {
                let key = root.open_subkey_with_flags(&subkey, KEY_READ | view);
                let id = format!(r"{prefix}\{physical}\{subkey}");
                let Some(key) = purpose.read(key, |e| format!("Cannot read {id}. {e}"))? else {
                    return Ok(());
                };
                if let Some(program) = entry(&key, id, per_user, is_32bit, purpose)? {
                    programs.push(program);
                }
                Ok(())
            })?;
        }
    }
    if !opened {
        if let Purpose::Browse(warnings) = purpose
            && !warnings.is_empty()
        {
            return Err(warnings.join("\n"));
        }
        return Err("Windows uninstall registrations could not be read.".into());
    }
    programs.sort_by_cached_key(|p| p.name.to_lowercase());
    Ok(programs)
}

pub(crate) fn system_directory() -> Result<String, String> {
    let mut buf = vec![0; 32768];
    // SAFETY: buf is writable for its full reported capacity.
    let len = unsafe { GetSystemDirectoryW(buf.as_mut_ptr(), buf.len() as u32) } as usize;
    if len == 0 || len >= buf.len() {
        return Err("Windows system directory unavailable.".into());
    }
    String::from_utf16(&buf[..len]).map_err(|e| e.to_string())
}

fn product_code(value: &str) -> bool {
    value.len() == 38
        && value.bytes().enumerate().all(|(i, c)| match i {
            0 => c == b'{',
            37 => c == b'}',
            9 | 14 | 19 | 24 => c == b'-',
            _ => c.is_ascii_hexdigit(),
        })
}

fn msi_code(args: &str) -> Option<&str> {
    let args = args.strip_prefix(['/', '-'])?;
    for flag in ["uninstall", "package", "i", "x"] {
        if args
            .get(..flag.len())
            .is_some_and(|s| s.eq_ignore_ascii_case(flag))
        {
            let code = args[flag.len()..].trim();
            return product_code(code).then_some(code);
        }
    }
    None
}

fn split_command(command: &str) -> Result<(&str, &str), String> {
    if command.is_empty() {
        return Err("No uninstaller is registered for this program.".into());
    }
    if command.chars().any(|c| {
        (c.is_control() && c != '\t')
            || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
    }) {
        return Err("The uninstall command contains unsupported control characters.".into());
    }
    let command = command.trim();
    if let Some(quoted) = command.strip_prefix('"') {
        let (exe, rest) = quoted.split_once('"').ok_or("Unclosed executable path.")?;
        if !rest.is_empty() && !rest.starts_with([' ', '\t']) {
            return Err("Ambiguous arguments after the executable path.".into());
        }
        Ok((exe, rest.trim_start()))
    } else {
        let (first, rest) = command.split_once([' ', '\t']).unwrap_or((command, ""));
        if first.eq_ignore_ascii_case("msiexec") {
            return Ok((first, rest.trim_start()));
        }
        // An unquoted path with spaces can still be launched safely if there
        // is a single executable boundary. Pass the complete literal filename
        // to ShellExecuteEx and never try progressively shorter path prefixes.
        let lower = command.to_ascii_lowercase();
        let mut ends = lower
            .match_indices(".exe")
            .map(|(i, _)| i + 4)
            .filter(|&end| end == command.len() || command[end..].starts_with([' ', '\t']));
        let Some(end) = ends.next() else {
            return Err("Expected a Windows executable.".into());
        };
        if ends.next().is_some() {
            return Err("Ambiguous unquoted executable path.".into());
        }
        Ok((&command[..end], command[end..].trim_start()))
    }
}

fn local_exe(exe: &str) -> bool {
    let bytes = exe.as_bytes();
    bytes.len() > 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1..3] == *b":\\"
        && !exe[3..].contains([':', '/', '*', '?', '<', '>', '"', '|', '\t'])
        && exe[3..]
            .split('\\')
            .all(|part| !part.is_empty() && !part.ends_with(['.', ' ']))
        && exe.to_ascii_lowercase().ends_with(".exe")
}

fn unsupported_helper(exe: &str) -> bool {
    let file = exe.rsplit('\\').next().unwrap_or(exe).to_ascii_lowercase();
    matches!(
        file.as_str(),
        "cmd.exe"
            | "powershell.exe"
            | "powershell_ise.exe"
            | "pwsh.exe"
            | "wscript.exe"
            | "cscript.exe"
            | "mshta.exe"
            | "rundll32.exe"
            | "regsvr32.exe"
            | "reg.exe"
            | "explorer.exe"
            | "conhost.exe"
            | "wt.exe"
            | "wsl.exe"
            | "bash.exe"
            | "sh.exe"
            | "python.exe"
            | "pythonw.exe"
            | "py.exe"
            | "node.exe"
            | "msiexec.exe"
    )
}

struct Launch {
    exe: String,
    args: String,
}

impl Launch {
    fn parse(program: &Program, system: &str) -> Result<Self, String> {
        let (exe, args) = split_command(&program.command)?;
        let msiexec = format!(r"{system}\msiexec.exe");
        let wow = system
            .rsplit_once('\\')
            .map(|(win, _)| format!(r"{win}\SysWOW64\msiexec.exe"));
        if exe.eq_ignore_ascii_case("msiexec")
            || exe.eq_ignore_ascii_case("msiexec.exe")
            || exe.eq_ignore_ascii_case(&msiexec)
            || wow.is_some_and(|path| exe.eq_ignore_ascii_case(&path))
        {
            // Never pass through arbitrary MSI switches, packages or transforms.
            let code = msi_code(args).ok_or("Expected a Windows Installer product code.")?;
            let key = program.id.rsplit('\\').next().unwrap_or_default();
            if product_code(key) && !key.eq_ignore_ascii_case(code) {
                return Err("The product code differs from the registered program.".into());
            }
            return Ok(Self {
                exe: msiexec,
                args: format!("/x {code}"),
            });
        }
        let in_windows = system.rsplit_once('\\').is_some_and(|(windows, _)| {
            exe.get(..windows.len())
                .is_some_and(|prefix| prefix.eq_ignore_ascii_case(windows))
                && exe.as_bytes().get(windows.len()) == Some(&b'\\')
        });
        if !local_exe(exe) || in_windows || unsupported_helper(exe) {
            return Err(
                "Unsupported uninstall command. Use Windows Installed apps for this entry.".into(),
            );
        }
        Ok(Self {
            exe: exe.to_owned(),
            args: args.to_owned(),
        })
    }
}

// Silent removal is restricted to a verified Windows Installer registration.
// Never pass through a registry-provided quiet string or infer vendor switches.
fn quiet_msi(program: &Program, system: &str, launch: &mut Launch) -> bool {
    let key = program.id.rsplit('\\').next().unwrap_or_default();
    if product_code(key)
        && launch
            .exe
            .eq_ignore_ascii_case(&format!(r"{system}\msiexec.exe"))
        && launch.args.eq_ignore_ascii_case(&format!("/x {key}"))
    {
        launch.args.push_str(" /quiet /norestart");
        return true;
    }
    false
}
pub(crate) fn batch_command(program: &Program, quiet: bool) -> Result<String, String> {
    let system = system_directory()?;
    let mut launch = Launch::parse(program, &system)?;
    if quiet {
        quiet_msi(program, &system, &mut launch);
    }
    Ok(format!("\"{}\" {}", launch.exe, launch.args)
        .trim_end()
        .to_owned())
}

/// The exact executable and arguments that will be passed to the shell.
pub fn preview(program: &Program) -> Result<String, String> {
    let launch = Launch::parse(program, &system_directory()?)?;
    Ok(format!("\"{}\" {}", launch.exe, launch.args)
        .trim_end()
        .to_owned())
}

pub(crate) fn executable(program: &Program) -> Result<String, String> {
    Launch::parse(program, &system_directory()?).map(|launch| launch.exe)
}

pub(crate) fn stale_registration(key: &RegKey, expected: &Program) -> bool {
    // Never offer updates, MSI-managed products or child components for repair.
    // Malformed protection flags are not evidence of a removable listing.
    for name in ["NoRemove", "SystemComponent", "WindowsInstaller"] {
        if !matches!(optional(key.get_value::<u32, _>(name)), Ok(None | Some(0))) {
            return false;
        }
    }
    if [
        "ParentKeyName",
        "ParentDisplayName",
        "ReleaseType",
        "QuietUninstallString",
    ]
    .iter()
    .any(|name| !string_value(key, name).is_ok_and(|s| s.is_empty()))
    {
        return false;
    }
    matches!(entry(key, expected.id.clone(), true, expected.is_32bit, &mut Purpose::Verify),
        Ok(Some(current)) if current == *expected && !current.hidden)
}

pub fn open_settings() -> Result<(), String> {
    // SAFETY: the URI is constant. No registry data enters the shell command.
    let result = unsafe {
        windows_sys::Win32::UI::Shell::ShellExecuteW(
            ptr::null_mut(),
            windows_sys::core::w!("open"),
            windows_sys::core::w!("ms-settings:appsfeatures"),
            ptr::null(),
            ptr::null(),
            SW_SHOWNORMAL,
        )
    };
    if (result as isize) <= 32 {
        Err("Could not open Windows Settings. Open Apps > Installed apps manually.".into())
    } else {
        Ok(())
    }
}

fn start(launch: Launch) -> Result<OwnedHandle, String> {
    let exe = wide(&launch.exe);
    let args = wide(&launch.args);
    let directory = Path::new(&launch.exe)
        .parent()
        .and_then(Path::to_str)
        .ok_or("Missing executable directory.")?;
    let directory = wide(directory);
    let drive = wide(&launch.exe[..3]);
    // SAFETY: each argument is backed by a live NUL-terminated UTF-16 buffer.
    if unsafe { GetDriveTypeW(drive.as_ptr()) } != DRIVE_FIXED {
        return Err("The uninstaller must be on a local fixed drive.".into());
    }
    // Inspect each component from the root down, before touching its children.
    // A fixed drive can still contain junctions pointing to a network share.
    let ancestors: Vec<_> = Path::new(&launch.exe).ancestors().collect();
    for part in ancestors.into_iter().rev() {
        let attrs = part
            .symlink_metadata()
            .map_err(|e| format!("Cannot access the uninstaller. {e}"))?
            .file_attributes();
        if attrs & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return Err("The uninstaller path contains a link or junction.".into());
        }
    }
    let mut kind = 0;
    // SAFETY: exe is NUL-terminated and kind is writable.
    if unsafe { GetBinaryTypeW(exe.as_ptr(), &mut kind) } == 0
        || !matches!(kind, SCS_32BIT_BINARY | SCS_64BIT_BINARY)
    {
        return Err("The uninstaller is missing or is not a Windows executable.".into());
    }

    let mut info = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
        lpVerb: windows_sys::core::w!("open"),
        lpFile: exe.as_ptr(),
        lpParameters: args.as_ptr(),
        lpDirectory: directory.as_ptr(),
        nShow: SW_SHOWNORMAL,
        ..Default::default()
    };
    // SAFETY: called on a dedicated worker thread. Balance every successful COM
    // initialization before waiting, and preserve the shell's last error.
    unsafe {
        if CoInitializeEx(ptr::null(), COINIT_APARTMENTTHREADED as u32) < 0 {
            return Err("Could not initialize the Windows shell.".into());
        }
        let success = ShellExecuteExW(&mut info);
        let error = io::Error::last_os_error();
        CoUninitialize();
        if success == 0 {
            return Err(if error.raw_os_error() == Some(ERROR_CANCELLED as i32) {
                "The uninstall request was cancelled.".into()
            } else {
                format!("Could not start the uninstaller. {error}")
            });
        }
        if info.hProcess.is_null() {
            return Err(
                "Uninstaller opened. Windows cannot track it. Refresh when it finishes.".into(),
            );
        }
        // SEE_MASK_NOCLOSEPROCESS transfers ownership of this handle to us.
        Ok(OwnedHandle::from_raw_handle(info.hProcess))
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum LaunchStatus {
    Finished,
    Restart,
    /// Windows may still be running the vendor's process.
    Stopped,
}

/// Called only after confirmation. Wait on a background thread, never the GUI.
pub fn launch_wait(
    program: &Program,
    stop: &AtomicBool,
    quiet: bool,
) -> Result<LaunchStatus, String> {
    let system = system_directory()?;
    let mut launch = Launch::parse(program, &system)?;
    if quiet {
        quiet_msi(program, &system, &mut launch);
    }
    if !list()?.contains(program) {
        return Err("The registration changed. Refresh and review the program again.".into());
    }
    let process = start(launch)?;
    wait_for_exit(&process, stop)
}

fn wait_for_exit(process: &OwnedHandle, stop: &AtomicBool) -> Result<LaunchStatus, String> {
    let mut code = 0;
    loop {
        // Only release our own handle. Never terminate the vendor's process.
        if stop.load(Ordering::Relaxed) {
            return Ok(LaunchStatus::Stopped);
        }
        // SAFETY: the caller owns the handle for the duration of this function.
        match unsafe { WaitForSingleObject(process.as_raw_handle(), 100) } {
            WAIT_TIMEOUT => continue,
            WAIT_OBJECT_0 => break,
            _ => {
                return Err(format!(
                    "Could not track the uninstaller. {}",
                    io::Error::last_os_error()
                ));
            }
        }
    }
    // SAFETY: the process handle remains live and code is writable.
    if unsafe { GetExitCodeProcess(process.as_raw_handle(), &mut code) } == 0 {
        return Err(format!(
            "Cannot read the uninstaller's exit code. {}",
            io::Error::last_os_error()
        ));
    }
    exit_status(code)
}

fn exit_status(code: u32) -> Result<LaunchStatus, String> {
    match code {
        0 => Ok(LaunchStatus::Finished),
        1641 | 3010 => Ok(LaunchStatus::Restart),
        1602 | ERROR_CANCELLED => Err("The uninstall was cancelled.".into()),
        _ => Err(format!(
            "Uninstaller exited with code {code}. Check the program before cleaning up."
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    const SYSTEM: &str = r"C:\Windows\System32";
    const PRODUCT: &str = "{AFFB0123-0000-4567-89AB-FEDCBA987654}";

    fn parse(command: &str) -> Result<Launch, String> {
        Launch::parse(
            &Program {
                id: format!(r"HKLM\{UNINSTALL}\{PRODUCT}"),
                command: command.into(),
                ..Default::default()
            },
            SYSTEM,
        )
    }

    #[test]
    fn native_launch_and_wait_with_a_harmless_test_process() {
        let this_test_binary = std::env::current_exe().unwrap();
        let cmd = format!(
            r#""{}" --exact inventory::tests::tolerates_missing_or_malformed_dates"#,
            this_test_binary.display()
        );
        let handle = start(parse(&cmd).unwrap()).unwrap();
        assert_eq!(
            wait_for_exit(&handle, &AtomicBool::new(false)),
            Ok(LaunchStatus::Finished)
        );
    }

    #[test]
    fn restart_and_failure_exit_codes_do_not_start_cleanup() {
        for code in [1641, 3010] {
            assert_eq!(exit_status(code), Ok(LaunchStatus::Restart));
        }
        for code in [1602, ERROR_CANCELLED, 1603, 1, u32::MAX] {
            assert!(exit_status(code).is_err());
        }
    }

    #[test]
    fn stopping_wait_leaves_the_vendor_process_running() {
        use std::{os::windows::io::AsHandle, process::Command, thread, time::Duration};
        // Use a bounded, harmless copy of this test as the vendor process.
        const CHILD: &str = "UNLATCH_WAIT_TEST_CHILD";
        if std::env::var_os(CHILD).is_some() {
            thread::sleep(Duration::from_millis(900));
            return;
        }
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "inventory::tests::stopping_wait_leaves_the_vendor_process_running",
            ])
            .env(CHILD, "1")
            .spawn()
            .unwrap();
        let handle = child.as_handle().try_clone_to_owned().unwrap();
        let stop = AtomicBool::new(false);
        let result = thread::scope(|scope| {
            scope.spawn(|| {
                thread::sleep(Duration::from_millis(25));
                stop.store(true, Ordering::Relaxed);
            });
            wait_for_exit(&handle, &stop)
        });
        drop(handle);
        assert_eq!(result, Ok(LaunchStatus::Stopped));
        assert!(child.try_wait().unwrap().is_none());
        assert!(child.wait().unwrap().success());
    }

    #[test]
    fn only_optional_absences_are_safe_to_ignore_during_verification() {
        let missing = || Err::<(), _>(io::Error::from(io::ErrorKind::NotFound));
        let denied = || Err::<(), _>(io::Error::from(io::ErrorKind::PermissionDenied));
        let here = |e| format!("Cannot read Fixture. {e}");
        assert_eq!(
            Purpose::Verify.read(optional(missing()), here),
            Ok(Some(None))
        );
        assert!(Purpose::Verify.read(missing(), here).is_err());
        assert!(Purpose::Verify.read(optional(denied()), here).is_err());
        assert!(
            Purpose::Verify
                .read(denied(), here)
                .unwrap_err()
                .contains("Fixture")
        );
    }

    #[test]
    fn browsing_distinguishes_absent_optional_keys_from_failed_reads() {
        let mut warnings = Vec::new();
        let mut browse = Purpose::Browse(&mut warnings);
        let missing = || Err::<(), _>(io::Error::from(io::ErrorKind::NotFound));
        let root = |e| format!(r"Cannot read HKCU\{WOW_UNINSTALL}. {e}");
        assert_eq!(browse.read(optional(missing()), root), Ok(Some(None)));
        assert_eq!(
            browse.read(Ok(1), |_| panic!("formatted a successful read")),
            Ok(Some(1))
        );
        let denied = io::Error::new(io::ErrorKind::PermissionDenied, "test denial");
        assert_eq!(browse.read(optional(Err::<(), _>(denied)), root), Ok(None));
        assert_eq!(
            browse.read(missing(), |e| format!(
                r"Cannot read HKCU\{WOW_UNINSTALL}\Gone. {e}"
            )),
            Ok(None)
        );
        assert_eq!(warnings.len(), 2);
        assert_eq!(
            warnings[0],
            format!(r"Cannot read HKCU\{WOW_UNINSTALL}. test denial")
        );
        assert!(warnings[1].contains(r"\Gone."));
    }

    #[test]
    fn enumeration_failures_warn_once_for_browsing_and_stop_verification() {
        let keys = || {
            [
                Ok("Visible".to_owned()),
                Err(io::Error::other("fixture error")),
            ]
            .into_iter()
            .chain(std::iter::once_with(|| {
                panic!("retried a failed enumeration")
            }))
        };
        let mut visited = Vec::new();
        let mut warnings = Vec::new();
        Purpose::Browse(&mut warnings)
            .enumerate(keys(), "HKLM", UNINSTALL, |_, key| {
                visited.push(key);
                Ok(())
            })
            .unwrap();
        assert_eq!(visited, ["Visible"]);
        let message = format!(r"Cannot enumerate HKLM\{UNINSTALL}. fixture error");
        assert_eq!(warnings, [message.as_str()]);
        assert_eq!(
            Purpose::Verify.enumerate(keys(), "HKLM", UNINSTALL, |_, _| Ok(())),
            Err(message)
        );
    }

    fn with_registration(test: impl FnOnce(&RegKey)) {
        // The fixture is outside the uninstall inventory and never committed.
        let tx = winreg::transaction::Transaction::new().unwrap();
        let path = format!(
            r"Software\UnlatchTest-{}-{:p}",
            std::process::id(),
            tx.handle
        );
        let (key, _) = RegKey::predef(HKEY_CURRENT_USER)
            .create_subkey_transacted(path, &tx)
            .unwrap();
        test(&key);
        drop(key);
        tx.rollback().unwrap();
    }

    #[test]
    fn stale_repair_rejects_hidden_changed_or_managed_entries() {
        with_registration(|key| {
            key.set_value("DisplayName", &"Example").unwrap();
            key.set_value("UninstallString", &r#""C:\Example\fixture.exe" /remove"#)
                .unwrap();
            let p = entry(key, "Fixture".into(), true, false, &mut Purpose::Verify)
                .unwrap()
                .unwrap();
            assert!(stale_registration(key, &p));
            for flag in ["SystemComponent", "NoRemove", "WindowsInstaller"] {
                key.set_value(flag, &1u32).unwrap();
                assert!(!stale_registration(key, &p));
                key.set_value(flag, &"0").unwrap();
                assert!(!stale_registration(key, &p));
                key.delete_value(flag).unwrap();
            }
            for flag in [
                "QuietUninstallString",
                "ParentDisplayName",
                "ParentKeyName",
                "ReleaseType",
                "Publisher",
            ] {
                key.set_value(flag, &"Other").unwrap();
                assert!(!stale_registration(key, &p));
                key.delete_value(flag).unwrap();
            }
            assert!(stale_registration(key, &p));
        });
    }

    #[test]
    fn hidden_and_path_only_registrations_still_protect_installed_files() {
        with_registration(|key| {
            let read = |purpose: &mut Purpose<'_>| {
                entry(key, r"HKCU\Fixture".into(), true, false, purpose).unwrap()
            };
            let mut warnings = Vec::new();
            let mut browse = Purpose::Browse(&mut warnings);
            key.set_value("InstallLocation", &r"C:\Fixture").unwrap();
            assert!(read(&mut browse).is_none());
            let app = read(&mut Purpose::Verify).unwrap();
            assert!(!visible(&app));
            assert_eq!(app.name, "Fixture");
            assert_eq!(app.location, r"C:\Fixture");
            key.set_value("DisplayName", &"Example").unwrap();
            key.set_value("SystemComponent", &1u32).unwrap();
            assert!(read(&mut browse).is_none());
            assert!(warnings.is_empty());
            let app = read(&mut Purpose::Verify).unwrap();
            assert!(!visible(&app));
            assert_eq!(app.name, "Example");
        });
    }

    #[test]
    fn malformed_guard_fields_block_verification_but_allow_browsing() {
        with_registration(|key| {
            let read =
                |purpose: &mut Purpose<'_>| entry(key, "Fixture".into(), true, false, purpose);
            key.set_value("DisplayVersion", &123u32).unwrap();
            key.set_value("DisplayName", &"Example").unwrap();
            assert!(read(&mut Purpose::Verify).unwrap().is_some());
            for name in [
                "Publisher",
                "DisplayIcon",
                "UninstallString",
                "InstallLocation",
                "DisplayName",
            ] {
                key.set_value(name, &123u32).unwrap();
                let reason = read(&mut Purpose::Verify).unwrap_err();
                assert!(reason.contains(&format!(r"Fixture\{name}")));
                let mut warnings = Vec::new();
                let app = read(&mut Purpose::Browse(&mut warnings)).unwrap();
                assert_eq!(app.is_none(), name == "DisplayName");
                assert_eq!(warnings, [reason]);
                key.delete_value(name).unwrap();
            }
        });
    }

    #[test]
    #[ignore = "live Windows inventory may intentionally block incomplete reads"]
    fn checked_inventory_matches_visible_programs() {
        let mut checked = checked_list().unwrap();
        let total = checked.len();
        checked.retain(visible);
        println!("Verified {total} registrations, {} visible.", checked.len());
        assert!(checked == list().unwrap());
    }

    #[test]
    fn quiet_switches_only_apply_to_a_matching_msi_registration() {
        let mut p = Program {
            id: format!(r"HKCU\{PRODUCT}"),
            command: format!("msiexec /i {PRODUCT}"),
            ..Default::default()
        };
        assert!(
            batch_command(&p, true)
                .unwrap()
                .ends_with(" /quiet /norestart")
        );
        assert_eq!(batch_command(&p, false), preview(&p));
        p.id = "custom".into();
        assert_eq!(batch_command(&p, true), preview(&p));
        p.command = r"C:\Example\uninstall.exe /remove".into();
        assert_eq!(batch_command(&p, true), preview(&p));
    }
    #[test]
    fn preserves_exact_vendor_arguments() {
        let launch = parse(r#""C:\Program Files\R&D\remove.exe" /uninstall "a b""#).unwrap();
        assert_eq!(launch.exe, r"C:\Program Files\R&D\remove.exe");
        assert_eq!(launch.args, r#"/uninstall "a b""#);
        assert_eq!(parse(r"D:\Apps\remove.EXE").unwrap().args, "");
        let unquoted = parse(r"C:\Program Files\My App\remove.exe /uninstall").unwrap();
        assert_eq!(unquoted.exe, r"C:\Program Files\My App\remove.exe");
        assert_eq!(unquoted.args, "/uninstall");
    }

    #[test]
    fn normalizes_msi_maintenance_to_interactive_removal() {
        for cmd in [
            "MsiExec.exe /I",
            "msiexec /x ",
            r#""C:\Windows\System32\msiexec.exe" /X"#,
            r"C:\Windows\SysWOW64\msiexec.exe /uninstall ",
        ] {
            let launch = parse(&format!("{cmd}{PRODUCT}")).unwrap();
            assert_eq!(launch.exe, r"C:\Windows\System32\msiexec.exe");
            assert_eq!(launch.args, format!("/x {PRODUCT}"));
        }
    }

    #[test]
    fn rejects_msi_arguments_beyond_the_registered_product() {
        for cmd in [
            "msiexec /i C:\\other.msi".to_owned(),
            format!("msiexec /x {PRODUCT} /qn"),
            format!("msiexec /x {}", PRODUCT.replace('A', "Z")),
            format!("msiexec /x {}", PRODUCT.replace('A', "B")),
            format!(r"C:\Other\msiexec.exe /x {PRODUCT}"),
        ] {
            assert!(parse(&cmd).is_err(), "{cmd}");
        }
    }

    #[test]
    fn rejects_ambiguous_remote_and_script_commands() {
        for cmd in [
            "",
            "uninstall.exe",
            r"C:\Program.exe Files\uninstall.exe",
            r#""C:\Apps\uninstall.exe"/quiet"#,
            r#""D:\Apps\uninstall.exe"#,
            r"\\server\share\uninstall.exe",
            r"\\?\C:\Apps\uninstall.exe",
            r"C:\..\uninstall.exe",
            r"C:\file.dat:uninstall.exe",
            r"C:\Scripts\cmd.exe /c exit",
            r"C:\Tools\PowerShell.exe -File x",
            r"C:\Windows\System32\reg.exe",
            r"C:\Apps\uninstall.bat",
            "C:\\Apps\\uninstall.exe\0hidden",
            "C:\\Apps\\uninstall.exe\nhidden",
        ] {
            assert!(parse(cmd).is_err(), "{cmd}");
        }
    }

    #[test]
    fn tolerates_missing_or_malformed_dates() {
        assert_eq!(install_date("20240229"), "2024-02-29");
        for raw in [
            "",
            "abcdefgh",
            "é123456",
            "1é23456",
            "20241401",
            "20231200",
            "+0240229",
            "00000101",
            "2024011",
            "202401010",
            "2024-101",
            "20240001",
        ] {
            assert_eq!(install_date(raw), "", "{raw}");
        }
    }

    #[test]
    fn install_dates_respect_month_lengths_and_gregorian_leap_years() {
        for (raw, expected) in [
            ("00010101", "0001-01-01"),
            ("19000228", "1900-02-28"),
            ("20000229", "2000-02-29"),
            ("20260430", "2026-04-30"),
            ("20260731", "2026-07-31"),
            ("99991231", "9999-12-31"),
        ] {
            assert_eq!(install_date(raw), expected);
        }
        for raw in [
            "19000229", "21000229", "20230229", "20240230", "20260231", "20260431", "20260631",
            "20260931", "20261131", "20260132",
        ] {
            assert_eq!(install_date(raw), "", "{raw}");
        }
    }

    #[test]
    fn read_only_inventory_has_distinct_registration_identities() {
        let programs = list().unwrap();
        let mut seen = HashSet::new();
        for p in &programs {
            assert!(seen.insert(&p.id));
            assert!(!p.name.is_empty());
            assert!(p.id.starts_with(if p.per_user { r"HKCU\" } else { r"HKLM\" }));
            assert_eq!(p.is_32bit, p.id[5..].starts_with(WOW_UNINSTALL));
        }
    }
}
