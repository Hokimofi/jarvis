<#
.SYNOPSIS
  Teste automatizado de ponta a ponta da Fase 1 com o executável real.
  Verifica: nenhuma janela em repouso, atalho abre a cápsula sem roubar foco, tempo até aparecer,
  microfone só enquanto ouve, push-to-talk, ocultar e liberar o WebView2, modo privado.
.NOTES
  Usa o Bloco de Notas como janela em foco e simula o atalho padrão Ctrl+Alt+J.
  Altera temporariamente %APPDATA%\JARVIS\settings.json (backup e restauração automáticos).
#>
param(
  [string]$Exe = "$PSScriptRoot\..\src-tauri\target\release\jarvis.exe",
  [int]$DestroyAfter = 5,
  [int]$DisplaySeconds = 3
)
$ErrorActionPreference = "Stop"
Add-Type @"
using System; using System.Text; using System.Runtime.InteropServices;
public static class W {
  [DllImport("user32.dll")] public static extern void keybd_event(byte vk, byte scan, uint flags, UIntPtr extra);
  [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h, uint msg, IntPtr w, IntPtr l);
  [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetWindowText(IntPtr h, StringBuilder s, int n);
  public delegate bool EnumProc(IntPtr h, IntPtr l);
  [DllImport("user32.dll")] public static extern bool EnumWindows(EnumProc f, IntPtr l);
  public static IntPtr Find(uint pid, string title) {
    IntPtr found = IntPtr.Zero;
    EnumWindows((h, l) => { uint p; GetWindowThreadProcessId(h, out p);
      if (p == pid) { var sb = new StringBuilder(256); GetWindowText(h, sb, 256); if (sb.ToString() == title) { found = h; return false; } }
      return true; }, IntPtr.Zero);
    return found;
  }
  public static int CountVisible(uint pid) {
    int n = 0;
    EnumWindows((h, l) => { uint p; GetWindowThreadProcessId(h, out p); if (p == pid && IsWindowVisible(h)) n++; return true; }, IntPtr.Zero);
    return n;
  }
}
"@

$falhas = 0
function Check([string]$nome, [bool]$ok, [string]$det = "") {
  if ($ok) { Write-Output "PASS  $nome $det" } else { Write-Output "FAIL  $nome $det"; $script:falhas++ }
}
function Hotkey([int]$segurarMs = 60) {
  [W]::keybd_event(0x11, 0, 0, [UIntPtr]::Zero); [W]::keybd_event(0x12, 0, 0, [UIntPtr]::Zero)
  [W]::keybd_event(0x4A, 0, 0, [UIntPtr]::Zero); Start-Sleep -Milliseconds $segurarMs
  [W]::keybd_event(0x4A, 0, 2, [UIntPtr]::Zero); [W]::keybd_event(0x12, 0, 2, [UIntPtr]::Zero); [W]::keybd_event(0x11, 0, 2, [UIntPtr]::Zero)
}
function WebViews([int]$procId) {
  @(Get-CimInstance Win32_Process -Filter "ParentProcessId=$procId" | Where-Object Name -eq "msedgewebview2.exe").Count
}
$exePath = (Resolve-Path $Exe).Path
$micKey = "HKCU:\Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\microphone\NonPackaged\" + ($exePath -replace '\\', '#')
function MicInUse { try { (Get-ItemProperty $micKey -ErrorAction Stop).LastUsedTimeStop -eq 0 } catch { $false } }

$dir = Join-Path $env:APPDATA "JARVIS"; $cfg = Join-Path $dir "settings.json"; $bak = "$cfg.smoke-backup"
New-Item -ItemType Directory -Force $dir | Out-Null
if (Test-Path $cfg) { Copy-Item $cfg $bak -Force }
function SetCfg([bool]$privado) {
  # continuous desligado: o teste mede abrir/fechar, não uma conversa que segue ouvindo.
  @{ displaySeconds = $DisplaySeconds; destroyAfterSeconds = $DestroyAfter; privateMode = $privado; continuous = $false } | ConvertTo-Json | Set-Content -Encoding utf8 $cfg
}

Get-Process jarvis -ErrorAction SilentlyContinue | Stop-Process -Force
# Este teste mede abrir/fechar e o microfone da cápsula; sem conversa por voz (que ouviria o ambiente).
$env:JARVIS_SEM_VOZ = "1"
$note = Start-Process notepad -PassThru
try {
  # ---------- Execução normal ----------
  SetCfg $false
  $j = Start-Process $exePath -PassThru
  Start-Sleep -Seconds 4
  $ui = [W]::Find([uint32]$j.Id, "JARVIS"); Check "repouso sem janela do JARVIS" ($ui -eq [IntPtr]::Zero -or -not [W]::IsWindowVisible($ui))
  Check "repouso sem WebView2" ((WebViews $j.Id) -eq 0)

  $null = $note.WaitForInputIdle(3000); [W]::SetForegroundWindow($note.MainWindowHandle) | Out-Null; Start-Sleep -Milliseconds 400
  $fg = [W]::GetForegroundWindow()
  $sw = [Diagnostics.Stopwatch]::StartNew(); Hotkey
  $cap = [IntPtr]::Zero
  while ($sw.ElapsedMilliseconds -lt 5000) {
    $cap = [W]::Find([uint32]$j.Id, "JARVIS")
    if ($cap -ne [IntPtr]::Zero -and [W]::IsWindowVisible($cap)) { break }
    Start-Sleep -Milliseconds 10
  }
  $ms = $sw.ElapsedMilliseconds
  Check "atalho mostra a cápsula" ($cap -ne [IntPtr]::Zero -and [W]::IsWindowVisible($cap)) "(${ms} ms, primeira abertura)"
  Start-Sleep -Milliseconds 800
  Add-Type -AssemblyName System.Windows.Forms
  if (-not ("WR" -as [type])) { Add-Type 'using System; using System.Runtime.InteropServices; public class WR { public struct R { public int L, T, Rt, B; } [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out R r); }' }
  $r = New-Object WR+R; [WR]::GetWindowRect($cap, [ref]$r) | Out-Null; $wa = [Windows.Forms.Screen]::PrimaryScreen.WorkingArea
  $meio = [Math]::Abs((($r.L + $r.Rt) / 2) - ($wa.Left + $wa.Width / 2)); $topo = $r.T - $wa.Top
  Check "cápsula no centro superior e pequena" ($meio -le 3 -and $topo -ge 0 -and $topo -le 40 -and ($r.B - $r.T) -le 100) "(desvio $meio px, topo $topo px, $($r.Rt - $r.L)x$($r.B - $r.T))"
  Check "foco continua no Bloco de Notas" ([W]::GetForegroundWindow() -eq $fg)
  Check "microfone aberto ao ouvir" (MicInUse)

  Hotkey; Start-Sleep -Milliseconds 800
  Check "segundo toque encerra e fecha o microfone" (-not (MicInUse))
  Check "cápsula ainda visível no mascote" ([W]::IsWindowVisible($cap))

  # Push-to-talk: segurar e soltar.
  Hotkey 900; Start-Sleep -Milliseconds 800
  Check "push-to-talk encerra ao soltar" (-not (MicInUse))

  Start-Sleep -Seconds ($DisplaySeconds + 1)
  Check "cápsula some após o tempo de exibição" (-not [W]::IsWindowVisible($cap))
  Start-Sleep -Seconds ($DestroyAfter + 3)
  Check "WebView2 liberado após ocultar" ((WebViews $j.Id) -eq 0)

  # Reabertura com janela destruída (latência a frio de novo) e reaberturas seguidas.
  $sw.Restart(); Hotkey
  while ($sw.ElapsedMilliseconds -lt 5000) { $cap = [W]::Find([uint32]$j.Id, "JARVIS"); if ($cap -ne [IntPtr]::Zero -and [W]::IsWindowVisible($cap)) { break }; Start-Sleep -Milliseconds 10 }
  Check "reabre após destruição" ([W]::IsWindowVisible($cap)) "($($sw.ElapsedMilliseconds) ms)"
  Hotkey; Start-Sleep -Milliseconds 300

  $j2 = Start-Process $exePath -PassThru; Start-Sleep -Seconds 3
  Check "segunda instância não fica rodando" ($j2.HasExited)
  # A segunda instância ativa a cápsula; encerra e espera sumir antes do próximo bloco.
  Hotkey; Start-Sleep -Seconds ($DisplaySeconds + 1)

  # ---------- Configurações: abrir, trocar atalho pela interface, fechar e liberar WebView2 ----------
  $null = Start-Process $exePath -ArgumentList "--configuracoes" -PassThru; Start-Sleep -Seconds 3
  $cfgWin = [W]::Find([uint32]$j.Id, "JARVIS — Configurações")
  Check "--configuracoes abre a janela" ($cfgWin -ne [IntPtr]::Zero -and [W]::IsWindowVisible($cfgWin))
  Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes
  $root = [Windows.Automation.AutomationElement]::FromHandle($cfgWin)
  $cond = New-Object Windows.Automation.AndCondition((New-Object Windows.Automation.PropertyCondition([Windows.Automation.AutomationElement]::NameProperty, "Atalho para chamar o JARVIS")), (New-Object Windows.Automation.PropertyCondition([Windows.Automation.AutomationElement]::ControlTypeProperty, [Windows.Automation.ControlType]::Button)))
  $btn = $null
  for ($i = 0; $i -lt 20 -and -not $btn; $i++) { $btn = $root.FindFirst([Windows.Automation.TreeScope]::Descendants, $cond); if (-not $btn) { Start-Sleep -Milliseconds 250 } }
  Check "botão do atalho acessível (UIA)" ($null -ne $btn)
  if ($btn) {
    [W]::keybd_event(0x12,0,0,[UIntPtr]::Zero); [W]::keybd_event(0x12,0,2,[UIntPtr]::Zero); [W]::SetForegroundWindow($cfgWin) | Out-Null; Start-Sleep -Milliseconds 300; Check "Configurações em primeiro plano (pré-condição do teste)" ([W]::GetForegroundWindow() -eq $cfgWin); $btn.SetFocus(); Start-Sleep -Milliseconds 150; [W]::keybd_event(0x0D,0,0,[UIntPtr]::Zero); [W]::keybd_event(0x0D,0,2,[UIntPtr]::Zero); Start-Sleep -Milliseconds 400; Check "Enter ativa a captura do atalho (teclado)" ($btn.GetCurrentPattern([Windows.Automation.TogglePattern]::Pattern).Current.ToggleState -eq "On")
    [W]::keybd_event(0x11,0,0,[UIntPtr]::Zero); [W]::keybd_event(0x12,0,0,[UIntPtr]::Zero); [W]::keybd_event(0x4B,0,0,[UIntPtr]::Zero); Start-Sleep -Milliseconds 60
    [W]::keybd_event(0x4B,0,2,[UIntPtr]::Zero); [W]::keybd_event(0x12,0,2,[UIntPtr]::Zero); [W]::keybd_event(0x11,0,2,[UIntPtr]::Zero); Start-Sleep -Milliseconds 800
    $saved = (Get-Content $cfg -Raw | ConvertFrom-Json).hotkey
    Check "novo atalho salvo" ($saved -eq "Ctrl+Alt+K") "($saved)"
    [W]::SetForegroundWindow($note.MainWindowHandle) | Out-Null; Start-Sleep -Milliseconds 300
    Hotkey; Start-Sleep -Milliseconds 800
    $cap = [W]::Find([uint32]$j.Id, "JARVIS")
    Check "atalho antigo deixou de funcionar" ($cap -eq [IntPtr]::Zero -or -not [W]::IsWindowVisible($cap))
    [W]::keybd_event(0x11,0,0,[UIntPtr]::Zero); [W]::keybd_event(0x12,0,0,[UIntPtr]::Zero); [W]::keybd_event(0x4B,0,0,[UIntPtr]::Zero); Start-Sleep -Milliseconds 60
    [W]::keybd_event(0x4B,0,2,[UIntPtr]::Zero); [W]::keybd_event(0x12,0,2,[UIntPtr]::Zero); [W]::keybd_event(0x11,0,2,[UIntPtr]::Zero); Start-Sleep -Milliseconds 1000
    $cap = [W]::Find([uint32]$j.Id, "JARVIS")
    Check "novo atalho abre a cápsula" ($cap -ne [IntPtr]::Zero -and [W]::IsWindowVisible($cap))
    # Encerra a escuta e espera a janela ser destruída para testar "Testar cápsula" a frio.
    [W]::keybd_event(0x11,0,0,[UIntPtr]::Zero); [W]::keybd_event(0x12,0,0,[UIntPtr]::Zero); [W]::keybd_event(0x4B,0,0,[UIntPtr]::Zero); Start-Sleep -Milliseconds 60
    [W]::keybd_event(0x4B,0,2,[UIntPtr]::Zero); [W]::keybd_event(0x12,0,2,[UIntPtr]::Zero); [W]::keybd_event(0x11,0,2,[UIntPtr]::Zero)
    Start-Sleep -Seconds ($DisplaySeconds + $DestroyAfter + 3)
    Check "cápsula destruída antes do teste a frio" ([W]::Find([uint32]$j.Id, "JARVIS") -eq [IntPtr]::Zero)
    $byName = { param($n) $root.FindFirst([Windows.Automation.TreeScope]::Descendants, (New-Object Windows.Automation.AndCondition((New-Object Windows.Automation.PropertyCondition([Windows.Automation.AutomationElement]::NameProperty, $n)), (New-Object Windows.Automation.PropertyCondition([Windows.Automation.AutomationElement]::ControlTypeProperty, [Windows.Automation.ControlType]::Button))))) }
    (& $byName "Aparência").GetCurrentPattern([Windows.Automation.InvokePattern]::Pattern).Invoke(); Start-Sleep -Milliseconds 800
    $tb = & $byName "Testar cápsula"
    if ($tb) { $tb.GetCurrentPattern([Windows.Automation.InvokePattern]::Pattern).Invoke() }
    Start-Sleep -Milliseconds 1500
    $cap = [W]::Find([uint32]$j.Id, "JARVIS")
    Check "Testar cápsula cria a janela sem travar o app" ($cap -ne [IntPtr]::Zero -and [W]::IsWindowVisible($cap) -and (Get-Process -Id $j.Id).Responding)
  }
  $before = WebViews $j.Id
  [W]::PostMessage($cfgWin, 0x0010, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null; Start-Sleep -Seconds 3
  Check "fechar Configurações não encerra o JARVIS" (-not $j.HasExited)
  Check "janela de Configurações destruída" ([W]::Find([uint32]$j.Id, "JARVIS — Configurações") -eq [IntPtr]::Zero) "(WebView2 antes: $before, depois: $(WebViews $j.Id))"

  Stop-Process -Id $j.Id -Force; Start-Sleep -Seconds 1

  # ---------- Modo privado (arquivo em UTF-16, como o ">" do PowerShell 5 grava) ----------
  @{ displaySeconds = $DisplaySeconds; destroyAfterSeconds = $DestroyAfter; privateMode = $true } | ConvertTo-Json | Out-File -Encoding unicode $cfg
  $j = Start-Process $exePath -PassThru; Start-Sleep -Seconds 4
  [W]::SetForegroundWindow($note.MainWindowHandle) | Out-Null; Start-Sleep -Milliseconds 300
  Hotkey; Start-Sleep -Milliseconds 1500
  $cap = [W]::Find([uint32]$j.Id, "JARVIS")
  Check "modo privado: cápsula aparece" ($cap -ne [IntPtr]::Zero -and [W]::IsWindowVisible($cap))
  Check "modo privado: microfone nunca abre" (-not (MicInUse))
  Hotkey; Start-Sleep -Milliseconds 1200
  Check "segundo toque sai do modo privado" (-not (Get-Content $cfg -Raw | ConvertFrom-Json).privateMode)
  Check "sair do modo privado não abre o microfone sozinho" (-not (MicInUse))
  Stop-Process -Id $j.Id -Force
}
finally {
  Get-Process jarvis -ErrorAction SilentlyContinue | Stop-Process -Force
  if (-not $note.HasExited) { Stop-Process -Id $note.Id -Force }
  if (Test-Path $bak) { Move-Item $bak $cfg -Force } else { Remove-Item $cfg -ErrorAction SilentlyContinue }
}
Write-Output "Falhas: $falhas"
exit $falhas
