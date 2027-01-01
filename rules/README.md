# Contributing app detection rules

Version 0.13.0 indexes **591 apps, 45 aliases and 598 folder names**. The original catalog and [470 additional rules](windows.md) pass through one parser. Collisions across the two sources invalidate the catalog. The test suite checks every rule against a similarly named neighbor.

The [Windows supplement](windows.json) and [isolated layout fixtures](layouts.json) are adapted from Winapp2 under [CC BY-SA 4.0](https://creativecommons.org/licenses/by-sa/4.0/). See [attribution and reference lines](windows.md). Contribute independently verified new rules to the original catalog.

[apps.json](apps.json) maps Windows display names to exact folder names. Unlatch embeds this file when it builds. The scanner runs on demand and never downloads rules or runs code from them.

Version 0.9.0 covers **121 apps**, 33 alternate display names and 128 directory names. The [folder reference table](evidence.md) lists the source for each spelling and explains the limits of the evidence. It includes desktop app profiles, install directories and earlier releases. It does not imply that all 121 products have been installed and removed in a lab.

For example, a program listed as GitHub Desktop can also use a folder called GitHubDesktop.

```json
{"name":"GitHub Desktop","aliases":[],"folders":["GitHub Desktop","GitHubDesktop"]}
```

The **name** is the usual Windows display name. **aliases** lists alternate display names. **folders** lists individual directory names. Use the spelling shown by the application. Matching ignores ASCII case and strips the exact suffixes ` (x64)`, ` (x86)`, ` (64-bit)` and ` (32-bit)` from incoming display names. Leave those suffixes out of the catalog. A display name, alias and folder can share a spelling only within the same rule.

## Validate the catalog

Run `cargo test --locked deep::rules::` on Windows. The tests look up every display name and alias, exercise the architecture variants, and reject similar names. They create a temporary directory for each exact folder name and a similarly named neighbor, then run the real orphan folder discovery code. Protected folders with a cache must stay out of the results. A separate example checks that an unknown folder with a cache stays distinguishable from a rule match.

## Submit a rule

1. Check the app on a clean profile. Record its version and the directory names it creates. Remove identifying details from any evidence you publish.
2. Edit [apps.json](apps.json) and use one object per application. A rule supports up to 16 aliases and 16 folders. Keep shared publishers, Windows names, profile folders, drive names, wildcards and path separators out of the lists. Each folder should map to one app.
3. Add an entry to [the folder reference table](evidence.md) and include a test for any unusual spelling or similar product that should stay separate. The [rule tests](../src/deep/rules.rs) exercise new mappings automatically.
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
