<#
.SYNOPSIS
  Instala o JARVIS em silêncio numa pasta temporária (por usuário, sem administrador), abre, mede o
  repouso e desinstala. Os dados em %APPDATA%\JARVIS não são tocados.
#>
$ErrorActionPreference = "Stop"
$falhas = 0
function Check([string]$nome, [bool]$ok, [string]$det = "") { if ($ok) { "PASS  $nome $det" } else { "FAIL  $nome $det"; $script:falhas++ } }
$setup = Get-ChildItem "$PSScriptRoot\..\src-tauri\target\release\bundle\nsis\*-setup.exe" | Sort-Object LastWriteTime | Select-Object -Last 1
$dir = Join-Path $env:TEMP "jarvis-instalado"
$jaInstalado = Test-Path "HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\JARVIS"
if ($jaInstalado) { "SKIP  o JARVIS já está instalado neste PC; não mexo nele"; "Falhas: 0"; exit 0 }
Get-Process jarvis -ErrorAction SilentlyContinue | Stop-Process -Force
try {
  Check "instalador existe" ([bool]$setup) "($([math]::Round($setup.Length/1MB,1)) MB)"
  Start-Process $setup.FullName -ArgumentList "/S", "/D=$dir" -Wait
  Check "instalou" (Test-Path "$dir\jarvis.exe")
  $j = Start-Process "$dir\jarvis.exe" -PassThru; Start-Sleep -Seconds 8
  Check "abre e fica na bandeja" (-not $j.HasExited)
  $p = Get-Process -Id $j.Id; $c0 = $p.CPU; Start-Sleep -Seconds 10; $p.Refresh()
  "MEDIDA instalado em repouso: $([math]::Round($p.PrivateMemorySize64/1MB,1)) MB privados, CPU $([math]::Round(($p.CPU-$c0)/10/[Environment]::ProcessorCount*100,2))%"
  Stop-Process -Id $j.Id -Force; Start-Sleep -Seconds 2
  Start-Process "$dir\uninstall.exe" -ArgumentList "/S" -Wait; Start-Sleep -Seconds 5
  Check "desinstalou" (-not (Test-Path "$dir\jarvis.exe"))
  Check "dados do JARVIS preservados" (Test-Path "$env:APPDATA\JARVIS\settings.json")
}
finally { Get-Process jarvis -ErrorAction SilentlyContinue | Stop-Process -Force }
"Falhas: $falhas"
exit $falhas
