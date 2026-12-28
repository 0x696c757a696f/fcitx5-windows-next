#define ProductName "Fcitx5 for Windows Next"
#ifndef ProductVersion
  #define ProductVersion "0.1.0"
#endif
#ifndef ReleaseChannel
  #define ReleaseChannel "stable"
#endif
#if ReleaseChannel == "beta"
  #define ChannelSuffix " Beta"
  #define DirectorySuffix "-Beta"
  #define ArtifactSuffix "-beta"
  #define InstallerAppId "{{61C768CC-19D8-4314-9ADE-CA5E70A836B2}"
#elif ReleaseChannel == "nightly"
  #define ChannelSuffix " Nightly"
  #define DirectorySuffix "-Nightly"
  #define ArtifactSuffix "-nightly"
  #define InstallerAppId "{{50F78015-B016-4F62-8D37-A376505333C3}"
#else
  #define ChannelSuffix ""
  #define DirectorySuffix ""
  #define ArtifactSuffix ""
  #define InstallerAppId "{{A57DA7F2-9343-4FD4-8D29-CB68B77B82B1}"
#endif
#ifndef StageDir
  #error StageDir must be passed to ISCC
#endif
#ifndef ArtifactDir
  #error ArtifactDir must be passed to ISCC
#endif
#ifndef ReleaseGeneration
  #define ReleaseGeneration "current"
#endif
; tools/build-online-installer.ps1 passes the data pack it built. The online
; installer leaves the data files (every file under lib and share except
; libraries, listed in data-pack.txt) out and downloads them only when the
; installed copy differs from the list.
#ifdef DataPackSha256
  #define OnlineInstaller
  #define OutputSuffix "-online-installer"
#else
  #define OutputSuffix "-setup"
#endif

[Setup]
AppId={#InstallerAppId}
AppName={#ProductName}{#ChannelSuffix}
AppVersion={#ProductVersion}
DefaultDirName={autopf}\Fcitx5{#DirectorySuffix}
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
PrivilegesRequired=admin
OutputDir={#ArtifactDir}
OutputBaseFilename=fcitx5-windows-{#ProductVersion}{#ArtifactSuffix}{#OutputSuffix}
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
SetupIconFile=..\resources\icons\fcitx5.ico
UninstallDisplayIcon={app}\bin\fcitx5-config.exe
ChangesEnvironment=no
CloseApplications=no
RestartApplications=no
SetupLogging=yes
#ifdef SignToolName
; Release builds sign the uninstaller as well; an unsigned uninstaller left in
; Program Files is a common source of antivirus warnings.
SignTool={#SignToolName}
SignedUninstaller=yes
#endif

#define RuntimeStageDir StageDir + "\runtime\" + ReleaseGeneration

[InstallDelete]
; Files of earlier versions that this one no longer installs.
Type: files; Name: "{app}\Start Fcitx5.exe"
Type: files; Name: "{app}\Fcitx5 Settings.exe"
Type: files; Name: "{app}\Unregister Fcitx5.exe"
Type: files; Name: "{app}\bin\fcitx5-comp-spell-dict.exe"
Type: files; Name: "{app}\bin\rime_*.exe"
Type: files; Name: "{app}\share\rime-data\rime_frost.dict.yaml"
Type: filesandordirs; Name: "{app}\share\rime-data\cn_dicts"
Type: filesandordirs; Name: "{app}\share\rime-data\cn_dicts_cell"

[Files]
; First, because Setup reads them before it installs anything.
Source: "{#RuntimeStageDir}\bin\fcitx5-updater.exe"; Flags: dontcopy
Source: "{#StageDir}\data-pack.txt"; Flags: dontcopy
; Programs and libraries exist twice, at the top level and in the runtime
; generation, so an update can replace one while the other runs. Both copies
; are sourced from the runtime tree, so Setup stores each once. The data files
; (lib and share except libraries) exist once: fcitx5-updater links them into
; the generation after the last entry. The three starters at the top level are
; for the portable build; Setup makes shortcuts instead.
Source: "{#StageDir}\*"; DestDir: "{app}"; Excludes: "portable.flag,\*Fcitx5*.exe,\data-pack.txt,\bin,\bin\*,\lib,\lib\*,\share,\share\*,\runtime,\runtime\*,tsf\x64\fcitx5-tsf.dll,tsf\x64\fcitx5-tsf.generation,tsf\x86\fcitx5-tsf.dll,tsf\x86\fcitx5-tsf.generation,\tsf\arm64,\tsf\arm64\*"; Flags: ignoreversion recursesubdirs createallsubdirs
Source: "{#RuntimeStageDir}\*"; DestDir: "{app}\runtime\{#ReleaseGeneration}"; Excludes: "portable.flag,\lib,\lib\*,\share,\share\*"; Flags: ignoreversion recursesubdirs createallsubdirs
Source: "{#RuntimeStageDir}\lib\*.dll"; DestDir: "{app}\runtime\{#ReleaseGeneration}\lib"; Flags: ignoreversion recursesubdirs createallsubdirs
Source: "{#RuntimeStageDir}\bin\*"; DestDir: "{app}\bin"; Flags: ignoreversion recursesubdirs createallsubdirs
#ifdef OnlineInstaller
; The data files come from the installed copy or the data pack.
Source: "{#RuntimeStageDir}\lib\*.dll"; DestDir: "{app}\lib"; Flags: ignoreversion recursesubdirs createallsubdirs
#else
Source: "{#RuntimeStageDir}\lib\*"; DestDir: "{app}\lib"; Flags: ignoreversion recursesubdirs createallsubdirs; Check: DataFileNeeded
Source: "{#RuntimeStageDir}\share\*"; DestDir: "{app}\share"; Flags: ignoreversion recursesubdirs createallsubdirs; Check: DataFileNeeded
#endif
Source: "{#StageDir}\tsf\x64\fcitx5-tsf.dll"; DestDir: "{tmp}\Fcitx5Tsf\x64"; Flags: deleteafterinstall
Source: "{#StageDir}\tsf\x86\fcitx5-tsf.dll"; DestDir: "{tmp}\Fcitx5Tsf\x86"; Flags: deleteafterinstall
Source: "{#StageDir}\tsf\arm64\*.dll"; DestDir: "{tmp}\Fcitx5Tsf\arm64"; Flags: deleteafterinstall; Check: IsArm64
; Last, so every program it needs is already written.
Source: "{#StageDir}\data-pack.txt"; DestDir: "{app}"; Flags: ignoreversion; AfterInstall: CompleteDataPack

[Icons]
Name: "{group}\Fcitx5 Settings"; Filename: "{app}\bin\fcitx5-config.exe"
Name: "{autodesktop}\Fcitx5 Settings"; Filename: "{app}\bin\fcitx5-config.exe"; Tasks: desktopicon

[Registry]
; Which languages fcitx5-tsf.dll registers its keyboard under. Every DLL (x64,
; x86, ARM64) reads this one value in the 64-bit view, and an update or repair
; keeps it.
Root: HKLM; Subkey: "Software\Fcitx5"; ValueType: string; ValueName: "TsfLanguages"; ValueData: "{code:TsfLanguagesValue}"; Flags: uninsdeletevalue uninsdeletekeyifempty

[Tasks]
Name: "desktopicon"; Description: "Create a desktop shortcut"; Flags: unchecked

[Run]
Filename: "{app}\bin\fcitx5-updater.exe"; Parameters: "--install-tsf-dll ""{app}\tsf\x64\fcitx5-tsf.dll"" ""{tmp}\Fcitx5Tsf\x64\fcitx5-tsf.dll"" ""{#ReleaseGeneration}"""; Flags: runhidden waituntilterminated
Filename: "{app}\bin\fcitx5-updater.exe"; Parameters: "--install-tsf-dll ""{app}\tsf\x86\fcitx5-tsf.dll"" ""{tmp}\Fcitx5Tsf\x86\fcitx5-tsf.dll"" ""{#ReleaseGeneration}"""; Flags: runhidden waituntilterminated; Check: IsWin64
; ARM64 Windows shares one 64-bit registration between native and emulated x64
; apps. tsf\arm64\fcitx5-tsf.dll forwards each to the DLL it can load.
Filename: "{app}\bin\fcitx5-updater.exe"; Parameters: "--install-tsf-dll ""{app}\tsf\arm64\fcitx5-tsf-arm64.dll"" ""{tmp}\Fcitx5Tsf\arm64\fcitx5-tsf-arm64.dll"" ""{#ReleaseGeneration}"""; Flags: runhidden waituntilterminated; Check: IsArm64
Filename: "{app}\bin\fcitx5-updater.exe"; Parameters: "--install-tsf-dll ""{app}\tsf\arm64\fcitx5-tsf-x64.dll"" ""{tmp}\Fcitx5Tsf\arm64\fcitx5-tsf-x64.dll"" ""{#ReleaseGeneration}"""; Flags: runhidden waituntilterminated; Check: IsArm64
Filename: "{app}\bin\fcitx5-updater.exe"; Parameters: "--install-tsf-dll ""{app}\tsf\arm64\fcitx5-tsf.dll"" ""{tmp}\Fcitx5Tsf\arm64\fcitx5-tsf.dll"" ""{#ReleaseGeneration}"""; Flags: runhidden waituntilterminated; Check: IsArm64
Filename: "{app}\bin\fcitx5-register.exe"; Parameters: "--register --dll ""{app}\tsf\x64\fcitx5-tsf.dll"""; Flags: runhidden waituntilterminated; Check: not IsArm64
Filename: "{app}\bin\fcitx5-register.exe"; Parameters: "--register --dll ""{app}\tsf\arm64\fcitx5-tsf.dll"""; Flags: runhidden waituntilterminated; Check: IsArm64
Filename: "{app}\bin\fcitx5-register-x86.exe"; Parameters: "--register --dll ""{app}\tsf\x86\fcitx5-tsf.dll"""; Flags: runhidden waituntilterminated; Check: IsWin64
; Switch over only now: the previous generation served input during the whole
; copy. Its launcher saves user data and exits, hosts that still hold the old
; TSF DLL follow the new generation on their next key, and the new launcher
; starts right away so the gap stays short.
Filename: "{app}\bin\fcitx5-control.exe"; Parameters: "--retire-generations"; Flags: runhidden waituntilterminated runasoriginaluser; Check: UpgradingExistingInstallCheck
Filename: "{app}\bin\fcitx5-launcher.exe"; Parameters: "--background"; Flags: runhidden nowait runasoriginaluser; Check: UpgradingExistingInstallCheck
Filename: "{app}\bin\fcitx5-updater.exe"; Parameters: "--cleanup-install ""{app}"""; Flags: runhidden waituntilterminated
; An update without a window says that it is done, or nothing would.
Filename: "{app}\bin\fcitx5-config.exe"; Parameters: "--notice fcitx-app-updated"; Flags: nowait runasoriginaluser; Check: SilentUpgradeCheck
Filename: "{app}\bin\fcitx5-config.exe"; Description: "Open Fcitx5 settings"; Flags: nowait postinstall skipifsilent runasoriginaluser

[UninstallRun]
Filename: "{app}\bin\fcitx5-register-x86.exe"; Parameters: "--unregister --dll ""{app}\tsf\x86\fcitx5-tsf.dll"""; Flags: runhidden waituntilterminated; Check: IsWin64; RunOnceId: "unregister-x86-tsf"
Filename: "{app}\bin\fcitx5-register.exe"; Parameters: "--unregister --dll ""{app}\tsf\x64\fcitx5-tsf.dll"""; Flags: runhidden waituntilterminated; Check: not IsArm64; RunOnceId: "unregister-x64-tsf"
Filename: "{app}\bin\fcitx5-register.exe"; Parameters: "--unregister --dll ""{app}\tsf\arm64\fcitx5-tsf.dll"""; Flags: runhidden waituntilterminated; Check: IsArm64; RunOnceId: "unregister-arm64-tsf"

[UninstallDelete]
; fcitx5-updater writes the TSF DLLs, so the uninstall log does not list them.
Type: filesandordirs; Name: "{app}\tsf"
Type: filesandordirs; Name: "{app}\pending-delete"
; Nor the data files that it links into the runtime generation.
Type: filesandordirs; Name: "{app}\runtime"
; And two records of what the installer owns, written after the files.
Type: files; Name: "{app}\install-ownership.json"
Type: files; Name: "{app}\update-owner.json"
; The data pack step can write the top-level data files as well.
Type: filesandordirs; Name: "{app}\share"
Type: filesandordirs; Name: "{app}\lib"

[Code]
const
  TsfLanguageSimplified = 0;
  TsfLanguageTraditional = 1;
  TsfLanguageBoth = 2;
  TsfLanguagesKey = 'Software\Fcitx5';
  TsfProfileKey = 'SOFTWARE\Microsoft\CTF\TIP\{3A21B9E2-4F47-4C36-8BFA-91D7D3B3E901}\LanguageProfile\';

var
  UpgradingExistingInstall: Boolean;
  ChangedDataAside: Boolean;
  TsfLanguagePage: TInputOptionWizardPage;
  TsfLanguageChoice: Integer;

function TsfLanguageFromText(Text: String): Integer;
var
  HasSimplified, HasTraditional: Boolean;
begin
  Text := Lowercase(Trim(Text));
  if Text = 'both' then
  begin
    Result := TsfLanguageBoth;
    Exit;
  end;
  HasSimplified := Pos('zh-cn', Text) > 0;
  HasTraditional := Pos('zh-tw', Text) > 0;
  if HasSimplified and HasTraditional then
    Result := TsfLanguageBoth
  else if HasTraditional then
    Result := TsfLanguageTraditional
  else if HasSimplified then
    Result := TsfLanguageSimplified
  else
    Result := -1;
end;

{ Whether the current user has a language in Windows: the tags in
  Settings > Time & language > Language & region. }
function UserHasLanguage(const Languages, Script, Region: String): Boolean;
var
  List: String;
begin
  List := #0 + Lowercase(Languages) + #0;
  Result := (Pos(#0 + 'zh-' + Script + '-' + Region + #0, List) > 0) or
    (Pos(#0 + 'zh-' + Region + #0, List) > 0);
end;

{ The choice to start from: /TSFLANGUAGES=zh-CN|zh-TW|both, then what this
  computer already uses (a reinstall or update keeps it), then the Chinese the
  user has added to Windows. }
function InitialTsfLanguage(var HasSimplified, HasTraditional: Boolean): Integer;
var
  Value, Languages: String;
  CnRegistered, TwRegistered: Boolean;
begin
  HasSimplified := False;
  HasTraditional := False;
  if RegQueryMultiStringValue(HKCU, 'Control Panel\International\User Profile', 'Languages',
      Languages) then
  begin
    HasSimplified := UserHasLanguage(Languages, 'hans', 'cn');
    HasTraditional := UserHasLanguage(Languages, 'hant', 'tw');
  end;
  Result := TsfLanguageFromText(ExpandConstant('{param:TSFLANGUAGES|}'));
  if Result >= 0 then
    Exit;
  if RegQueryStringValue(HKLM, TsfLanguagesKey, 'TsfLanguages', Value) then
  begin
    Result := TsfLanguageFromText(Value);
    if Result >= 0 then
      Exit;
  end;
  { Versions before this choice registered under Simplified Chinese only. }
  CnRegistered := RegKeyExists(HKLM, TsfProfileKey + '0x00000804');
  TwRegistered := RegKeyExists(HKLM, TsfProfileKey + '0x00000404');
  if CnRegistered and TwRegistered then
    Result := TsfLanguageBoth
  else if TwRegistered then
    Result := TsfLanguageTraditional
  else if CnRegistered then
    Result := TsfLanguageSimplified
  else if HasTraditional and not HasSimplified then
    Result := TsfLanguageTraditional
  else
    Result := TsfLanguageSimplified;
end;

function AddedMark(const Added: Boolean): String;
begin
  if Added then
    Result := '  (added in Windows)'
  else
    Result := '';
end;

procedure CreateTsfLanguagePage;
var
  HasSimplified, HasTraditional: Boolean;
begin
  TsfLanguageChoice := InitialTsfLanguage(HasSimplified, HasTraditional);
  TsfLanguagePage := CreateInputOptionPage(wpSelectDir, 'Keyboard language',
    'Which Chinese should Fcitx5 appear under?',
    'Windows groups keyboards by language. Choose a language you have already added ' +
    'in Windows: registering under one you have not added makes Windows add that ' +
    'language too, Fcitx5 then appears twice, and the extra entry cannot be removed ' +
    'without installing that language.',
    True, False);
  TsfLanguagePage.Add('Chinese (Simplified, China)' + AddedMark(HasSimplified));
  TsfLanguagePage.Add('Chinese (Traditional, Taiwan)' + AddedMark(HasTraditional));
  TsfLanguagePage.Add('Both (only if both languages are added)');
  TsfLanguagePage.SelectedValueIndex := TsfLanguageChoice;
end;

function TsfLanguagesValue(Param: String): String;
begin
  if TsfLanguagePage <> nil then
    TsfLanguageChoice := TsfLanguagePage.SelectedValueIndex;
  case TsfLanguageChoice of
    TsfLanguageTraditional: Result := 'zh-TW';
    TsfLanguageBoth: Result := 'zh-CN,zh-TW';
  else
    Result := 'zh-CN';
  end;
end;

function UpgradingExistingInstallCheck: Boolean;
begin
  Result := UpgradingExistingInstall;
end;

function SilentUpgradeCheck: Boolean;
begin
  Result := UpgradingExistingInstall and WizardSilent;
end;

{ The data files that stay installed are the ones this version needs once the
  changed ones are out of the way, so only missing ones are written. }
function DataFileNeeded: Boolean;
var
  Path: String;
begin
  Path := ExpandConstant(CurrentFilename);
  Result := (not ChangedDataAside) or (Lowercase(ExtractFileExt(Path)) = '.dll') or
    (not FileExists(Path));
end;

{ The running input method maps the larger data files into memory, and Windows
  does not let a mapped file be replaced. Unchanged files stay as they are, and
  changed ones are renamed out of the way. Some cannot be renamed while the
  input method uses them; only then it is stopped, and it starts again at the
  end of Setup. }
function SetChangedDataAside: Boolean;
var
  Parameters: String;
  Attempt, ResultCode: Integer;
begin
  ExtractTemporaryFile('fcitx5-updater.exe');
  ExtractTemporaryFile('data-pack.txt');
  Parameters := '--set-changed-data-aside "' + RemoveBackslashUnlessRoot(WizardDirValue) +
    '" "' + ExpandConstant('{tmp}\data-pack.txt') + '"';
  Result := False;
  for Attempt := 1 to 5 do
  begin
    if not Exec(ExpandConstant('{tmp}\fcitx5-updater.exe'), Parameters, '', SW_HIDE,
        ewWaitUntilTerminated, ResultCode) then
      Exit;
    Result := ResultCode = 0;
    if Result or (ResultCode <> 5) then
      Exit;
    Log('Changed data is in use; stopping the input method.');
    ExecAsOriginalUser(ExpandConstant('{app}\bin\fcitx5-control.exe'), '--shutdown', '',
      SW_HIDE, ewWaitUntilTerminated, ResultCode);
    Sleep(1000);
  end;
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  NoticeResult: Integer;
begin
  Result := '';
  UpgradingExistingInstall := FileExists(ExpandConstant('{app}\bin\fcitx5-control.exe'));
  if UpgradingExistingInstall then
  begin
    { An update without a window says that it has begun. The installed
      Settings shows it; a version that does not know the notice shows none. }
    if WizardSilent then
      ExecAsOriginalUser(ExpandConstant('{app}\bin\fcitx5-config.exe'),
        '--notice fcitx-app-updating', '', SW_HIDE, ewNoWait, NoticeResult);
    ChangedDataAside := SetChangedDataAside;
    if not ChangedDataAside then
      Log('Changed data could not be set aside; all data files are written again.');
  end;
end;

{ Windows lets a running program or a loaded library be renamed, but not
  overwritten. Move every such file below Directory into the pending-delete
  folder so the new version can be written in its place while the input method
  keeps running; fcitx5-updater --cleanup-install removes them once they are
  free, or at the next restart. Files nothing holds open stay where they are
  and are overwritten as usual. }
procedure MoveOpenImagesAside(const Directory, Relative, PendingRoot: String);
var
  FindRec: TFindRec;
  Path, Extension, Target: String;
  Stream: TFileStream;
  InUse: Boolean;
begin
  if not FindFirst(Directory + '\*', FindRec) then
    Exit;
  try
    repeat
      if (FindRec.Name <> '.') and (FindRec.Name <> '..') then
      begin
        Path := Directory + '\' + FindRec.Name;
        if (FindRec.Attributes and FILE_ATTRIBUTE_DIRECTORY) <> 0 then
          MoveOpenImagesAside(Path, Relative + '\' + FindRec.Name, PendingRoot)
        else
        begin
          Extension := Lowercase(ExtractFileExt(FindRec.Name));
          if (Extension = '.exe') or (Extension = '.dll') then
          begin
            InUse := False;
            try
              Stream := TFileStream.Create(Path, fmOpenReadWrite or fmShareDenyNone);
              Stream.Free;
            except
              InUse := True;
            end;
            if InUse then
            begin
              Target := PendingRoot + Relative + '\' + FindRec.Name;
              ForceDirectories(ExtractFileDir(Target));
              if RenameFile(Path, Target) then
                Log('Moved open file aside: ' + Path)
              else
                Log('Could not move open file aside: ' + Path);
            end;
          end;
        end;
      end;
    until not FindNext(FindRec);
  finally
    FindClose(FindRec);
  end;
end;

procedure CurStepChanged(CurStep: TSetupStep);
var
  Owner, PendingRoot: String;
  ResultCode: Integer;
begin
  if (CurStep = ssInstall) and UpgradingExistingInstall then
  begin
    PendingRoot := ExpandConstant('{app}\pending-delete\') +
      GetDateTimeString('yyyymmddhhnnss', #0, #0);
    MoveOpenImagesAside(ExpandConstant('{app}\bin'), '\bin', PendingRoot);
    MoveOpenImagesAside(ExpandConstant('{app}\lib'), '\lib', PendingRoot);
    MoveOpenImagesAside(ExpandConstant('{app}\runtime\{#ReleaseGeneration}'),
      '\runtime\{#ReleaseGeneration}', PendingRoot);
  end;
  if CurStep = ssPostInstall then
  begin
    Owner := ExpandConstant('{param:UPDATEOWNER|builtin}');
    if (Owner <> 'builtin') and (Owner <> 'chocolatey') and (Owner <> 'winget') and
       (Owner <> 'enterprise') and (Owner <> 'manual') then
      RaiseException('Invalid UPDATEOWNER value');
    SaveStringToFile(ExpandConstant('{app}\update-owner.json'),
      '{"format_version":1,"update_owner":"' + Owner + '"}' + #10, False);
    SaveStringToFile(ExpandConstant('{app}\install-ownership.json'),
      '{"format_version":1,"machine_artifacts":"installer","system_registration":"register-helper","per_user_startup":"user-plane","per_user_session":"user-plane","per_user_config":"user-plane"}' + #10,
      False);
    { Start the launcher at sign-in so packaged (UWP) apps, which cannot
      start it themselves, have an engine from the first keystroke. Only a
      fresh install turns this on; an update keeps the user's choice. }
    if not UpgradingExistingInstall then
      ExecAsOriginalUser(ExpandConstant('{app}\bin\fcitx5-control.exe'),
        '--set-startup enabled', '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
  end;
end;

#ifdef OnlineInstaller
var
  DataPackDownloadPage: TDownloadWizardPage;
  DataPackArchive: String;

procedure InitializeDataPackPage;
begin
  DataPackDownloadPage := CreateDownloadPage(SetupMessage(msgWizardPreparing),
    'Downloading the dictionaries and language data...', nil);
  DataPackDownloadPage.ShowBaseNameInsteadOfUrl := True;
end;

{ The new fcitx5-updater compares the data already installed in Root with
  the new data-pack.txt. Any version installed with the same data passes, so
  an update downloads the data pack only when the data really changed. }
function InstalledDataMatches(const Root: String): Boolean;
var
  ResultCode: Integer;
begin
  Result := False;
  if not DirExists(Root) then
    Exit;
  ExtractTemporaryFile('fcitx5-updater.exe');
  ExtractTemporaryFile('data-pack.txt');
  if Exec(ExpandConstant('{tmp}\fcitx5-updater.exe'),
      '--check-data-pack "' + Root + '" "' + ExpandConstant('{tmp}\data-pack.txt') + '"',
      '', SW_HIDE, ewWaitUntilTerminated, ResultCode) then
    Result := ResultCode = 0;
end;

function NextButtonClick(CurPageID: Integer): Boolean;
var
  LocalPack: String;
begin
  Result := True;
  if CurPageID <> wpReady then
    Exit;
  DataPackArchive := '';
  if InstalledDataMatches(RemoveBackslashUnlessRoot(WizardDirValue)) then
  begin
    Log('Data pack already installed; skipping its download.');
    Exit;
  end;
  { /DATAPACK=path uses a data pack downloaded beforehand, for offline use. }
  LocalPack := ExpandConstant('{param:DATAPACK|}');
  if LocalPack <> '' then
  begin
    if FileExists(LocalPack) and
       (Lowercase(GetSHA256OfFile(LocalPack)) = '{#DataPackSha256}') then
    begin
      DataPackArchive := LocalPack;
      Log('Using the data pack ' + LocalPack);
    end
    else
    begin
      SuppressibleMsgBox('The data pack ' + LocalPack + ' is not {#DataPackFile}.',
        mbCriticalError, MB_OK, IDOK);
      Result := False;
    end;
    Exit;
  end;
  DataPackDownloadPage.Clear;
  DataPackDownloadPage.Add('{#DataPackUrl}', '{#DataPackFile}', '{#DataPackSha256}');
  DataPackDownloadPage.Show;
  try
    try
      DataPackDownloadPage.Download;
      DataPackArchive := ExpandConstant('{tmp}\{#DataPackFile}');
      Log('Downloaded the data pack from {#DataPackUrl}');
    except
      if not DataPackDownloadPage.AbortedByUser then
        SuppressibleMsgBox('Could not download {#DataPackFile} ({#DataPackSize} bytes) from ' +
          '{#DataPackUrl}: ' + GetExceptionMessage + #13#10#13#10 +
          'Download it yourself and run Setup with /DATAPACK=<path>, or use the full ' +
          'installer.', mbCriticalError, MB_OK, IDOK);
      Result := False;
    end;
  finally
    DataPackDownloadPage.Hide;
  end;
end;
#endif

procedure InitializeWizard;
begin
  CreateTsfLanguagePage;
#ifdef OnlineInstaller
  InitializeDataPackPage;
#endif
end;

{ Runs before the [Run] entries: puts the data in place, checks every file
  against data-pack.txt and links it into the new runtime generation. A
  failure here aborts Setup and rolls the installed files back. }
procedure CompleteDataPack;
var
#ifdef OnlineInstaller
  Extracted: String;
#endif
  Parameters: String;
  ResultCode: Integer;
begin
  Parameters := '--complete-data-pack "' + ExpandConstant('{app}') + '"';
#ifdef OnlineInstaller
  if DataPackArchive <> '' then
  begin
    WizardForm.StatusLabel.Caption := 'Extracting the dictionaries and language data...';
    Extracted := ExpandConstant('{tmp}\data-pack');
    ExtractArchive(DataPackArchive, Extracted, '', True, nil);
    Parameters := Parameters + ' "' + Extracted + '"';
  end;
#endif
  if not Exec(ExpandConstant('{app}\bin\fcitx5-updater.exe'), Parameters, '', SW_HIDE,
      ewWaitUntilTerminated, ResultCode) or (ResultCode <> 0) then
    RaiseException('The dictionaries and language data could not be installed (' +
      IntToStr(ResultCode) + ').');
  Log('Data pack complete.');
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var
  ResultCode: Integer;
begin
  { Remove the sign-in entry while fcitx5-control still exists. }
  if CurUninstallStep = usUninstall then
    Exec(ExpandConstant('{app}\bin\fcitx5-control.exe'), '--set-startup disabled', '',
      SW_HIDE, ewWaitUntilTerminated, ResultCode);
end;
