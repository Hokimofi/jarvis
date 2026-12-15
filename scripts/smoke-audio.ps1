<#
.SYNOPSIS
  Teste de ponta a ponta da Fase 2 (aba Áudio + comandos locais) no Windows real.
  Tudo o que muda (volume, mudo, saída padrão, rota do JARVIS) é desfeito pelo próprio teste;
  audio.json é salvo antes e restaurado no fim. Toca dois toques curtos de teste no fone.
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
$dir = Join-Path $env:APPDATA "JARVIS"; $cfg = Join-Path $dir "audio.json"; $bak = "$cfg.smoke-bak"
if (Test-Path $cfg) { Copy-Item $cfg $bak -Force }
# Sem modelo do Gemini durante o teste: o atalho não pode abrir conversa real (áudio ao Google).
$set = Join-Path $dir "settings.json"; $setBak = "$set.smoke-bak"
if (Test-Path $set) { Copy-Item $set $setBak -Force; $o = Get-Content $set -Raw -Encoding UTF8 | ConvertFrom-Json; $o.geminiModel = $null; [IO.File]::WriteAllText($set, ($o | ConvertTo-Json)) }
$log = Join-Path $env:TEMP "jarvis-debug.log"; Remove-Item $log -ErrorAction SilentlyContinue
$exePath = (Resolve-Path $Exe).Path
$T = [Windows.Automation.TreeScope]::Descendants
$P = [Windows.Automation.AutomationElement]

try {
  $env:JARVIS_DEBUG = "1"
  $j = Start-Process $exePath -ArgumentList "--configuracoes" -PassThru; Start-Sleep -Seconds 3
  for ($i = 0; $i -lt 20 -and [WA]::Find([uint32]$j.Id, "JARVIS — Configurações") -eq [IntPtr]::Zero; $i++) { Start-Sleep -Milliseconds 250 }
  $win = [WA]::Find([uint32]$j.Id, "JARVIS — Configurações")
  Check "Configurações abertas" ($win -ne [IntPtr]::Zero)
  $root = $P::FromHandle($win)
  function ByName($n, $type) {
    $c = New-Object Windows.Automation.AndCondition((New-Object Windows.Automation.PropertyCondition($P::NameProperty, $n)), (New-Object Windows.Automation.PropertyCondition($P::ControlTypeProperty, $type)))
    for ($i = 0; $i -lt 60; $i++) { $e = $root.FindFirst($T, $c); if ($e) { return $e }; Start-Sleep -Milliseconds 250; $script:root = $P::FromHandle($win) }
    return $null
  }
  function TextLike($pattern) {
    $all = $root.FindAll($T, (New-Object Windows.Automation.PropertyCondition($P::ControlTypeProperty, [Windows.Automation.ControlType]::Text)))
    foreach ($e in $all) { if ($e.Current.Name -like $pattern) { return $e.Current.Name } }
    return $null
  }
  function Status {
    $e = $root.FindFirst($T, (New-Object Windows.Automation.PropertyCondition($P::AutomationIdProperty, "audio-status")))
    if (-not $e) { return "" }
    $t = $e.FindFirst($T, (New-Object Windows.Automation.PropertyCondition($P::ControlTypeProperty, [Windows.Automation.ControlType]::Text)))
    if ($t) { $t.Current.Name } else { $e.Current.Name }
  }
  function Cmd([string]$text, [int]$timeoutS = 20) {
    $box = ByName "Comando de áudio" ([Windows.Automation.ControlType]::Edit)
    $box.GetCurrentPattern([Windows.Automation.ValuePattern]::Pattern).SetValue($text)
    Start-Sleep -Milliseconds 150
    (ByName "Executar" ([Windows.Automation.ControlType]::Button)).GetCurrentPattern([Windows.Automation.InvokePattern]::Pattern).Invoke()
    $sw = [Diagnostics.Stopwatch]::StartNew()
    do { Start-Sleep -Milliseconds 200; $s = Status } while (($s -eq "" -or $s -like "*…") -and $sw.Elapsed.TotalSeconds -lt $timeoutS)
    Start-Sleep -Milliseconds 300
    return (Status)
  }

  # O primeiro clique automatizado logo após a janela abrir às vezes se perde: repete até a aba aparecer.
  $abriu = $false
  for ($vez = 0; $vez -lt 4 -and -not $abriu; $vez++) {
    (ByName "Áudio" ([Windows.Automation.ControlType]::Button)).GetCurrentPattern([Windows.Automation.InvokePattern]::Pattern).Invoke()
    for ($k = 0; $k -lt 12 -and -not $abriu; $k++) {
      Start-Sleep -Milliseconds 250; $script:root = $P::FromHandle($win)
      $abriu = $null -ne $root.FindFirst($T, (New-Object Windows.Automation.PropertyCondition($P::NameProperty, "Comando de áudio")))
    }
  }
  Start-Sleep -Seconds 1
  Check "aba Áudio abre com a caixa de comando" $abriu
  $volLabel = TextLike "Volume geral (*%)"
  $micLabel = TextLike "Volume do microfone (*%)"
  Check "aba mostra volume geral e do microfone reais" ($volLabel -and $micLabel) "($volLabel / $micLabel)"

  $s = Cmd "quais saídas estão disponíveis?"
  Check "lista saídas com a que está em uso" ($s -like "Saídas disponíveis:*em uso*") "($s)"
  $s = Cmd "quais microfones tenho?"
  Check "lista entradas" ($s -like "Entradas disponíveis:*") "($s)"

  $s = Cmd "diminui o volume de tudo"
  Check "reduz o volume geral" ($s -like "Volume geral de *% para *%*") "($s)"
  $s = Cmd "restaura o volume"
  Check "restaura exatamente o volume anterior" ($s -like "Restaurei: volume geral em *%*") "($s)"
  $now = TextLike "Volume geral (*%)"
  Check "volume final igual ao inicial" ($now -eq $volLabel) "($volLabel → $now)"

  if ($volLabel -match "\((\d+)%\)" -and [int]$Matches[1] -le 80) {
    $v = [int]$Matches[1]
    $s = Cmd "volume $v%"
    Check "volume por comando confirmado por releitura" ($s -eq "Volume em $v%.") "($s)"
  }
  $wasMuted = $null -ne (ByName "Tirar do mudo" ([Windows.Automation.ControlType]::Button))
  if (-not $wasMuted) {
    $s = Cmd "muta o pc"; Check "mudo do sistema" ($s -eq "Som do PC no mudo.") "($s)"
    $s = Cmd "volta o som"; Check "tira do mudo" ($s -eq "Som do PC de volta.") "($s)"
  }
  if ($micLabel -match "\((\d+)%\)") {
    $m = [int]$Matches[1]
    $s = Cmd "volume do microfone $m%"
    Check "volume do microfone separado da saída" ($s -like "Volume do microfone (*) em $m%.") "($s)"
  }

  $s = Cmd "usa a geladeira"
  Check "dispositivo inexistente: explica e não muda nada" ($s -like "Não encontrei*") "($s)"
  $s = Cmd "silencia o aplicativoquenaoexiste"
  Check "app sem som: não finge sucesso" ($s -like "Não encontrei*") "($s)"

  $s = Cmd "usa a steam streaming speakers"
  Check "troca a saída global com verificação" ($s -like "Saída trocada para *Steam Streaming Speakers*") "($s)"
  $s = Cmd "volta como estava"
  Check "volta para a saída anterior" ($s -like "Voltei:*saída em*") "($s)"
  $s = Cmd "quais saídas estão disponíveis?"
  Check "saída original de novo em uso" ($s -notlike "*Steam Streaming Speakers (Virtual), em uso*") "($s)"

  $s = Cmd "só sua voz no fone"
  Check "voz do JARVIS só no fone (toque de teste)" ($s -like "Combinado: quando eu falar, a voz vai sair em*") "($s)"
  $s = Cmd "sua voz no padrão"
  Check "voz do JARVIS volta ao padrão" ($s -like "Minha voz volta a seguir*") "($s)"

  # Microfone só do JARVIS: a cápsula abre exatamente esse dispositivo.
  $s = Cmd "só você ouvir pelo microfone da webcam"
  Check "microfone só do JARVIS escolhido" ($s -like "Vou ouvir pelo*") "($s)"
  if ($s -like "Vou ouvir pelo*") {
    $hk = { [WA]::keybd_event(0x11,0,0,[UIntPtr]::Zero); [WA]::keybd_event(0x12,0,0,[UIntPtr]::Zero); [WA]::keybd_event(0x4A,0,0,[UIntPtr]::Zero); Start-Sleep -Milliseconds 60; [WA]::keybd_event(0x4A,0,2,[UIntPtr]::Zero); [WA]::keybd_event(0x12,0,2,[UIntPtr]::Zero); [WA]::keybd_event(0x11,0,2,[UIntPtr]::Zero) }
    & $hk; Start-Sleep -Seconds 2
    $webcam = (Get-PnpDevice -Class AudioEndpoint | Where-Object FriendlyName -like "*Webcam*" | Select-Object -First 1).InstanceId
    $guid = if ($webcam -match "\{([0-9A-Fa-f-]{36})\}$") { $Matches[1] } else { "?" }
    $opened = Select-String -Path $log -Pattern "microfone: aberto em (.*)" | Select-Object -Last 1
    Check "cápsula abre o microfone escolhido" ($opened -and $opened.Line -match [regex]::Escape($guid)) "($($opened.Line))"
    & $hk; Start-Sleep -Seconds 1
    $s = Cmd "só você no microfone padrão"
    Check "microfone do JARVIS volta ao padrão" ($s -like "Volto a ouvir pelo microfone padrão*") "($s)"
  }
  Check "app continua respondendo" ((Get-Process -Id $j.Id).Responding)
  [WA]::PostMessage($win, 0x0010, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null; Start-Sleep -Seconds 2
  Check "fechar Configurações não encerra o JARVIS" (-not $j.HasExited)
}
finally {
  Remove-Item Env:JARVIS_DEBUG -ErrorAction SilentlyContinue
  if ($j -and -not $j.HasExited) { Stop-Process -Id $j.Id -Force }
  if (Test-Path $bak) { Move-Item $bak $cfg -Force } else { Remove-Item $cfg -ErrorAction SilentlyContinue }
  if (Test-Path $setBak) { Move-Item $setBak $set -Force }
}
Write-Output "Falhas: $falhas"
exit $falhas
