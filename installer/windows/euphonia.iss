; Euphonia - Windows installer (Inno Setup 6.7 or newer: https://jrsoftware.org/isdl.php)
;
; Normally built by scripts/windows/package.ps1, which passes the defines below. By hand:
;   iscc /DSourceExe=..\..\target\dist\toki.exe installer\windows\euphonia.iss
;
; Defines (all optional, /DName=value on the iscc command line):
;   SourceExe    the game exe to ship, full path (default <repo>\target\dist\toki.exe)
;   AppVersion   version shown in Setup and Apps & features (default: the exe's ProductVersion)
;   OutputDir    where Setup lands, full path (default <repo>\dist\windows)
;   OutputName   Setup file name without .exe (default Euphonia-Setup-<version>)
;   SongsDir     a songs\ folder to ship next to the exe (private builds; default: none)
;   NoVCRedist   don't check for / install the Microsoft Visual C++ runtime
;   Sign         sign Setup + uninstaller with the sign tool named "toki"
;                (iscc "/Stoki=signtool sign ... $f"; package.ps1 sets this up)
;   WebInstall   build the small web installer instead (euphonia-web.iss sets this): Setup asks
;                tokigame.com for the latest release, downloads Euphonia.exe, checks its SHA-256
;                and installs it. /BETA=1 on Setup's command line takes the beta channel.
;
; Install: C:\UnpaidInternGames\Euphonia by default, per user, no admin prompt. The folder stays
; writable by the player, so the game's own self-updater (src/update.rs) keeps working.
; Command line (Inno Setup's standard switches, plus Euphonia's own /LAUNCH=1):
;   Euphonia-Setup.exe /VERYSILENT /SUPPRESSMSGBOXES            quiet install, default options
;   Euphonia-Setup.exe /SILENT /DIR="D:\Games\Euphonia"             progress bar only, other folder
;   Euphonia-Setup.exe /VERYSILENT /MERGETASKS="!desktopicon"   no desktop shortcut
;   Euphonia-Setup.exe /VERYSILENT /LAUNCH=1                    start the game when done
;   Euphonia-Setup.exe /ALLUSERS                                for every account (asks for admin)
;   Euphonia-Setup.exe /LOG="%TEMP%\euphonia-setup.log"             write a log
;   unins000.exe /VERYSILENT                                quiet uninstall (keeps player data)

#if Ver < EncodeVer(6, 7, 0)
  #error Euphonia's installer needs Inno Setup 6.7.0 or newer (custom background image support)
#endif

#define AppName       "Euphonia"
#define Publisher     "Unpaid Intern Games"
#define PublisherDir  "UnpaidInternGames"
#define AppURL        "https://tokigame.com"
#define ExeName       "Euphonia.exe"

#ifdef WebInstall
  ; The game's version is only known at install time (code:LatestVersion).
  #define AppVersion "latest"
  #define AppVersionNum "1.0.0.0"
  #ifndef OutputName
    #define OutputName "EuphoniaInstaller"
  #endif
#else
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
  #ifndef OutputName
    #define OutputName "Euphonia-Setup-" + AppVersion
  #endif
#endif
#ifndef OutputDir
  #define OutputDir AddBackslash(SourcePath) + "..\..\dist\windows"
#endif

[Setup]
; Never change AppId: it is how Setup finds an existing install to upgrade, and how Windows
; tells this game apart from every other one in Apps & features.
AppId={{1FA39B9A-C67D-4A0C-9FAE-4E128E14E715}
AppName={#AppName}
#ifdef WebInstall
AppVersion={code:LatestVersion}
AppVerName={#AppName}
#else
AppVersion={#AppVersion}
AppVerName={#AppName} {#AppVersion}
#endif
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
; Close a running Euphonia before files are replaced (Windows Restart Manager).
CloseApplications=yes
RestartApplications=no
UninstallDisplayName={#AppName}
UninstallDisplayIcon={app}\{#ExeName}
SetupLogging=yes

; ---- output ----
OutputDir={#OutputDir}
OutputBaseFilename={#OutputName}
SetupIconFile=..\..\assets\icon\euphonia.ico
Compression=lzma2/ultra64
SolidCompression=yes
#ifdef Sign
SignTool=toki
SignedUninstaller=yes
#endif

; ---- look: the Euphonia brand (ink, pink ball, white paddle), always dark ----
WizardStyle=modern dark includetitlebar hidebevels
WizardBackColor=#14102a
WizardBackImageFile=art\back-596.png,art\back-993.png,art\back-1490.png
WizardImageFile=art\side-202.png,art\side-337.png,art\side-535.png
WizardSmallImageFile=art\small-58.png,art\small-97.png,art\small-160.png
DisableWelcomePage=no
DisableReadyPage=yes
ShowLanguageDialog=no

[Languages]
Name: "en"; MessagesFile: "compiler:Default.isl"

[Messages]
SetupWindowTitle=Euphonia Setup
WelcomeLabel1=Welcome to Euphonia
WelcomeLabel2=A one-paddle rhythm game. Balls launch from the horizon of a concert stage and land on your paddle exactly on the beat.%n%nThis installs [name/ver] on your PC. It takes a few seconds.
SelectTasksLabel2=Pick what you'd like, then click Install.
SelectDirLabel3=Euphonia goes into this folder. You can play from anywhere you like - the game keeps your scores and settings in your user profile, not here.
FinishedHeadingLabel=Euphonia is ready
FinishedLabel=[name/ver] is installed. Catch the beat!
FinishedLabelNoIcons=[name/ver] is installed. Catch the beat!
ClickFinish=
BeveledLabel=Unpaid Intern Games  |  tokigame.com

[CustomMessages]
ShortcutsGroup=Shortcuts:
DesktopShortcut=Put Euphonia on the desktop
PlayNow=Play Euphonia now
DirNotWritable=Euphonia can't be installed into%n%n%1%n%nwithout administrator rights. Pick another folder (for example one inside your user folder), or start Setup again with /ALLUSERS.
VCRedistStatus=Installing the Microsoft Visual C++ runtime...
VCRedistFailed=Euphonia is installed, but the Microsoft Visual C++ runtime it needs couldn't be set up (%1).%n%nIf the game doesn't start, install it from https://aka.ms/vc14/vc_redist.x64.exe
WebWelcome=A one-paddle rhythm game. Balls launch from the horizon of a concert stage and land on your paddle exactly on the beat.%n%nThis downloads the latest Euphonia (%1, %2 MB) from tokigame.com and installs it on your PC.
WebFinished=Euphonia %1 is installed. Catch the beat!
WebNoServer=Euphonia Setup couldn't reach tokigame.com to get the latest version (%1).%n%nCheck your internet connection and run Setup again.
WebDownloadCaption=Downloading Euphonia
WebDownloadDesc=Getting Euphonia %1 from tokigame.com...
WebDownloadFailed=Euphonia couldn't be downloaded (%1).%n%nCheck your internet connection and run Setup again.
DeleteData=Also delete your Euphonia scores, settings, playlists and downloaded songs?%n%n(%1)%n%nChoose No to keep them for a later install.

[Tasks]
Name: "desktopicon"; Description: "{cm:DesktopShortcut}"; GroupDescription: "{cm:ShortcutsGroup}"

[InstallDelete]
; Leftovers of the game's self-updater (src/update.rs).
Type: files; Name: "{app}\Euphonia.exe.old"
Type: files; Name: "{app}\Euphonia.exe.new"
; Installed as Euphonia before the rename: the old exe, its updater leftovers and its shortcuts go.
Type: files; Name: "{app}\Euphonia.exe"
Type: files; Name: "{app}\Euphonia.exe.old"
Type: files; Name: "{app}\Euphonia.exe.new"
Type: files; Name: "{autoprograms}\Euphonia.lnk"
Type: files; Name: "{autodesktop}\Euphonia.lnk"

[Dirs]
; Keep the install writable for the self-updater when installed for all users.
Name: "{app}"; Permissions: users-modify; Check: IsAdminInstallMode

[Files]
#ifdef WebInstall
; Downloaded into {tmp} before the install starts (see [Code]).
Source: "{tmp}\Euphonia.exe"; DestDir: "{app}"; DestName: "{#ExeName}"; Flags: external ignoreversion; ExternalSize: 320000000
#else
Source: "{#SourceExe}"; DestDir: "{app}"; DestName: "{#ExeName}"; Flags: ignoreversion
#endif
#ifdef SongsDir
Source: "{#SongsDir}\*"; DestDir: "{app}\songs"; Flags: ignoreversion recursesubdirs createallsubdirs
#endif

[Icons]
Name: "{autoprograms}\{#AppName}"; Filename: "{app}\{#ExeName}"; Comment: "Euphonia - a one-paddle rhythm game"
Name: "{autodesktop}\{#AppName}"; Filename: "{app}\{#ExeName}"; Comment: "Euphonia - a one-paddle rhythm game"; Tasks: desktopicon

[Registry]
; .toki level files and euphonia:// links (the website's "Play in Euphonia" buttons) open with
; Euphonia. Same values the game writes itself on start (src/winassoc.rs), so they work before
; the first launch too. The ProgId stays Toki.Level, like in the game.
Root: HKA; Subkey: "Software\Classes\.toki"; ValueType: string; ValueName: ""; ValueData: "Toki.Level"; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\Toki.Level"; ValueType: string; ValueName: ""; ValueData: "Euphonia level"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\Toki.Level\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: """{app}\{#ExeName}"",0"
Root: HKA; Subkey: "Software\Classes\Toki.Level\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\{#ExeName}"" ""%1"""
Root: HKA; Subkey: "Software\Classes\euphonia"; ValueType: string; ValueName: ""; ValueData: "URL:Euphonia"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\euphonia"; ValueType: string; ValueName: "URL Protocol"; ValueData: ""
Root: HKA; Subkey: "Software\Classes\euphonia\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: """{app}\{#ExeName}"",0"
Root: HKA; Subkey: "Software\Classes\euphonia\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\{#ExeName}"" ""%1"""
; Win+R -> "euphonia" (and the Euphonia-era entry goes)
Root: HKA; Subkey: "Software\Microsoft\Windows\CurrentVersion\App Paths\Euphonia.exe"; ValueType: none; Flags: deletekey
Root: HKA; Subkey: "Software\Microsoft\Windows\CurrentVersion\App Paths\{#ExeName}"; ValueType: string; ValueName: ""; ValueData: "{app}\{#ExeName}"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Microsoft\Windows\CurrentVersion\App Paths\{#ExeName}"; ValueType: string; ValueName: "Path"; ValueData: "{app}"

[Run]
Filename: "{app}\{#ExeName}"; Description: "{cm:PlayNow}"; Flags: nowait postinstall skipifsilent
; Silent installs: /LAUNCH=1 starts the game at the end.
Filename: "{app}\{#ExeName}"; Flags: nowait runasoriginaluser; Check: LaunchAfterSilentInstall

[UninstallDelete]
Type: files; Name: "{app}\Euphonia.exe.old"
Type: files; Name: "{app}\Euphonia.exe.new"
Type: files; Name: "{app}\Euphonia.exe.old"
Type: dirifempty; Name: "{app}\songs"
Type: dirifempty; Name: "{app}"

[Code]
const
  VCRedistUrl = 'https://aka.ms/vc14/vc_redist.x64.exe';
  ServerUrl = 'https://tokigame.com';

#ifdef WebInstall
{ ---------------------------------------------------------------- web install }

var
  GameVersion, GameUrl, GameSha: String;
  GameSize: Int64;
  DownloadPage: TDownloadWizardPage;

{ The value of "Key" in a flat JSON text, searched from position From on: a string (without
  escapes, which these values don't have) or a number. '' when missing. }
function JsonValue(const Json, Key: String; From: Integer): String;
var
  S: String;
  P, Q: Integer;
begin
  Result := '';
  S := Copy(Json, From, Length(Json));
  P := Pos('"' + Key + '"', S);
  if P = 0 then
    Exit;
  S := Copy(S, P + Length(Key) + 2, Length(S));
  P := Pos(':', S);
  if P = 0 then
    Exit;
  S := Trim(Copy(S, P + 1, Length(S)));
  if S = '' then
    Exit;
  if S[1] = '"' then
  begin
    S := Copy(S, 2, Length(S));
    Q := Pos('"', S);
    if Q > 0 then
      Result := Copy(S, 1, Q - 1);
    StringChangeEx(Result, '\/', '/', True);
  end else
  begin
    Q := 1;
    while (Q <= Length(S)) and (S[Q] >= '0') and (S[Q] <= '9') do
      Q := Q + 1;
    Result := Copy(S, 1, Q - 1);
  end;
end;

{ Ask tokigame.com what the latest Euphonia is: the same public endpoint the game's own updater
  uses (src/update.rs). The download must be on tokigame.com and carries its SHA-256. }
function FetchLatest(var Error: String): Boolean;
var
  Api: String;
  Raw: AnsiString;
  Json: String;
  D: Integer;
begin
  Result := False;
  Api := ServerUrl + '/api/game/updates?platform=windows&current=0.0.0';
  if ExpandConstant('{param:BETA|0}') = '1' then
    Api := Api + '&channel=beta';
  try
    DownloadTemporaryFile(Api, 'euphonia-latest.json', '', nil);
  except
    Error := GetExceptionMessage;
    Exit;
  end;
  if not LoadStringFromFile(ExpandConstant('{tmp}\euphonia-latest.json'), Raw) then
  begin
    Error := 'no answer';
    Exit;
  end;
  Json := String(Raw);
  GameVersion := JsonValue(Json, 'version', 1);
  D := Pos('"download"', Json);
  if D = 0 then
  begin
    Error := 'no download in the answer';
    Exit;
  end;
  GameUrl := JsonValue(Json, 'url', D);
  GameSha := Lowercase(JsonValue(Json, 'sha256', D));
  GameSize := StrToInt64Def(JsonValue(Json, 'size', D), 0);
  if (GameVersion = '') or (Length(GameSha) <> 64) or (Copy(GameUrl, 1, 1) <> '/') or (Copy(GameUrl, 1, 2) = '//') then
  begin
    Error := 'unexpected answer';
    Exit;
  end;
  GameUrl := ServerUrl + GameUrl;
  Log(Format('Latest Euphonia: %s, %s (%d bytes, sha256 %s)', [GameVersion, GameUrl, GameSize, GameSha]));
  Result := True;
end;

function LatestVersion(Param: String): String;
begin
  Result := GameVersion;
end;

function InitializeSetup: Boolean;
var
  Error: String;
begin
  Result := FetchLatest(Error);
  if not Result then
    SuppressibleMsgBox(FmtMessage(CustomMessage('WebNoServer'), [Error]), mbCriticalError, MB_OK, IDOK);
end;

function DownloadedGame: String;
begin
  Result := ExpandConstant('{tmp}\Euphonia.exe');
end;

{ Downloads Euphonia.exe with the progress page. True when it's there and its SHA-256 matched. }
function DownloadGameWithPage: Boolean;
begin
  Result := FileExists(DownloadedGame);
  if Result then
    Exit;
  DownloadPage.Clear;
  DownloadPage.Add(GameUrl, 'Euphonia.exe', GameSha);
  DownloadPage.Show;
  try
    try
      DownloadPage.Download;
      Result := True;
    except
      if not DownloadPage.AbortedByUser then
        SuppressibleMsgBox(FmtMessage(CustomMessage('WebDownloadFailed'), [GetExceptionMessage]), mbCriticalError, MB_OK, IDOK);
      Result := False;
    end;
  finally
    DownloadPage.Hide;
  end;
end;

function OnSilentDownloadProgress(const Url, FileName: String; const Progress, ProgressMax: Int64): Boolean;
begin
  if ProgressMax > 0 then
    WizardForm.StatusLabel.Caption := FmtMessage(CustomMessage('WebDownloadDesc'), [GameVersion]) +
      Format(' %d%%', [Integer(Progress * 100 div ProgressMax)]);
  Result := True;
end;

{ Silent installs never click Next, so they download here instead. }
function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  Result := '';
  if FileExists(DownloadedGame) then
    Exit;
  try
    DownloadTemporaryFile(GameUrl, 'Euphonia.exe', GameSha, @OnSilentDownloadProgress);
  except
    Result := FmtMessage(CustomMessage('WebDownloadFailed'), [GetExceptionMessage]);
  end;
end;

procedure InitializeWizard;
begin
  WizardForm.WelcomeLabel2.Caption := FmtMessage(CustomMessage('WebWelcome'), [GameVersion, IntToStr(Integer(GameSize div 1048576))]);
  DownloadPage := CreateDownloadPage(CustomMessage('WebDownloadCaption'), FmtMessage(CustomMessage('WebDownloadDesc'), [GameVersion]), nil);
  DownloadPage.ShowBaseNameInsteadOfUrl := True;
end;
#endif

{ ---------------------------------------------------------------- page tweaks }

procedure CurPageChanged(CurPageID: Integer);
begin
  { No Ready page: the last page before installing says Install, not Next. }
  if CurPageID = wpSelectTasks then
    WizardForm.NextButton.Caption := SetupMessage(msgButtonInstall);
#ifdef WebInstall
  { Setup fills the Finish text in when the page opens, so the version goes in here. }
  if CurPageID = wpFinished then
    WizardForm.FinishedLabel.Caption := FmtMessage(CustomMessage('WebFinished'), [GameVersion]);
#endif
end;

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
#ifdef WebInstall
  if CurPageID = wpSelectTasks then
  begin
    Result := DownloadGameWithPage;
    Exit;
  end;
#endif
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
{ Euphonia.exe is built with MSVC and loads the VC++ 2015-2022+ runtime (vcruntime140.dll,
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
  if RegQueryStringValue(HKCU, 'Software\Classes\euphonia\shell\open\command', '', Cmd)
    and (Pos(Lowercase(ExpandConstant('{app}\{#ExeName}')), Lowercase(Cmd)) > 0) then
    RegDeleteKeyIncludingSubkeys(HKCU, 'Software\Classes\euphonia');
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var
  Data, Parent: String;
begin
  if CurUninstallStep = usUninstall then
    RemoveUserFileAssociation;

  if CurUninstallStep = usPostUninstall then
  begin
    { Player data: %APPDATA%\Euphonia (scores, settings, playlists, downloaded songs, caches;
      the game moved it there from %APPDATA%\Euphonia). 
      Kept unless the player says otherwise; silent uninstalls always keep it. }
    Data := ExpandConstant('{userappdata}\Euphonia');
    if DirExists(Data) and not UninstallSilent then
      if MsgBox(FmtMessage(CustomMessage('DeleteData'), [Data]), mbConfirmation, MB_YESNO or MB_DEFBUTTON2) = IDYES then
        DelTree(Data, True, True, True);

    { C:\UnpaidInternGames goes too once the last game in it is uninstalled. }
    Parent := ExtractFileDir(ExpandConstant('{app}'));
    if CompareText(ExtractFileName(Parent), '{#PublisherDir}') = 0 then
      RemoveDir(Parent);
  end;
end;
