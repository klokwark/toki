; Toki - Windows installer (Inno Setup 6.7 or newer: https://jrsoftware.org/isdl.php)
;
; Normally built by scripts/windows/package.ps1, which passes the defines below. By hand:
;   iscc /DSourceExe=..\..\target\dist\toki.exe installer\windows\toki.iss
;
; Defines (all optional, /DName=value on the iscc command line):
;   SourceExe    the game exe to ship, full path (default <repo>\target\dist\toki.exe)
;   AppVersion   version shown in Setup and Apps & features (default: the exe's ProductVersion)
;   OutputDir    where Setup lands, full path (default <repo>\dist\windows)
;   OutputName   Setup file name without .exe (default Toki-Setup-<version>)
;   SongsDir     a songs\ folder to ship next to the exe (private builds; default: none)
;   NoVCRedist   don't check for / install the Microsoft Visual C++ runtime
;   Sign         sign Setup + uninstaller with the sign tool named "toki"
;                (iscc "/Stoki=signtool sign ... $f"; package.ps1 sets this up)
;
; Install: C:\UnpaidInternGames\Toki by default, per user, no admin prompt. The folder stays
; writable by the player, so the game's own self-updater (src/update.rs) keeps working.
; Command line (Inno Setup's standard switches, plus Toki's own /LAUNCH=1):
;   Toki-Setup.exe /VERYSILENT /SUPPRESSMSGBOXES            quiet install, default options
;   Toki-Setup.exe /SILENT /DIR="D:\Games\Toki"             progress bar only, other folder
;   Toki-Setup.exe /VERYSILENT /MERGETASKS="!desktopicon"   no desktop shortcut
;   Toki-Setup.exe /VERYSILENT /LAUNCH=1                    start the game when done
;   Toki-Setup.exe /ALLUSERS                                for every account (asks for admin)
;   Toki-Setup.exe /LOG="%TEMP%\toki-setup.log"             write a log
;   unins000.exe /VERYSILENT                                quiet uninstall (keeps player data)

#if Ver < EncodeVer(6, 7, 0)
  #error Toki's installer needs Inno Setup 6.7.0 or newer (custom background image support)
#endif

#define AppName       "Toki"
#define Publisher     "Unpaid Intern Games"
#define PublisherDir  "UnpaidInternGames"
#define AppURL        "https://tokigame.com"
#define ExeName       "Toki.exe"

#ifndef SourceExe
  #define SourceExe AddBackslash(SourcePath) + "..\..\target\dist\toki.exe"
#endif
#if !FileExists(SourceExe)
  #error SourceExe not found - build the game first (cargo build --profile dist) or pass /DSourceExe=...
#endif
#ifndef AppVersion
  #define AppVersion GetFileProductVersionString(SourceExe)
#endif
; Numeric a.b.c.d for Setup's own version resource (from the exe, which build.rs stamps).
#define AppVersionNum GetVersionNumbersString(SourceExe)
#ifndef OutputDir
  #define OutputDir AddBackslash(SourcePath) + "..\..\dist\windows"
#endif
#ifndef OutputName
  #define OutputName "Toki-Setup-" + AppVersion
#endif

[Setup]
; Never change AppId: it is how Setup finds an existing install to upgrade, and how Windows
; tells this game apart from every other one in Apps & features.
AppId={{1FA39B9A-C67D-4A0C-9FAE-4E128E14E715}
AppName={#AppName}
AppVersion={#AppVersion}
AppVerName={#AppName} {#AppVersion}
AppPublisher={#Publisher}
AppPublisherURL={#AppURL}
AppSupportURL={#AppURL}
AppUpdatesURL={#AppURL}
AppCopyright=(c) 2026 Liliya - klokwark.com
VersionInfoVersion={#AppVersionNum}
VersionInfoProductName={#AppName}
VersionInfoProductTextVersion={#AppVersion}
VersionInfoDescription={#AppName} Setup
VersionInfoCompany={#Publisher}

; ---- where it goes ----
DefaultDirName={sd}\{#PublisherDir}\{#AppName}
DisableDirPage=auto
UsePreviousAppDir=yes
DisableProgramGroupPage=yes
DefaultGroupName={#AppName}
; Per user, no UAC prompt. /ALLUSERS on the command line installs for everyone instead.
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=commandline
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
ChangesAssociations=yes
; Close a running Toki before files are replaced (Windows Restart Manager).
CloseApplications=yes
RestartApplications=no
UninstallDisplayName={#AppName}
UninstallDisplayIcon={app}\{#ExeName}
SetupLogging=yes

; ---- output ----
OutputDir={#OutputDir}
OutputBaseFilename={#OutputName}
SetupIconFile=..\..\assets\icon\toki.ico
Compression=lzma2/ultra64
SolidCompression=yes
#ifdef Sign
SignTool=toki
SignedUninstaller=yes
#endif

; ---- look: Toki's concert stage, always dark ----
WizardStyle=modern dark includetitlebar hidebevels
WizardBackColor=#0b0816
WizardBackImageFile=art\back-596.png,art\back-993.png,art\back-1490.png
WizardImageFile=art\side-202.png,art\side-337.png,art\side-535.png
WizardSmallImageFile=art\small-58.png,art\small-97.png,art\small-160.png
DisableWelcomePage=no
DisableReadyPage=yes
ShowLanguageDialog=no

[Languages]
Name: "en"; MessagesFile: "compiler:Default.isl"

[Messages]
SetupWindowTitle=Toki Setup
WelcomeLabel1=Welcome to Toki
WelcomeLabel2=A one-paddle rhythm game. Balls launch from the horizon of a concert stage and land on your paddle exactly on the beat.%n%nThis installs [name/ver] on your PC. It takes a few seconds.
SelectDirLabel3=Toki goes into this folder. You can play from anywhere you like - the game keeps your scores and settings in your user profile, not here.
FinishedHeadingLabel=Toki is ready
FinishedLabel=[name/ver] is installed. Catch the beat!
FinishedLabelNoIcons=[name/ver] is installed. Catch the beat!
ClickFinish=
BeveledLabel=Unpaid Intern Games  |  tokigame.com

[CustomMessages]
ShortcutsGroup=Shortcuts:
DesktopShortcut=Put Toki on the desktop
PlayNow=Play Toki now
DirNotWritable=Toki can't be installed into%n%n%1%n%nwithout administrator rights. Pick another folder (for example one inside your user folder), or start Setup again with /ALLUSERS.
VCRedistStatus=Installing the Microsoft Visual C++ runtime...
VCRedistFailed=Toki is installed, but the Microsoft Visual C++ runtime it needs couldn't be set up (%1).%n%nIf the game doesn't start, install it from https://aka.ms/vc14/vc_redist.x64.exe
DeleteData=Also delete your Toki scores, settings, playlists and downloaded songs?%n%n(%1)%n%nChoose No to keep them for a later install.

[Tasks]
Name: "desktopicon"; Description: "{cm:DesktopShortcut}"; GroupDescription: "{cm:ShortcutsGroup}"

[InstallDelete]
; Leftovers of the game's self-updater (src/update.rs).
Type: files; Name: "{app}\Toki.exe.old"
Type: files; Name: "{app}\Toki.exe.new"

[Dirs]
; Keep the install writable for the self-updater when installed for all users.
Name: "{app}"; Permissions: users-modify; Check: IsAdminInstallMode

[Files]
Source: "{#SourceExe}"; DestDir: "{app}"; DestName: "{#ExeName}"; Flags: ignoreversion
#ifdef SongsDir
Source: "{#SongsDir}\*"; DestDir: "{app}\songs"; Flags: ignoreversion recursesubdirs createallsubdirs
#endif

[Icons]
Name: "{autoprograms}\{#AppName}"; Filename: "{app}\{#ExeName}"; Comment: "Toki - a one-paddle rhythm game"
Name: "{autodesktop}\{#AppName}"; Filename: "{app}\{#ExeName}"; Comment: "Toki - a one-paddle rhythm game"; Tasks: desktopicon

[Registry]
; .toki level files open with Toki. Same values the game writes itself on start
; (src/winassoc.rs), so double-clicking a level works before the first launch too.
Root: HKA; Subkey: "Software\Classes\.toki"; ValueType: string; ValueName: ""; ValueData: "Toki.Level"; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\Toki.Level"; ValueType: string; ValueName: ""; ValueData: "Toki level"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\Toki.Level\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: """{app}\{#ExeName}"",0"
Root: HKA; Subkey: "Software\Classes\Toki.Level\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\{#ExeName}"" ""%1"""
; Win+R -> "toki"
Root: HKA; Subkey: "Software\Microsoft\Windows\CurrentVersion\App Paths\{#ExeName}"; ValueType: string; ValueName: ""; ValueData: "{app}\{#ExeName}"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Microsoft\Windows\CurrentVersion\App Paths\{#ExeName}"; ValueType: string; ValueName: "Path"; ValueData: "{app}"

[Run]
Filename: "{app}\{#ExeName}"; Description: "{cm:PlayNow}"; Flags: nowait postinstall skipifsilent
; Silent installs: /LAUNCH=1 starts the game at the end.
Filename: "{app}\{#ExeName}"; Flags: nowait runasoriginaluser; Check: LaunchAfterSilentInstall

[UninstallDelete]
Type: files; Name: "{app}\Toki.exe.old"
Type: files; Name: "{app}\Toki.exe.new"
Type: dirifempty; Name: "{app}\songs"
Type: dirifempty; Name: "{app}"

[Code]
const
  VCRedistUrl = 'https://aka.ms/vc14/vc_redist.x64.exe';

{ ---------------------------------------------------------------- install folder }

{ The deepest folder of Path that already exists ('' if not even the drive does). }
function DeepestExistingDir(Path: String): String;
var
  Up: String;
begin
  Result := RemoveBackslashUnlessRoot(Path);
  while (Result <> '') and not DirExists(Result) do
  begin
    Up := ExtractFileDir(Result);
    if Up = Result then
      Result := ''
    else
      Result := Up;
  end;
end;

{ Can this user create folders in Dir? (C:\ lets normal users create folders but not files,
  Program Files lets neither, so test exactly what Setup will do.) }
function CanCreateFolderIn(Dir: String): Boolean;
var
  Probe: String;
begin
  Probe := AddBackslash(Dir) + '.toki-setup-probe-' + GetDateTimeString('hhnnsszzz', #0, #0);
  Result := CreateDir(Probe);
  if Result then
    RemoveDir(Probe);
end;

function NextButtonClick(CurPageID: Integer): Boolean;
var
  Dir: String;
begin
  Result := True;
  if (CurPageID = wpSelectDir) and not IsAdminInstallMode then
  begin
    Dir := DeepestExistingDir(WizardDirValue);
    if (Dir = '') or not CanCreateFolderIn(Dir) then
    begin
      MsgBox(FmtMessage(CustomMessage('DirNotWritable'), [WizardDirValue]), mbError, MB_OK);
      Result := False;
    end;
  end;
end;

function LaunchAfterSilentInstall: Boolean;
begin
  Result := WizardSilent and (ExpandConstant('{param:LAUNCH|0}') = '1');
end;

{ ---------------------------------------------------------------- Visual C++ runtime }

#ifndef NoVCRedist
{ Toki.exe is built with MSVC and loads the VC++ 2015-2022+ runtime (vcruntime140.dll,
  msvcp140.dll). Most PCs have it already; a fresh Windows may not. }
function VCRuntimeInstalled: Boolean;
var
  Installed, Minor: Cardinal;
begin
  Result := RegQueryDWordValue(HKLM64, 'SOFTWARE\Microsoft\VisualStudio\14.0\VC\Runtimes\x64', 'Installed', Installed)
    and (Installed = 1)
    and RegQueryDWordValue(HKLM64, 'SOFTWARE\Microsoft\VisualStudio\14.0\VC\Runtimes\x64', 'Minor', Minor)
    and (Minor >= 40);
end;

function OnDownloadProgress(const Url, FileName: String; const Progress, ProgressMax: Int64): Boolean;
begin
  Result := True;
end;

procedure InstallVCRuntime;
var
  Redist: String;
  Code: Integer;
  Ok: Boolean;
begin
  if VCRuntimeInstalled then
  begin
    Log('VC++ runtime already installed');
    Exit;
  end;
  WizardForm.StatusLabel.Caption := CustomMessage('VCRedistStatus');
  try
    DownloadTemporaryFile(VCRedistUrl, 'vc_redist.x64.exe', '', @OnDownloadProgress);
  except
    Log('VC++ runtime download failed: ' + GetExceptionMessage);
    SuppressibleMsgBox(FmtMessage(CustomMessage('VCRedistFailed'), ['download failed']), mbError, MB_OK, IDOK);
    Exit;
  end;
  Redist := ExpandConstant('{tmp}\vc_redist.x64.exe');
  Code := 0;
  { It installs for the whole PC, so a per-user Setup asks Windows for admin rights here. }
  if IsAdminInstallMode then
    Ok := Exec(Redist, '/install /quiet /norestart', '', SW_SHOW, ewWaitUntilTerminated, Code)
  else
    Ok := ShellExec('runas', Redist, '/install /quiet /norestart', '', SW_SHOW, ewWaitUntilTerminated, Code);
  { 0 ok, 1638 a newer one is already there, 3010 ok but wants a reboot. ShellExec can't
    report the exit code, so check the registry again instead. }
  if Ok then
    Log(Format('vc_redist finished (%d)', [Code]))
  else
    Log(Format('vc_redist did not run: %s', [SysErrorMessage(Code)]));
  if not VCRuntimeInstalled then
    SuppressibleMsgBox(FmtMessage(CustomMessage('VCRedistFailed'), ['not installed']), mbError, MB_OK, IDOK);
end;
#endif

procedure CurStepChanged(CurStep: TSetupStep);
begin
#ifndef NoVCRedist
  if CurStep = ssPostInstall then
    InstallVCRuntime;
#endif
end;

{ ---------------------------------------------------------------- uninstall }

{ The game registers .toki files for the current user on every start (src/winassoc.rs).
  Remove that registration too if it points into this install. }
procedure RemoveUserFileAssociation;
var
  Cmd, ProgId: String;
begin
  if RegQueryStringValue(HKCU, 'Software\Classes\Toki.Level\shell\open\command', '', Cmd)
    and (Pos(Lowercase(ExpandConstant('{app}\{#ExeName}')), Lowercase(Cmd)) > 0) then
  begin
    RegDeleteKeyIncludingSubkeys(HKCU, 'Software\Classes\Toki.Level');
    if RegQueryStringValue(HKCU, 'Software\Classes\.toki', '', ProgId) and (ProgId = 'Toki.Level') then
      RegDeleteValue(HKCU, 'Software\Classes\.toki', '');
    RegDeleteKeyIfEmpty(HKCU, 'Software\Classes\.toki');
  end;
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var
  Data, Parent: String;
begin
  if CurUninstallStep = usUninstall then
    RemoveUserFileAssociation;

  if CurUninstallStep = usPostUninstall then
  begin
    { Player data: %APPDATA%\Toki (scores, settings, playlists, downloaded songs, caches).
      Kept unless the player says otherwise; silent uninstalls always keep it. }
    Data := ExpandConstant('{userappdata}\Toki');
    if DirExists(Data) and not UninstallSilent then
      if MsgBox(FmtMessage(CustomMessage('DeleteData'), [Data]), mbConfirmation, MB_YESNO or MB_DEFBUTTON2) = IDYES then
        DelTree(Data, True, True, True);

    { C:\UnpaidInternGames goes too once the last game in it is uninstalled. }
    Parent := ExtractFileDir(ExpandConstant('{app}'));
    if CompareText(ExtractFileName(Parent), '{#PublisherDir}') = 0 then
      RemoveDir(Parent);
  end;
end;
