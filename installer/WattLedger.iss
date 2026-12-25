; WattLedger — Inno Setup Script (Rust-сборка)
; Версия задаётся из version.txt через /DMyAppVersion (scripts\build_release.ps1)
; или запасным #define ниже. Артефакт: installer_dist\WattLedger-Setup-v{версия}-x64.exe
; Установщик для WattLedger: app + service + UI + WebView2Loader + регистрация службы.
;
; Раскладка установки (плоская, как у ранней Rust-сборки):
;   {app}\wattledger-app.exe        — GUI-приложение (WebView2)
;   {app}\wattledger-service.exe    — фоновая служба (WebSocket 127.0.0.1:8765)
;   {app}\ui\index.html, widget.html— интерфейс
;   {app}\assets\wattledger.ico     — иконка
;   {app}\WebView2Loader.dll        — рантайм WebView2
;
; Служба: приложение само поднимает service по требованию (ensure_service);
; дополнительно регистрируется Windows-служба WattLedgerService (автозапуск при старте ОС).

#define MyAppName "WattLedger"
; Версия: единственный источник — version.txt в корне репозитория.
; scripts\build_release.ps1 читает version.txt и передаёт /DMyAppVersion=X.Y.Z.
; Значение ниже — запасной вариант для ручной сборки без скрипта (держать в
; синхронизации с version.txt).
#ifndef MyAppVersion
  #define MyAppVersion "1.9.1"
#endif
#define MyAppPublisher "krabov_beret"
#define MyAppExeName "wattledger-app.exe"
#define MyAppServiceExe "wattledger-service.exe"
#define MyAppUrl "https://github.com/wattledger/wattledger"
#define MyAppIcon "..\crates\wattledger-app\assets\wattledger.ico"

[Setup]
; AppId сохранён от предыдущей установки — чтобы обновление/shadow-установка
; распознавались как то же приложение.
AppId={{A8B3C4D5-E6F7-8901-2345-6789ABCDEF01}
AppName={#MyAppName}
AppVersion={#MyAppVersion}
AppVerName={#MyAppName} {#MyAppVersion}
AppPublisher={#MyAppPublisher}
AppPublisherURL={#MyAppUrl}
AppSupportURL={#MyAppUrl}
AppUpdatesURL={#MyAppUrl}
DefaultDirName={commonpf}\WattLedger
DefaultGroupName={#MyAppName}
AllowNoIcons=yes
LicenseFile=
OutputDir=installer_dist
OutputBaseFilename=WattLedger-Setup-v{#MyAppVersion}-x64
SetupIconFile={#MyAppIcon}
; Версия в свойствах файла установщика (ПКМ → Свойства → Подробно)
VersionInfoVersion={#MyAppVersion}
VersionInfoTextVersion={#MyAppVersion}
VersionInfoProductName={#MyAppName}
VersionInfoProductVersion={#MyAppVersion}
VersionInfoCompany={#MyAppPublisher}
VersionInfoCopyright="Copyright (C) 2026 {#MyAppPublisher}"
; Список изменений на странице перед установкой (UTF-8 с BOM — без кракозябр)
InfoBeforeFile=changelog.txt
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
PrivilegesRequired=admin
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
UninstallDisplayName={#MyAppName} {#MyAppVersion}

[Languages]
Name: russian; MessagesFile: "compiler:Languages\Russian.isl"

[Tasks]
Name: "desktopicon"; Description: "Создать ярлык на рабочем столе"; Flags: unchecked

[Files]
; GUI-приложение и служба (релиз-сборка cargo)
Source: "..\target\release\{#MyAppExeName}"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\target\release\{#MyAppServiceExe}"; DestDir: "{app}"; Flags: ignoreversion
; UI (только два html; index.html самодостаточен)
Source: "..\ui\index.html"; DestDir: "{app}\ui"; Flags: ignoreversion
Source: "..\ui\widget.html"; DestDir: "{app}\ui"; Flags: ignoreversion
; Иконка
Source: "{#MyAppIcon}"; DestDir: "{app}\assets"; Flags: ignoreversion
; Рантайм WebView2 (x64)
Source: "WebView2Loader.dll"; DestDir: "{app}"; Flags: ignoreversion
; Список изменений: текстовый файл для установщика + полный CHANGELOG в docs
Source: "changelog.txt"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\docs\CHANGELOG.md"; DestDir: "{app}\docs"; Flags: ignoreversion

[Icons]
Name: "{group}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"; IconFilename: "{app}\assets\wattledger.ico"
Name: "{group}\История обновлений"; Filename: "{app}\changelog.txt"
Name: "{group}\{cm:UninstallProgram,{#MyAppName}}"; Filename: "{uninstallexe}"
Name: "{autodesktop}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"; IconFilename: "{app}\assets\wattledger.ico"; Tasks: desktopicon

[Registry]
; Автозапуск при старте Windows с аргументом --boot: главное окно стартует
; скрытым в трее, виджет восстанавливает позицию и закреплённость прошлой
; сессии (widget_pos.json / widget_pin.txt). Ключ удаляется при деинсталляции.
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "WattLedger"; ValueData: """{app}\{#MyAppExeName}"" --boot"; Flags: uninsdeletevalue

[Run]
Filename: "{app}\{#MyAppExeName}"; Description: "Запустить {#MyAppName}"; Flags: nowait postinstall skipifsilent

[UninstallRun]
; Останавливаем и удаляем службу при удалении
Filename: "{sys}\sc.exe"; Parameters: "stop WattLedgerService"; Flags: runhidden; RunOnceId: "WLSvcStop"; StatusMsg: "Остановка службы WattLedgerService..."
Filename: "{sys}\sc.exe"; Parameters: "delete WattLedgerService"; Flags: runhidden; RunOnceId: "WLSvcDelete"; StatusMsg: "Удаление службы WattLedgerService..."

[Code]
const
  SvcName = 'WattLedgerService';
  SvcDisplay = 'WattLedger Energy Monitor';

procedure RunHidden(const Exe, Params: string);
var
  RC: Integer;
begin
  Exec(Exe, Params, '', SW_HIDE, ewWaitUntilTerminated, RC);
end;

function ServiceExists: Boolean;
var
  RC: Integer;
begin
  // sc query: 0 — служба существует, 1060 — не существует
  Result := False;
  if Exec(ExpandConstant('{sys}\sc.exe'), 'query ' + SvcName, '', SW_HIDE,
          ewWaitUntilTerminated, RC) then
    Result := (RC = 0);
end;

// Останавливаем службу и закрывающие файлы процессы ДО копирования файлов
// (иначе wattledger-service.exe занят и не перезапишется).
function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  Result := '';
  NeedsRestart := False;
  RunHidden(ExpandConstant('{sys}\sc.exe'), 'stop ' + SvcName);
  RunHidden(ExpandConstant('{sys}\taskkill.exe'), '/F /IM {#MyAppExeName}');
  RunHidden(ExpandConstant('{sys}\taskkill.exe'), '/F /IM {#MyAppServiceExe}');
end;

// Красное окно со списком изменений прямо внутри установщика (вместо блокнота).
procedure ShowChangelogWindow;
var
  F: TForm;
  Header: TLabel;
  Memo: TMemo;
  OkBtn: TButton;
  Lines: TArrayOfString;
  I, N: Integer;
  Body: string;
begin
  if WizardSilent then
    Exit;
  if not LoadStringsFromFile(ExpandConstant('{app}\changelog.txt'), Lines) then
    Exit;
  N := GetArrayLength(Lines);
  Body := '';
  for I := 0 to N - 1 do
    Body := Body + Lines[I] + #13#10;

  F := TForm.Create(nil);
  with F do
  begin
    Caption := 'WattLedger {#MyAppVersion} — список изменений';
    Position := poScreenCenter;
    BorderStyle := bsSingle;
    Width := 660;
    Height := 520;
    Color := clBlack;
  end;

  OkBtn := TButton.Create(F);
  with OkBtn do
  begin
    Parent := F;
    Align := alBottom;
    Height := 34;
    Caption := 'Закрыть';
    ModalResult := mrOk;
    Default := True;
  end;

  Header := TLabel.Create(F);
  with Header do
  begin
    Parent := F;
    Align := alTop;
    Height := 40;
    Layout := tlCenter;
    Caption := '  Что нового в WattLedger {#MyAppVersion}';
    Font.Name := 'Segoe UI';
    Font.Size := 13;
    Font.Style := [fsBold];
    Font.Color := $0080DE4A;
  end;

  Memo := TMemo.Create(F);
  with Memo do
  begin
    Parent := F;
    Align := alClient;
    ReadOnly := True;
    WordWrap := False;
    ScrollBars := ssVertical;
    Font.Name := 'Consolas';
    Font.Size := 9;
    Color := clBlack;
    Font.Color := clWhite;
    Lines.Text := Body;
  end;

  F.ShowModal;
  F.Free;
end;

procedure CurStepChanged(CurStep: TSetupStep);
var
  SvcExe: string;
begin
  if CurStep = ssPostInstall then
  begin
    SvcExe := ExpandConstant('{app}\{#MyAppServiceExe}');
    if not ServiceExists then
    begin
      // Чистая установка: создаём службу с автозапуском
      RunHidden(ExpandConstant('{sys}\sc.exe'),
        'create ' + SvcName + ' binPath= "' + SvcExe + ' --service" start= auto');
      RunHidden(ExpandConstant('{sys}\sc.exe'),
        'description ' + SvcName + ' "' + SvcDisplay + '"');
    end
    else
    begin
      // Обновление: приводим путь к службе к текущей установке
      RunHidden(ExpandConstant('{sys}\sc.exe'),
        'config ' + SvcName + ' binPath= "' + SvcExe + ' --service" start= auto');
    end;
    RunHidden(ExpandConstant('{sys}\sc.exe'), 'start ' + SvcName);
    // показываем список изменений красивым окном внутри мастера
    ShowChangelogWindow;
  end;
end;