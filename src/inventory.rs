//! Windows desktop registrations and interactive, user-confirmed uninstall.
use std::io;
use std::os::windows::fs::MetadataExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::Path;
use std::ptr;
use std::sync::atomic::{AtomicBool, Ordering};

use windows_sys::Win32::{
    Foundation::{ERROR_CANCELLED, ERROR_MORE_DATA, WAIT_OBJECT_0, WAIT_TIMEOUT},
    Storage::FileSystem::{FILE_ATTRIBUTE_REPARSE_POINT, GetBinaryTypeW, GetDriveTypeW},
    System::{
        Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize},
        Environment::ExpandEnvironmentStringsW,
        Registry::{REG_DWORD, REG_DWORD_BIG_ENDIAN, REG_EXPAND_SZ, REG_SZ, RegQueryValueExW},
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
        HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_QUERY_VALUE, KEY_READ, KEY_WOW64_32KEY,
        KEY_WOW64_64KEY,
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

// All field names here are short constants. Keep both the name and the common
// case value on the stack, including when an optional field is absent.
fn query_value(key: &RegKey, name: &str, words: &mut [u16]) -> io::Result<(u32, usize)> {
    let mut field = [0u16; 32];
    if name.len() >= field.len() || name.contains('\0') {
        return Err(io::Error::other("Invalid inventory field name."));
    }
    for (dest, unit) in field.iter_mut().zip(name.encode_utf16()) {
        *dest = unit;
    }
    let mut kind = 0;
    let mut bytes = std::mem::size_of_val(words) as u32;
    // SAFETY: the borrowed key stays open, field is NUL-terminated and the
    // byte count is the capacity of this writable, aligned UTF-16 buffer.
    let code = unsafe {
        RegQueryValueExW(
            key.raw_handle(),
            field.as_ptr(),
            ptr::null(),
            &mut kind,
            words.as_mut_ptr().cast(),
            &mut bytes,
        )
    };
    if code != 0 {
        return Err(io::Error::from_raw_os_error(code as i32));
    }
    Ok((kind, bytes as usize))
}

// Never substitute replacement characters into an executable path or let an
// embedded NUL hide arguments in the confirmation. Enforce the 64 KiB limit
// before allocating for an unusually long registry string.
fn string_value(key: &RegKey, name: &str) -> io::Result<String> {
    let mut small = [0u16; 256];
    let mut large;
    let mut words = &mut small[..];
    let (kind, bytes) = match query_value(key, name, words) {
        Ok(value) => value,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(String::new()),
        Err(e) if e.raw_os_error() == Some(ERROR_MORE_DATA as i32) => {
            large = vec![0u16; 32768];
            words = &mut large;
            // A previously present value disappearing on retry is a read failure.
            query_value(key, name, words)?
        }
        Err(e) => return Err(e),
    };
    if !matches!(kind, REG_SZ | REG_EXPAND_SZ) || !bytes.is_multiple_of(2) {
        return Err(io::Error::other("Invalid registry string type or length."));
    }
    let mut value = String::from_utf16(&words[..bytes / 2]).map_err(io::Error::other)?;
    value.truncate(value.trim_end_matches('\0').len());
    if value.contains('\0') {
        return Err(io::Error::other("Embedded NUL in a registry string."));
    }
    if value.len() != value.trim().len() {
        value = value.trim().to_owned();
    }
    if kind == REG_EXPAND_SZ || matches!(name, "InstallLocation" | "DisplayIcon") {
        expand(value)
    } else {
        Ok(value)
    }
}

fn number_value(key: &RegKey, name: &str) -> u32 {
    let mut words = [0u16; 2];
    match query_value(key, name, &mut words) {
        Ok((kind @ (REG_DWORD | REG_DWORD_BIG_ENDIAN), 4)) => {
            let n = u32::from(words[0]) | (u32::from(words[1]) << 16);
            if kind == REG_DWORD { n } else { n.swap_bytes() }
        }
        _ => 0,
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

// Each of two readers holds at most one batch of open registrations.
const OPEN_BATCH: usize = 256;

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

    fn enumerate<T>(
        &mut self,
        keys: impl Iterator<Item = io::Result<String>>,
        prefix: &str,
        physical: &str,
        mut open: impl FnMut(&str) -> io::Result<T>,
        mut visit: impl FnMut(&mut Self, String, T) -> Result<(), String>,
    ) -> Result<(), String> {
        for item in keys {
            let Some(name) = self.read(item, |e| {
                format!(r"Cannot enumerate {prefix}\{physical}. {e}")
            })?
            else {
                break;
            };
            let id = format!(r"{prefix}\{physical}\{name}");
            if let Some(key) = self.read(open(&name), |e| format!("Cannot read {id}. {e}"))? {
                visit(self, id, key)?;
            }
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
    let number = |name| number_value(key, name);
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
    // Read one machine view per lane. Group the smaller per-user roots
    // with the second view so merging preserves the original registry order.
    let (mut native, mut other) = std::thread::scope(|scope| {
        let (ready, wait) = std::sync::mpsc::sync_channel(0);
        let worker = std::thread::Builder::new().spawn_scoped(scope, move || {
            browse(&VIEWS[..1], || {
                let _ = ready.send(());
            })
        });
        let Ok(worker) = worker else {
            return Ok::<_, String>((browse(&VIEWS[..1], || {})?, browse(&VIEWS[1..], || {})?));
        };
        let other = browse(&VIEWS[1..], move || {
            let _ = wait.recv();
        });
        let native = worker
            .join()
            .map_err(|_| "Inventory worker stopped unexpectedly.".to_owned())??;
        Ok((native, other?))
    })?;
    native.warnings.append(&mut other.warnings);
    let opened = native.opened || other.opened;
    if !opened && !native.warnings.is_empty() {
        return Err(native.warnings.join("\n"));
    }
    native.programs.append(&mut other.programs);
    Ok((sorted(native.programs, opened)?, native.warnings))
}

fn browse(views: &[View], ready: impl FnOnce()) -> Result<Inventory, String> {
    let mut inventory = Inventory::default();
    let roots: Vec<_> = views.iter().map(|v| v.open()).collect();
    let mut pending = Pending::new(ready);
    for (&view, root) in views.iter().zip(&roots) {
        let parent = match root {
            Ok(Some(parent)) => parent,
            Ok(None) => continue,
            Err(e) => {
                pending.flush(&mut inventory)?;
                inventory.warnings.push(e.clone());
                continue;
            }
        };
        inventory.opened = true;
        for result in parent.enum_keys() {
            let name = match result {
                Ok(name) => name,
                Err(e) => {
                    pending.flush(&mut inventory)?;
                    inventory
                        .warnings
                        .push(format!("Cannot enumerate {}. {e}", view.id()));
                    break;
                }
            };
            pending.push(view, parent, name, &mut inventory)?;
        }
    }
    pending.flush(&mut inventory)?;
    Ok(inventory)
}

#[derive(Clone, Copy)]
struct View {
    per_user: bool,
    is_32bit: bool,
}

const MACHINE: View = View {
    per_user: false,
    is_32bit: false,
};
const MACHINE_32: View = View {
    per_user: false,
    is_32bit: true,
};
const VIEWS: [View; 4] = [
    MACHINE,
    MACHINE_32,
    View {
        per_user: true,
        is_32bit: false,
    },
    View {
        per_user: true,
        is_32bit: true,
    },
];

impl View {
    fn flags(self) -> u32 {
        if self.is_32bit && !self.per_user {
            KEY_WOW64_32KEY
        } else {
            KEY_WOW64_64KEY
        }
    }

    fn prefix(self) -> &'static str {
        if self.per_user { "HKCU" } else { "HKLM" }
    }

    fn physical(self) -> &'static str {
        if self.is_32bit {
            WOW_UNINSTALL
        } else {
            UNINSTALL
        }
    }

    fn id(self) -> String {
        format!(r"{}\{}", self.prefix(), self.physical())
    }

    fn open(self) -> Result<Option<RegKey>, String> {
        let hive = if self.per_user {
            HKEY_CURRENT_USER
        } else {
            HKEY_LOCAL_MACHINE
        };
        // HKCU\Software is shared between views. Its explicit WOW6432Node
        // path must be visited separately from the normal uninstall root.
        let path = if self.is_32bit && self.per_user {
            WOW_UNINSTALL
        } else {
            UNINSTALL
        };
        let root = RegKey::predef(hive).open_subkey_with_flags(path, KEY_READ | self.flags());
        optional(root).map_err(|e| format!("Cannot read {}. {e}", self.id()))
    }
}

#[derive(Default)]
struct Inventory {
    opened: bool,
    programs: Vec<Program>,
    warnings: Vec<String>,
}

fn sorted(mut programs: Vec<Program>, opened: bool) -> Result<Vec<Program>, String> {
    if !opened {
        return Err("Windows uninstall registrations could not be read.".into());
    }
    programs.sort_by_cached_key(|p| p.name.to_lowercase());
    Ok(programs)
}

/// Verification deliberately stays serial and reads each key immediately.
/// A partial inventory must never be used to infer that an app is gone.
pub fn checked_list() -> Result<Vec<Program>, String> {
    let mut programs = Vec::new();
    let mut opened = false;
    for view in VIEWS {
        let Some(root) = view.open()? else { continue };
        opened = true;
        Purpose::Verify.enumerate(
            root.enum_keys(),
            view.prefix(),
            view.physical(),
            |subkey| root.open_subkey_with_flags(subkey, KEY_QUERY_VALUE | view.flags()),
            |purpose, id, key| {
                if let Some(program) = entry(&key, id, view.per_user, view.is_32bit, purpose)? {
                    programs.push(program)
                }
                Ok(())
            },
        )?;
    }
    sorted(programs, opened)
}

type Registration = (View, String, io::Result<RegKey>);
struct Pending<'a, F> {
    keys: Vec<(View, &'a RegKey, String)>,
    ready: Option<F>,
}

impl<'a, F: FnOnce()> Pending<'a, F> {
    fn new(ready: F) -> Self {
        Self {
            keys: Vec::with_capacity(OPEN_BATCH),
            ready: Some(ready),
        }
    }

    fn push(
        &mut self,
        view: View,
        root: &'a RegKey,
        name: String,
        inventory: &mut Inventory,
    ) -> Result<(), String> {
        self.keys.push((view, root, name));
        if self.keys.len() == OPEN_BATCH {
            self.flush(inventory)?;
        }
        Ok(())
    }

    fn flush(&mut self, inventory: &mut Inventory) -> Result<(), String> {
        if self.keys.is_empty() {
            return Ok(());
        }
        // Both readers collect names before opening their first group. This
        // avoids a gap for thread startup in the middle of registry access.
        // An empty view drops its channel endpoint, releasing the other reader.
        if let Some(ready) = self.ready.take() {
            ready();
        }
        let batch = self
            .keys
            .drain(..)
            .map(|(view, root, name)| {
                let key = root.open_subkey_with_flags(&name, KEY_QUERY_VALUE | view.flags());
                (view, name, key)
            })
            .collect();
        read_batch(batch, inventory)
    }
}

fn read_entries(batch: Vec<Registration>, inventory: &mut Inventory) -> Result<(), String> {
    let mut purpose = Purpose::Browse(&mut inventory.warnings);
    for (view, name, handle) in batch {
        let id = format!(r"{}\{}\{name}", view.prefix(), view.physical());
        if let Some(key) = purpose.read(handle, |e| format!("Cannot read {id}. {e}"))?
            && let Some(program) = entry(&key, id, view.per_user, view.is_32bit, &mut purpose)?
        {
            inventory.programs.push(program);
        }
    }
    Ok(())
}

fn read_batch(mut batch: Vec<Registration>, inventory: &mut Inventory) -> Result<(), String> {
    if batch.len() < 80 {
        return read_entries(batch, inventory);
    }
    let mut tail = Some(batch.split_off(batch.len() / 2));
    let part = std::thread::scope(|scope| {
        let worker = std::thread::Builder::new().spawn_scoped(scope, || {
            let mut part = Inventory::default();
            read_entries(tail.take().unwrap(), &mut part)?;
            Ok::<_, String>(part)
        });
        read_entries(batch, inventory)?;
        match worker {
            Ok(worker) => worker
                .join()
                .map_err(|_| "Inventory worker stopped unexpectedly.".to_string())?
                .map(Some),
            Err(_) => Ok(None),
        }
    })?;
    if let Some(mut part) = part {
        inventory.warnings.append(&mut part.warnings);
        inventory.programs.append(&mut part.programs);
    } else if let Some(rest) = tail {
        read_entries(rest, inventory)?;
    }
    Ok(())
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

fn start(launch: Launch) -> Result<Option<OwnedHandle>, String> {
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
            return Ok(None);
        }
        // SEE_MASK_NOCLOSEPROCESS transfers ownership of this handle to us.
        Ok(Some(OwnedHandle::from_raw_handle(info.hProcess)))
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum LaunchStatus {
    Finished,
    Restart,
    /// Windows may still be running the vendor's process.
    Stopped,
}

/// Called only after confirmation. Only Err guarantees the launch failed.
/// Windows can accept an uninstall request without returning a process handle.
pub fn launch(program: &Program, quiet: bool) -> Result<Option<OwnedHandle>, String> {
    let system = system_directory()?;
    let mut launch = Launch::parse(program, &system)?;
    if quiet {
        quiet_msi(program, &system, &mut launch);
    }
    if !list()?.contains(program) {
        return Err("The registration changed. Refresh and review the program again.".into());
    }
    start(launch)
}

pub fn wait_for_exit(process: &OwnedHandle, stop: &AtomicBool) -> Result<LaunchStatus, String> {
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
        let handle = start(parse(&cmd).unwrap()).unwrap().unwrap();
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
            .enumerate(
                keys(),
                "HKLM",
                UNINSTALL,
                |name| Ok(name.to_owned()),
                |_, _, key| {
                    visited.push(key);
                    Ok(())
                },
            )
            .unwrap();
        assert_eq!(visited, ["Visible"]);
        let message = format!(r"Cannot enumerate HKLM\{UNINSTALL}. fixture error");
        assert_eq!(warnings, [message.as_str()]);
        assert_eq!(
            Purpose::Verify.enumerate(keys(), "HKLM", UNINSTALL, |_| Ok(()), |_, _, _| Ok(())),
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
    fn parallel_metadata_reports_read_failures_in_original_order() {
        let items: Vec<Registration> = (0..353)
            .map(|n| {
                (
                    VIEWS[n % 4],
                    format!("key{n}"),
                    Err(io::Error::other("denied")),
                )
            })
            .collect();
        let mut inventory = Inventory::default();
        read_batch(items, &mut inventory).unwrap();
        assert!(inventory.programs.is_empty());
        assert_eq!(
            inventory.warnings,
            (0..353)
                .map(|i| format!(r"Cannot read {}\key{i}. denied", VIEWS[i % 4].id()))
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn browsing_bounds_handles_and_preserves_order_across_batches() {
        let root = RegKey::predef(HKEY_CURRENT_USER);
        let started = std::cell::Cell::new(0);
        let mut pending = Pending::new(|| started.set(started.get() + 1));
        let mut inventory = Inventory::default();
        let count = OPEN_BATCH * 2 + 7;
        let fixture = |i| format!("UnlatchAbsentFixture-{}-{i}", std::process::id());
        for i in 0..count {
            let view = VIEWS[i % VIEWS.len()];
            pending
                .push(view, &root, fixture(i), &mut inventory)
                .unwrap();
            assert_eq!(pending.keys.len(), (i + 1) % OPEN_BATCH);
            assert_eq!(inventory.warnings.len() + pending.keys.len(), i + 1);
        }
        pending.flush(&mut inventory).unwrap();
        assert!(pending.keys.is_empty());
        assert_eq!(started.get(), 1);
        assert!(inventory.programs.is_empty());
        assert_eq!(inventory.warnings.len(), count);
        for (i, warning) in inventory.warnings.iter().enumerate() {
            let view = VIEWS[i % VIEWS.len()];
            assert!(warning.starts_with(&format!(r"Cannot read {}\{}. ", view.id(), fixture(i))));
        }
    }

    #[test]
    fn empty_reader_releases_its_peer_without_starting_a_batch() {
        let (sender, receiver) = std::sync::mpsc::sync_channel(0);
        let empty = browse(&[], move || {
            sender.try_send(()).unwrap();
        })
        .unwrap();
        assert!(!empty.opened);
        assert_eq!(
            receiver.try_recv(),
            Err(std::sync::mpsc::TryRecvError::Disconnected)
        );
    }

    #[test]
    fn denied_open_warns_in_order_and_verification_stops_immediately() {
        let keys = || ["A", "B", "C"].into_iter().map(|s| Ok(s.to_owned()));
        let open = |s: &str| match s {
            "A" | "C" => Err(io::Error::other("denied")),
            _ => Ok(()),
        };
        let mut visits = Vec::new();
        let mut warnings = Vec::new();
        Purpose::Browse(&mut warnings)
            .enumerate(keys(), "HKCU", UNINSTALL, open, |_, id, ()| {
                visits.push(id);
                Ok(())
            })
            .unwrap();
        assert_eq!(visits, [format!(r"HKCU\{UNINSTALL}\B")]);
        assert_eq!(
            warnings,
            ["A", "C"].map(|key| format!(r"Cannot read HKCU\{UNINSTALL}\{key}. denied"))
        );
        let error = Purpose::Verify
            .enumerate(
                keys(),
                "HKCU",
                UNINSTALL,
                |s| {
                    assert_eq!(s, "A");
                    open(s)
                },
                |_, _, ()| panic!("incomplete inventory"),
            )
            .unwrap_err();
        assert_eq!(error, warnings[0]);
    }

    #[test]
    fn registry_text_supports_long_unicode_and_rejects_malformed_data() {
        use winreg::{
            RegValue,
            enums::{REG_EXPAND_SZ, REG_SZ},
        };
        with_registration(|key| {
            let read = || string_value(key, "DisplayName");
            assert_eq!(read().unwrap(), "");
            for len in [254, 255, 256, 257, 32767] {
                let name = "α".repeat(len);
                key.set_value("DisplayName", &name).unwrap();
                assert_eq!(read().unwrap(), name);
            }
            key.set_value("DisplayName", &"x".repeat(32768)).unwrap();
            assert!(read().is_err());
            for bytes in [vec![65], vec![0, 216], vec![65, 0, 0, 0, 66, 0]] {
                key.set_raw_value(
                    "DisplayName",
                    &RegValue {
                        bytes,
                        vtype: REG_SZ,
                    },
                )
                .unwrap();
                assert!(read().is_err());
            }
            let bytes = |s: &str| wide(s).into_iter().flat_map(u16::to_le_bytes).collect();
            key.set_raw_value(
                "DisplayName",
                &RegValue {
                    bytes: bytes("  Test 💡 \0\0"),
                    vtype: REG_SZ,
                },
            )
            .unwrap();
            assert_eq!(read().unwrap(), "Test 💡");
            key.set_raw_value(
                "DisplayName",
                &RegValue {
                    bytes: bytes("%SystemRoot%"),
                    vtype: REG_EXPAND_SZ,
                },
            )
            .unwrap();
            assert_eq!(read().unwrap(), std::env::var("SystemRoot").unwrap());
        });
    }

    #[test]
    fn inventory_numbers_accept_both_dword_byte_orders_and_check_width() {
        use winreg::{
            RegValue,
            enums::{REG_DWORD, REG_DWORD_BIG_ENDIAN},
        };
        with_registration(|key| {
            let field = "EstimatedSize";
            let n = 0x12345678u32;
            for (vtype, bytes) in [
                (REG_DWORD, n.to_le_bytes()),
                (REG_DWORD_BIG_ENDIAN, n.to_be_bytes()),
            ] {
                key.set_raw_value(
                    field,
                    &RegValue {
                        bytes: bytes.to_vec(),
                        vtype,
                    },
                )
                .unwrap();
                assert_eq!(number_value(key, field), n);
            }
            for bytes in [vec![1, 2], vec![1, 2, 3, 4, 5]] {
                key.set_raw_value(
                    field,
                    &RegValue {
                        bytes,
                        vtype: REG_DWORD,
                    },
                )
                .unwrap();
                assert_eq!(number_value(key, field), 0);
            }
            key.set_value(field, &"999").unwrap();
            assert_eq!(number_value(key, field), 0);
        });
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
