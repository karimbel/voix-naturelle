; Installateur Windows : un seul fichier, sans droits d'administrateur.
[Setup]
AppId={{B6E0B3B4-5B0E-4C0A-9A43-6B1D2F0C7A11}
AppName=Voix naturelle
AppVersion={#Version}
AppPublisher=karimbel
DefaultDirName={autopf}\Voix naturelle
DefaultGroupName=Voix naturelle
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
OutputDir=target\installation
OutputBaseFilename=Voix-naturelle-{#Version}-installation
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
UninstallDisplayIcon={app}\Voix naturelle.exe

[Languages]
Name: "fr"; MessagesFile: "compiler:Languages\French.isl"

[Tasks]
Name: "bureau"; Description: "{cm:CreateDesktopIcon}"

[Files]
Source: "dist\Voix naturelle\*"; DestDir: "{app}"; Flags: recursesubdirs ignoreversion

[Icons]
Name: "{autoprograms}\Voix naturelle"; Filename: "{app}\Voix naturelle.exe"
Name: "{autodesktop}\Voix naturelle"; Filename: "{app}\Voix naturelle.exe"; Tasks: bureau

[Run]
Filename: "{app}\Voix naturelle.exe"; Description: "{cm:LaunchProgram,Voix naturelle}"; Flags: nowait postinstall skipifsilent
