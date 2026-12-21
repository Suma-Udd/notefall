; Windows installer for NoteFall (Inno Setup 6). Built by scripts/build_windows.py.
; Installs for the current user only, so no admin prompt. Running a newer
; setup over an old one updates it in place (the app does this by itself).

#ifndef AppVersion
  #define AppVersion "0.0.0"
#endif

[Setup]
AppId={{6E0B3C52-4F1D-4B7A-9C55-2F1A6E9D7B10}
AppName=NoteFall
AppVersion={#AppVersion}
AppVerName=NoteFall {#AppVersion}
AppPublisher=Sumayer Uddin
AppPublisherURL=https://github.com/Suma-Udd/notefall
AppUpdatesURL=https://github.com/Suma-Udd/notefall/releases/latest
DefaultDirName={localappdata}\Programs\NoteFall
DisableDirPage=yes
DisableProgramGroupPage=yes
DisableReadyPage=yes
DisableWelcomePage=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
OutputDir={#OutputDir}
OutputBaseFilename=NoteFall-{#AppVersion}-windows-x64-Setup
SetupIconFile={#IconFile}
UninstallDisplayIcon={app}\NoteFall.exe
UninstallDisplayName=NoteFall
Compression=lzma2/ultra64
SolidCompression=yes
LZMANumBlockThreads=4
WizardStyle=modern
CloseApplications=force
RestartApplications=no

[Tasks]
Name: "desktopicon"; Description: "Put NoteFall on the desktop"

[InstallDelete]
; the Python version of NoteFall (up to 7.0) kept its files in here
Type: filesandordirs; Name: "{app}\_internal"

[Files]
Source: "{#SourceDir}\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs
Source: "{#WebView2}"; DestDir: "{tmp}"; DestName: "webview2.exe"; Flags: deleteafterinstall; Check: NeedsWebView2

[Icons]
Name: "{autoprograms}\NoteFall"; Filename: "{app}\NoteFall.exe"
Name: "{autodesktop}\NoteFall"; Filename: "{app}\NoteFall.exe"; Tasks: desktopicon

[Run]
Filename: "{tmp}\webview2.exe"; Parameters: "/silent /install"; StatusMsg: "Getting the window ready..."; Check: NeedsWebView2
; no skipifsilent: after a quiet update NoteFall opens again by itself
Filename: "{app}\NoteFall.exe"; Description: "Open NoteFall"; Flags: nowait postinstall

[Code]
{ WebView2 draws the window. Windows 11 always has it, a few Windows 10 computers don't. }
function NeedsWebView2: Boolean;
var
  Version: String;
  Key: String;
begin
  Key := 'Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}';
  Result := True;
  if RegQueryStringValue(HKLM32, 'SOFTWARE\' + Key, 'pv', Version) then
    if (Version <> '') and (Version <> '0.0.0.0') then
      Result := False;
  if RegQueryStringValue(HKCU, 'Software\' + Key, 'pv', Version) then
    if (Version <> '') and (Version <> '0.0.0.0') then
      Result := False;
end;
