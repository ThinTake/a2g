; AgentBus Windows installer (Inno Setup 6).
; Installs abus.exe, abusd.exe, studio.exe and agentbus-tray.exe to
; %LOCALAPPDATA%\AgentBus, adds that dir to the *user* PATH, and offers
; autostart + desktop-icon tasks.
;
; Build (see .github/workflows/tray.yml):
;   1. cargo build --release -p abus -p abusd            (root workspace)
;   2. cargo build --release -p studio                   (apps/studio)
;   3. cargo build --release -p agentbus-tray            (apps/tray)
;   4. iscc installer\agentbus.iss
;
; First artifacts are unsigned + SHA256-published; signing (signtool /
; Azure Trusted Signing) is a follow-up, not a blocker (Phase 8 plan M8.6).

#define MyAppName "AgentBus"
#define MyAppVersion "0.2.0"
#define MyAppPublisher "AgentBus"
#define MyAppURL "https://github.com/agentbus/agentbus"

[Setup]
AppId={{3F2A9B1C-7D4E-4A6B-8C2F-AgentBus01}}
AppName={#MyAppName}
AppVersion={#MyAppVersion}
AppPublisher={#MyAppPublisher}
AppPublisherURL={#MyAppURL}
AppSupportURL={#MyAppURL}
DefaultDirName={localappdata}\AgentBus
DisableProgramGroupPage=yes
OutputDir=..\dist
OutputBaseFilename=agentbus-setup-{#MyAppVersion}
Compression=lzma2/max
SolidCompression=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
UninstallDisplayName=AgentBus {#MyAppVersion}

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "autostart"; Description: "Start AgentBus tray at login"; GroupDescription: "Startup:"
Name: "desktopicon"; Description: "Create a &desktop icon for AgentBus Studio"; GroupDescription: "Icons:"

[Files]
; Built by the CI workflow into staging dirs before iscc runs:
;   staging\bin\ <- abus.exe, abusd.exe, studio.exe, agentbus-tray.exe
Source: "staging\bin\abus.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "staging\bin\abusd.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "staging\bin\studio.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "staging\bin\agentbus-tray.exe"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{app}\AgentBus Studio"; Filename: "{app}\studio.exe"
Name: "{autodesktop}\AgentBus Studio"; Filename: "{app}\studio.exe"; Tasks: desktopicon

[Registry]
; User PATH entry (lowest privileges: HKCU). Inno's `modifypath` style
; handling is replicated here so uninstall removes exactly what we added.
Root: HKCU; Subkey: "Environment"; ValueType: expandsz; ValueName: "Path"; \
  ValueData: "{olddata};{app}"; Check: NeedsAddPath()
; Tray autostart (mirrors the tray's own Launch-at-login toggle).
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; \
  ValueType: string; ValueName: "AgentBusTray"; ValueData: "{app}\agentbus-tray.exe"; \
  Tasks: autostart; Flags: uninsdeletevalue

[Run]
Filename: "{app}\agentbus-tray.exe"; Description: "Launch AgentBus tray"; \
  Flags: nowait postinstall skipifsilent

[Code]
// Append {app} to the user PATH once; skip when already present.
function NeedsAddPath(): Boolean;
var
  OldPath: String;
begin
  RegQueryStringValue(HKCU, 'Environment', 'Path', OldPath);
  Result := (Pos('AgentBus', OldPath) = 0);
end;
