# Releasing Euphonia

(Formerly Toki. Internal names stay: the `toki` binary inside the app, the bundle id
`com.klokwark.toki`, the `.toki` level format, the `TOKI_*` variables and secrets.)

Nothing runs on GitHub by itself while you develop.

**macOS is no longer developed or built** (performance): releases and test builds are Windows
only. `scripts/bundle_macos.sh` / `sign_macos.sh` still work by hand on a Mac.

- **Test build:** Actions → **build** → Run workflow → artifact `Euphonia-Windows` (Euphonia.exe).
- **Windows installer:** every release run also uploads `Euphonia-Setup-<version>.exe` and a
  portable zip as the artifact `windows-installer-<version>-files` (not attached to the release).
  Without CI: `scripts/windows/build_on_linux.sh` (full installer) or `--web` (the small
  `EuphoniaInstaller.exe` that downloads the latest release); on Windows `scripts\windows\package.ps1`
  ([docs/WINDOWS_DISTRIBUTION.md](docs/WINDOWS_DISTRIBUTION.md)).
- **Release:** Actions → **release** → Run workflow. Type the version (e.g. `0.1.3`) or leave it
  empty to use the one in `Cargo.toml`. The workflow sets `Cargo.toml` to that version before
  building (so the game knows its own version), builds Windows and publishes a GitHub
  Release `Euphonia vX.Y.Z` with `Euphonia.exe` (no `Toki.*` files any more: see *The rename
  bridge*). Pushing a tag `vX.Y.Z` does the same.
  Versions with a `-` (`0.2.0-beta.1`) become pre-releases (the game's beta channel).
  Versions with `-test` (`0.3.7-test.1`) are test builds for testers: built with the `testbuild`
  feature (no unlicensed songs, a watermark, no capture, pre-release updates only, no dev
  console; see `src/testbuild.rs`).
- **Android test build (APK):** `scripts/build_apk.sh` on a Linux machine with the Android
  NDK + SDK (see the script's header; no CI minutes). Writes `dist/Euphonia.apk` (arm64, Android 8+,
  debug-signed). Phone-only code: `src/mobile.rs`, `src/android.rs`, `scripts/android/`.
- **Release + test build together:** Actions → **release-all** → Run workflow (version, e.g.
  `0.3.8`, and the test build number). Publishes `v0.3.8` (latest) and `v0.3.8-test.1`
  (pre-release) from the same commit, each with notes from its `CHANGELOG.md` section.

Release notes: the annotated tag message, else a `## 0.1.3` section in `CHANGELOG.md`.

The repository is private on purpose. tokigame.com has the token, picks new releases up from
here and serves them; the game itself never talks to GitHub and contains no tokens or keys.

Repo → Settings → Actions → General → *Workflow permissions* should be **Read and write** so the
workflow can create the release.

## The rename bridge (Toki → Euphonia)

Releases carry only `Euphonia.dmg` / `Euphonia.exe`. The server serves them to every game that
asks for an update, the old Toki ones (0.4.4 and older) included, so those update straight to
Euphonia:

- Windows: the old `Toki.exe` downloads `Euphonia.exe` and swaps itself for it (the file keeps its
  name, so shortcuts stay valid);
- macOS: the old updater copies `Toki.app` out of the DMG, so the DMG still holds a hidden
  `Toki.app` (hard links to `Euphonia.app`, so no extra size); after that the game moves itself to
  `Euphonia.app` on its next update (a Dock item pointing at the old name has to be pinned again);
- on the first start of Euphonia the data folder `Toki` → `Euphonia` moves over (songs, settings,
  scores, login).

The server must answer old games with the `Euphonia.*` file for their platform. To end the bridge
once players are past 0.4.4: drop the hidden copy in `scripts/sign_macos.sh`.

## How the game updates itself

1. On start (background thread) and every 6 h while on menus it asks
   `GET https://tokigame.com/api/game/updates?platform=macos|windows&current=<version>`
   (`&channel=beta` with *Beta updates* on). No connection / non-200 → silently later.
2. If `updateAvailable`, the title screen and song select show
   **update vX.Y.Z available — UPDATE / LATER / SKIP VERSION** (notes in an expandable panel).
   Never during a song.
3. UPDATE downloads `https://tokigame.com<download.url>` next to the install (resumes with
   `Range` if interrupted) and checks size + SHA-256 from the answer. Mismatch → deleted, error,
   nothing installed.
4. macOS: Euphonia.app (older DMGs: Toki.app) is copied out of the DMG to `.Euphonia.app.new`,
   quarantine is cleared, the running app becomes `.Euphonia.app.old`, the new one takes its place
   and starts (`open -n`); an app still called Toki.app becomes Euphonia.app. Windows:
   `Euphonia.exe.new` replaces the running exe (renamed to `Euphonia.exe.old`; the exe keeps its
   file name, so shortcuts stay valid) and starts with the same arguments. Leftovers (also the
   Toki-named ones) are deleted on the next start.
5. If the folder isn't writable the game says "download the new version from tokigame.com"; if
   macOS runs the app from a translocated copy (never moved out of Downloads) it says
   "move Euphonia to Applications to enable updates".

The game does not self-update when it runs under Steam (`SteamAppId` / `SteamGameId`,
`steam_appid.txt` next to the exe), from the itch.io app (`.itch` folder next to the game), as a
dev build (macOS outside a `.app`), or with `TOKI_DISABLE_UPDATER=1`. Settings → Updates says
which. `TOKI_API_URL` points it at another server for testing.

## Signing (optional)

Without certificates the builds are ad-hoc signed (macOS) / unsigned (Windows): first launch needs
right-click → Open on macOS and "More info → Run anyway" on Windows. Updates installed by the game
itself don't trigger those prompts again.

### Optional — macOS signing + notarization (Apple Developer Program, $99/year)

| Secret | How to get it |
|---|---|
| `APPLE_CERT_P12_BASE64` | Developer ID Application certificate + private key, exported as .p12, base64 |
| `APPLE_CERT_PASSWORD` | the password you set when exporting the .p12 |
| `APPLE_TEAM_ID` | 10-character Team ID (developer.apple.com → Account → Membership details) |
| `APPLE_API_KEY_ID` | App Store Connect API key ID |
| `APPLE_API_ISSUER_ID` | App Store Connect issuer ID |
| `APPLE_API_KEY_P8_BASE64` | the downloaded `AuthKey_XXXX.p8`, base64 |

1. Join the Apple Developer Program (developer.apple.com/programs) as the account holder.
2. **Certificate.** On a Mac: Keychain Access → Certificate Assistant → *Request a Certificate
   From a Certificate Authority* → save to disk. Then developer.apple.com → Certificates → **+** →
   **Developer ID Application** → upload the request → download and double-click the `.cer`.
   In Keychain Access → *My Certificates*, right-click "Developer ID Application: …" → Export →
   `.p12` with a password. Then:
   ```bash
   base64 -i DeveloperID.p12 | pbcopy     # paste into APPLE_CERT_P12_BASE64
   ```
3. **Notarization key.** appstoreconnect.apple.com → Users and Access → Integrations →
   App Store Connect API → **+** (access: *Developer*). Note the **Key ID** and the **Issuer ID**
   shown above the list, download `AuthKey_XXXX.p8` (only possible once), then:
   ```bash
   base64 -i AuthKey_XXXX.p8 | pbcopy     # paste into APPLE_API_KEY_P8_BASE64
   ```

`scripts/sign_macos.sh` imports the certificate into a temporary keychain, signs the binary and
then the bundle with the hardened runtime and a secure timestamp (no entitlements: the game needs
none), notarizes with `xcrun notarytool submit --wait`, staples, and puts the app into `Euphonia.dmg`
(signed, notarized and stapled too; with a hidden `Toki.app`, see *The rename bridge*).

Free ways around the Windows warning (Steam, the Microsoft Store, Microsoft's file submission) and
the styled installer: [docs/WINDOWS_DISTRIBUTION.md](docs/WINDOWS_DISTRIBUTION.md).

### Optional — Windows code signing, one of the two

**(a) Azure Trusted Signing / Artifact Signing** (cheapest option today, about $10/month; needs
an organization or an eligible individual identity validated by Microsoft):

| Secret | |
|---|---|
| `AZURE_TENANT_ID` | Microsoft Entra tenant ID |
| `AZURE_CLIENT_ID` | app registration (service principal) client ID |
| `AZURE_CLIENT_SECRET` | a client secret of that app registration |
| `AZURE_SIGNING_ENDPOINT` | e.g. `https://weu.codesigning.azure.net/` (your account's region) |
| `AZURE_SIGNING_ACCOUNT` | the Trusted Signing account name |
| `AZURE_CERT_PROFILE` | the certificate profile name |

1. Azure portal → create a **Trusted Signing account** → complete **identity validation** →
   create a **certificate profile** (Public Trust).
2. Entra ID → App registrations → **New registration** → Certificates & secrets → new client
   secret. Give this app the role **Trusted Signing Certificate Profile Signer** on the account.

**(b) A code-signing certificate as a .pfx** (from a CA; most new certificates live on hardware
tokens / cloud HSMs and can't be exported — then use (a) or your CA's cloud signing):

| Secret | |
|---|---|
| `WINDOWS_CERT_PFX_BASE64` | the .pfx, base64 (`[Convert]::ToBase64String([IO.File]::ReadAllBytes("cert.pfx"))`) |
| `WINDOWS_CERT_PASSWORD` | its password |

Signing uses SHA-256 with an RFC 3161 timestamp. `Euphonia.exe` is signed (it carries the Euphonia icon and
version info).
