#ifndef MyAppVersion
  #define MyAppVersion "0.1.0"
#endif

[Setup]
AppId={{8E9D19B4-7D65-4C1E-A4F1-BB7A5FB4A001}
AppName=BetterBetterTaskBar (BBTaskbar)
AppVersion={#MyAppVersion}
AppPublisher=f0rknturkoglu
AppPublisherURL=https://github.com/f0rknturkoglu/BetterBetterTaskbar
AppSupportURL=https://github.com/f0rknturkoglu/BetterBetterTaskbar/issues
AppUpdatesURL=https://github.com/f0rknturkoglu/BetterBetterTaskbar/releases
DefaultDirName={localappdata}\BetterTaskbar
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
OutputDir=Output
OutputBaseFilename=BBTaskbar-Setup-x64
VersionInfoVersion={#MyAppVersion}
SetupIconFile=..\..\assets\bbtaskbar.ico
UninstallDisplayIcon={app}\bettertaskbar.exe
Compression=lzma2/ultra64
SolidCompression=yes
WizardStyle=modern
CloseApplications=yes

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"
Name: "turkish"; MessagesFile: "compiler:Languages\Turkish.isl"

[Tasks]
Name: "autostart"; Description: "Start BBTaskbar automatically when signing in to Windows"; Flags: checkedonce
Name: "desktopicon"; Description: "Create a Desktop shortcut"; Flags: unchecked

[Files]
Source: "..\..\target\release\bettertaskbar.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\README.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\LICENSE"; DestDir: "{app}"; DestName: "LICENSE.txt"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\BBTaskbar"; Filename: "{app}\bettertaskbar.exe"
Name: "{autoprograms}\BBTaskbar Settings"; Filename: "{app}\bettertaskbar.exe"; Parameters: "--settings"
Name: "{autoprograms}\Restore Windows Taskbar"; Filename: "{app}\bettertaskbar.exe"; Parameters: "--restore"
Name: "{autodesktop}\BBTaskbar"; Filename: "{app}\bettertaskbar.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\bettertaskbar.exe"; Parameters: "--install-autostart"; Flags: runhidden; Tasks: autostart
Filename: "{app}\bettertaskbar.exe"; Description: "Launch BetterBetterTaskBar (BBTaskbar)"; Flags: nowait postinstall skipifsilent

[UninstallRun]
; Stop the bar first (a clean quit restores the taskbar), force-kill leftovers, then restore
; explicitly so the Windows taskbar is guaranteed to come back.
Filename: "{app}\bettertaskbar.exe"; Parameters: "--quit"; Flags: runhidden waituntilterminated; RunOnceId: "QuitRunning"
Filename: "{sys}\timeout.exe"; Parameters: "/t 2 /nobreak"; Flags: runhidden waituntilterminated; RunOnceId: "WaitQuit"
Filename: "{sys}\taskkill.exe"; Parameters: "/IM bettertaskbar.exe /F"; Flags: runhidden waituntilterminated; RunOnceId: "StopRunning"
Filename: "{app}\bettertaskbar.exe"; Parameters: "--restore"; Flags: runhidden waituntilterminated; RunOnceId: "RestoreTaskbar"
Filename: "{app}\bettertaskbar.exe"; Parameters: "--uninstall-autostart"; Flags: runhidden waituntilterminated; RunOnceId: "RemoveAutostart"

[Code]
function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  ResultCode: Integer;
begin
  Result := '';
  if FileExists(ExpandConstant('{app}\bettertaskbar.exe')) then
  begin
    Exec(ExpandConstant('{app}\bettertaskbar.exe'), '--restore', '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
  end;
  Exec('taskkill', '/IM bettertaskbar.exe /F', '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
  Sleep(500);
end;
