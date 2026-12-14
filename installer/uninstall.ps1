Add-Type -AssemblyName System.Windows.Forms

$AppName = 'SoundDeck Studio'
$InstallDir = Join-Path $env:LOCALAPPDATA 'Programs\SoundDeck Studio'

Get-Process -Name 'sounddeck-studio' -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
Start-Sleep -Milliseconds 400

Remove-Item (Join-Path ([Environment]::GetFolderPath('Desktop')) "$AppName.lnk") -Force -ErrorAction SilentlyContinue
Remove-Item (Join-Path ([Environment]::GetFolderPath('Programs')) $AppName) -Recurse -Force -ErrorAction SilentlyContinue
Remove-Item 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\SoundDeckStudio' -Recurse -Force -ErrorAction SilentlyContinue

$RunKey = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
Remove-ItemProperty -Path $RunKey -Name 'SoundDeckStudio' -ErrorAction SilentlyContinue

# Agenda remocao da propria pasta apos encerrar o script
Start-Process cmd.exe -ArgumentList "/c ping 127.0.0.1 -n 2 > nul & rmdir /s /q `"$InstallDir`"" -WindowStyle Hidden

[System.Windows.Forms.MessageBox]::Show(
    'SoundDeck Studio foi desinstalado do seu computador.',
    'Desinstalacao Concluida',
    [System.Windows.Forms.MessageBoxButtons]::OK,
    [System.Windows.Forms.MessageBoxIcon]::Information
) | Out-Null
