#Requires -Version 5.1
<#
.SYNOPSIS
  WattLedger — профессиональная сборка релиза.

.DESCRIPTION
  Единый источник версии — version.txt в корне репозитория.
  Шаги:
    0) чтение version.txt + сверка с версией в Cargo.toml;
    1) остановка запущенных процессов WattLedger (app/service/служба);
    2) cargo build --release;
    3) генерация installer\changelog.txt из docs\CHANGELOG.md (UTF-8 с BOM);
    4) компиляция установщика ISCC /DMyAppVersion=<версия>;
    5) проверка артефакта (существование, размер, версия в свойствах);
    6) копирование CHANGELOG.md в installer_dist;
    7) запись SHA256SUMS.txt.
  При любом сбое — nonzero exit code.

.EXAMPLE
  pwsh -File scripts\build_release.ps1
#>

[CmdletBinding()]
param()

$ErrorActionPreference = 'Stop'
$Root = Split-Path -Parent $PSScriptRoot
if (-not $Root) { $Root = (Get-Location).Path }

function Fail([string]$Message) {
    Write-Host "ОШИБКА: $Message" -ForegroundColor Red
    exit 1
}

Write-Host "=== WattLedger build_release ===" -ForegroundColor Cyan
Write-Host "Корень репозитория: $Root"

# ---------------------------------------------------------------------------
# 0. Версия: version.txt — единственный источник; сверяем с Cargo.toml
# ---------------------------------------------------------------------------
$VersionFile = Join-Path $Root 'version.txt'
if (-not (Test-Path $VersionFile)) { Fail "не найден $VersionFile" }
$Version = (Get-Content $VersionFile -Raw).Trim()
if ($Version -notmatch '^\d+\.\d+\.\d+$') { Fail "некорректная версия в version.txt: '$Version' (ожидается X.Y.Z)" }
Write-Host "Версия (version.txt): $Version"

$CargoToml = Join-Path $Root 'Cargo.toml'
if (-not (Test-Path $CargoToml)) { Fail "не найден $CargoToml" }
$cargoRaw = Get-Content $CargoToml -Raw
if ($cargoRaw -notmatch '(?m)^\s*version\s*=\s*"([^"]+)"') { Fail "не удалось прочитать version из Cargo.toml" }
$CargoVersion = $Matches[1]
if ($CargoVersion -ne $Version) {
    Fail "рассинхрон версий: version.txt=$Version, Cargo.toml=$CargoVersion. Обновите оба."
}

$DistDir = Join-Path $Root 'installer\installer_dist'
New-Item -ItemType Directory -Force -Path $DistDir | Out-Null

# ---------------------------------------------------------------------------
# 1. Остановить работающие процессы WattLedger (иначе cargo не перезапишет exe)
# ---------------------------------------------------------------------------
Write-Host "Остановка процессов WattLedger..."
foreach ($procName in @('wattledger-app', 'wattledger-service')) {
    Get-Process -Name $procName -ErrorAction SilentlyContinue |
        ForEach-Object {
            Write-Host "  завершаю $($_.ProcessName) (PID $($_.Id))"
            $_ | Stop-Process -Force -ErrorAction SilentlyContinue
        }
}
Get-Service -Name 'WattLedgerService' -ErrorAction SilentlyContinue |
    Where-Object { $_.Status -eq 'Running' } |
    ForEach-Object {
        Write-Host "  останавливаю службу WattLedgerService..."
        try { Stop-Service $_.Name -ErrorAction SilentlyContinue } catch { }
    }

# ---------------------------------------------------------------------------
# 2. cargo build --release
# ---------------------------------------------------------------------------
Write-Host "cargo build --release..."
Push-Location $Root
try {
    # Перенаправление через cmd: cargo пишет прогресс в stderr, а PowerShell 5.1
    # при 2>&1 + $ErrorActionPreference='Stop' падает на самих этих строках.
    $CargoLog = Join-Path $DistDir 'cargo-build.log'
    cmd /c "cargo build --release > `"$CargoLog`" 2>&1"
    $CargoExit = $LASTEXITCODE
    if ($CargoExit -ne 0) {
        if (Test-Path $CargoLog) { Write-Host (Get-Content $CargoLog -Tail 40) }
        Fail "cargo build завершился с кодом $CargoExit (см. $CargoLog)"
    }
} finally {
    Pop-Location
}

foreach ($exe in @('wattledger-app.exe', 'wattledger-service.exe')) {
    $p = Join-Path $Root "target\release\$exe"
    if (-not (Test-Path $p)) { Fail "после сборки не найден $p" }
}
Write-Host "Релиз-бинарники собраны." -ForegroundColor Green

# ---------------------------------------------------------------------------
# 3. changelog.txt для установщика из docs\CHANGELOG.md (UTF-8 с BOM)
# ---------------------------------------------------------------------------
$MdPath = Join-Path $Root 'docs\CHANGELOG.md'
if (-not (Test-Path $MdPath)) { Fail "не найден $MdPath" }
Write-Host "Генерация installer\changelog.txt из docs\CHANGELOG.md..."
$Plain = Get-Content $MdPath -Encoding UTF8 | ForEach-Object {
    ($_ -replace '^\s*#{1,6}\s*', '') -replace '\*\*', '' -replace '__', '' -replace '`', ''
}
$TxtPath = Join-Path $Root 'installer\changelog.txt'
# UTF-8 с BOM (явно, через .NET — работает и в PowerShell 5.1, и в pwsh 7),
# чтобы Inno Setup и Notepad читали кириллицу без «кракозябр».
[System.IO.File]::WriteAllLines($TxtPath, $Plain, (New-Object System.Text.UTF8Encoding($true)))

# ---------------------------------------------------------------------------
# 4. Компиляция установщика (ISCC)
# ---------------------------------------------------------------------------
$IsscCandidates = @(
    'C:\Program Files (x86)\Inno Setup 6\ISCC.exe',
    'C:\Program Files\Inno Setup 6\ISCC.exe'
)
$Issc = $IsscCandidates | Where-Object { Test-Path $_ } | Select-Object -First 1
if (-not $Issc) { Fail "ISCC.exe не найден (Inno Setup 6 не установлен?)" }
$IssPath = Join-Path $Root 'installer\WattLedger.iss'
Write-Host "ISCC: $Issc"
Write-Host "Компиляция установщика (версия $Version)..."
# Так же через cmd — предупреждения ISCC в stderr не должны ронять скрипт.
$IssLog = Join-Path $DistDir 'iscc.log'
cmd /c "`"$Issc`" `"$IssPath`" /DMyAppVersion=$Version > `"$IssLog`" 2>&1"
$IssExit = $LASTEXITCODE
if (Test-Path $IssLog) { Get-Content $IssLog | Select-Object -Last 15 }
if ($IssExit -ne 0) { Fail "ISCC завершился с кодом $IssExit (см. $IssLog)" }

# ---------------------------------------------------------------------------
# 5. Проверка артефакта
# ---------------------------------------------------------------------------
$SetupPath = Join-Path $DistDir "WattLedger-Setup-v$Version-x64.exe"
if (-not (Test-Path $SetupPath)) { Fail "установщик не найден: $SetupPath" }
$SetupItem = Get-Item $SetupPath
if ($SetupItem.Length -le 0) { Fail "установщик пустой: $SetupPath" }
$FileVersion = $SetupItem.VersionInfo.FileVersion
if ($FileVersion -and ($FileVersion -notlike "$Version*")) {
    Fail "версия в свойствах установщика ($FileVersion) не совпадает с version.txt ($Version)"
}
$SizeMb = [math]::Round($SetupItem.Length / 1MB, 2)
Write-Host ("Установщик: {0} ({1} МБ)" -f $SetupPath, $SizeMb) -ForegroundColor Green

# ---------------------------------------------------------------------------
# 6. CHANGELOG в папку дистрибутива
# ---------------------------------------------------------------------------
Copy-Item $MdPath (Join-Path $DistDir 'CHANGELOG.md') -Force

# ---------------------------------------------------------------------------
# 7. SHA256SUMS.txt
# ---------------------------------------------------------------------------
$Hash = (Get-FileHash $SetupPath -Algorithm SHA256).Hash
$SumPath = Join-Path $DistDir 'SHA256SUMS.txt'
@(
    "# WattLedger $Version — контрольные суммы (SHA256)"
    "# Собрано: $(Get-Date -Format 'yyyy-MM-dd HH:mm:ss')"
    "$Hash  WattLedger-Setup-v$Version-x64.exe"
) | Set-Content -Path $SumPath -Encoding utf8

# ---------------------------------------------------------------------------
# Итоговый отчёт
# ---------------------------------------------------------------------------
Write-Host ""
Write-Host "=== РЕЛИЗ СОБРАН ===" -ForegroundColor Green
Write-Host "Версия:        $Version"
Write-Host "Установщик:    $SetupPath"
Write-Host "Размер:        $SizeMb МБ"
Write-Host "SHA256:        $Hash"
Write-Host "Свойства файла: $FileVersion"
Write-Host "CHANGELOG:     $(Join-Path $DistDir 'CHANGELOG.md')"
Write-Host "Суммы:         $SumPath"
exit 0