# Shipping Euphonia on Windows

One script builds every Windows package from the same `Euphonia.exe`:

```powershell
powershell -ExecutionPolicy Bypass -File scripts\windows\package.ps1 -Channel all
```

| Channel | Output | Who updates the game |
|---|---|---|
| `installer` | `dist\packages\Euphonia-Setup-<version>.exe` | the game's own updater (tokigame.com) |
| `portable` | `dist\packages\Euphonia-<version>-windows-portable.zip` | the game's own updater |
| `steam` | `dist\steam\content\windows\` + `dist\steam\scripts\app_build.vdf` | Steam |
| `msix` | `dist\packages\Euphonia-<version>.msix` | the Microsoft Store |

Useful switches: `-Channel installer,portable` (several), `-SkipBuild` (reuse `target\dist\toki.exe`),
`-Exe <path>` (package an existing exe), `-Features testbuild`, `-WithSongs` (ship `songs\` next to
the exe, private builds only), `-Sign auto|none|pfx|selfsigned` (see [Signing](#signing)).
`Get-Help scripts\windows\package.ps1 -Full` lists everything.

**No Windows PC / no CI minutes?** `scripts/windows/build_on_linux.sh` builds the same exe, installer
and zip on Linux (cross-compiled with `cargo xwin`, Inno Setup under Wine; setup steps in the
script's header).

**Needs on the Windows PC:** Rust with the MSVC toolchain, Inno Setup 6.7 or newer
(`winget install JRSoftware.InnoSetup`), and for signing / MSIX the Windows SDK (Visual Studio
Installer → Individual components → *Windows 11 SDK*).

The release workflow (Actions → release) also builds the installer and the portable zip. They
are a **workflow artifact** (`windows-installer-<version>-files`), not release assets, because
tokigame.com's updater reads `Euphonia.exe` from the GitHub release. Before attaching
`Euphonia-Setup-*.exe` to the release, make sure the server picks the Windows update by the exact
name `Euphonia.exe` and not "the first .exe".

## Small web installers (Windows + macOS)

Tiny installers that always install the **latest release**, so they never need rebuilding:
they ask tokigame.com (`/api/game/updates`, the same public endpoint the game's updater uses)
for the newest version, download it, check its SHA-256 and set everything up. Only the
installer is a browser download, so only the installer gets the SmartScreen / Gatekeeper
warning; the game it fetches itself opens without one.

| | Build | What it does |
|---|---|---|
| `EuphoniaInstaller.exe` (~4 MB) | `scripts/windows/build_on_linux.sh --web` (or `iscc installer\windows\euphonia-web.iss`) | the styled installer below, in web mode: download page with progress, then the same folder, shortcuts, file types and uninstaller. `/BETA=1` takes the beta channel; silent switches work too |
| `EuphoniaInstaller-macOS.zip` (~0.6 MB) | `installer/macos/build_app.sh` (Linux or Mac) | "Euphonia Installer.app": confirms, downloads the DMG, checks it, installs Euphonia.app into /Applications (or ~/Applications), offers to open it. The logic is `installer/macos/install-euphonia.sh`, which also runs on its own (`EUPHONIA_CHANNEL=beta` for betas) |

The Mac installer isn't signed either: the first open is right-click → Open, or on macOS 15+
System Settings → Privacy & Security → Open Anyway.

## The installer

Source: [`installer/windows/euphonia.iss`](../installer/windows/euphonia.iss) (Inno Setup). Artwork:
[`installer/windows/art/`](../installer/windows/art/), drawn in `art.html` in Euphonia's stage look
and rendered with `node installer/windows/art/render.js` (several sizes, sharp at any display
scaling). Publisher name, folder and colours are at the top of `toki.iss`.

- **Look:** always dark, the concert-stage background behind every page, the TOKI / SETUP panel on
  the Welcome and Finish pages, the icon in the corner, and a styled title bar.
- **Pages:** Welcome → folder (first install only) → shortcuts → install → Finish ("Play Euphonia now").
- **Where:** `C:\UnpaidInternGames\Euphonia` by default, **per user, no admin prompt**. The folder stays
  writable by the player, so the in-game updater can replace `Euphonia.exe`. If the player picks a
  folder they can't write to (e.g. Program Files), Setup says so before installing.
  `/ALLUSERS` installs for every account instead (asks for admin; the folder is then made
  writable for users so updates still work).
- **What it sets up:** Start menu shortcut, optional desktop shortcut, `.toki` level files open
  with Euphonia, `Win+R → toki`, an entry in Settings → Apps. Upgrading = running a newer Setup; a
  running Euphonia is closed first.
- **Visual C++ runtime:** `Euphonia.exe` is an MSVC build and needs the VC++ runtime
  (`vcruntime140.dll`, `msvcp140.dll`). Most PCs have it; if not, Setup downloads Microsoft's
  installer and runs it (one admin prompt). Build with `-NoVCRedist` to leave this out.
- **Uninstall:** removes the game, shortcuts and file types, then asks whether to delete the
  player's data in `%APPDATA%\Euphonia` (scores, settings, playlists, downloaded songs). The answer
  defaults to No. A silent uninstall always keeps the data.

### Command line (silent installs, launchers, future auto-update via Setup)

```bat
Euphonia-Setup-0.3.8.exe /VERYSILENT /SUPPRESSMSGBOXES
Euphonia-Setup-0.3.8.exe /SILENT /DIR="D:\Games\Euphonia"
Euphonia-Setup-0.3.8.exe /VERYSILENT /MERGETASKS="!desktopicon"
Euphonia-Setup-0.3.8.exe /VERYSILENT /LAUNCH=1
Euphonia-Setup-0.3.8.exe /ALLUSERS
Euphonia-Setup-0.3.8.exe /LOG="%TEMP%\toki-setup.log"
"C:\UnpaidInternGames\Euphonia\unins000.exe" /VERYSILENT
```

### Test it on your PC

1. `powershell -ExecutionPolicy Bypass -File scripts\windows\package.ps1 -Channel all -Sign selfsigned`
2. Run `dist\packages\Euphonia-Setup-<version>.exe`. Check: every page looks right (try 100 % and
   150 % display scaling), it installs to `C:\UnpaidInternGames\Euphonia`, no admin prompt, Start
   menu + desktop shortcut, "Play Euphonia now" starts the game.
3. In the game: Settings → Updates offers updates (installer copy = self-updating).
4. Double-click a `.toki` file → it opens in Euphonia.
5. Run Setup again → it upgrades in place without asking for the folder.
6. Settings → Apps → Euphonia → Uninstall: the data question appears; the folder
   `C:\UnpaidInternGames` disappears when empty.
7. `Euphonia-Setup-<version>.exe /VERYSILENT /LAUNCH=1` → installs quietly and starts the game.
8. MSIX: trust the dev certificate as the script prints (admin PowerShell,
   `Cert:\LocalMachine\TrustedPeople`), double-click `Euphonia-<version>.msix`, install, start Euphonia
   from the Start menu → Settings → Updates says *updates via the Microsoft Store*.

## Steam

Steam doesn't use your installer: it copies the depot's files and keeps them updated itself.

1. Steamworks: pay the Steam Direct fee, create the app and a Windows depot. Launch option:
   executable `Euphonia.exe`.
2. Steamworks → Installation → **Redistributables**: tick *Visual C++ Redist 2022* (or newer) so
   Steam installs the runtime the game needs.
3. `scripts\windows\package.ps1 -Channel steam -SteamAppId <app> -SteamDepotId <depot>`
4. Upload: `steamcmd +login <account> +run_app_build "<repo>\dist\steam\scripts\app_build.vdf" +quit`,
   then set the build live on a branch in Steamworks → SteamPipe → Builds.

The game never self-updates under Steam: Steam starts it with `SteamAppId` set, and the depot
carries a `distribution.txt` reading `steam` (src/update.rs). Achievements, the overlay, cloud
saves etc. need the Steamworks SDK, which isn't in the game yet (the `steamworks` crate is the
usual way from Rust).

## Microsoft Store

1. Register as an **individual** developer
   (<https://learn.microsoft.com/windows/apps/get-started/sign-up>): free since
   September 2025 (ID + selfie check, personal Microsoft account).
2. Partner Center → create the app → *Product identity* gives three values.
3. `scripts\windows\package.ps1 -Channel msix -MsixName <Package/Identity/Name> -MsixPublisher "<Package/Identity/Publisher>" -MsixPublisherName "<PublisherDisplayName>"`
4. Upload the unsigned `Euphonia-<version>.msix` in a submission. The Store signs it.

Store copies are installed read-only under `WindowsApps`; the game sees that and leaves updates
to the Store. The game's data then lives in the package's private copy of `%APPDATA%`.

## Signing

Without a signature, a Setup **downloaded with a browser** shows *Windows protected your PC* →
*More info* → *Run anyway*, publisher "Unknown". Only the download gets the warning: once
installed, `Euphonia.exe` and the game's own updates start without it.

**There is no free, publicly trusted code-signing certificate for a closed-source game.** A
certificate Windows trusts means a certificate authority has checked who you are, and that
always costs something. What does work for free:

| Free route | What it gets you | Catch |
|---|---|---|
| **Steam** | No warning at all: Steam's downloads aren't marked as "from the internet", and Steam installs them | Steam Direct fee per game (not a signing cost) |
| **Microsoft Store (MSIX)** | Microsoft signs the package for you; trusted everywhere, auto-updates | Store review; the Store copy updates through the Store |
| **SignPath Foundation** | A real trusted certificate, free | Open-source projects only (OSI licence, public repository, built by CI). This repository is private, so not today |
| **Microsoft file submission** | Submit each new Setup at <https://www.microsoft.com/wdsi/filesubmission> as a software developer, "incorrectly detected": Microsoft can clear the SmartScreen warning for that file | Per file, takes days, no guarantee |
| **Self-signed** (`-Sign selfsigned`) | Signed builds on *your own* PCs: testing the installer, sideloading the MSIX | Nobody else trusts it. Never ask players to install your certificate |

SmartScreen also learns: an unsigned file that many people download and run without trouble
stops being flagged, but each new version starts over.

**When it's worth paying:** Azure Artifact Signing (formerly Trusted Signing, from about
$10/month) is the cheapest trusted option, and the release workflow already uses it once the
`AZURE_*` secrets are set ([RELEASING.md](../RELEASING.md)). Check that Microsoft validates
individual developers in your country before signing up. A `.pfx` certificate from a CA works
too (`WINDOWS_CERT_PFX_BASE64` + `WINDOWS_CERT_PASSWORD`, or `WINDOWS_CERT_PFX` locally); since
2023 most of those live on hardware tokens and can't be exported, so the Azure route is simpler.

Suggested order: ship the unsigned installer from tokigame.com now and submit each release to
Microsoft; put Euphonia on Steam and the Microsoft Store when it's ready (no signing needed there);
add Azure signing once the game earns money.
