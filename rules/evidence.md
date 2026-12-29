# Windows app folder references

This list covers the 121 bundled rules in Unlatch 0.9.0. It records where to check each directory spelling. Follow the links in the same order as the folder names. The [catalog](apps.json) also lists alternative display names.

A reference may describe a profile, an install root, local state, or an older desktop release. Windows Store builds, portable copies and custom locations can differ. Unlatch checks a fixed set of roots and never runs commands from these references. A matching name alone cannot establish who owns the data.

## Reading the evidence

Links marked **W** include the line number in the [Winapp2 community catalog, version 261121](https://github.com/MoscaDotTo/Winapp2/blob/f967330a5cf0e701954fb51726e85722d0d36487/Winapp2.ini). We used that catalog to check individual Windows directory spellings. Credit goes to the [Winapp2 contributors](https://github.com/MoscaDotTo/Winapp2/graphs/contributors). Their catalog is available under [CC BY-SA 4.0](https://creativecommons.org/licenses/by-sa/4.0/). Unlatch includes no third-party cleanup commands, file patterns or removal instructions.

The [automated tests](../src/deep/rules.rs) check names and aliases, architecture suffixes, close nonmatches, ambiguous entries and protected names. They also exercise orphan discovery with temporary directories. These tests use synthetic data. We have not run a full install and uninstall cycle for each product.

| Windows app | Folder name | Reference |
| --- | --- | --- |
| 7-Zip | `7-Zip` | [7-Zip FAQ](https://www.7-zip.org/faq.html) |
| AIMP | `AIMP` | [W 3672](https://github.com/MoscaDotTo/Winapp2/blob/f967330a5cf0e701954fb51726e85722d0d36487/Winapp2.ini#L3672) |
| AnyDesk | `AnyDesk` | [W 4438](https://github.com/MoscaDotTo/Winapp2/blob/f967330a5cf0e701954fb51726e85722d0d36487/Winapp2.ini#L4438) |
| Arduino IDE | `Arduino IDE`, `arduino-ide` | [W 5156](https://github.com/MoscaDotTo/Winapp2/blob/f967330a5cf0e701954fb51726e85722d0d36487/Winapp2.ini#L5156), [W 5159](https://github.com/MoscaDotTo/Winapp2/blob/f967330a5cf0e701954fb51726e85722d0d36487/Winapp2.ini#L5159) |
| Audacity | `audacity` | [W 6318](https://github.com/MoscaDotTo/Winapp2/blob/f967330a5cf0e701954fb51726e85722d0d36487/Winapp2.ini#L6318) |
| Avidemux | `Avidemux` | [W 7083](https://github.com/MoscaDotTo/Winapp2/blob/f967330a5cf0e701954fb51726e85722d0d36487/Winapp2.ini#L7083) |
| Battle.net | `Battle.net` | [W 7590](https://github.com/MoscaDotTo/Winapp2/blob/f967330a5cf0e701954fb51726e85722d0d36487/Winapp2.ini#L7590) |
| BitTorrent | `BitTorrent` | [W 7778](https://github.com/MoscaDotTo/Winapp2/blob/f967330a5cf0e701954fb51726e85722d0d36487/Winapp2.ini#L7778) |
| Bitwarden | `Bitwarden` | [W 7791](https://github.com/MoscaDotTo/Winapp2/blob/f967330a5cf0e701954fb51726e85722d0d36487/Winapp2.ini#L7791) |
| CCleaner | `CCleaner` | [W 8952](https://github.com/MoscaDotTo/Winapp2/blob/f967330a5cf0e701954fb51726e85722d0d36487/Winapp2.ini#L8952) |
| Cisco Webex | `Webex` | [W 9754](https://github.com/MoscaDotTo/Winapp2/blob/f967330a5cf0e701954fb51726e85722d0d36487/Winapp2.ini#L9754) |
| Claude | `Claude` | [W 4298](https://github.com/MoscaDotTo/Winapp2/blob/f967330a5cf0e701954fb51726e85722d0d36487/Winapp2.ini#L4298) |
| CopyQ | `CopyQ` | [W 10714](https://github.com/MoscaDotTo/Winapp2/blob/f967330a5cf0e701954fb51726e85722d0d36487/Winapp2.ini#L10714) |
| CrystalDiskInfo | `CrystalDiskInfo` | [W 11152](https://github.com/MoscaDotTo/Winapp2/blob/f967330a5cf0e701954fb51726e85722d0d36487/Winapp2.ini#L11152) |
| CurseForge | `CurseForge` | [W 11175](https://github.com/MoscaDotTo/Winapp2/blob/f967330a5cf0e701954fb51726e85722d0d36487/Winapp2.ini#L11175) |
| Cyberduck | `Cyberduck` | [W 11231](https://github.com/MoscaDotTo/Winapp2/blob/f967330a5cf0e701954fb51726e85722d0d36487/Winapp2.ini#L11231) |
| DBeaver Community | `DBeaverData` | [DBeaver workspace locations](https://dbeaver.com/docs/dbeaver/Workspace-Location/) |
| Discord | `Discord` | [Discord support](https://support.discord.com/hc/en-us/articles/115004307527--Windows-Corrupt-Installation) |
| Discord Canary | `DiscordCanary` | [TcNo Discord paths](https://github.com/TCNOco/TcNo-Acc-Switcher/wiki/Platform-Discord) |
| Discord PTB | `DiscordPTB` | [TcNo Discord paths](https://github.com/TCNOco/TcNo-Acc-Switcher/wiki/Platform-Discord) |
| Docker Desktop | `Docker Desktop` | [Docker uninstall guide](https://docs.docker.com/desktop/uninstall/) |
| Dropbox | `Dropbox` | [W 12429](https://github.com/MoscaDotTo/Winapp2/blob/f967330a5cf0e701954fb51726e85722d0d36487/Winapp2.ini#L12429) |
| EA app | `EADesktop` | [W 12974](https://github.com/MoscaDotTo/Winapp2/blob/f967330a5cf0e701954fb51726e85722d0d36487/Winapp2.ini#L12974) |
| eM Client | `eM Client` | [W 13419](https://github.com/MoscaDotTo/Winapp2/blob/f967330a5cf0e701954fb51726e85722d0d36487/Winapp2.ini#L13419) |
| Epic Games Launcher | `EpicGamesLauncher` | [W 13519](https://github.com/MoscaDotTo/Winapp2/blob/f967330a5cf0e701954fb51726e85722d0d36487/Winapp2.ini#L13519) |
| Evernote | `Evernote` | [W 13847](https://github.com/MoscaDotTo/Winapp2/blob/f967330a5cf0e701954fb51726e85722d0d36487/Winapp2.ini#L13847) |
| Everything | `Everything` | [W 13859](https://github.com/MoscaDotTo/Winapp2/blob/f967330a5cf0e701954fb51726e85722d0d36487/Winapp2.ini#L13859) |
| EverythingToolbar | `EverythingToolbar` | [W 13862](https://github.com/MoscaDotTo/Winapp2/blob/f967330a5cf0e701954fb51726e85722d0d36487/Winapp2.ini#L13862) |
| FastCopy | `FastCopy` | [W 14085](https://github.com/MoscaDotTo/Winapp2/blob/f967330a5cf0e701954fb51726e85722d0d36487/Winapp2.ini#L14085) |
| Fiddler Everywhere | `Fiddler Everywhere` | [W 30565](https://github.com/MoscaDotTo/Winapp2/blob/f967330a5cf0e701954fb51726e85722d0d36487/Winapp2.ini#L30565) |
| FileZilla Client | `FileZilla` | [FileZilla settings example](https://superuser.com/questions/1759275/moving-filezilla-stored-connections-to-new-computer) |
| foobar2000 | `foobar2000` | [W 14658](https://github.com/MoscaDotTo/Winapp2/blob/f967330a5cf0e701954fb51726e85722d0d36487/Winapp2.ini#L14658) |
| Free Download Manager | `Free Download Manager` | [W 14848](https://github.com/MoscaDotTo/Winapp2/blob/f967330a5cf0e701954fb51726e85722d0d36487/Winapp2.ini#L14848) |
| FreeFileSync | `FreeFileSync` | [W 14908](https://github.com/MoscaDotTo/Winapp2/blob/f967330a5cf0e701954fb51726e85722d0d36487/Winapp2.ini#L14908) |
| GIMP | `GIMP` | [W 15683](https://github.com/MoscaDotTo/Winapp2/blob/f967330a5cf0e701954fb51726e85722d0d36487/Winapp2.ini#L15683) |
| GitHub Desktop | `GitHub Desktop`, `GitHubDesktop` | [GitHub Desktop support example](https://github.com/desktop/desktop/issues/15745), [W 15707](https://github.com/MoscaDotTo/Winapp2/blob/f967330a5cf0e701954fb51726e85722d0d36487/Winapp2.ini#L15707) |
| Greenshot | `Greenshot` | [W 16068](https://github.com/MoscaDotTo/Winapp2/blob/f967330a5cf0e701954fb51726e85722d0d36487/Winapp2.ini#L16068) |
| HandBrake | `HandBrake` | [W 16176](https://github.com/MoscaDotTo/Winapp2/blob/f967330a5cf0e701954fb51726e85722d0d36487/Winapp2.ini#L16176) |
| Heroic Games Launcher | `Heroic` | [W 16473](https://github.com/MoscaDotTo/Winapp2/blob/f967330a5cf0e701954fb51726e85722d0d36487/Winapp2.ini#L16473) |
| ImageGlass | `ImageGlass` | [W 17276](https://github.com/MoscaDotTo/Winapp2/blob/f967330a5cf0e701954fb51726e85722d0d36487/Winapp2.ini#L17276) |
| Inkscape | `Inkscape` | [W 17433](https://github.com/MoscaDotTo/Winapp2/blob/f967330a5cf0e701954fb51726e85722d0d36487/Winapp2.ini#L17433) |
| Internet Download Manager | `Internet Download Manager` | [W 17653](https://github.com/MoscaDotTo/Winapp2/blob/f967330a5cf0e701954fb51726e85722d0d36487/Winapp2.ini#L17653) |
| JDownloader 2 | `JDownloader 2.0` | [W 18433](https://github.com/MoscaDotTo/Winapp2/blob/f967330a5cf0e701954fb51726e85722d0d36487/Winapp2.ini#L18433) |
| Joplin | `Joplin`, `Joplin-desktop` | [Joplin installation example](https://github.com/laurent22/joplin/issues/11457), [Joplin profile discussion (see note below)](https://discourse.joplinapp.org/t/config-joplin-and-config-joplin-desktop/20981) |
| Kdenlive | `kdenlive` | [Kdenlive installation guide](https://docs.kdenlive.org/en/getting_started/installation.html) |
| KeePassXC | `KeePassXC` | [KeePassXC user guide](https://keepassxc.org/docs/KeePassXC_UserGuide) |
| Krita | `Krita` | [Krita resources](https://docs.krita.org/en/reference_manual/resource_management.html) |
| LibreOffice | `LibreOffice` | [W 19132](https://github.com/MoscaDotTo/Winapp2/blob/f967330a5cf0e701954fb51726e85722d0d36487/Winapp2.ini#L19132) |
| Mailbird | `Mailbird` | [W 19660](https://github.com/MoscaDotTo/Winapp2/blob/f967330a5cf0e701954fb51726e85722d0d36487/Winapp2.ini#L19660) |
| Maxthon | `Maxthon` | [W 19823](https://github.com/MoscaDotTo/Winapp2/blob/f967330a5cf0e701954fb51726e85722d0d36487/Winapp2.ini#L19823) |
| Microsoft Visual Studio Code | `Code`, `Microsoft VS Code` | [W 21708](https://github.com/MoscaDotTo/Winapp2/blob/f967330a5cf0e701954fb51726e85722d0d36487/Winapp2.ini#L21708), [VS Code setup](https://code.visualstudio.com/docs/configure/command-line) |
| Microsoft Visual Studio Code Insiders | `Code - Insiders` | [VS Code support example](https://github.com/microsoft/vscode/issues/312625) |
| Mozilla Thunderbird | `Thunderbird` | [W 1171](https://github.com/MoscaDotTo/Winapp2/blob/f967330a5cf0e701954fb51726e85722d0d36487/Winapp2.ini#L1171) |
| mpv | `mpv` | [W 22417](https://github.com/MoscaDotTo/Winapp2/blob/f967330a5cf0e701954fb51726e85722d0d36487/Winapp2.ini#L22417) |
| MSI Afterburner | `MSI Afterburner` | [W 22434](https://github.com/MoscaDotTo/Winapp2/blob/f967330a5cf0e701954fb51726e85722d0d36487/Winapp2.ini#L22434) |
| Mullvad VPN | `Mullvad VPN` | [W 22534](https://github.com/MoscaDotTo/Winapp2/blob/f967330a5cf0e701954fb51726e85722d0d36487/Winapp2.ini#L22534) |
| Mumble | `Mumble` | [W 22610](https://github.com/MoscaDotTo/Winapp2/blob/f967330a5cf0e701954fb51726e85722d0d36487/Winapp2.ini#L22610) |
| MusicBee | `MusicBee` | [W 22634](https://github.com/MoscaDotTo/Winapp2/blob/f967330a5cf0e701954fb51726e85722d0d36487/Winapp2.ini#L22634) |
| Nextcloud | `Nextcloud` | [W 23444](https://github.com/MoscaDotTo/Winapp2/blob/f967330a5cf0e701954fb51726e85722d0d36487/Winapp2.ini#L23444) |
| NordVPN | `NordVPN` | [W 23573](https://github.com/MoscaDotTo/Winapp2/blob/f967330a5cf0e701954fb51726e85722d0d36487/Winapp2.ini#L23573) |
| Notepad++ | `Notepad++` | [W 24000](https://github.com/MoscaDotTo/Winapp2/blob/f967330a5cf0e701954fb51726e85722d0d36487/Winapp2.ini#L24000) |
| Notion | `Notion` | [W 24015](https://github.com/MoscaDotTo/Winapp2/blob/f967330a5cf0e701954fb51726e85722d0d36487/Winapp2.ini#L24015) |
| OBS Studio | `obs-studio` | [OBS logs](https://obsproject.com/forum/threads/please-post-a-log-with-your-issue-heres-how.23074/) |
| Obsidian | `obsidian` | [Obsidian data locations](https://obsidian.md/help/data-storage) |
| ocenaudio | `ocenaudio` | [W 24279](https://github.com/MoscaDotTo/Winapp2/blob/f967330a5cf0e701954fb51726e85722d0d36487/Winapp2.ini#L24279) |
| OpenRGB | `OpenRGB` | [W 24445](https://github.com/MoscaDotTo/Winapp2/blob/f967330a5cf0e701954fb51726e85722d0d36487/Winapp2.ini#L24445) |
| OpenShot Video Editor | `OpenShot Video Editor` | [W 24450](https://github.com/MoscaDotTo/Winapp2/blob/f967330a5cf0e701954fb51726e85722d0d36487/Winapp2.ini#L24450) |
| OpenVPN | `OpenVPN` | [W 24460](https://github.com/MoscaDotTo/Winapp2/blob/f967330a5cf0e701954fb51726e85722d0d36487/Winapp2.ini#L24460) |
| Oracle VirtualBox | `VirtualBox` | [W 24759](https://github.com/MoscaDotTo/Winapp2/blob/f967330a5cf0e701954fb51726e85722d0d36487/Winapp2.ini#L24759) |
| paint.net | `paint.net` | [W 24845](https://github.com/MoscaDotTo/Winapp2/blob/f967330a5cf0e701954fb51726e85722d0d36487/Winapp2.ini#L24845) |
| Parsec | `Parsec` | [W 25047](https://github.com/MoscaDotTo/Winapp2/blob/f967330a5cf0e701954fb51726e85722d0d36487/Winapp2.ini#L25047) |
| PDF24 Creator | `PDF24` | [W 25172](https://github.com/MoscaDotTo/Winapp2/blob/f967330a5cf0e701954fb51726e85722d0d36487/Winapp2.ini#L25172) |
| PDFCreator | `PDFCreator` | [W 25180](https://github.com/MoscaDotTo/Winapp2/blob/f967330a5cf0e701954fb51726e85722d0d36487/Winapp2.ini#L25180) |
| PDFsam Basic | `PDFsam Basic` | [W 25193](https://github.com/MoscaDotTo/Winapp2/blob/f967330a5cf0e701954fb51726e85722d0d36487/Winapp2.ini#L25193) |
| PeaZip | `PeaZip` | [W 25213](https://github.com/MoscaDotTo/Winapp2/blob/f967330a5cf0e701954fb51726e85722d0d36487/Winapp2.ini#L25213) |
| pgAdmin 4 | `pgAdmin` | [W 25280](https://github.com/MoscaDotTo/Winapp2/blob/f967330a5cf0e701954fb51726e85722d0d36487/Winapp2.ini#L25280) |
| Playnite | `Playnite` | [Playnite logs](https://api.playnite.link/docs/tutorials/extensions/logging.html) |
| Plex for Windows | `Plex` | [W 25497](https://github.com/MoscaDotTo/Winapp2/blob/f967330a5cf0e701954fb51726e85722d0d36487/Winapp2.ini#L25497) |
| Plex Media Server | `Plex Media Server` | [W 25508](https://github.com/MoscaDotTo/Winapp2/blob/f967330a5cf0e701954fb51726e85722d0d36487/Winapp2.ini#L25508) |
| Postbox | `Postbox` | [W 25625](https://github.com/MoscaDotTo/Winapp2/blob/f967330a5cf0e701954fb51726e85722d0d36487/Winapp2.ini#L25625) |
| Postman | `Postman` | [W 25632](https://github.com/MoscaDotTo/Winapp2/blob/f967330a5cf0e701954fb51726e85722d0d36487/Winapp2.ini#L25632) |
| PotPlayer | `PotPlayer` | [W 25647](https://github.com/MoscaDotTo/Winapp2/blob/f967330a5cf0e701954fb51726e85722d0d36487/Winapp2.ini#L25647) |
| Prism Launcher | `PrismLauncher` | [Prism Launcher data locations](https://prismlauncher.org/wiki/getting-started/data-location/) |
| Proton VPN | `ProtonVPN` | [W 25922](https://github.com/MoscaDotTo/Winapp2/blob/f967330a5cf0e701954fb51726e85722d0d36487/Winapp2.ini#L25922) |
| qBittorrent | `qBittorrent` | [W 26024](https://github.com/MoscaDotTo/Winapp2/blob/f967330a5cf0e701954fb51726e85722d0d36487/Winapp2.ini#L26024) |
| Rainmeter | `Rainmeter` | [W 26362](https://github.com/MoscaDotTo/Winapp2/blob/f967330a5cf0e701954fb51726e85722d0d36487/Winapp2.ini#L26362) |
| Resilio Sync | `Resilio Sync` | [W 26678](https://github.com/MoscaDotTo/Winapp2/blob/f967330a5cf0e701954fb51726e85722d0d36487/Winapp2.ini#L26678) |
| ShareX | `ShareX` | [W 28264](https://github.com/MoscaDotTo/Winapp2/blob/f967330a5cf0e701954fb51726e85722d0d36487/Winapp2.ini#L28264) |
| Signal | `Signal` | [W 28717](https://github.com/MoscaDotTo/Winapp2/blob/f967330a5cf0e701954fb51726e85722d0d36487/Winapp2.ini#L28717) |
| Slack | `Slack` | [W 28834](https://github.com/MoscaDotTo/Winapp2/blob/f967330a5cf0e701954fb51726e85722d0d36487/Winapp2.ini#L28834) |
| Spotify | `Spotify` | [W 29564](https://github.com/MoscaDotTo/Winapp2/blob/f967330a5cf0e701954fb51726e85722d0d36487/Winapp2.ini#L29564) |
| Steam | `Steam` | [W 29799](https://github.com/MoscaDotTo/Winapp2/blob/f967330a5cf0e701954fb51726e85722d0d36487/Winapp2.ini#L29799) |
| Streamlabs Desktop | `slobs-client` | [W 19473](https://github.com/MoscaDotTo/Winapp2/blob/f967330a5cf0e701954fb51726e85722d0d36487/Winapp2.ini#L19473) |
| Sublime Text | `Sublime Text`, `Sublime Text 3` | [W 29978](https://github.com/MoscaDotTo/Winapp2/blob/f967330a5cf0e701954fb51726e85722d0d36487/Winapp2.ini#L29978), [W 29971](https://github.com/MoscaDotTo/Winapp2/blob/f967330a5cf0e701954fb51726e85722d0d36487/Winapp2.ini#L29971) |
| SumatraPDF | `SumatraPDF` | [W 29987](https://github.com/MoscaDotTo/Winapp2/blob/f967330a5cf0e701954fb51726e85722d0d36487/Winapp2.ini#L29987) |
| Surfshark | `Surfshark` | [W 30233](https://github.com/MoscaDotTo/Winapp2/blob/f967330a5cf0e701954fb51726e85722d0d36487/Winapp2.ini#L30233) |
| Syncthing | `Syncthing` | [Syncthing configuration](https://docs.syncthing.net/users/config.html) |
| TeamSpeak 3 Client | `TeamSpeak 3 Client`, `TS3Client` | [W 30487](https://github.com/MoscaDotTo/Winapp2/blob/f967330a5cf0e701954fb51726e85722d0d36487/Winapp2.ini#L30487), [W 30493](https://github.com/MoscaDotTo/Winapp2/blob/f967330a5cf0e701954fb51726e85722d0d36487/Winapp2.ini#L30493) |
| TeamViewer | `TeamViewer` | [W 30498](https://github.com/MoscaDotTo/Winapp2/blob/f967330a5cf0e701954fb51726e85722d0d36487/Winapp2.ini#L30498) |
| Telegram Desktop | `Telegram Desktop` | [W 30552](https://github.com/MoscaDotTo/Winapp2/blob/f967330a5cf0e701954fb51726e85722d0d36487/Winapp2.ini#L30552) |
| TeraCopy | `TeraCopy` | [W 30600](https://github.com/MoscaDotTo/Winapp2/blob/f967330a5cf0e701954fb51726e85722d0d36487/Winapp2.ini#L30600) |
| TIDAL | `TIDAL` | [W 30988](https://github.com/MoscaDotTo/Winapp2/blob/f967330a5cf0e701954fb51726e85722d0d36487/Winapp2.ini#L30988) |
| Tixati | `Tixati` | [W 31056](https://github.com/MoscaDotTo/Winapp2/blob/f967330a5cf0e701954fb51726e85722d0d36487/Winapp2.ini#L31056) |
| TortoiseSVN | `TortoiseSVN` | [W 31199](https://github.com/MoscaDotTo/Winapp2/blob/f967330a5cf0e701954fb51726e85722d0d36487/Winapp2.ini#L31199) |
| Twitch | `Twitch` | [W 31457](https://github.com/MoscaDotTo/Winapp2/blob/f967330a5cf0e701954fb51726e85722d0d36487/Winapp2.ini#L31457) |
| uTorrent | `uTorrent` | [W 32071](https://github.com/MoscaDotTo/Winapp2/blob/f967330a5cf0e701954fb51726e85722d0d36487/Winapp2.ini#L32071) |
| Vivaldi | `Vivaldi` | [W 453](https://github.com/MoscaDotTo/Winapp2/blob/f967330a5cf0e701954fb51726e85722d0d36487/Winapp2.ini#L453) |
| VLC media player | `vlc` | [W 32305](https://github.com/MoscaDotTo/Winapp2/blob/f967330a5cf0e701954fb51726e85722d0d36487/Winapp2.ini#L32305) |
| Vortex | `Vortex` | [W 32367](https://github.com/MoscaDotTo/Winapp2/blob/f967330a5cf0e701954fb51726e85722d0d36487/Winapp2.ini#L32367) |
| VSCodium | `VSCodium` | [VSCodium user settings](https://github.com/VSCodium/vscodium/blob/master/docs/migration.md) |
| Vuze | `Vuze`, `Azureus` | [W 32471](https://github.com/MoscaDotTo/Winapp2/blob/f967330a5cf0e701954fb51726e85722d0d36487/Winapp2.ini#L32471), [W 32466](https://github.com/MoscaDotTo/Winapp2/blob/f967330a5cf0e701954fb51726e85722d0d36487/Winapp2.ini#L32466) |
| Waterfox | `Waterfox` | [W 32541](https://github.com/MoscaDotTo/Winapp2/blob/f967330a5cf0e701954fb51726e85722d0d36487/Winapp2.ini#L32541) |
| WhatsApp | `WhatsApp` | [W 32898](https://github.com/MoscaDotTo/Winapp2/blob/f967330a5cf0e701954fb51726e85722d0d36487/Winapp2.ini#L32898) |
| Winamp | `Winamp` | [W 32969](https://github.com/MoscaDotTo/Winapp2/blob/f967330a5cf0e701954fb51726e85722d0d36487/Winapp2.ini#L32969) |
| WinRAR | `WinRAR` | [W 33943](https://github.com/MoscaDotTo/Winapp2/blob/f967330a5cf0e701954fb51726e85722d0d36487/Winapp2.ini#L33943) |
| WinSCP | `WinSCP` | [WinSCP installation guide](https://winscp.net/eng/docs/ui_installer) |
| WinZip | `WinZip` | [W 34066](https://github.com/MoscaDotTo/Winapp2/blob/f967330a5cf0e701954fb51726e85722d0d36487/Winapp2.ini#L34066) |
| Wire | `Wire` | [W 34084](https://github.com/MoscaDotTo/Winapp2/blob/f967330a5cf0e701954fb51726e85722d0d36487/Winapp2.ini#L34084) |
| Wireshark | `Wireshark` | [W 34096](https://github.com/MoscaDotTo/Winapp2/blob/f967330a5cf0e701954fb51726e85722d0d36487/Winapp2.ini#L34096) |
| XnView MP | `XnViewMP` | [W 34423](https://github.com/MoscaDotTo/Winapp2/blob/f967330a5cf0e701954fb51726e85722d0d36487/Winapp2.ini#L34423) |
| Zoom Workplace | `Zoom` | [Zoom support](https://support.zoom.com/hc/en/article?id=zm_kb&sysparm_article=KB0058835) |

The legacy `Joplin-desktop` hint predates this expansion. The standard Windows Joplin profile is under `%USERPROFILE%\.config\joplin-desktop`, outside the roots searched by this rule. The separately listed `Joplin` install directory is a candidate under local Programs.
