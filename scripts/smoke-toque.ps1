<#
.SYNOPSIS
  Toque rápido no atalho com o modo local instalado: a escuta tem de continuar aberta (antes, abrir demorava
  ~450 ms e o toque era lido como "segurar e soltar", fechando tudo). Sem fala, sem rede.
#>
param([string]$Exe = "$PSScriptRoot\..\src-tauri\target\release\jarvis.exe")
$ErrorActionPreference = "Stop"
Add-Type 'using System; using System.Runtime.InteropServices; public class KB2 { [DllImport("user32.dll")] public static extern void keybd_event(byte vk, byte scan, uint flags, UIntPtr extra); }'
$falhas = 0
function Check([string]$n, [bool]$ok, [string]$d = "") { if ($ok) { "PASS  $n $d" } else { "FAIL  $n $d"; $script:falhas++ } }
$dir = Join-Path $env:APPDATA "JARVIS"; $cfg = Join-Path $dir "settings.json"; $bak = "$cfg.smoke-bak"; $log = Join-Path $env:TEMP "jarvis-debug.log"
function Tap([int]$ms = 60) { foreach ($k in 0x11,0x12,0x4A) { [KB2]::keybd_event($k,0,0,[UIntPtr]::Zero) }; Start-Sleep -Milliseconds $ms; foreach ($k in 0x4A,0x12,0x11) { [KB2]::keybd_event($k,0,2,[UIntPtr]::Zero) } }
function Estados { if (Test-Path $log) { @(Select-String -Path $log -Pattern "estado: (\w+)" | ForEach-Object { $_.Matches[0].Groups[1].Value }) } else { @() } }
if (Test-Path $cfg) { Copy-Item $cfg $bak -Force }
Get-Process jarvis -ErrorAction SilentlyContinue | Stop-Process -Force
try {
  [IO.File]::WriteAllText($cfg, '{"aiPreference":"local","continuous":false,"displaySeconds":20}')
  Remove-Item $log -ErrorAction SilentlyContinue; $env:JARVIS_DEBUG = "1"
  $j = Start-Process (Resolve-Path $Exe).Path -PassThru; Start-Sleep -Seconds 7
  Tap; Start-Sleep -Seconds 3
  $e = Estados
  Check "toque rápido abre e continua ouvindo" (($e -contains "Ouvindo") -and ($e[-1] -eq "Ouvindo")) "($($e -join ' > '))"
  Tap; Start-Sleep -Seconds 2
  $e = Estados
  # Com fala no ambiente ele pode estar "Pensando"; o que importa é ter saído de "Ouvindo".
  Check "segundo toque encerra a escuta" ($e[-1] -ne "Ouvindo") "($($e[-1]))"
  Check "app responde" ((Get-Process -Id $j.Id).Responding)
}
finally {
  Remove-Item Env:JARVIS_DEBUG -ErrorAction SilentlyContinue
  Get-Process jarvis -ErrorAction SilentlyContinue | Stop-Process -Force
  if (Test-Path $bak) { Move-Item $bak $cfg -Force } else { Remove-Item $cfg -ErrorAction SilentlyContinue }
}
"Falhas: $falhas"
exit $falhas
