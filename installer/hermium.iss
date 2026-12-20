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

[Setup]
; Never change AppId: Windows uses it to recognise Hermium when updating or uninstalling.
AppId={{70E04E51-EB37-49D1-BB80-EC4375D6784F}
AppName=Hermium
AppVersion={#AppVersion}
AppPublisher=Hermium contributors
AppPublisherURL=https://github.com/Na3cy/Hermium
AppSupportURL=https://github.com/Na3cy/Hermium/issues
; Current user only: installs to %LOCALAPPDATA%\Programs\Hermium and needs no admin rights.
PrivilegesRequired=lowest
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

[Icons]
Name: "{autoprograms}\Hermium"; Filename: "{app}\hermium.exe"
Name: "{autodesktop}\Hermium"; Filename: "{app}\hermium.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\hermium.exe"; Description: "{cm:LaunchProgram,Hermium}"; Flags: nowait postinstall skipifsilent

[UninstallDelete]
; Only the replay buffer: short pieces of video that are recorded over all the time.
; Saved clips (Videos\Hermium, or the output_folder setting) and settings.json are never deleted.
Type: filesandordirs; Name: "{localappdata}\Hermium\buffer"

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
