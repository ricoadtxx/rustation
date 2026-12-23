; Windows installer (ADR-008): per user, without admin rights. Built by package.ps1 from the same
; folder as the zip, which passes Version, Stage, OutDir and Name. ASCII only.
#define App "RUSTATION"
#define ProgId "RUSTATION.Project"

[Setup]
; never change: an update finds the installed version by it
AppId={{3642AB12-8632-4BF2-B900-E3275A821C32}
AppName={#App}
AppVersion={#Version}
AppVerName={#App} {#Version}
AppPublisherURL=https://github.com/ricoadtxx/rustation
AppSupportURL=https://github.com/ricoadtxx/rustation/issues
VersionInfoVersion={#Copy(Version, 1, Pos("-", Version + "-") - 1)}
PrivilegesRequired=lowest
DefaultDirName={autopf}\{#App}
; a folder of the user's choice could hold files of the same names
DisableDirPage=yes
DisableProgramGroupPage=yes
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
WizardStyle=modern dark
; a running program holds its files: ask to close it
CloseApplications=yes
RestartApplications=no
ChangesAssociations=yes
UninstallDisplayIcon={app}\rustation-gui.exe
SourceDir={#Stage}
OutputDir={#OutDir}
OutputBaseFilename={#Name}

[Tasks]
Name: desktopicon; Description: "{cm:CreateDesktopIcon}"

[Files]
Source: "*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs

[Icons]
Name: "{autoprograms}\{#App}"; Filename: "{app}\rustation-gui.exe"
Name: "{autodesktop}\{#App}"; Filename: "{app}\rustation-gui.exe"; Tasks: desktopicon

[Run]
; the program itself sets up the .rstn file type at its first start (gui/src/file_type.rs)
Filename: "{app}\rustation-gui.exe"; Description: "{cm:LaunchProgram,{#App}}"; Flags: nowait postinstall skipifsilent

[Code]
// The file type stays when it opens another copy of the program, such as one from the zip.
procedure CurUninstallStepChanged(Step: TUninstallStep);
var
  Command, Kind: String;
  Classes: String;
begin
  if Step <> usPostUninstall then
    Exit;
  Classes := 'Software\Classes\';
  if not RegQueryStringValue(HKCU, Classes + '{#ProgId}\shell\open\command', '', Command) then
    Exit;
  if Pos(Lowercase(ExpandConstant('"{app}\rustation-gui.exe"')), Lowercase(Command)) <> 1 then
    Exit;
  RegDeleteKeyIncludingSubkeys(HKCU, Classes + '{#ProgId}');
  RegDeleteValue(HKCU, Classes + '.rstn\OpenWithProgids', '{#ProgId}');
  if RegQueryStringValue(HKCU, Classes + '.rstn', '', Kind) and (Kind = '{#ProgId}') then
    RegDeleteValue(HKCU, Classes + '.rstn', '');
  RegDeleteKeyIfEmpty(HKCU, Classes + '.rstn\OpenWithProgids');
  RegDeleteKeyIfEmpty(HKCU, Classes + '.rstn');
end;
