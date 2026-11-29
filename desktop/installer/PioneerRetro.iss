#ifndef AppVersion
#define AppVersion "0.2.13"
#endif
[Setup]
AppId={{566315C0-3EFA-4A75-991C-8D3B99207791}
AppName=Pioneer Retro
AppVersion={#AppVersion}
AppPublisher=Retro Audio
DefaultDirName={localappdata}\Programs\Pioneer Retro
DefaultGroupName=Pioneer Retro
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
OutputDir=..\..\dist
OutputBaseFilename=PioneerRetro-Setup-{#AppVersion}-x64
SetupIconFile=..\assets\icon.ico
UninstallDisplayIcon={app}\pioneer-retro.exe
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
CloseApplications=yes
[Files]
Source: "..\target\release\pioneer-retro.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\web\radio\WORLD-ATLAS-LICENSE.txt"; DestDir: "{app}"; Flags: ignoreversion
[Tasks]
Name: "desktopicon"; Description: "Create a desktop shortcut"; Flags: unchecked
[Icons]
Name: "{group}\Pioneer Retro"; Filename: "{app}\pioneer-retro.exe"
Name: "{autodesktop}\Pioneer Retro"; Filename: "{app}\pioneer-retro.exe"; Tasks: desktopicon
[Run]
Filename: "{app}\pioneer-retro.exe"; Description: "Launch Pioneer Retro"; Flags: nowait postinstall skipifsilent
