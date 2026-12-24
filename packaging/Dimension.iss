; Installer of Dimension. scripts\build.ps1 gathers the program folder and compiles this with Inno Setup 6.

#define AppName "Dimension"
#ifndef AppVersion
  #define AppVersion "3.0.0"
#endif
#define AppPublisher "Mini-Puft"
#ifndef DistDir
  #define DistDir "dist"
#endif

[Setup]
AppId={{7C3E9A21-4B58-4E1D-9F06-2A8D5C0E71B4}
AppName={#AppName}
AppVersion={#AppVersion}
AppPublisher={#AppPublisher}
DefaultDirName={autopf}\Dimension
DefaultGroupName=Dimension
DisableProgramGroupPage=yes
UsePreviousAppDir=no
UsePreviousGroup=no
SetupIconFile=dimension.ico
OutputDir=..\installer-out
OutputBaseFilename=Dimension-Setup
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
UninstallDisplayIcon={app}\Dimension.exe
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
ChangesAssociations=yes
CloseApplications=yes

[InstallDelete]
; Remove every file of the previous version before the new files are copied.
Type: filesandordirs; Name: "{app}\_internal"
Type: filesandordirs; Name: "{app}\data"
Type: files; Name: "{app}\*.dll"

[Files]
Source: "..\{#DistDir}\Dimension\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs
Source: "..\docs\USER_GUIDE.md"; DestDir: "{app}\docs"; Flags: ignoreversion
Source: "..\docs\FILE_FORMAT.md"; DestDir: "{app}\docs"; Flags: ignoreversion
Source: "..\Standards\NASA-KSC-GP-435-Vol1-RevH.pdf"; DestDir: "{app}\docs\reference"; DestName: "KSC-GP-435_Vol1_RevH.pdf"; Flags: ignoreversion skipifsourcedoesntexist
Source: "..\data\guides\dimensioning.md"; DestDir: "{app}\docs"; DestName: "DIMENSIONING_GUIDE.md"; Flags: ignoreversion
Source: "..\data\guides\standards.md"; DestDir: "{app}\docs"; DestName: "STANDARDS_QUICK_REFERENCE.md"; Flags: ignoreversion
Source: "..\integrations\fusion\dimension_export.py"; DestDir: "{app}\integrations\fusion"; Flags: ignoreversion
Source: "..\data\guides\fusion.md"; DestDir: "{app}\docs"; DestName: "FUSION_HANDOFF.md"; Flags: ignoreversion
Source: "..\data\fonts\LICENSE_FONTS.md"; DestDir: "{app}\docs"; Flags: ignoreversion
Source: "..\LICENSE"; DestDir: "{app}\docs"; DestName: "LICENSE.txt"; Flags: ignoreversion
Source: "..\NOTICE"; DestDir: "{app}\docs"; DestName: "NOTICE.txt"; Flags: ignoreversion
Source: "..\README.md"; DestDir: "{app}\docs"; Flags: ignoreversion
Source: "..\rust\THIRD_PARTY_NOTICES.md"; DestDir: "{app}\docs"; Flags: ignoreversion

[Icons]
Name: "{group}\Dimension"; Filename: "{app}\Dimension.exe"; Comment: "Dimensioned drawings from STEP parts"
Name: "{group}\Dimension user guide"; Filename: "{app}\docs\USER_GUIDE.md"
Name: "{autodesktop}\Dimension"; Filename: "{app}\Dimension.exe"

[Registry]
Root: HKA; Subkey: "Software\Classes\.dsd"; ValueType: string; ValueName: ""; ValueData: "Dimension.Drawing"; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\Dimension.Drawing"; ValueType: string; ValueName: ""; ValueData: "Dimension Drawing"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\Dimension.Drawing\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: "{app}\Dimension.exe,0"
Root: HKA; Subkey: "Software\Classes\Dimension.Drawing\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\Dimension.exe"" ""%1"""

[UninstallDelete]
; Only what the program itself creates. Never the whole folder: someone may have installed into a folder that holds other files.
Type: filesandordirs; Name: "{app}\data"
Type: filesandordirs; Name: "{app}\docs"
Type: dirifempty; Name: "{app}"
