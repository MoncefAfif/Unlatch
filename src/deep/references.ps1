# Read-only inventory for the explicit System references check. Never return
# command arguments, task triggers, unselected variables or registry objects.
$items = [Collections.Generic.List[object]]::new()
$partial = [Collections.Generic.List[string]]::new()
function Add-Reference($source, [string]$name, [string]$path) {
    if (!$path -or !$name) { return }
    if ($name.Length -gt 260 -or $path.Length -gt 1024 -or $items.Count -ge 4096) {
        if (!$partial.Contains($source)) { $partial.Add($source) }
        return
    }
    $items.Add([pscustomobject]@{ source=$source; name=$name; path=$path })
}
try {
    Get-CimInstance -ClassName Win32_Service -Property Name,PathName -Filter "State='Stopped' AND ServiceType='Own Process'" -OperationTimeoutSec 15 -ErrorAction Stop | ForEach-Object {
        # An unquoted command containing spaces has an ambiguous executable.
        if ($_.PathName -match '^\s*(?:"([^"]+\.exe)"|([^"\s]+\.exe))(?:\s|$)') {
            Add-Reference 'Service' $_.Name ($Matches[1] + $Matches[2])
        }
    }
} catch { $partial.Add('Service') }
try {
    Get-ScheduledTask -ErrorAction Stop | ForEach-Object {
        if ($_.TaskPath -notlike '\Microsoft\*' -and $_.State -ne 'Running') {
            $name = $_.TaskPath + $_.TaskName
            foreach ($action in $_.Actions) {
                if ($action.Execute) {
                    Add-Reference 'Task' $name $action.Execute
                }
            }
        }
    }
} catch { $partial.Add('Task') }
function Read-PathVariables($source, $hive, $branch) {
    $key = $null
    try {
        $key = $hive.OpenSubKey($branch, $false)
        if (!$key) { return }
        foreach ($name in $key.GetValueNames()) {
            if ($name -notmatch '^(PATH|[A-Z0-9_]+_(HOME|ROOT|DIR))$') { continue }
            if ($key.GetValueKind($name) -notin 'String','ExpandString') { continue }
            $value = $key.GetValue($name, $null, [Microsoft.Win32.RegistryValueOptions]::DoNotExpandEnvironmentNames)
            if ($name -eq 'PATH') {
                foreach ($entry in ($value -split ';')) {
                    Add-Reference $source $name $entry
                }
            } else {
                Add-Reference $source $name $value
            }
        }
    } catch { $partial.Add($source) }
    finally { if ($key) { $key.Dispose() } }
}
Read-PathVariables 'User' ([Microsoft.Win32.Registry]::CurrentUser) 'Environment'
Read-PathVariables 'Machine' ([Microsoft.Win32.Registry]::LocalMachine) 'SYSTEM\CurrentControlSet\Control\Session Manager\Environment'
ConvertTo-Json -InputObject @{items=$items.ToArray();partial=$partial.ToArray()} -Compress -Depth 4
