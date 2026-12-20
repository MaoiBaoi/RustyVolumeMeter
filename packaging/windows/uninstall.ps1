$ErrorActionPreference = "SilentlyContinue"
$installDir = Join-Path $env:LOCALAPPDATA "RustyVolumeMeterCross"

Get-Process RustyVolumeMeter, RustyVolumeMeterSettings |
    Where-Object { $_.Path -like "$installDir\*" } |
    Stop-Process -Force

Start-Sleep -Milliseconds 250
Remove-ItemProperty -Path "HKCU:\Software\Microsoft\Windows\CurrentVersion\Run" -Name "RustyVolumeMeterCross"
Remove-Item (Join-Path $env:APPDATA "Microsoft\Windows\Start Menu\Programs\RustyVolumeMeter Settings.lnk") -Force
Remove-Item $installDir -Recurse -Force

Write-Host "Removed RustyVolumeMeterCross from $installDir" -ForegroundColor Yellow
