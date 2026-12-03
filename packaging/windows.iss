#ifndef StageDir
  #error StageDir is required
#endif
#ifndef OutputDir
  #error OutputDir is required
#endif
#ifndef AppVersion
  #error AppVersion is required
#endif

[Setup]
AppId={{8548B9A8-9061-4D75-9262-F67871651696}
AppName=Batik
AppVersion={#AppVersion}
DefaultDirName={localappdata}\Programs\Batik
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
OutputDir={#OutputDir}
OutputBaseFilename=Batik-windows-x86_64-setup
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
UninstallDisplayIcon={app}\bin\batik.exe

[Files]
Source: "{#StageDir}\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs

[Icons]
Name: "{autoprograms}\Batik"; Filename: "{app}\bin\batik.exe"

[Run]
Filename: "{app}\bin\batik.exe"; Description: "Open Batik"; Flags: nowait postinstall skipifsilent
