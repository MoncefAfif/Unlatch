//! Optional Windows PowerShell 5.1 cmdlets, using only static commands. Paths
//! and package identifiers never enter the script or PowerShell command line.
use super::paths;
use crate::inventory::{self, Program};
use serde::Deserialize;
use std::{
    os::windows::process::CommandExt,
    path::Path,
    process::{Command, Stdio},
};

pub(crate) fn run(script: &str, target: &str, family: &str) -> Result<String, String> {
    let system = inventory::system_directory()?;
    let home = Path::new(&system).join(r"WindowsPowerShell\v1.0");
    let modules = home.join("Modules");
    let init = r#"
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
$WarningPreference = 'SilentlyContinue'
$env:PSModulePath = [IO.Path]::Combine($PSHOME,'Modules')
[Console]::OutputEncoding = [Text.UTF8Encoding]::new($false)
"#;
    let out = Command::new(home.join("powershell.exe"))
        .creation_flags(0x08000000) // CREATE_NO_WINDOW
        .current_dir(&system)
        .env("PSModulePath", modules)
        .env("UNLATCH_TARGET", target)
        .env("UNLATCH_FAMILY", family)
        .stdin(Stdio::null())
        .args(["-NoLogo", "-NoProfile", "-NonInteractive", "-Command"])
        .arg(format!("{init}\n{script}"))
        .output()
        .map_err(|e| format!("Windows PowerShell is unavailable. {e}"))?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        let detail = stderr.lines().take(3).collect::<Vec<_>>().join(" ");
        return Err(format!(
            "Windows could not complete this request. {}",
            detail.chars().take(350).collect::<String>()
        ));
    }
    String::from_utf8(out.stdout)
        .map(|s| s.trim().to_owned())
        .map_err(|_| "Invalid Windows response.".into())
}

// Microsoft publishes Store-signed components alongside regular applications.
// Permit only known end-user apps in its namespaces. Require a visible app in
// the manifest, not just a registered package, in every namespace.
const FILTER: &str = r#"
function Get-UnlatchApps {
    $consumer = '^(Microsoft\.(MicrosoftStickyNotes|Whiteboard|WindowsCalculator|WindowsNotepad|Paint|Windows\.Photos|WindowsCamera|WindowsSoundRecorder|WindowsAlarms|ScreenSketch|BingWeather|BingNews|WindowsMaps|Todos|MicrosoftSolitaireCollection|ZuneMusic|ZuneVideo|OutlookForWindows|MicrosoftOfficeHub|People|YourPhone|GamingApp|WindowsFeedbackHub|WindowsTerminal|WindowsScan|WindowsReadingList|SkypeApp|PowerAutomateDesktop)|MicrosoftCorporationII\.(QuickAssist|WindowsHDRCalibration))$'
    Get-AppxPackage -PackageTypeFilter Main -ErrorAction Stop | Where-Object {
        $_.SignatureKind -eq 'Store' -and $_.Status -eq 'Ok' -and
        $_.NonRemovable -eq $false -and $_.IsFramework -eq $false -and
        $_.IsBundle -eq $false -and $_.IsResourcePackage -eq $false -and
        $_.IsDevelopmentMode -eq $false -and $_.IsPartiallyStaged -eq $false -and
        ($_.Name -notmatch '^(Microsoft|Windows)' -or $_.Name -match $consumer)
    } | ForEach-Object {
        $pkg = $_
        $manifest = Get-AppxPackageManifest -Package $pkg.PackageFullName -ErrorAction Stop
        $visible = @($manifest.Package.Applications.Application | Where-Object {
            $_.Id -and $_.VisualElements -and $_.VisualElements.AppListEntry -ne 'none'
        })
        if ($visible.Count -gt 0) { $pkg }
    }
}
"#;
const LIST: &str = r#"
$apps = @(Get-UnlatchApps | ForEach-Object {
    [pscustomobject]@{ name=$_.Name; version=[string]$_.Version; full=$_.PackageFullName; family=$_.PackageFamilyName }
})
ConvertTo-Json -InputObject $apps -Compress
"#;
const REMOVE: &str = r#"
$found = @(Get-UnlatchApps | Where-Object {
    $_.PackageFullName -ceq $env:UNLATCH_TARGET -and $_.PackageFamilyName -ceq $env:UNLATCH_FAMILY
})
if ($found.Count -ne 1) { throw 'The package changed or is protected. Refresh Store apps.' }
Remove-AppxPackage -Package $found[0].PackageFullName -ErrorAction Stop
$remaining = @(Get-AppxPackage -PackageTypeFilter Main -ErrorAction Stop | Where-Object {
    $_.PackageFamilyName -ceq $env:UNLATCH_FAMILY
})
if ($remaining.Count -ne 0) { throw 'The app is still registered for this user. Refresh Store apps.' }
'removed'
"#;

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub(super) struct Package {
    pub name: String,
    pub version: String,
    pub full: String,
    pub family: String,
}

impl Package {
    fn valid(&self) -> bool {
        let Some((name, publisher)) = self.family.rsplit_once('_') else {
            return false;
        };
        let fields = self.full.split('_').collect::<Vec<_>>();
        self.full.len() <= 256
            && self
                .full
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b".-_".contains(&b))
            && !self.name.is_empty()
            && name == self.name
            && !publisher.is_empty()
            && fields.len() == 5
            && fields[0] == name
            && fields[1] == self.version
            && !self.version.is_empty()
            && !fields[2].is_empty()
            && fields[4] == publisher
    }
}

pub(super) fn packages() -> Result<Vec<Package>, String> {
    let json = run(&format!("{FILTER}{LIST}"), "", "")?;
    let mut apps: Vec<Package> =
        serde_json::from_str(&json).map_err(|_| "Invalid package list.")?;
    if !apps.iter().all(Package::valid) {
        return Err("Unexpected package identity.".into());
    }
    apps.sort_unstable_by_key(|p| p.name.to_ascii_lowercase());
    Ok(apps)
}

pub(super) fn remove(app: &Package) -> Result<(), String> {
    if !app.valid() {
        return Err("Unexpected package identity.".into());
    }
    if run(&format!("{FILTER}{REMOVE}"), &app.full, &app.family)? != "removed" {
        return Err("Could not verify the package removal. Refresh Store apps.".into());
    }
    Ok(())
}

const SIGNATURE: &str = r#"
$signature = Get-AuthenticodeSignature -LiteralPath $env:UNLATCH_TARGET -ErrorAction Stop
[pscustomobject]@{ status=[string]$signature.Status; publisher=[string]$signature.SignerCertificate.Subject } | ConvertTo-Json -Compress
"#;
#[derive(Deserialize)]
pub(super) struct Signature {
    pub status: String,
    pub publisher: String,
}

fn check_file(path: &Path) -> Result<Signature, String> {
    let _guard = paths::pin(path).map_err(|e| e.to_string())?;
    let response = run(SIGNATURE, path.to_str().ok_or("Invalid path.")?, "")?;
    serde_json::from_str(&response).map_err(|_| "Invalid signature response.".into())
}

pub(super) fn signature(app: &Program) -> Result<Signature, String> {
    if !inventory::checked_list()?.contains(app) {
        return Err("The registration changed. Refresh Installed apps.".into());
    }
    check_file(Path::new(&inventory::executable(app)?))
}

const RESTORE_POINT: &str = r#"
$label = 'Unlatch ' + [Guid]::NewGuid().ToString('N')
Checkpoint-Computer -Description $label -RestorePointType APPLICATION_UNINSTALL -ErrorAction Stop -WarningAction Stop
$points = @(Get-ComputerRestorePoint -ErrorAction Stop | Where-Object { $_.Description -ceq $label })
if ($points.Count -ne 1) { throw 'Windows did not confirm a new restore point.' }
$label
"#;
pub(super) fn restore_point() -> Result<String, String> {
    let label=run(RESTORE_POINT,"","").map_err(|e|format!("Could not verify a new restore point. Check System Protection and administrator permissions. Windows may limit creation to one point in 24 hours. {e}"))?;
    if !label
        .strip_prefix("Unlatch ")
        .is_some_and(|s| s.len() == 32 && s.bytes().all(|b| b.is_ascii_hexdigit()))
    {
        return Err("Windows did not confirm a new restore point.".into());
    }
    Ok(label)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "Creates a disposable Windows shortcut to an empty fixture"]
    fn reads_a_windows_generated_local_shortcut_without_launching_it() {
        let dir = std::env::temp_dir().join(format!(
            "Unlatch lnk {}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir(&dir).unwrap();
        let exe = dir.join("Local file.exe");
        let link = dir.join("Test.lnk");
        std::fs::File::create_new(&exe).unwrap();
        let saved = run(
            r#"
$fixture=(New-Object -ComObject WScript.Shell).CreateShortcut($env:UNLATCH_FAMILY)
$fixture.TargetPath=$env:UNLATCH_TARGET
$fixture.Arguments='--ignored'
$fixture.Save()
"#,
            exe.to_str().unwrap(),
            link.to_str().unwrap(),
        );
        let target = paths::exe_from_drop(&link);
        let _ = std::fs::remove_file(&link);
        std::fs::remove_file(&exe).unwrap();
        std::fs::remove_dir(&dir).unwrap();
        saved.unwrap();
        assert!(
            target
                .unwrap()
                .as_os_str()
                .eq_ignore_ascii_case(exe.as_os_str())
        );
    }

    #[test]
    #[ignore = "Runs Windows PowerShell with synthetic in-memory package commands"]
    fn store_removal_revalidates_and_verifies_without_invoking_appx() {
        let test_script = format!("{FILTER}{REMOVE}").replace("AppxPackage", "UnlatchFixture");
        assert!(!test_script.contains("AppxPackage"));
        let fixtures = r#"
$script:didRemove = $false
function Get-UnlatchFixture {
    if ($script:didRemove) { return }
    [pscustomobject]@{
        SignatureKind='Store'; Status='Ok'; IsFramework=$false; NonRemovable=$false
        IsBundle=$false; IsResourcePackage=$false; IsDevelopmentMode=$false; IsPartiallyStaged=$false
        Name='Example'; PackageFullName='Example_1.0_x64__pub'; PackageFamilyName='Example_pub'
    }
}
function Get-UnlatchFixtureManifest {
    [pscustomobject]@{ Package=@{ Applications=@{ Application=@{ Id='App'; VisualElements=@{AppListEntry='default'} } } } }
}
function Remove-UnlatchFixture {
    param([string] $Package)
    if ($Package -ne 'Example_1.0_x64__pub') { throw 'Unexpected package' }
    $script:didRemove = $true
}
"#;
        let try_remove =
            |mock: &str, full: &str| run(&format!("{mock}\n{test_script}"), full, "Example_pub");
        let expected = "Example_1.0_x64__pub";
        assert_eq!(try_remove(fixtures, expected).unwrap(), "removed");
        assert!(try_remove(fixtures, "Example_0.9_x64__pub").is_err());
        assert!(
            try_remove(
                &fixtures.replace("NonRemovable=$false", "NonRemovable=$true"),
                expected
            )
            .is_err()
        );
        assert!(
            try_remove(
                &fixtures.replace("IsFramework=$false", "IsFramework=$true"),
                expected
            )
            .is_err()
        );
        assert!(
            try_remove(
                &fixtures.replace("didRemove = $true", "didRemove = $false"),
                expected
            )
            .is_err()
        );
    }

    #[test]
    #[ignore = "Runs Windows PowerShell with synthetic in-memory restore points"]
    fn refuses_unverified_restore_point_without_running_checkpoint_computer() {
        let test_script = RESTORE_POINT
            .replace("Checkpoint-Computer", "New-UnlatchFixture")
            .replace("Get-ComputerRestorePoint", "Get-UnlatchFixture");
        assert!(!test_script.contains("Checkpoint-Computer"));
        let fixtures = r#"
function New-UnlatchFixture {
    param([string] $Description)
    $script:stored = $Description
}
function Get-UnlatchFixture {
    [pscustomobject]@{ Description=$script:stored }
}
"#;
        let check = |mock: &str| run(&format!("{mock}\n{test_script}"), "", "");
        assert!(check(fixtures).unwrap().starts_with("Unlatch "));
        assert!(check(&fixtures.replace("=$script:stored", "='Old point'")).is_err());
    }

    #[test]
    fn malformed_or_inconsistent_identity_is_rejected() {
        let mut p = Package {
            name: "Test".into(),
            version: "1.0.1.0".into(),
            family: "Test_pub".into(),
            full: "Test_1.0.1.0_x64__pub".into(),
        };
        assert!(p.valid());
        p.family = "Test_other".into();
        assert!(!p.valid());
        p.family = "Test_pub".into();
        p.full = "Test_1.0.1.0_x64*__pub".into();
        assert!(!p.valid());
        p.full = "Test_1.0.2.0_x64__pub".into();
        assert!(!p.valid());
    }

    #[test]
    #[ignore = "Read-only Windows PowerShell package inventory"]
    fn store_inventory_returns_consistent_identities() {
        let entries = packages().unwrap();
        println!("{} eligible apps", entries.len());
        assert!(entries.iter().all(|p| p.valid()
            && !matches!(
                p.name.as_str(),
                "Microsoft.WindowsStore"
                    | "Microsoft.DesktopAppInstaller"
                    | "Microsoft.StorePurchaseApp"
            )));
    }

    #[test]
    #[ignore = "Checks Authenticode on the installed Windows PowerShell binary"]
    fn signature_reports_os_publisher() {
        let exe = Path::new(&inventory::system_directory().unwrap())
            .join(r"WindowsPowerShell\v1.0\powershell.exe");
        let sig = check_file(&exe).unwrap();
        assert_eq!(sig.status, "Valid");
        assert!(sig.publisher.contains("Microsoft"));
    }
}
