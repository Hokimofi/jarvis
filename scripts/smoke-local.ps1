<#
.SYNOPSIS
  Ponta a ponta do modo offline: a cápsula "ouve" um WAV, o whisper local transcreve, o comando ou o Qwen
  respondem e o Piper fala. Precisa dos componentes em %APPDATA%\JARVIS\local e de um build com
  --features teste-wav (scripts/build-rapido.ps1 -Teste). Usa só pedidos que não mudam nada no PC.
#>
param([string]$Exe = "$PSScriptRoot\..\src-tauri\target-rapido\release\jarvis.exe",
      [string]$Wavs = "$PSScriptRoot\..\..\Projetos Aleatórios\jarvis-offline-teste\stt")
$ErrorActionPreference = "Stop"
Add-Type 'using System; using System.Runtime.InteropServices; public class KB { [DllImport("user32.dll")] public static extern void keybd_event(byte vk, byte scan, uint flags, UIntPtr extra); }'
$falhas = 0
function Check([string]$nome, [bool]$ok, [string]$det = "") { if ($ok) { "PASS  $nome $det" } else { "FAIL  $nome $det"; $script:falhas++ } }
$dir = Join-Path $env:APPDATA "JARVIS"; $cfg = Join-Path $dir "settings.json"; $bak = "$cfg.smoke-bak"
$log = Join-Path $env:TEMP "jarvis-debug.log"
function Hk { foreach ($k in 0x11,0x12,0x4A) { [KB]::keybd_event($k,0,0,[UIntPtr]::Zero) }; Start-Sleep -Milliseconds 60; foreach ($k in 0x4A,0x12,0x11) { [KB]::keybd_event($k,0,2,[UIntPtr]::Zero) } }
function WaitLog($pat, [int]$s = 90) { for ($i = 0; $i -lt $s * 4; $i++) { if ((Test-Path $log) -and (Select-String -Path $log -SimpleMatch $pat -Quiet)) { return $true }; Start-Sleep -Milliseconds 250 }; return $false }
if (Test-Path $cfg) { Copy-Item $cfg $bak -Force }
Get-Process jarvis, whisper-server, llama-server -ErrorAction SilentlyContinue | Stop-Process -Force
try {
  [IO.File]::WriteAllText($cfg, '{"aiPreference":"local","transcription":true}')
  $env:JARVIS_DEBUG = "1"
  foreach ($caso in @(@{ n = "comando direto"; wav = "03.wav" }, @{ n = "pergunta ao modelo"; wav = "09.wav" })) {
    Remove-Item $log -ErrorAction SilentlyContinue
    $env:JARVIS_FEED_WAV = (Resolve-Path (Join-Path $Wavs $caso.wav)).Path
    $j = Start-Process (Resolve-Path $Exe).Path -PassThru; Start-Sleep -Seconds 3
    $sw = [Diagnostics.Stopwatch]::StartNew(); Hk
    Check "$($caso.n): conversa local abre" (WaitLog "local: conversa aberta" 10)
    Check "$($caso.n): whisper transcreve" (WaitLog "local: entendi" 90)
    $ok = WaitLog "local: resposta falada" 120
    Check "$($caso.n): responde falando" $ok "($([int]$sw.Elapsed.TotalSeconds) s do atalho à fala)"
    if ($caso.wav -eq "09.wav") { Check "$($caso.n): usou o Qwen" ((Get-Process llama-server -ErrorAction SilentlyContinue) -ne $null) }
    Stop-Process -Id $j.Id -Force; Start-Sleep -Seconds 2
    Check "$($caso.n): nenhum programa local sobra após fechar o JARVIS" ($null -eq (Get-Process whisper-server, llama-server -ErrorAction SilentlyContinue))
  }
}
finally {
  Remove-Item Env:JARVIS_DEBUG, Env:JARVIS_FEED_WAV -ErrorAction SilentlyContinue
  Get-Process jarvis, whisper-server, llama-server -ErrorAction SilentlyContinue | Stop-Process -Force
  if (Test-Path $bak) { Move-Item $bak $cfg -Force } else { Remove-Item $cfg -ErrorAction SilentlyContinue }
}
"Falhas: $falhas"
exit $falhas
