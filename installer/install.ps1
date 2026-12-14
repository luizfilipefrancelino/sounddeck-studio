Add-Type -AssemblyName System.Windows.Forms

$ErrorActionPreference = 'Stop'
$AppName = 'SoundDeck Studio'
$AppVersion = '1.0.0'
$InstallDir = Join-Path $env:LOCALAPPDATA 'Programs\SoundDeck Studio'
$ExeDest = Join-Path $InstallDir 'sounddeck-studio.exe'
$IconDest = Join-Path $InstallDir 'icon.ico'
$SourceDir = Split-Path -Parent $MyInvocation.MyCommand.Path

# Fecha instancia em execucao se houver
Get-Process -Name 'sounddeck-studio' -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
Start-Sleep -Milliseconds 400

New-Item -ItemType Directory -Force -Path $InstallDir | Out-Null
Copy-Item (Join-Path $SourceDir 'sounddeck-studio.exe') $ExeDest -Force
Copy-Item (Join-Path $SourceDir 'icon.ico') $IconDest -Force
Copy-Item (Join-Path $SourceDir 'uninstall.ps1') (Join-Path $InstallDir 'uninstall.ps1') -Force

$UninstallCmd = "@echo off`r`npowershell.exe -NoProfile -ExecutionPolicy Bypass -WindowStyle Hidden -File `"%~dp0uninstall.ps1`"`r`n"
Set-Content -Path (Join-Path $InstallDir 'uninstall.cmd') -Value $UninstallCmd -Encoding ASCII

# Atalhos (Area de Trabalho + Menu Iniciar)
$WshShell = New-Object -ComObject WScript.Shell

$DesktopShortcut = $WshShell.CreateShortcut((Join-Path ([Environment]::GetFolderPath('Desktop')) "$AppName.lnk"))
$DesktopShortcut.TargetPath = $ExeDest
$DesktopShortcut.WorkingDirectory = $InstallDir
$DesktopShortcut.IconLocation = $IconDest
$DesktopShortcut.Description = 'SoundDeck Studio - Soundboard Profissional para Streamers'
$DesktopShortcut.Save()

$StartMenuDir = Join-Path ([Environment]::GetFolderPath('Programs')) $AppName
New-Item -ItemType Directory -Force -Path $StartMenuDir | Out-Null
$StartShortcut = $WshShell.CreateShortcut((Join-Path $StartMenuDir "$AppName.lnk"))
$StartShortcut.TargetPath = $ExeDest
$StartShortcut.WorkingDirectory = $InstallDir
$StartShortcut.IconLocation = $IconDest
$StartShortcut.Save()

$UninstallShortcut = $WshShell.CreateShortcut((Join-Path $StartMenuDir "Desinstalar $AppName.lnk"))
$UninstallShortcut.TargetPath = Join-Path $InstallDir 'uninstall.cmd'
$UninstallShortcut.WorkingDirectory = $InstallDir
$UninstallShortcut.Save()

# Registro em Aplicativos Instalados (HKCU - sem precisar de administrador)
$RegPath = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\SoundDeckStudio'
New-Item -Path $RegPath -Force | Out-Null
Set-ItemProperty -Path $RegPath -Name 'DisplayName' -Value $AppName
Set-ItemProperty -Path $RegPath -Name 'DisplayVersion' -Value $AppVersion
Set-ItemProperty -Path $RegPath -Name 'Publisher' -Value 'SoundDeck Studio'
Set-ItemProperty -Path $RegPath -Name 'DisplayIcon' -Value $IconDest
Set-ItemProperty -Path $RegPath -Name 'InstallLocation' -Value $InstallDir
Set-ItemProperty -Path $RegPath -Name 'UninstallString' -Value "`"$InstallDir\uninstall.cmd`""
Set-ItemProperty -Path $RegPath -Name 'NoModify' -Value 1 -Type DWord
Set-ItemProperty -Path $RegPath -Name 'NoRepair' -Value 1 -Type DWord

$res = [System.Windows.Forms.MessageBox]::Show(
    "SoundDeck Studio foi instalado com sucesso!`n`nAtalhos criados na Area de Trabalho e no Menu Iniciar.`nDeseja abrir o SoundDeck Studio agora?",
    'Instalacao Concluida — SoundDeck Studio',
    [System.Windows.Forms.MessageBoxButtons]::YesNo,
    [System.Windows.Forms.MessageBoxIcon]::Information
)

if ($res -eq [System.Windows.Forms.DialogResult]::Yes) {
    Start-Process -FilePath $ExeDest -WorkingDirectory $InstallDir
}
