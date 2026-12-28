# Contributing app detection rules

[apps.json](apps.json) maps Windows display names to exact folder names. Unlatch embeds this file when it builds. The scanner runs on demand and never downloads rules or runs code from them.

For example, a program listed as GitHub Desktop can also use a folder called GitHubDesktop.

```json
{"name":"GitHub Desktop","aliases":[],"folders":["GitHub Desktop","GitHubDesktop"]}
```

The **name** is the usual Windows display name. **aliases** lists alternate display names. **folders** lists individual directory names. Use the spelling shown by the application. Matching ignores ASCII case and a small set of architecture suffixes on display names.

## Submit a rule

1. Check the app on a clean profile. Record its version and the directory names it creates. Remove identifying details from any evidence you publish.
2. Edit [apps.json](apps.json) and use one object per application. A rule supports up to 16 aliases and 16 folders. Keep shared publishers, Windows names, profile folders, drive names, wildcards and path separators out of the lists. Each folder should map to one app.
3. Add a test covering the expected match and a similar name that should stay separate. See [the rule tests](../src/deep/rules.rs).
4. Run `cargo test --locked deep::` on Windows. In a pull request, describe the tested versions and include an example of a nearby unrelated folder.

The parser rejects unknown fields, duplicate mappings and unsafe names. Invalid data disables the bundled rules. Folder aliases are read-only discovery hints. Adding a mapping cannot grant a rule permission to move files.

## Understand a result

A **Possible** match can come from a folder or shortcut name alone. **Likely** indicates additional structure such as a matching publisher folder. **Strong** means the registered install location matches the directory. These labels describe evidence. Even a strong match can contain personal files or shared components.

The orphan scan looks for bundled names and direct cache folders in Local and Roaming AppData. It excludes detected desktop registrations, including hidden registrations. An unlisted folder may still belong to a portable app, Store app, or another user of that directory.

The simulation also checks conventional Chrome, Edge, Brave and Firefox profile locations, plus eligible registered installation directories below supported local roots. These additional matches remain read-only. The dependency map shows overlapping registrations and references. It cannot identify every library a program loads at runtime.

The privacy view estimates logical file sizes using names and directory structure. The summary counts cache subfolders once. The scanner limits each preview to 150,000 entries across locations and 48 levels. Inaccessible, linked and partial folders can affect the totals. The separate orphan search checks up to 4,096 entries and shows at most 256 candidates.

**Keep my data** permits review of individual direct Cache, Code Cache, GPUCache and cache2 folders without detected personal files. Check the preview before confirming. A name-based scan cannot identify every personal file. Turning this option off lets you review eligible whole folders.

Forced removal requires a verified broken per-user registration, a missing uninstaller inside the registered location, and an exact dedicated folder under the supported per-user roots. Try repairing or reinstalling first. A forced move leaves the listing, shortcuts and other components in place. Check **Windows tools → Broken entries** separately.

A move sends one folder to **Recovery**. It frees no disk space until you permanently delete that copy. Machine-wide files, shortcuts, registry keys and rule aliases are view-only in the deep scan. Existing registry cleanup and backup controls are available under **Leftovers**.
