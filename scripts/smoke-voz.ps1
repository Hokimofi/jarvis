<#
.SYNOPSIS
  Teste de ponta a ponta da Fase 3 (aba Voz e IA, chave, modelo de ativação, detector) no Windows real.
  Usa uma chave falsa (o Google recusa) e a apaga; baixa os modelos oficiais e os remove no fim se não
  existiam; settings.json é salvo antes e restaurado. Não envia áudio para a internet.
#>
param([string]$Exe = "$PSScriptRoot\..\src-tauri\target\release\jarvis.exe")
$ErrorActionPreference = "Stop"
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes
Add-Type @"
using System; using System.Runtime.InteropServices; using System.Text;
public class WA {
  [DllImport("user32.dll")] public static extern void keybd_event(byte vk, byte scan, uint flags, UIntPtr extra);
  [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
  public delegate bool EP(IntPtr h, IntPtr l);
  [DllImport("user32.dll")] static extern bool EnumWindows(EP cb, IntPtr l);
  [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, out uint p);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetWindowText(IntPtr h, StringBuilder s, int n);
  public static IntPtr Find(uint pid, string title) {
    IntPtr found = IntPtr.Zero;
    EnumWindows((h, l) => { uint p; GetWindowThreadProcessId(h, out p); var sb = new StringBuilder(256); GetWindowText(h, sb, 256);
      if (p == pid && sb.ToString() == title) { found = h; return false; } return true; }, IntPtr.Zero);
    return found;
  }
}
"@

$falhas = 0
function Check([string]$nome, [bool]$ok, [string]$det = "") {
  if ($ok) { Write-Output "PASS  $nome $det" } else { Write-Output "FAIL  $nome $det"; $script:falhas++ }
}
$dir = Join-Path $env:APPDATA "JARVIS"; $cfg = Join-Path $dir "settings.json"; $bak = "$cfg.smoke-bak"
if (Test-Path $cfg) { Copy-Item $cfg $bak -Force }
# Sem modelo do Gemini durante o teste: o atalho não pode abrir conversa real (áudio ao Google).
if (Test-Path $cfg) { $o = Get-Content $cfg -Raw -Encoding UTF8 | ConvertFrom-Json; $o.geminiModel = $null; $o.wakeEnabled = $false; $o.continuous = $false; $o | Add-Member -Force aiPreference "local"; [IO.File]::WriteAllText($cfg, ($o | ConvertTo-Json)) }
$models = Join-Path $dir "modelos\openwakeword"; $hadModels = Test-Path $models
function HasKey { [bool](cmdkey /list:JARVIS/gemini | Select-String -SimpleMatch "Destino:", "Target:") }
$hadKey = HasKey
$log = Join-Path $env:TEMP "jarvis-debug.log"; Remove-Item $log -ErrorAction SilentlyContinue
$exePath = (Resolve-Path $Exe).Path
$T = [Windows.Automation.TreeScope]::Descendants
$P = [Windows.Automation.AutomationElement]
$CT = [Windows.Automation.ControlType]
function LogCount($pat) { if (Test-Path $log) { @(Select-String -Path $log -Pattern $pat -SimpleMatch).Count } else { 0 } }
function WaitLog($pat, [int]$n, [int]$s = 10) {
  for ($i = 0; $i -lt $s * 4; $i++) { if ((LogCount $pat) -ge $n) { return $true }; Start-Sleep -Milliseconds 250 }
  return $false
}
$hk = { [WA]::keybd_event(0x11,0,0,[UIntPtr]::Zero); [WA]::keybd_event(0x12,0,0,[UIntPtr]::Zero); [WA]::keybd_event(0x4A,0,0,[UIntPtr]::Zero); Start-Sleep -Milliseconds 60; [WA]::keybd_event(0x4A,0,2,[UIntPtr]::Zero); [WA]::keybd_event(0x12,0,2,[UIntPtr]::Zero); [WA]::keybd_event(0x11,0,2,[UIntPtr]::Zero) }

try {
  $env:JARVIS_DEBUG = "1"
  $j = Start-Process $exePath -ArgumentList "--configuracoes" -PassThru; Start-Sleep -Seconds 3
  for ($i = 0; $i -lt 20 -and [WA]::Find([uint32]$j.Id, "JARVIS — Configurações") -eq [IntPtr]::Zero; $i++) { Start-Sleep -Milliseconds 250 }
  $win = [WA]::Find([uint32]$j.Id, "JARVIS — Configurações")
  Check "Configurações abertas" ($win -ne [IntPtr]::Zero)
  $root = $P::FromHandle($win)
  function Like($pattern, $type) {
    $c = New-Object Windows.Automation.PropertyCondition($P::ControlTypeProperty, $type)
    for ($i = 0; $i -lt 40; $i++) {
      foreach ($e in $root.FindAll($T, $c)) { if ($e.Current.Name -like $pattern) { return $e } }
      Start-Sleep -Milliseconds 250; $script:root = $P::FromHandle($win)
    }
    return $null
  }
  function Click($pattern) { $b = Like $pattern $CT::Button; if ($b) { $b.GetCurrentPattern([Windows.Automation.InvokePattern]::Pattern).Invoke() }; return [bool]$b }
  function Toggle($pattern) { $b = Like $pattern $CT::CheckBox; if ($b) { $b.GetCurrentPattern([Windows.Automation.TogglePattern]::Pattern).Toggle() }; return [bool]$b }
  function Status {
    $e = $root.FindFirst($T, (New-Object Windows.Automation.PropertyCondition($P::AutomationIdProperty, "voice-status")))
    if (-not $e) { return "" }
    $t = $e.FindFirst($T, (New-Object Windows.Automation.PropertyCondition($P::ControlTypeProperty, $CT::Text)))
    if ($t) { $t.Current.Name } else { $e.Current.Name }
  }
  function WaitStatus($pattern, [int]$s = 20) {
    for ($i = 0; $i -lt $s * 4; $i++) { $x = Status; if ($x -like $pattern) { return $x }; Start-Sleep -Milliseconds 250 }
    return (Status)
  }

  Check "aba Voz e IA" (Click "Voz e IA")
  Start-Sleep -Seconds 2
  if (-not $hadKey) {
    Check "sem chave: tela diz (nenhuma)" ($null -ne (Like "Chave da API (nenhuma)*" $CT::Text))
    $fake = "AIzaTESTEJARVIS" + ("x" * 24)
    $box = Like "Chave da API*" $CT::Edit
    $box.GetCurrentPattern([Windows.Automation.ValuePattern]::Pattern).SetValue($fake); Start-Sleep -Milliseconds 300
    Check "botão Salvar" (Click "Salvar")
    $s = WaitStatus "*recusada*" 25
    Check "chave falsa: Google recusa e o JARVIS diz isso" ($s -like "*recusada*") "($s)"
    Check "chave guardada no Gerenciador de Credenciais" ((HasKey))
    Check "tela mostra só o fim da chave" ($null -ne (Like "Chave da API (salva: ••••xxxx)*" $CT::Text))
    Check "chave não aparece no log" (-not ((Test-Path $log) -and (Select-String -Path $log -Pattern $fake -SimpleMatch -Quiet)))
    Check "botão Remover" (Click "Remover")
    $s = WaitStatus "Chave removida.*" 10
    Check "chave removida do Windows" (($s -like "Chave removida.*") -and -not (HasKey)) "($s)"
  } else { Write-Output "SKIP  teste de chave (já existe uma chave salva)" }

  if (-not $hadModels) {
    Check "licença mostrada antes do download" ($null -ne (Like "*CC BY-NC-SA 4.0*" $CT::Text))
    Check "botão Baixar modelo" (Click "Baixar modelo de ativação")
    $s = WaitStatus "Modelo de ativação instalado*" 120
    Check "modelo baixado e conferido (SHA-256)" ($s -like "Modelo de ativação instalado*") "($s)"
  }
  Check "opção Ativar por voz" (Toggle "Ativar por voz*")
  Check "detector liga" (WaitLog "ativação: detector ligado" 1)

  Check "aba Privacidade" (Click "Privacidade"); Start-Sleep -Seconds 1
  Check "liga modo privado" (Toggle "Modo privado*")
  Check "modo privado desliga o detector" (WaitLog "ativação: detector parado" 1)
  Check "desliga modo privado" (Toggle "Modo privado*")
  Check "detector volta" (WaitLog "ativação: detector ligado" 2)

  [WA]::PostMessage($win, 0x0010, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null; Start-Sleep -Seconds 8
  $p = Get-Process -Id $j.Id; $c0 = $p.CPU; Start-Sleep -Seconds 10; $p.Refresh()
  $cpu = [math]::Round(($p.CPU - $c0) / 10 / [Environment]::ProcessorCount * 100, 2)
  $mb = [math]::Round($p.PrivateMemorySize64 / 1MB, 1)
  $wv = @(Get-CimInstance Win32_Process -Filter "Name='msedgewebview2.exe'" | Where-Object { $_.ParentProcessId -eq $j.Id }).Count
  Write-Output "MEDIDA repouso com detector: $mb MB privados, CPU $cpu%, webviews filhas: $wv"
  Check "repouso com detector: sem janela web" ($wv -eq 0)
  Check "repouso com detector: CPU < 2%" ($cpu -lt 2) "($cpu%)"

  & $hk
  Check "atalho: detector para enquanto a esfera ouve" (WaitLog "ativação: detector parado" 2)
  Start-Sleep -Seconds 2; & $hk
  Check "fim da escuta: detector volta" (WaitLog "ativação: detector ligado" 3)
  Check "app continua respondendo" ((Get-Process -Id $j.Id).Responding)
}
finally {
  Remove-Item Env:JARVIS_DEBUG -ErrorAction SilentlyContinue
  if ($j -and -not $j.HasExited) { Stop-Process -Id $j.Id -Force }
  if (Test-Path $bak) { Move-Item $bak $cfg -Force } else { Remove-Item $cfg -ErrorAction SilentlyContinue }
  if (-not $hadModels) { Remove-Item (Join-Path $dir "modelos") -Recurse -Force -ErrorAction SilentlyContinue }
  if (-not $hadKey) { cmdkey /delete:JARVIS/gemini 2>$null | Out-Null }
}
Write-Output "Falhas: $falhas"
exit $falhas
