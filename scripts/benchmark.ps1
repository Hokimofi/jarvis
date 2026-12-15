<#
.SYNOPSIS
  Benchmark da Fase 1 com o executável release: repouso, cápsula ativa, ciclos (vazamento).
  Simula o atalho padrão Ctrl+Alt+J. Resultado em tabela.
#>
param([string]$Exe = "$PSScriptRoot\..\src-tauri\target\release\jarvis.exe", [int]$Repouso = 300)
Add-Type @"
using System; using System.Runtime.InteropServices;
public static class KB { [DllImport("user32.dll")] public static extern void keybd_event(byte vk, byte scan, uint flags, UIntPtr extra); }
"@
function HK { [KB]::keybd_event(0x11,0,0,[UIntPtr]::Zero); [KB]::keybd_event(0x12,0,0,[UIntPtr]::Zero); [KB]::keybd_event(0x4A,0,0,[UIntPtr]::Zero)
  Start-Sleep -Milliseconds 60; [KB]::keybd_event(0x4A,0,2,[UIntPtr]::Zero); [KB]::keybd_event(0x12,0,2,[UIntPtr]::Zero); [KB]::keybd_event(0x11,0,2,[UIntPtr]::Zero) }
$medir = Join-Path $PSScriptRoot "medir.ps1"
Get-Process jarvis -ErrorAction SilentlyContinue | Stop-Process -Force
$sw = [Diagnostics.Stopwatch]::StartNew()
$j = Start-Process (Resolve-Path $Exe).Path -PassThru
$ini = $null
while ($sw.ElapsedMilliseconds -lt 10000) { if ((Get-CimInstance Win32_Process -Filter "Name='jarvis.exe'")) { $ini = $sw.ElapsedMilliseconds; break }; Start-Sleep -Milliseconds 20 }
Start-Sleep -Seconds 10
$r = @()
$r += & $medir -Segundos $Repouso -Cenario "repouso (sem janela)"
$ativa = @()
1..3 | ForEach-Object { HK; Start-Sleep -Milliseconds 500; $ativa += & $medir -Segundos 18 -Cenario "ativa" }
$r += [pscustomobject]@{ Cenario = "cápsula ativa ouvindo"; Segundos = 54; Processos = ($ativa | Measure-Object Processos -Maximum).Maximum
  MB_media = [math]::Round(($ativa | Measure-Object MB_media -Average).Average, 1); MB_pico = ($ativa | Measure-Object MB_pico -Maximum).Maximum
  CPU_media = [math]::Round(($ativa | Measure-Object CPU_media -Average).Average, 2); CPU_pico = ($ativa | Measure-Object CPU_pico -Maximum).Maximum }
Start-Sleep -Seconds 2
1..10 | ForEach-Object { HK; Start-Sleep -Milliseconds 1500; HK; Start-Sleep -Milliseconds 1000 }
Start-Sleep -Seconds 75
$r += & $medir -Segundos 60 -Cenario "repouso após 10 ciclos"
Stop-Process -Id $j.Id -Force
$r | Format-Table -AutoSize | Out-String -Width 200
"Processo iniciado em: $ini ms"
