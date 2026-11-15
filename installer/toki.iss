; Toki - Windows installer (Inno Setup 6). Built by .github/workflows/release.yml:
;   ISCC /DVersion=0.1.1 /DSourceDir=<folder with Toki.exe> /DOutputDir=<out> installer\toki.iss
; Per-user install (no admin) to %LOCALAPPDATA%\Programs\Toki, Start menu shortcut, uninstaller.
; The in-game updater runs it with /VERYSILENT /SUPPRESSMSGBOXES /NORESTART /CLOSEAPPLICATIONS;
; after a silent install the game is started again.

#ifndef Version
  #define Version "0.0.0"
#endif
#ifndef SourceDir
  #define SourceDir "..\dist\windows"
#endif
#ifndef OutputDir
  #define OutputDir "..\dist\release"
#endif

[Setup]
AppId={{6E8B2B61-3C77-4F0B-9B4E-7D0A2F5C1A44}
AppName=Toki
AppVersion={#Version}
AppVerName=Toki {#Version}
AppPublisher=klokwark
AppPublisherURL=https://tokigame.com
AppSupportURL=https://tokigame.com
VersionInfoVersion={#Version}
DefaultDirName={localappdata}\Programs\Toki
DefaultGroupName=Toki
DisableProgramGroupPage=yes
DisableDirPage=yes
DisableReadyPage=yes
PrivilegesRequired=lowest
OutputDir={#OutputDir}
OutputBaseFilename=Toki-Windows-Setup
SetupIconFile=..\assets\icon\toki.ico
UninstallDisplayIcon={app}\Toki.exe
UninstallDisplayName=Toki
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
CloseApplications=yes
RestartApplications=no

[Tasks]
Name: "desktopicon"; Description: "Create a desktop shortcut"; Flags: unchecked

[Files]
Source: "{#SourceDir}\Toki.exe"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\Toki"; Filename: "{app}\Toki.exe"
Name: "{autodesktop}\Toki"; Filename: "{app}\Toki.exe"; Tasks: desktopicon

[Run]
; Normal install: offer to start the game. Silent install (in-game update): start it again.
Filename: "{app}\Toki.exe"; Description: "Play Toki"; Flags: nowait postinstall skipifsilent
Filename: "{app}\Toki.exe"; Flags: nowait; Check: WizardSilent
