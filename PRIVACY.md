# Unlatch Privacy Policy

**Last updated:** 2 January 2027

Unlatch is an independent, open-source Windows desktop uninstaller maintained by MoncefAfif. This policy covers the official Windows desktop application, including v0.3.1 (the version submitted to WinGet) and v0.13.0. Features described below are available only in versions that include them.

## 1. Information accessed and purposes

Unlatch runs on your computer under your Windows account. Its core functionality does not require an online account or send usage telemetry.

To identify installed desktop applications and possible leftovers, Unlatch reads Windows app registration information such as application names, publishers, versions, installation locations, uninstall commands, and relevant file and registry metadata. When you review a cleanup, it examines matching folders and registry keys. These can contain personal information, including Windows user names in paths, application settings, saved data or other information created by an installed application.

In v0.3.1, Unlatch accesses the desktop application inventory, matching Local and Roaming AppData folders, and selected registry trees. The later releases, including v0.13.0, offer broader optional scans and read-only views, such as startup entries, package registrations and installed browser extension metadata. The browser extension viewer reads extension manifests and related metadata, rather than browser history, cookies or saved passwords.

The install monitor can capture changes in installed-app registrations, relevant AppData folders and Windows software registry branches. A live recording can capture file and registry change notifications, paths, names, event details and timestamps within selected or supported locations. These changes may be caused by other programs, not just the app you are investigating. Monitoring runs only while Unlatch is open.

## 2. Local storage and protection

When you confirm moving selected files to Recovery, Unlatch retains the files and recovery metadata locally in `%LOCALAPPDATA%\Unlatch\Quarantine`. The files are moved, not uploaded or independently encrypted by Unlatch; the recovery metadata can contain original paths, names and other file details. When you confirm backing up and removing a registry key, Unlatch saves the selected tree, including subkeys and typed registry values, under `%LOCALAPPDATA%\Unlatch\RegistryBackups`. These backups are encrypted with Windows Data Protection API (DPAPI) for the current Windows user. They can contain sensitive application data.

In v0.13.0, where applicable, other per-user records are stored locally under `%LOCALAPPDATA%\Unlatch` and encrypted using Windows DPAPI. These include:

- Cleanup history (app, action, time, details such as paths, outcome and errors; not raw registry values or uninstall commands).
- Install-monitor snapshots, named comparison sessions, and live recordings you choose to save.
- Pending scan checkpoints, saved uninstall queues, latest batch results and scan summaries, including app identities, folder paths, registry key names and warnings where relevant.
- Preferences, app protections and exclusions, favorites, groups, display settings, and disk-space cleanup totals.

If you choose to save portable appearance settings, `Unlatch.settings.json` beside the executable contains the theme and language, rather than your per-user cleanup records. Reports, exports and copied text are not automatically encrypted by Unlatch. Keep them private if they contain identifying information.

## 3. Internet access and sharing

The v0.3.1 application does not include the later automatic update-check feature. In the documented v0.13.0 release, update checks are off by default. Selecting **Check now** or enabling the optional startup check sends an HTTPS request to GitHub for public release metadata. The request identifies the application through its user agent and the requested release endpoint; it does not upload your local app inventory, scans, registry backups, history, or personal files. GitHub and network providers may receive ordinary connection information, including your IP address. See [GitHub's privacy statement](https://docs.github.com/en/site-policy/privacy-policies/github-general-privacy-statement). You can turn startup checks off in Settings. The unsigned v0.13.0 release requires manual update installation.

You can choose to export local reports or inventory, snapshots and recordings to files, or copy diagnostic text. Some exports hide names or details by default; review the preview and any exported content before sharing it. The bug-report feature prepares text locally and can open the GitHub issue form; you decide whether to paste or submit that information. Opening project links, downloading releases or sharing reports with GitHub, Discord or others uses their respective services and privacy practices.

Unlatch does not automatically send your cleanup records or personal files to the project maintainer. Vendor uninstallers and other Windows tools you choose to run operate independently and may have their own privacy practices.

## 4. Retention and your choices

Quarantined files and registry backups do not expire automatically. You can review and restore supported items in Recovery, and permanently delete quarantined files only when you no longer need them. Registry backups are retained even after restoration. Preserve access to your original Windows account for DPAPI-protected recovery.

In v0.13.0, cleanup history is bounded to 200 entries and can be erased with **History → Clear history**. Named monitor sessions retain their baseline and up to eight follow-up readings, with limits on storage; saved recordings have separate limits and can be removed through the recording controls. You can clear saved snapshots, dismiss pending scans, forget saved queues or batch results, and manage local settings, exclusions and saved app groups through the corresponding features. Other local state may remain until changed or removed.

Deleting the portable executable alone does not delete the local recovery data or settings. Before removing any remaining Unlatch data from your Windows profile, close the application, review outstanding recovery items and save anything you still need. Deleting a recovery copy can permanently remove your ability to restore it. You control any copies of exports you have saved or shared.

## 5. Questions and changes

For questions about this policy or how the application handles information, contact the project through [Unlatch's GitHub Issues](https://github.com/MoncefAfif/Unlatch/issues). Issues are public: do not include private paths, account details, passwords, or raw registry backups. Describe sensitive concerns without exposing the underlying data.

This policy will be updated when relevant data practices change. The current policy is maintained in the project's public repository.

[Source code](https://github.com/MoncefAfif/Unlatch) · [v0.3.1 source](https://github.com/MoncefAfif/Unlatch/tree/v0.3.1) · [v0.13.0 source](https://github.com/MoncefAfif/Unlatch/tree/v0.13.0)
