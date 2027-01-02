; The Windows installer. Inno Setup reads this file and runs no program of ours.
;
;   ISCC /DAppVersion=0.1.0 /DAppBuild=1234 packaging\windows\enedi.iss
;
; It packs dist\Enedi, which core/examples/package_windows.rs lays out, and dist\Enedi.ico.
; Everything goes in the person's own account, so Windows asks for no administrator.
; Saves, books and logs are in %APPDATA%\DungeonMaster, and nothing here touches them.

#ifndef AppVersion
  #error Name the version: /DAppVersion=0.1.0
#endif
#ifndef AppBuild
  #error Name the build: /DAppBuild=1234
#endif

[Setup]
; Windows knows an installed Enedi by this id. A new one would install a second copy.
AppId={{7E0C6A52-3F0B-4B57-9C7A-3B1C2C7D4E11}
AppName=Enedi
AppVersion={#AppVersion} ({#AppBuild})
AppVerName=Enedi {#AppVersion}
AppPublisher=Enedi
VersionInfoVersion={#AppVersion}.{#AppBuild}
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0.17763
DefaultDirName={autopf}\Enedi
DisableProgramGroupPage=yes
DisableDirPage=auto
CloseApplications=yes
RestartApplications=no
SourceDir=..\..\dist
OutputDir=.
OutputBaseFilename=Enedi-Windows-Setup
SetupIconFile=Enedi.ico
UninstallDisplayIcon={app}\Enedi.ico
UninstallDisplayName=Enedi
WizardStyle=modern
Compression=lzma2
SolidCompression=yes

[InstallDelete]
; A file that a newer version no longer ships must not stay behind.
Type: filesandordirs; Name: "{app}\engine"
Type: filesandordirs; Name: "{app}\studio-web"

[Files]
Source: "Enedi\*"; DestDir: "{app}"; Flags: recursesubdirs createallsubdirs ignoreversion
Source: "Enedi.ico"; DestDir: "{app}"; Flags: ignoreversion

[Tasks]
Name: "desktopicon"; Description: "Put Enedi on the desktop"; Flags: unchecked

[Icons]
Name: "{autoprograms}\Enedi"; Filename: "{app}\Enedi.exe"; IconFilename: "{app}\Enedi.ico"
Name: "{autodesktop}\Enedi"; Filename: "{app}\Enedi.exe"; IconFilename: "{app}\Enedi.ico"; Tasks: desktopicon

[Run]
Filename: "{app}\Enedi.exe"; Description: "Open Enedi"; Flags: nowait postinstall skipifsilent
