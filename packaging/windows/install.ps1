param(
    [switch]$NoAutostart,
    [switch]$NoLaunch
)

$ErrorActionPreference = "Stop"
$scriptDir = Split-Path -Parent $MyInvocation.MyCommand.Path
$rootCandidates = @(
    $scriptDir,
    (Join-Path $scriptDir "..\..\target\release"),
    (Join-Path $scriptDir "..\..")
)

$volExe = $null
$setExe = $null
foreach ($dir in $rootCandidates) {
    $v = Join-Path $dir "RustyVolumeMeter.exe"
    $s = Join-Path $dir "RustyVolumeMeterSettings.exe"
    if ((Test-Path $v) -and (Test-Path $s)) {
        $volExe = (Resolve-Path $v).Path
        $setExe = (Resolve-Path $s).Path
        break
    }
}

if (-not $volExe) {
    throw "Could not find RustyVolumeMeter.exe & RustyVolumeMeterSettings.exe. Build first with 'cargo build --release'."
}

$installDir = Join-Path $env:LOCALAPPDATA "RustyVolumeMeterCross"
New-Item -ItemType Directory -Force -Path $installDir | Out-Null

Get-Process RustyVolumeMeter, RustyVolumeMeterSettings -ErrorAction SilentlyContinue |
    Where-Object { $_.Path -eq (Join-Path $installDir "RustyVolumeMeter.exe") -or $_.Path -eq (Join-Path $installDir "RustyVolumeMeterSettings.exe") } |
    Stop-Process -Force -ErrorAction SilentlyContinue

Start-Sleep -Milliseconds 250
Copy-Item $volExe (Join-Path $installDir "RustyVolumeMeter.exe") -Force
Copy-Item $setExe (Join-Path $installDir "RustyVolumeMeterSettings.exe") -Force

$startMenu = Join-Path $env:APPDATA "Microsoft\Windows\Start Menu\Programs"
$ws = New-Object -ComObject WScript.Shell
$lnk = $ws.CreateShortcut((Join-Path $startMenu "RustyVolumeMeter Settings.lnk"))
$lnk.TargetPath = (Join-Path $installDir "RustyVolumeMeterSettings.exe")
$lnk.WorkingDirectory = $installDir
$lnk.Save()

if (-not $NoAutostart) {
    Set-ItemProperty -Path "HKCU:\Software\Microsoft\Windows\CurrentVersion\Run" `
        -Name "RustyVolumeMeterCross" `
        -Value "`"$(Join-Path $installDir 'RustyVolumeMeter.exe')`""
}

if (-not $NoLaunch) {
    Start-Process (Join-Path $installDir "RustyVolumeMeter.exe")
}

Write-Host "Installed RustyVolumeMeter to $installDir" -ForegroundColor Green
