; Installer of Dimension. scripts\build.ps1 gathers the program folder and compiles this with Inno Setup 6.
;
; ISCC /DTrial makes an installer to try out the installer itself: it installs "Dimension Trial" for one person, beside the
; real program, with a kind of file of its own, and needs no administrator.

#ifdef Trial
  #define AppName "Dimension Trial"
  #define Id "{7C3E9A21-4B58-4E1D-9F06-2A8D5C0E71B5}"
  #define Ending ".dsdtrial"
  #define Kind "Dimension.TrialDrawing"
#else
  #define AppName "Dimension"
  #define Id "{7C3E9A21-4B58-4E1D-9F06-2A8D5C0E71B4}"
  #define Ending ".dsd"
  #define Kind "Dimension.Drawing"
#endif
#define Site "https://github.com/Mini-Puft/Dimension"
#ifndef AppVersion
  #define AppVersion "3.0.0"
#endif
#define AppPublisher "Mini-Puft"
#ifndef DistDir
  #define DistDir "dist"
#endif

[Setup]
AppId={{#Id}
AppName={#AppName}
AppVersion={#AppVersion}
AppPublisher={#AppPublisher}
AppPublisherURL={#Site}
AppSupportURL={#Site}/issues
AppUpdatesURL={#Site}/releases
VersionInfoVersion={#AppVersion}
UninstallDisplayName={#AppName}
#ifdef Trial
PrivilegesRequired=lowest
#endif
DefaultDirName={autopf}\{#AppName}
DefaultGroupName={#AppName}
DisableProgramGroupPage=yes
UsePreviousAppDir=no
UsePreviousGroup=no
SetupIconFile=dimension.ico
OutputDir=..\installer-out
#ifdef Trial
OutputBaseFilename=Dimension-Trial-Setup
#else
OutputBaseFilename=Dimension-Setup
#endif
#ifdef Trial
Compression=zip/1
#else
Compression=lzma2
SolidCompression=yes
#endif
WizardStyle=modern
WizardSmallImageFile=installer-small.png
; The start screen asks and shows everything (see the code below). Should it not work, the pages of Setup are there instead.
DisableFinishedPage=yes
DirExistsWarning=no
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
; The start screen, for the installer itself.
Source: "..\{#DistDir}\Dimension\Dimension-splash.exe"; Flags: dontcopy
Source: "..\{#DistDir}\Dimension\vcruntime140.dll"; Flags: dontcopy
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
Name: "{group}\{#AppName}"; Filename: "{app}\Dimension.exe"; Comment: "Dimensioned drawings from STEP parts"
Name: "{group}\Dimension user guide"; Filename: "{app}\docs\USER_GUIDE.md"
Name: "{group}\Uninstall {#AppName}"; Filename: "{app}\Uninstaller.exe"; Parameters: "/VERYSILENT /ASK"; Comment: "Removes {#AppName} from this computer"
Name: "{autodesktop}\{#AppName}"; Filename: "{app}\Dimension.exe"

[Registry]
Root: HKA; Subkey: "Software\Classes\{#Ending}"; ValueType: string; ValueName: ""; ValueData: "{#Kind}"; Flags: uninsdeletevalue uninsdeletekeyifempty
Root: HKA; Subkey: "Software\Classes\{#Kind}"; ValueType: string; ValueName: ""; ValueData: "Dimension Drawing"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\{#Kind}\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: "{app}\Dimension.exe,0"
Root: HKA; Subkey: "Software\Classes\{#Kind}\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\Dimension.exe"" ""%1"""

[UninstallDelete]
; Only what the program itself creates. Never the whole folder: someone may have installed into a folder that holds other files.
Type: filesandordirs; Name: "{app}\data"
Type: filesandordirs; Name: "{app}\docs"
Type: dirifempty; Name: "{app}"

[Code]
{ ---- the start screen: another program, spoken to with messages; see crates/splash ---- }

const
  SplashClass = 'DimensionInstallerSplash';
  SplashProgress = $8001;
  SplashPage = $8002;
  SplashAnswer = $8003;
  SplashDone = $8004;
  PageOpen = 1;
  PageRemoved = 3;
  PageConnect = 4;
  PageNotConnected = 5;
  PageConnected = 6;
  AnswerYes = 1;
  AnswerNo = 2;
  { With a yes: what goes too. }
  AlsoStandards = 4;
  AlsoProjects = 8;
  { With a yes to connecting: the chosen assistant, times this. }
  Chosen = 256;
  { From here on they are connected by hand: the window of Dimension then shows what to do. }
  ByHand = 64;
  ExtendedStyle = -20;
  Layered = $80000;
  ByAlpha = 2;
  ClickButton = $00F5;

var
  Splash: HWND;

function GetCurrentProcessId: Cardinal;
  external 'GetCurrentProcessId@kernel32.dll stdcall';
function IsWindow(Wnd: HWND): Boolean;
  external 'IsWindow@user32.dll stdcall';
function GetWindowLong(Wnd: HWND; Index: Integer): Longint;
  external 'GetWindowLongW@user32.dll stdcall setuponly';
function SetWindowLong(Wnd: HWND; Index: Integer; New: Longint): Longint;
  external 'SetWindowLongW@user32.dll stdcall setuponly';
function SetLayeredWindowAttributes(Wnd: HWND; Key: Longint; Alpha: Byte; Flags: Longint): Boolean;
  external 'SetLayeredWindowAttributes@user32.dll stdcall setuponly';

{ Starts the screen, which lies in the temporary folder, and waits until it can be spoken to. }
procedure OpenSplash(const Page: String);
var
  Code, I: Integer;
begin
  if not Exec(ExpandConstant('{tmp}\Dimension-splash.exe'), '{#AppVersion} ' + IntToStr(GetCurrentProcessId) + ' ' + Page, '', SW_SHOWNORMAL, ewNoWait, Code) then
    Exit;
  for I := 1 to 100 do begin
    Splash := FindWindowByClassName(SplashClass);
    if Splash <> 0 then
      Break;
    Sleep(30);
  end;
end;

{ Waits for the person. A screen that is gone without an answer is a no. }
function Answered: Integer;
begin
  Result := 0;
  while Result = 0 do begin
    if not IsWindow(Splash) then begin
      Splash := 0;
      Result := AnswerNo;
      Exit;
    end;
    Result := SendMessage(Splash, SplashAnswer, 0, 0);
    Sleep(30);
  end;
end;

{ Its file can only be removed when it has faded away. }
procedure WaitForSplash;
var
  I: Integer;
begin
  for I := 1 to 100 do begin
    if (Splash = 0) or not IsWindow(Splash) then
      Break;
    Sleep(30);
  end;
  Splash := 0;
  Sleep(50);
end;

function InUse(const Name: String): Boolean; forward;

function Running(const Folder: String): Boolean;
begin
  Result := InUse(Folder + '\Dimension.exe') or InUse(Folder + '\Dimension-mcp.exe');
end;

{ Closes Dimension, also the part an AI assistant talks to. False when a window of it stays open, which may ask about saving. }
function Closed(const Folder: String): Boolean;
var
  Code: Integer;
begin
  Result := True;
  if Running(Folder) then
    Result := Exec(ExpandConstant('{tmp}\Dimension-splash.exe'), 'close "' + Folder + '"', '', SW_HIDE, ewWaitUntilTerminated, Code)
      and (Code = 0) and not Running(Folder);
end;

{ After the first yes: until Dimension is closed, or the person says no. }
function ClosedOrNot(const Folder: String): Boolean;
begin
  Result := True;
  while Result and not Closed(Folder) do begin
    SendMessage(Splash, SplashPage, PageOpen, 0);
    Result := Answered <> AnswerNo;
  end;
  SendMessage(Splash, SplashPage, 0, 0);
end;

{ ---- installing ---- }

var
  { The questions were answered on the start screen, so the pages of Setup are passed by. }
  Asked: Boolean;
  { No version of it was there before. }
  First: Boolean;
  Folder: String;

function VerySilent: Boolean;
var
  I: Integer;
begin
  Result := False;
  for I := 1 to ParamCount do
    if CompareText(ParamStr(I), '/VERYSILENT') = 0 then
      Result := True;
end;

{ Where it is installed already, or the usual folder. }
function UsualFolder: String;
var
  Before: String;
begin
  Result := ExpandConstant('{param:DIR|{autopf}\{#AppName}}');
  if (ExpandConstant('{param:DIR}') = '')
      and RegQueryStringValue(HKA, 'Software\Microsoft\Windows\CurrentVersion\Uninstall\{#Id}_is1', 'Inno Setup: App Path', Before)
      and (CompareText(ExtractFileName(Before), '{#AppName}') = 0) and DirExists(Before) then
    Result := Before;
end;

function InitializeSetup: Boolean;
var
  Open: String;
  Lines: TArrayOfString;
begin
  Result := True;
  First := not RegKeyExists(HKA, 'Software\Microsoft\Windows\CurrentVersion\Uninstall\{#Id}_is1');
  Folder := UsualFolder;
  try
    ExtractTemporaryFile('vcruntime140.dll');
    ExtractTemporaryFile('Dimension-splash.exe');
  except
    { Without the start screen Setup shows its own pages. }
    Exit;
  end;
  if WizardSilent then begin
    if not VerySilent then
      OpenSplash('progress');
    Closed(Folder);
    Exit;
  end;
  Open := '0';
  if Running(Folder) then
    Open := '1';
  OpenSplash('install "' + Folder + '" ' + Open + ' "' + ExpandConstant('{tmp}\folder.txt') + '"');
  if Splash = 0 then
    Exit;
  Asked := Answered = AnswerYes;
  if Asked then begin
    if LoadStringsFromFile(ExpandConstant('{tmp}\folder.txt'), Lines) and (GetArrayLength(Lines) > 0) then
      Folder := Lines[0];
    Asked := ClosedOrNot(Folder);
  end;
  Result := Asked;
  if not Asked then
    WaitForSplash;
end;

procedure InitializeWizard;
begin
  if Asked then
    WizardForm.DirEdit.Text := Folder;
  { Setup shows its window in any case, so it is made clear. }
  if Splash <> 0 then begin
    SetWindowLong(WizardForm.Handle, ExtendedStyle, GetWindowLong(WizardForm.Handle, ExtendedStyle) or Layered);
    SetLayeredWindowAttributes(WizardForm.Handle, 0, 0, ByAlpha);
  end;
end;

procedure CurPageChanged(CurPageID: Integer);
begin
  { This page only comes when Windows has to be started again. }
  if CurPageID = wpFinished then begin
    if (Splash <> 0) and not WizardSilent then begin
      PostMessage(Splash, SplashDone, 0, 0);
      WaitForSplash;
      SetLayeredWindowAttributes(WizardForm.Handle, 0, 255, ByAlpha);
      WizardForm.Show;
    end;
  end else if Asked and (CurPageID <> wpInstalling) then
    PostMessage(WizardForm.NextButton.Handle, ClickButton, 0, 0);
end;

{ Setup calls its uninstaller unins000.exe and only knows it by that name. It finds its list of what was installed by its
  own name, so the two are renamed together: to Uninstaller.exe when Setup is done, and back before an update. }
function RenameUninstaller(const Before, After: String): Boolean;
var
  Name: String;
begin
  Name := ExpandConstant('{app}\');
  Result := FileExists(Name + Before + '.exe') and FileExists(Name + Before + '.dat');
  if Result then begin
    DeleteFile(Name + After + '.exe');
    DeleteFile(Name + After + '.dat');
    Result := RenameFile(Name + Before + '.dat', Name + After + '.dat');
    if Result and not RenameFile(Name + Before + '.exe', Name + After + '.exe') then begin
      RenameFile(Name + After + '.dat', Name + Before + '.dat');
      Result := False;
    end;
  end;
end;

var
  { An update has given the uninstaller its first name back, and it is not renamed yet. }
  NamedBack: Boolean;

{ Asks which AI assistant may start Dimension, and gives what its window is to be started with. Their settings are those of the person, not of the
  administrator Setup may run as. }
function ConnectAssistant: String;
var
  Found, Now, Answer, Failed: Integer;
  Dimension: String;
begin
  Result := '';
  Dimension := ExpandConstant('{app}\Dimension-mcp.exe');
  if not ExecAsOriginalUser(Dimension, 'connect --now', '', SW_HIDE, ewWaitUntilTerminated, Now) or (Now < 0) or (Now > 255) then
    Now := 0;
  { An update asks nothing, and says for a moment what is connected. }
  if not First then begin
    if Now > 0 then begin
      SendMessage(Splash, SplashPage, PageConnected, Now);
      Sleep(1800);
    end;
    Exit;
  end;
  if not ExecAsOriginalUser(Dimension, 'connect --open', '', SW_HIDE, ewWaitUntilTerminated, Found) or (Found <= 0) or (Found > 255) then
    Exit;
  SendMessage(Splash, SplashPage, PageConnect, Found + Now * 256);
  Answer := Answered;
  if (Answer = AnswerNo) or (Answer < Chosen) or (Answer div Chosen = Now) then
    Exit;
  if Answer div Chosen >= ByHand then begin
    Result := '--connect=' + IntToStr(Answer div Chosen);
    Exit;
  end;
  if not ExecAsOriginalUser(Dimension, 'connect --bits ' + IntToStr(Answer div Chosen), '', SW_HIDE, ewWaitUntilTerminated, Failed) then
    Failed := Answer div Chosen;
  if Failed <> 0 then begin
    SendMessage(Splash, SplashPage, PageNotConnected, Failed);
    Answered;
  end;
end;

procedure CurStepChanged(CurStep: TSetupStep);
var
  Key, Uninstaller, Start: String;
  Code: Integer;
begin
  if CurStep = ssInstall then begin
    if Splash <> 0 then
      WizardForm.Hide;
    if not FileExists(ExpandConstant('{app}\unins000.exe')) then
      NamedBack := RenameUninstaller('Uninstaller', 'unins000');
  end;
  if CurStep = ssPostInstall then begin
    Uninstaller := ExpandConstant('{uninstallexe}');
    if RenameUninstaller(ChangeFileExt(ExtractFileName(Uninstaller), ''), 'Uninstaller') then
      Uninstaller := ExpandConstant('{app}\Uninstaller.exe')
    else
      { The entry in the Start menu needs a file to start. }
      CreateShellLink(ExpandConstant('{group}\Uninstall {#AppName}.lnk'), 'Removes {#AppName} from this computer', Uninstaller, '/VERYSILENT /ASK', '', '', 0, SW_SHOWNORMAL);
    NamedBack := False;
    { Windows starts the uninstaller with this: it asks on the start screen too. }
    Key := 'Software\Microsoft\Windows\CurrentVersion\Uninstall\{#Id}_is1';
    if RegKeyExists(HKA, Key) then begin
      RegWriteStringValue(HKA, Key, 'UninstallString', '"' + Uninstaller + '" /VERYSILENT /ASK');
      RegWriteStringValue(HKA, Key, 'QuietUninstallString', '"' + Uninstaller + '" /SILENT');
    end;
    if Asked and (Splash <> 0) then
      Start := ConnectAssistant;
    { Not in a section [Run]: Setup would do that before the question. }
    if not WizardSilent then
      ExecAsOriginalUser(ExpandConstant('{app}\Dimension.exe'), Start, ExpandConstant('{app}'), SW_SHOWNORMAL, ewNoWait, Code);
  end;
end;

procedure CurInstallProgressChanged(CurProgress, MaxProgress: Integer);
begin
  if (Splash <> 0) and (MaxProgress > 0) then
    PostMessage(Splash, SplashProgress, Round(1000.0 * CurProgress / MaxProgress), 0);
end;

procedure DeinitializeSetup;
begin
  { The update was broken off: the version before keeps an uninstaller Windows can find. }
  if NamedBack then
    RenameUninstaller('unins000', 'Uninstaller');
  if Splash <> 0 then
    PostMessage(Splash, SplashDone, 0, 0);
  WaitForSplash;
end;

{ ---- removing ---- }

function InUse(const Name: String): Boolean;
var
  Stream: TFileStream;
begin
  Result := False;
  if FileExists(Name) then
    try
      { A program that runs cannot be opened for writing. }
      Stream := TFileStream.Create(Name, fmOpenReadWrite or fmShareDenyNone);
      Stream.Free;
    except
      Result := True;
    end;
end;

function UserFolder: String;
begin
  Result := ExpandConstant('{%USERPROFILE}\Documents\Dimension');
end;

function Told(const Name: String): Boolean;
var
  I: Integer;
begin
  Result := False;
  for I := 1 to ParamCount do
    if CompareText(ParamStr(I), Name) = 0 then
      Result := True;
end;

var
  StandardsToo, ProjectsToo: Boolean;

{ Asks on the start screen: False when Dimension stays. }
function AskToRemove: Boolean;
var
  Answer: Integer;
begin
  Result := False;
  if not CopyFile(ExpandConstant('{app}\Dimension-splash.exe'), ExpandConstant('{tmp}\Dimension-splash.exe'), False)
      or not CopyFile(ExpandConstant('{app}\vcruntime140.dll'), ExpandConstant('{tmp}\vcruntime140.dll'), False) then begin
    Result := MsgBox('Do you want to remove {#AppName}? Your own files stay.', mbConfirmation, MB_YESNO) = IDYES;
    Exit;
  end;
  OpenSplash('remove "' + UserFolder + '"');
  if Splash = 0 then
    Exit;
  Answer := Answered;
  StandardsToo := Answer and AlsoStandards <> 0;
  ProjectsToo := Answer and AlsoProjects <> 0;
  if (Answer = AnswerNo) or not ClosedOrNot(ExpandConstant('{app}')) then begin
    WaitForSplash;
    Exit;
  end;
  PostMessage(Splash, SplashProgress, 300, 0);
  Result := True;
end;

function InitializeUninstall: Boolean;
var
  Code: Integer;
begin
  if Told('/ASK') then
    Result := AskToRemove
  else if UninstallSilent then
    Result := not Running(ExpandConstant('{app}'))
  else begin
    { Started by a double click on its file: once more, in the way that asks on the start screen. }
    Exec(ExpandConstant('{uninstallexe}'), '/VERYSILENT /ASK', '', SW_SHOWNORMAL, ewNoWait, Code);
    Result := False;
  end;
end;

{ Windows keeps notes of its own on programs and kinds of files. Only those that name Dimension are removed. }
procedure ForgetValues(const Key: String);
var
  Names: TArrayOfString;
  Folder: String;
  I: Integer;
begin
  Folder := Lowercase(ExpandConstant('{app}\'));
  if RegGetValueNames(HKEY_CURRENT_USER, Key, Names) then
    for I := 0 to GetArrayLength(Names) - 1 do
      if Pos(Folder, Lowercase(Names[I])) = 1 then
        RegDeleteValue(HKEY_CURRENT_USER, Key, Names[I]);
end;

procedure ForgetInWindows;
var
  Kinds, Choice, Command: String;
begin
  Kinds := 'Software\Microsoft\Windows\CurrentVersion\Explorer\FileExts\{#Ending}';
  { Not when the person has given these files to another program. }
  if not RegQueryStringValue(HKEY_CURRENT_USER, Kinds + '\UserChoice', 'ProgId', Choice)
      or (Choice = '{#Kind}') or (CompareText(Choice, 'Applications\Dimension.exe') = 0) then
    RegDeleteKeyIncludingSubkeys(HKEY_CURRENT_USER, Kinds);
  RegDeleteValue(HKEY_CURRENT_USER, 'Software\Microsoft\Windows\CurrentVersion\ApplicationAssociationToasts', '{#Kind}_{#Ending}');
  RegDeleteValue(HKEY_CURRENT_USER, 'Software\Microsoft\Windows\CurrentVersion\ApplicationAssociationToasts', 'Applications\Dimension.exe_{#Ending}');
  if RegQueryStringValue(HKEY_CURRENT_USER, 'Software\Classes\Applications\Dimension.exe\shell\open\command', '', Command)
      and (Pos(Lowercase(ExpandConstant('{app}\')), Lowercase(Command)) > 0) then
    RegDeleteKeyIncludingSubkeys(HKEY_CURRENT_USER, 'Software\Classes\Applications\Dimension.exe');
  ForgetValues('Software\Classes\Local Settings\Software\Microsoft\Windows\Shell\MuiCache');
  ForgetValues('Software\Microsoft\Windows NT\CurrentVersion\AppCompatFlags\Compatibility Assistant\Store');
end;

var
  Stays: Integer;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var
  What: String;
begin
  if CurUninstallStep = usUninstall then begin
    { Only a clear choice removes files. The program itself knows best what else it left where. }
    What := 'forget';
    if StandardsToo then
      What := What + ' --standards';
    if ProjectsToo then
      What := What + ' --projects';
    if not Exec(ExpandConstant('{app}\Dimension-mcp.exe'), What, '', SW_HIDE, ewWaitUntilTerminated, Stays) then
      Stays := 0;
    if Splash <> 0 then
      PostMessage(Splash, SplashProgress, 600, 0);
  end;
  if CurUninstallStep = usPostUninstall then begin
    ForgetInWindows;
    if Splash <> 0 then
      PostMessage(Splash, SplashProgress, 1000, 0);
  end;
end;

procedure DeinitializeUninstall;
begin
  if (Splash <> 0) and IsWindow(Splash) then begin
    Sleep(700);
    SendMessage(Splash, SplashPage, PageRemoved, Stays);
    { The person closes it. }
    while IsWindow(Splash) do
      Sleep(50);
    Sleep(50);
  end;
end;
