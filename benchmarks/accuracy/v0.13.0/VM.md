# Testing cleanup after real Windows installations

Use this procedure for a separate real-app study. Keep its results separate from tests that create sample directory layouts. The CSV header below is a blank template.

## Prepare a disposable VM

1. Start with a patched Windows x64 virtual machine and a fresh local user. Disconnect host folders, synced drives and shared clipboard. Keep Windows protections enabled. Use only fictional documents and test accounts.
2. Download the [v0.13.0 release](https://github.com/MoncefAfif/Unlatch/releases/tag/v0.13.0). Check the executable’s SHA-256 against the release checksum. Record the Windows build, filesystem, account permissions, VM settings and Unlatch hash. Save a clean VM checkpoint.
3. Declare the app list before testing. Include browsers, launchers, utilities, developer tools and both per-user and machine installations. For a 50-app study, count distinct products and list versions, retries and exclusions separately. Use official installers under their applicable terms. Record the source, version, hash, installation scope and chosen options.
4. Revert to the clean checkpoint for every app and repetition. Test one app per VM run. Record the same idle interval at every capture, for example 60 seconds after closing a program or completing a requested restart.

## Establish an independent reference

Take before-and-after inventories with a tool independent of Unlatch. Record the tool version and captures locally. Include Local and Roaming AppData, ProgramData, installation folders, shortcuts, temporary folders and both registry views under user and machine Software keys. Record relative names, file lengths and SHA-256 hashes, plus registry paths, value names, types and data. Mark unreadable areas explicitly.

| Capture | Action |
| --- | --- |
| A | Record the clean state. Repeat after an idle interval to identify background changes. |
| B | Install the app, launch it, change one setting and create a fictional document or save. Close the app. Record its exact Windows display name. |
| C | Run the vendor uninstaller with recorded options. Complete any requested restart. Capture the remaining state before running either Unlatch scan. |

Compare B and C with A. Use installer logs, documented locations or a repeat installation to confirm ownership. Label each remaining root as app-owned, shared, personal, unrelated or uncertain. Flag personal files within app folders independently. Record anything the vendor already removed. Freeze this reference before inspecting Unlatch results.

Add a similarly named unrelated folder and registry key with unique markers, plus a protected test path beneath a candidate folder where available. Record their hashes or typed values separately. Keep these injected items out of the real-app target count. Save a post-uninstall checkpoint.

## Measure detection and protection

Run both read-only commands from the verified release folder, substituting the recorded display name. Retain the JSON privately.

~~~powershell
.\Unlatch.exe --scan "Exact display name"
.\Unlatch.exe --deep-scan "Exact display name"
~~~

- Score each mode separately. Count one match per distinct reference root and registry view. Count child caches separately only when specifically testing caches. Record partial matches and review-only items.
- Report confirmed targets found, missed targets, unrelated matches and uncertain results. Record inaccessible locations and warnings. For each mode, publish the eligible scope and list confirmed leftovers outside it.
- Calculate recall as found divided by confirmed in-scope targets. Calculate precision as confirmed matches divided by confirmed plus unrelated matches. Use N/A for a zero denominator. Report shared and personal items offered for cleanup separately.
- In the desktop app, enable **Keep my data** and add the protected path under **Permanent exclusions**. Verify that a protected child prevents moving its parent. Check whether decoys were displayed, selectable or changed. Stop if an operation includes anything outside the reviewed test selection.

## Verify recovery and disk space

1. On a fresh copy of the post-uninstall checkpoint, record a manifest of the exact test selection. Move only confirmed disposable folders into Recovery. For an eligible test key, verify the backup before removal. Record skipped items, failures and remaining roots.
2. Save another checkpoint. Restore the selection. Compare every original path, file hash and registry value type and data with the manifest. Count a fully restored root only when every expected item matches. Verify all protected, personal and unrelated markers again.
3. Revert to the checkpoint containing the backups. Use a separate deletion trial for disposable folder copies only. Measure available bytes on the same guest volume immediately before deletion and after the fixed idle interval. Record the signed difference and a same-duration idle control. Record logical bytes once per selected tree, excluding nested duplicates. Quarantining files alone earns no reclaimed-space credit.
4. Revert the VM. Publish only sanitized aggregate counts and reproducible settings. Remove user names, raw paths, identifiers, registry contents and document names from shared evidence.

## CSV template

Use one row per app, repetition, mode and trial. Keep detection, restore and deletion rows separate so the same recovery or disk measurement is never counted twice. Leave unmeasured fields blank and explain incomplete runs.

~~~csv
run_id,app,version,installer_sha256,windows_build,unlatch_sha256,scope,mode,trial,confirmed_roots,found_roots,missed_roots,unrelated_matches,uncertain_matches,out_of_scope_roots,decoys_total,decoys_reported,decoys_changed,protected_changed,personal_changed,roots_left,restore_attempted,restore_verified,logical_bytes,free_before,free_after,observed_delta,idle_delta,warnings,notes
~~~
