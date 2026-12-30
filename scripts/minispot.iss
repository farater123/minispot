; Inno Setup script for minispot (Windows x64).
; Build with: ISCC.exe /DVersion=1.1.0 /DSourceDir=dist\minispot-1.1.0-windows-x64 scripts\minispot.iss
#ifndef Version
  #define Version "1.1.0"
#endif
#ifndef SourceDir
  #define SourceDir "..\dist\minispot-" + Version + "-windows-x64"
#endif

[Setup]
AppId={{7C1D6E64-3F4B-4D2A-9A7E-4C1B5D8E2F10}
AppName=minispot
AppVersion={#Version}
AppPublisher=minispot contributors
DefaultDirName={autopf}\minispot
DefaultGroupName=minispot
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
OutputDir=..\dist
OutputBaseFilename=minispot-{#Version}-windows-x64-setup
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
UninstallDisplayName=minispot

[Languages]
Name: "russian"; MessagesFile: "compiler:Languages\Russian.isl"
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
Source: "{#SourceDir}\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs

[Icons]
Name: "{group}\minispot"; Filename: "{app}\minispot-player.exe"
Name: "{group}\minispot sync"; Filename: "{app}\minispot-sync.exe"; Parameters: "--config ""{userappdata}\minispot\config.toml"""; Comment: "Telegram sync (CLI)"
Name: "{group}\{cm:UninstallProgram,minispot}"; Filename: "{uninstallexe}"
Name: "{autodesktop}\minispot"; Filename: "{app}\minispot-player.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\minispot-player.exe"; Description: "{cm:LaunchProgram,minispot}"; Flags: nowait postinstall skipifsilent
