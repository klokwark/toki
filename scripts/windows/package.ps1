<#
.SYNOPSIS
  Builds Euphonia for Windows and packages it for every way of shipping it.

.DESCRIPTION
  Channels (-Channel, several allowed, or "all"):
    installer  dist\packages\Euphonia-Setup-<version>.exe   styled Inno Setup installer, self-updating game
    portable   dist\packages\Euphonia-<version>-windows-portable.zip   just unzip and play
    steam      dist\steam\content\windows\ + dist\steam\scripts\app_build.vdf   for steamcmd
    msix       dist\packages\Euphonia-<version>.msix   for the Microsoft Store (the Store signs it, free)

  Signing (-Sign):
    auto        sign with a .pfx when WINDOWS_CERT_PFX (path) or WINDOWS_CERT_PFX_BASE64 is set
                (+ WINDOWS_CERT_PASSWORD), otherwise leave unsigned. Never re-signs an exe that
                already carries a valid signature (CI signs Euphonia.exe first).
    none        don't sign anything
    pfx         like auto, but fail if no certificate is configured
    selfsigned  a free certificate made on this PC (Cert:\CurrentUser\My). Only trusted where you
                install it yourself: for testing the installer / sideloading the MSIX, not for
                players. See docs/WINDOWS_DISTRIBUTION.md.

  Needs: Rust (MSVC), Inno Setup 6.7+ (installer), Windows SDK (signing, msix).

.EXAMPLE
  scripts\windows\package.ps1
.EXAMPLE
  scripts\windows\package.ps1 -Channel all -WithSongs
.EXAMPLE
  scripts\windows\package.ps1 -Channel steam -SteamAppId 480 -SteamDepotId 481
.EXAMPLE
  scripts\windows\package.ps1 -Channel msix -MsixName 12345UnpaidInternGames.Euphonia -MsixPublisher "CN=ABCD-1234" -MsixPublisherName "Unpaid Intern Games"
.EXAMPLE
  scripts\windows\package.ps1 -Channel installer,msix -Sign selfsigned
#>
[CmdletBinding()]
param(
  [string[]] $Channel = @('installer'),
  # Cargo features for the build (e.g. testbuild). Default: $env:TOKI_FEATURES.
  [string] $Features = $env:TOKI_FEATURES,
  # Package this exe instead of building one.
  [string] $Exe,
  # Use target\dist\toki.exe as it is (no cargo build).
  [switch] $SkipBuild,
  [ValidateSet('auto', 'none', 'pfx', 'selfsigned')]
  [string] $Sign = 'auto',
  # Ship the songs\ folder next to the exe (private builds; song audio isn't in git).
  [switch] $WithSongs,
  # Installer: don't check for / install the Microsoft Visual C++ runtime.
  [switch] $NoVCRedist,
  [string] $SteamAppId = $env:STEAM_APP_ID,
  [string] $SteamDepotId = $env:STEAM_DEPOT_ID,
  # Partner Center -> your app -> Product identity.
  [string] $MsixName = $env:TOKI_MSIX_NAME,
  [string] $MsixPublisher = $env:TOKI_MSIX_PUBLISHER,
  [string] $MsixPublisherName = $env:TOKI_MSIX_PUBLISHER_NAME
)

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version 3

$Repo = (Resolve-Path (Join-Path $PSScriptRoot '..\..')).Path
$Out = Join-Path $Repo 'dist\packages'
$Stage = Join-Path $Out 'stage'
$Timestamp = 'http://timestamp.digicert.com'
$DevPublisher = 'CN=Unpaid Intern Games (dev)'

# "-Channel installer,portable" arrives as one string through `powershell -File`.
$Channels = @($Channel | ForEach-Object { $_ -split ',' } | ForEach-Object { $_.Trim().ToLowerInvariant() } | Where-Object { $_ })
if ($Channels -contains 'all') { $Channels = @('installer', 'portable', 'steam', 'msix') }
foreach ($c in $Channels) {
  if ($c -notin @('installer', 'portable', 'steam', 'msix')) { throw "Unknown channel '$c' (installer, portable, steam, msix, all)" }
}

function Step([string] $Text) { Write-Host "==> $Text" -ForegroundColor Magenta }

function Invoke-Native([string] $File, [string[]] $Arguments) {
  & $File @Arguments
  if ($LASTEXITCODE -ne 0) { throw "$([IO.Path]::GetFileName($File)) failed (exit $LASTEXITCODE)" }
}

function Find-SdkTool([string] $Name) {
  $cmd = Get-Command $Name -ErrorAction SilentlyContinue
  if ($cmd) { return $cmd.Source }
  foreach ($root in @("${env:ProgramFiles(x86)}\Windows Kits\10\bin", "$env:ProgramFiles\Windows Kits\10\bin")) {
    if (-not (Test-Path $root)) { continue }
    $hit = Get-ChildItem -Path $root -Filter $Name -Recurse -ErrorAction SilentlyContinue |
      Where-Object { $_.FullName -match '\\x64\\' } | Sort-Object FullName -Descending | Select-Object -First 1
    if ($hit) { return $hit.FullName }
  }
  return $null
}

function Find-Iscc {
  $cmd = Get-Command 'iscc.exe' -ErrorAction SilentlyContinue
  if ($cmd) { return $cmd.Source }
  foreach ($v in @('7', '6')) {
    foreach ($base in @(${env:ProgramFiles(x86)}, $env:ProgramFiles, (Join-Path $env:LOCALAPPDATA 'Programs'), 'C:')) {
      if (-not $base) { continue }
      foreach ($dir in @("Inno Setup $v", 'InnoSetup')) {
        $p = Join-Path $base "$dir\ISCC.exe"
        if (Test-Path $p) { return $p }
      }
    }
  }
  throw "Inno Setup not found. Install 6.7 or newer: winget install JRSoftware.InnoSetup  (or https://jrsoftware.org/isdl.php)"
}

# ---------------------------------------------------------------- version + exe

$CargoVersion = (Select-String -Path (Join-Path $Repo 'Cargo.toml') -Pattern '^version = "([^"]+)"' | Select-Object -First 1).Matches[0].Groups[1].Value
$Version = $CargoVersion
$NumVersion = ($Version -split '[-+]')[0]

if (-not $Exe) {
  $Exe = Join-Path $Repo 'target\dist\toki.exe'
  if (-not $SkipBuild) {
    Step "cargo build --profile dist $(if ($Features) { "--features $Features" })"
    Push-Location $Repo
    try {
      $cargoArgs = @('build', '--profile', 'dist')
      if ($Features) { $cargoArgs += @('--features', $Features) }
      Invoke-Native 'cargo' $cargoArgs
    } finally { Pop-Location }
  }
}
if (-not (Test-Path $Exe)) { throw "No game exe at $Exe (build it, or pass -Exe)" }
$Exe = (Resolve-Path $Exe).Path
$exeVersion = (Get-Item $Exe).VersionInfo.ProductVersion
if ($exeVersion) { $Version = $exeVersion.Trim(); $NumVersion = ($Version -split '[-+]')[0] }
Step "Euphonia $Version ($Exe)"

if (Test-Path $Stage) { Remove-Item -Recurse -Force $Stage }
New-Item -ItemType Directory -Force -Path $Stage, $Out | Out-Null
$StagedExe = Join-Path $Stage 'Euphonia.exe'
Copy-Item $Exe $StagedExe

$SongsDir = $null
if ($WithSongs) {
  $SongsDir = Join-Path $Repo 'songs'
  if (-not (Test-Path $SongsDir)) { throw "-WithSongs: no songs folder at $SongsDir" }
}

# ---------------------------------------------------------------- signing

$SignTool = $null
$SignArgs = $null      # certificate arguments for signtool
$InnoSign = $null      # the same, as an Inno Setup SignTool command ($f = file, $q = quote)
$TempPfx = $null

function Get-DevCertificate([string] $Subject) {
  $cert = Get-ChildItem Cert:\CurrentUser\My | Where-Object { $_.Subject -eq $Subject -and $_.NotAfter -gt (Get-Date).AddDays(7) -and $_.HasPrivateKey } |
    Sort-Object NotAfter -Descending | Select-Object -First 1
  if (-not $cert) {
    Step "Creating a self-signed code signing certificate '$Subject' (Cert:\CurrentUser\My)"
    $cert = New-SelfSignedCertificate -Type Custom -Subject $Subject -KeyUsage DigitalSignature `
      -FriendlyName 'Euphonia dev signing (self-signed)' -CertStoreLocation 'Cert:\CurrentUser\My' `
      -NotAfter (Get-Date).AddYears(3) -TextExtension @('2.5.29.37={text}1.3.6.1.5.5.7.3.3', '2.5.29.19={text}')
  }
  $cer = Join-Path $Out 'euphonia-dev-signing.cer'
  Export-Certificate -Cert $cert -FilePath $cer -Force | Out-Null
  Write-Host "    Public part: $cer"
  Write-Host "    To trust it on THIS PC only (admin PowerShell):"
  Write-Host "      Import-Certificate -FilePath '$cer' -CertStoreLocation Cert:\LocalMachine\TrustedPeople   # MSIX sideloading"
  Write-Host "      Import-Certificate -FilePath '$cer' -CertStoreLocation Cert:\LocalMachine\Root            # exe shows as signed"
  return $cert
}

$mode = $Sign
if ($mode -in @('auto', 'pfx')) {
  $pfxPath = $env:WINDOWS_CERT_PFX
  if (-not $pfxPath -and $env:WINDOWS_CERT_PFX_BASE64) {
    $TempPfx = Join-Path ([IO.Path]::GetTempPath()) ("euphonia-sign-" + [guid]::NewGuid().ToString('N') + '.pfx')
    [IO.File]::WriteAllBytes($TempPfx, [Convert]::FromBase64String($env:WINDOWS_CERT_PFX_BASE64))
    $pfxPath = $TempPfx
  }
  if ($pfxPath) {
    $pw = [string]$env:WINDOWS_CERT_PASSWORD
    $SignArgs = @('/f', $pfxPath, '/p', $pw)
    $InnoSign = '/f $q' + $pfxPath + '$q /p $q' + $pw.Replace('$', '$$') + '$q'
    $mode = 'pfx'
  } elseif ($mode -eq 'pfx') {
    throw '-Sign pfx: set WINDOWS_CERT_PFX (path) or WINDOWS_CERT_PFX_BASE64, and WINDOWS_CERT_PASSWORD'
  } else {
    $mode = 'none'
  }
}
if ($mode -eq 'selfsigned') {
  $subject = if ($Channels -contains 'msix' -and $MsixPublisher) { $MsixPublisher } else { $DevPublisher }
  $cert = Get-DevCertificate $subject
  $SignArgs = @('/sha1', $cert.Thumbprint, '/s', 'My')
  $InnoSign = "/sha1 $($cert.Thumbprint) /s My"
}
if ($mode -ne 'none') {
  $SignTool = Find-SdkTool 'signtool.exe'
  if (-not $SignTool) { throw 'signtool.exe not found: install the Windows SDK (Visual Studio Installer -> Individual components -> Windows SDK)' }
  Step "Signing with $mode"
} else {
  Write-Host '    Not signing (Windows SmartScreen will warn on downloaded copies; see docs/WINDOWS_DISTRIBUTION.md)' -ForegroundColor Yellow
}

function Invoke-Sign([string] $File, [switch] $Force) {
  if (-not $SignTool) { return }
  if (-not $Force -and (Get-AuthenticodeSignature $File).Status -eq 'Valid') {
    Write-Host "    already signed: $([IO.Path]::GetFileName($File))"
    return
  }
  Invoke-Native $SignTool (@('sign', '/fd', 'SHA256', '/tr', $Timestamp, '/td', 'SHA256') + $SignArgs + @($File))
}

try {
  Invoke-Sign $StagedExe

  # ---------------------------------------------------------------- installer
  if ($Channels -contains 'installer') {
    Step 'Installer (Inno Setup)'
    $iscc = Find-Iscc
    $name = "Euphonia-Setup-$Version"
    $isArgs = @(
      '/Qp',
      "/DSourceExe=$StagedExe",
      "/DAppVersion=$Version",
      "/DOutputDir=$Out",
      "/DOutputName=$name"
    )
    if ($SongsDir) { $isArgs += "/DSongsDir=$SongsDir" }
    if ($NoVCRedist) { $isArgs += '/DNoVCRedist' }
    if ($SignTool) {
      $isArgs += '/DSign'
      $isArgs += ('/Stoki=$q' + $SignTool + '$q sign /fd SHA256 /tr ' + $Timestamp + ' /td SHA256 ' + $InnoSign + ' $f')
    }
    $isArgs += (Join-Path $Repo 'installer\windows\euphonia.iss')
    Invoke-Native $iscc $isArgs
    Write-Host "    $(Join-Path $Out "$name.exe")" -ForegroundColor Green
  }

  # ---------------------------------------------------------------- portable zip
  if ($Channels -contains 'portable') {
    Step 'Portable zip'
    $zipDir = Join-Path $Out 'portable'
    if (Test-Path $zipDir) { Remove-Item -Recurse -Force $zipDir }
    New-Item -ItemType Directory -Force -Path $zipDir | Out-Null
    Copy-Item $StagedExe $zipDir
    if ($SongsDir) { Copy-Item -Recurse $SongsDir (Join-Path $zipDir 'songs') }
    $zip = Join-Path $Out "Euphonia-$Version-windows-portable.zip"
    if (Test-Path $zip) { Remove-Item -Force $zip }
    Compress-Archive -Path (Join-Path $zipDir '*') -DestinationPath $zip
    Remove-Item -Recurse -Force $zipDir
    Write-Host "    $zip" -ForegroundColor Green
  }

  # ---------------------------------------------------------------- steam
  if ($Channels -contains 'steam') {
    Step 'Steam depot (content + steamcmd build script)'
    $steam = Join-Path $Repo 'dist\steam'
    $content = Join-Path $steam 'content\windows'
    $scripts = Join-Path $steam 'scripts'
    if (Test-Path $content) { Remove-Item -Recurse -Force $content }
    New-Item -ItemType Directory -Force -Path $content, $scripts, (Join-Path $steam 'output') | Out-Null
    Copy-Item $StagedExe $content
    if ($SongsDir) { Copy-Item -Recurse $SongsDir (Join-Path $content 'songs') }
    # Steam updates the game; this keeps the self-updater off even when Euphonia.exe is started
    # straight from the Steam folder (src/update.rs).
    Set-Content -Path (Join-Path $content 'distribution.txt') -Value 'steam' -Encoding ascii
    $appId = if ($SteamAppId) { $SteamAppId } else { 'YOUR_APP_ID' }
    $depotId = if ($SteamDepotId) { $SteamDepotId } else { 'YOUR_DEPOT_ID' }
    $vdf = Get-Content -Raw (Join-Path $Repo 'installer\steam\app_build.template.vdf')
    $vdf = $vdf.Replace('@APPID@', $appId).Replace('@DEPOTID@', $depotId).Replace('@DESC@', "Euphonia $Version")
    $vdfPath = Join-Path $scripts 'app_build.vdf'
    Set-Content -Path $vdfPath -Value $vdf -Encoding ascii
    if (-not $SteamAppId -or -not $SteamDepotId) {
      Write-Host '    No -SteamAppId / -SteamDepotId yet: fill them into app_build.vdf before uploading' -ForegroundColor Yellow
    }
    Write-Host "    $content" -ForegroundColor Green
    Write-Host "    upload: steamcmd +login <account> +run_app_build `"$vdfPath`" +quit"
  }

  # ---------------------------------------------------------------- msix (Microsoft Store)
  if ($Channels -contains 'msix') {
    Step 'MSIX package (Microsoft Store)'
    $makeappx = Find-SdkTool 'makeappx.exe'
    if (-not $makeappx) { throw 'makeappx.exe not found: install the Windows SDK' }
    $identity = if ($MsixName) { $MsixName } else { 'UnpaidInternGames.Euphonia' }
    $publisher = if ($MsixPublisher) { $MsixPublisher } else { $DevPublisher }
    $publisherName = if ($MsixPublisherName) { $MsixPublisherName } else { 'Unpaid Intern Games' }
    if (-not $MsixName -or -not $MsixPublisher) {
      Write-Host '    Using placeholder identity (fine for a sideload test). For the Store pass -MsixName / -MsixPublisher / -MsixPublisherName from Partner Center.' -ForegroundColor Yellow
    }
    $layout = Join-Path $Out 'msix-layout'
    $work = Join-Path $Out 'msix-work'
    foreach ($d in @($layout, $work)) { if (Test-Path $d) { Remove-Item -Recurse -Force $d } }
    New-Item -ItemType Directory -Force -Path $layout, $work | Out-Null
    Copy-Item $StagedExe $layout
    Copy-Item -Recurse (Join-Path $Repo 'installer\windows\msix\Assets') (Join-Path $layout 'Assets')
    if ($SongsDir) { Copy-Item -Recurse $SongsDir (Join-Path $layout 'songs') }
    Set-Content -Path (Join-Path $layout 'distribution.txt') -Value 'msstore' -Encoding ascii
    # The Store wants a.b.c.0 (the last number is reserved).
    $v4 = (@(($NumVersion -split '\.') + @('0', '0', '0'))[0..2] -join '.') + '.0'
    $esc = { param($s) [Security.SecurityElement]::Escape($s) }
    $manifest = Get-Content -Raw (Join-Path $Repo 'installer\windows\msix\AppxManifest.template.xml')
    $manifest = $manifest.Replace('@NAME@', (& $esc $identity)).Replace('@PUBLISHER@', (& $esc $publisher))
    $manifest = $manifest.Replace('@PUBLISHER_NAME@', (& $esc $publisherName)).Replace('@VERSION@', $v4)
    [IO.File]::WriteAllText((Join-Path $layout 'AppxManifest.xml'), $manifest, (New-Object Text.UTF8Encoding $false))

    # resources.pri lets Windows pick the .scale-200 logos on HiDPI screens.
    $makepri = Find-SdkTool 'makepri.exe'
    if ($makepri) {
      $cfg = Join-Path $work 'priconfig.xml'
      Invoke-Native $makepri @('createconfig', '/cf', $cfg, '/dq', 'en-US', '/o')
      Invoke-Native $makepri @('new', '/pr', $layout, '/cf', $cfg, '/mn', (Join-Path $layout 'AppxManifest.xml'), '/of', (Join-Path $layout 'resources.pri'), '/o')
    } else {
      Write-Host '    makepri.exe not found: packaging without resources.pri (logos at 100% only)' -ForegroundColor Yellow
    }

    $msix = Join-Path $Out "Euphonia-$Version.msix"
    Invoke-Native $makeappx @('pack', '/d', $layout, '/p', $msix, '/o')
    # Store uploads go in unsigned (the Store signs them). Sign only when asked to, e.g. for a
    # sideload test with -Sign selfsigned (the certificate subject must equal the Publisher).
    if ($SignTool -and $Sign -ne 'auto') { Invoke-Sign $msix -Force }
    Remove-Item -Recurse -Force $work
    Write-Host "    $msix" -ForegroundColor Green
  }
} finally {
  if ($TempPfx -and (Test-Path $TempPfx)) { Remove-Item -Force $TempPfx }
}

Step "Done: $Out"
