; Hearsay Windows installer (Inno Setup 6). Built by scripts\dist-windows.ps1:
;   ISCC.exe /DAppVersion=0.1.1 packaging\windows\hearsay.iss
;
; Per-user install: no administrator rights, no UAC prompt.

#ifndef AppVersion
  #define AppVersion "0.0.0"
#endif
#ifndef BinDir
  #define BinDir "..\..\target\release"
#endif
#ifndef OutputDir
  #define OutputDir "..\..\dist"
#endif

[Setup]
AppId={{B6E1C0E4-2F5A-4C7E-9B1D-6A3F2E9D8C41}
AppName=Hearsay
AppVersion={#AppVersion}
AppVerName=Hearsay {#AppVersion}
AppPublisher=Christian Gouldy
AppPublisherURL=https://github.com/Gouldy-C/hearsay
AppSupportURL=https://github.com/Gouldy-C/hearsay/issues
AppUpdatesURL=https://github.com/Gouldy-C/hearsay/releases
AppCopyright=Copyright (C) 2026 Christian Gouldy
VersionInfoVersion={#AppVersion}
VersionInfoProductName=Hearsay
VersionInfoCompany=Christian Gouldy
VersionInfoDescription=Hearsay Setup
DefaultDirName={localappdata}\Programs\Hearsay
DisableDirPage=yes
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
OutputDir={#OutputDir}
OutputBaseFilename=hearsay-{#AppVersion}-windows-x64-setup
SetupIconFile=hearsay.ico
UninstallDisplayIcon={app}\hearsayw.exe
UninstallDisplayName=Hearsay
WizardStyle=modern
Compression=lzma2/ultra64
SolidCompression=yes
ChangesEnvironment=yes
; We stop the running copy ourselves (it has no window for Restart Manager to close).
CloseApplications=no
#ifdef Sign
; Enabled by scripts\dist-windows.ps1 when a signing command is configured.
SignTool=hearsaysign
SignedUninstaller=yes
#endif

[Messages]
FinishedHeadingLabel=Hearsay is installed
FinishedLabel=Highlight text in any app and press Ctrl+Alt+S to hear it read aloud.%n%nThe first time Hearsay starts, it downloads its voice (about 350 MB, one time only). Hover over the speaker icon in the system tray to see the progress. Click the icon to pick a voice or change the speed.

[Tasks]
Name: "autostart"; Description: "Start Hearsay when I sign in to Windows"; GroupDescription: "Options:"
Name: "desktopicon"; Description: "Create a desktop shortcut"; GroupDescription: "Options:"; Flags: unchecked
Name: "addtopath"; Description: "Add the ""hearsay"" command to my terminal (PATH)"; GroupDescription: "Options:"; Flags: unchecked

[Files]
Source: "{#BinDir}\hearsayw.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#BinDir}\hearsay.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\README.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\LICENSE"; DestDir: "{app}"; DestName: "LICENSE.txt"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\Hearsay"; Filename: "{app}\hearsayw.exe"; Comment: "Read selected text aloud (Ctrl+Alt+S)"
Name: "{autodesktop}\Hearsay"; Filename: "{app}\hearsayw.exe"; Comment: "Read selected text aloud (Ctrl+Alt+S)"; Tasks: desktopicon

[Registry]
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "Hearsay"; ValueData: """{app}\hearsayw.exe"""; Tasks: autostart

[Run]
Filename: "{app}\hearsayw.exe"; Description: "Start Hearsay now"; Flags: nowait postinstall

[UninstallRun]
Filename: "{app}\hearsay.exe"; Parameters: "quit"; Flags: runhidden; RunOnceId: "QuitHearsay"

[Code]
const
  EnvKey = 'Environment';
  RunKey = 'Software\Microsoft\Windows\CurrentVersion\Run';

procedure StopRunningHearsay();
var
  Exe: string;
  Code: Integer;
begin
  Exe := ExpandConstant('{app}\hearsay.exe');
  if FileExists(Exe) then
  begin
    Exec(Exe, 'quit', '', SW_HIDE, ewWaitUntilTerminated, Code);
    Sleep(1000);
  end;
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  StopRunningHearsay();
  Result := '';
end;

procedure AddToPath(Dir: string);
var
  Paths: string;
begin
  if not RegQueryStringValue(HKEY_CURRENT_USER, EnvKey, 'Path', Paths) then
    Paths := '';
  if Pos(';' + Uppercase(Dir) + ';', ';' + Uppercase(Paths) + ';') > 0 then
    exit;
  if (Paths <> '') and (Copy(Paths, Length(Paths), 1) <> ';') then
    Paths := Paths + ';';
  RegWriteExpandStringValue(HKEY_CURRENT_USER, EnvKey, 'Path', Paths + Dir);
end;

procedure RemoveFromPath(Dir: string);
var
  Paths, S: string;
  P: Integer;
begin
  if not RegQueryStringValue(HKEY_CURRENT_USER, EnvKey, 'Path', Paths) then
    exit;
  S := ';' + Paths + ';';
  P := Pos(';' + Uppercase(Dir) + ';', Uppercase(S));
  if P = 0 then
    exit;
  Delete(S, P, Length(Dir) + 1);
  if Copy(S, 1, 1) = ';' then
    Delete(S, 1, 1);
  if Copy(S, Length(S), 1) = ';' then
    Delete(S, Length(S), 1);
  RegWriteExpandStringValue(HKEY_CURRENT_USER, EnvKey, 'Path', S);
end;

procedure CurStepChanged(CurStep: TSetupStep);
begin
  if CurStep = ssPostInstall then
  begin
    if WizardIsTaskSelected('addtopath') then
      AddToPath(ExpandConstant('{app}'));
    if not WizardIsTaskSelected('autostart') then
      RegDeleteValue(HKEY_CURRENT_USER, RunKey, 'Hearsay');
  end;
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  if CurUninstallStep = usUninstall then
  begin
    RemoveFromPath(ExpandConstant('{app}'));
    RegDeleteValue(HKEY_CURRENT_USER, RunKey, 'Hearsay');
  end;
  if CurUninstallStep = usPostUninstall then
  begin
    if (not UninstallSilent) and
       (MsgBox('Also delete your Hearsay settings and the downloaded voice (about 350 MB)?',
               mbConfirmation, MB_YESNO or MB_DEFBUTTON2) = IDYES) then
    begin
      DelTree(ExpandConstant('{userappdata}\hearsay'), True, True, True);
      DelTree(ExpandConstant('{localappdata}\hearsay'), True, True, True);
    end;
  end;
end;
