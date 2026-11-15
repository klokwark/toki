# Releasing Toki

Releases are built by `.github/workflows/release.yml` when you push a tag `vX.Y.Z`. They are
published as a GitHub Release of **this repository** (it is public, so players can download
without a GitHub account) with four assets whose names never change:

| Asset | What it is |
|---|---|
| `Toki-macOS.dmg` | signed + notarized + stapled disk image (first installs) |
| `Toki-macOS.zip` | the same `Toki.app`, zipped (used by the in-game updater) |
| `Toki-Windows-Setup.exe` | signed per-user installer (no admin rights needed) |
| `latest.json` | version, notes, and for each platform: url, size, SHA-256, ed25519 signature |

So `https://github.com/klokwark/toki/releases/latest/download/Toki-macOS.dmg` (etc.) always
points at the newest stable release — link the website's download buttons there.

## Cut a release

1. Bump `version` in `Cargo.toml` (it is the only place the version lives; the game reads it with
   `env!("CARGO_PKG_VERSION")`). Commit.
2. Write the notes, either as an annotated tag message or as a `## 0.1.1` section in
   `CHANGELOG.md` (the tag message wins if both exist).
3. Tag and push:
   ```bash
   git tag -a v0.1.1 -m "Faster loading, friends screen"
   git push origin v0.1.1
   ```
4. Watch **Actions → release**. The tag must equal the Cargo version or the run fails at once.

Pre-releases: tags with a `-` (e.g. `v0.2.0-beta.1`) become GitHub pre-releases. Only players
with **Settings → Updates → Beta updates** turned on are offered them.

If any signing secret is missing the workflow still builds everything, but names the release
"Toki vX.Y.Z (unsigned)", marks it as a pre-release and prints warnings — an unsigned build never
becomes "latest" and the updater never offers it to regular players.

## Secrets

Add them under **GitHub → repository → Settings → Secrets and variables → Actions → New
repository secret**.

### Update signing key (required for in-game updates)

| Secret | |
|---|---|
| `UPDATE_SIGNING_KEY` | base64 of a 32-byte ed25519 seed |

The game only installs files whose ed25519 signature matches the public key compiled into it
(`assets/update_key.pub`). Create the pair once, on your own computer:

```bash
pip3 install cryptography
python3 scripts/update_signing.py keygen
```

It writes the **public** key to `assets/update_key.pub` (commit it) and prints the **private** seed
once: paste it into the `UPDATE_SIGNING_KEY` secret and don't keep other copies. The release
workflow refuses to publish if the secret doesn't match the committed public key. Builds made
before the public key was committed can't verify updates (they say so in Settings → Updates), so
commit the key before the release that players should install first.

Never commit or share the seed. If it leaks, make a new pair, release a version with the new
public key, and from then on sign with the new seed.

### macOS: signing + notarization (Apple Developer Program, $99/year)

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
none), notarizes with `xcrun notarytool submit --wait`, staples, and builds the zip and the DMG
(the DMG is signed, notarized and stapled too).

### Windows: code signing — one of the two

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

Signing uses SHA-256 with an RFC 3161 timestamp. Both `Toki.exe` and `Toki-Windows-Setup.exe`
are signed. The installer (Inno Setup, `installer/toki.iss`) installs per user to
`%LOCALAPPDATA%\Programs\Toki` without admin rights, adds a Start-menu entry and an uninstaller,
and restarts the game after a silent install (that's how the in-game updater uses it).

### Optional: publishing somewhere else

This repository is public, so nothing else is needed. If it ever goes private, create an empty
public repo (e.g. `klokwark/toki-releases`, just a README), then add:

| | |
|---|---|
| variable `RELEASES_REPO` | `klokwark/toki-releases` (Settings → Secrets and variables → Actions → *Variables*) |
| secret `RELEASES_TOKEN` | fine-grained token, *Contents: read and write* on that repo only |

The workflow then publishes there, and games built by it check that repo for updates.

## In-game updates

- The game checks `releases/latest/download/latest.json` on start and every 6 hours while on menus
  (Settings → Updates: *check automatically*, *beta updates*, *check for updates*). Network errors
  are ignored silently. Beta players get the newest release including pre-releases (GitHub API).
- A newer version shows a banner on the title screen: **UPDATE / LATER / SKIP THIS VERSION**.
  Nothing ever happens during a song.
- The download is checked for size, SHA-256 and the ed25519 signature before anything is
  installed; a mismatch deletes it and shows an error.
- macOS: the new `Toki.app` is unzipped next to the running one, checked with
  `codesign --verify --deep --strict`, swapped in (the old one becomes `Toki.app.old` and is
  deleted on the next start), and relaunched. If the folder isn't writable (or macOS runs the app
  from a translocated read-only copy because it was never moved out of Downloads), the release page
  opens instead.
- Windows: the setup runs with `/VERYSILENT /SUPPRESSMSGBOXES /NORESTART /CLOSEAPPLICATIONS` and
  starts the game again.

To try an update end to end: release `v0.1.0`, install it, release `v0.1.1`, start the installed
`v0.1.0`; it offers `v0.1.1`, installs it and restarts into it. To test rejection, edit one
byte of an asset in a draft release (or point `TOKI_UPDATE_MANIFEST` at a local `latest.json` with
a wrong hash/signature): the game refuses to install it.
