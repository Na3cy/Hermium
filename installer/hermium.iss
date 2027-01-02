; Inno Setup script for the Hermium installer (Inno Setup 6.3 or newer).
;
; Don't run this file by hand: run installer\build.ps1, which builds hermium.exe,
; gets the bundled FFmpeg ready in installer\build and then compiles this script.
; See docs/installer.md.
;
; Hermium installs for the current user only (in AppData, no admin rights), and
; uninstalling never touches saved clips.

#ifndef AppVersion
  #error Run installer\build.ps1 instead of compiling this file by hand.
#endif
#ifndef FileVersion
  #error Run installer\build.ps1 instead of compiling this file by hand.
#endif

[Setup]
; Never change AppId: Windows uses it to recognise Hermium when updating or uninstalling.
AppId={{70E04E51-EB37-49D1-BB80-EC4375D6784F}
AppName=Hermium
AppVersion={#AppVersion}
; The version in the installer's file properties, the same as in hermium.exe. Windows only
; allows numbers there, so it is the version without "-beta.2" (FileVersion, like 0.1.0).
VersionInfoVersion={#FileVersion}
VersionInfoProductName=Hermium
VersionInfoProductTextVersion={#AppVersion}
AppPublisher=Hermium contributors
AppPublisherURL=https://github.com/Novoah/Hermium
AppSupportURL=https://github.com/Novoah/Hermium/issues
; Current user only: installs to %LOCALAPPDATA%\Programs\Hermium and needs no admin rights.
PrivilegesRequired=lowest
; Hermium holds this lock while it runs (src/instance.rs). Installing or uninstalling asks you to
; close Hermium first, so no file is still in use.
AppMutex=Local\Hermium
DefaultDirName={autopf}\Hermium
DisableProgramGroupPage=yes
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
LicenseFile=..\LICENSE
SetupIconFile=..\assets\hermium.ico
UninstallDisplayIcon={app}\hermium.exe
WizardStyle=modern
Compression=lzma2
SolidCompression=yes
OutputDir=Output
OutputBaseFilename=hermium-{#AppVersion}-setup

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
Source: "..\target\release\hermium.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\LICENSE"; DestDir: "{app}"; DestName: "LICENSE.txt"
; FFmpeg runs as a separate program next to hermium.exe, which is where Hermium looks first.
Source: "build\ffmpeg.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "build\FFmpeg-LICENSE.txt"; DestDir: "{app}"
Source: "build\FFmpeg-NOTICE.txt"; DestDir: "{app}"
Source: "build\THIRD-PARTY-LICENSES.txt"; DestDir: "{app}"
Source: "build\Rust-LICENSES.html"; DestDir: "{app}"

[Icons]
Name: "{autoprograms}\Hermium"; Filename: "{app}\hermium.exe"
Name: "{autodesktop}\Hermium"; Filename: "{app}\hermium.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\hermium.exe"; Description: "{cm:LaunchProgram,Hermium}"; Flags: nowait postinstall skipifsilent

[UninstallDelete]
; Only the replay buffer (short pieces of video that are recorded over all the time), the log, and
; what Hermium told or asked you before.
; Saved clips (Videos\Hermium, or the output_folder setting) and settings.json are never deleted.
Type: filesandordirs; Name: "{localappdata}\Hermium\buffer"
Type: files; Name: "{localappdata}\Hermium\hermium.log"
Type: files; Name: "{localappdata}\Hermium\hermium.old.log"
Type: files; Name: "{localappdata}\Hermium\new-version.txt"
Type: files; Name: "{localappdata}\Hermium\other-recorders.txt"
Type: files; Name: "{localappdata}\Hermium\asked-games.txt"
Type: files; Name: "{localappdata}\Hermium\unknown-game.txt"
Type: dirifempty; Name: "{localappdata}\Hermium"

[Code]
const
  RunKey = 'Software\Microsoft\Windows\CurrentVersion\Run';

{ Hermium adds itself to the startup list when start_with_windows is on. Take that entry
  out when uninstalling, but only if it points to this copy of Hermium. }
procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var
  Command: String;
begin
  if (CurUninstallStep = usPostUninstall)
    and (RegQueryStringValue(HKEY_CURRENT_USER, RunKey, 'Hermium', Command))
    and (Pos(Lowercase(ExpandConstant('{app}')), Lowercase(Command)) > 0) then
    RegDeleteValue(HKEY_CURRENT_USER, RunKey, 'Hermium');
end;
