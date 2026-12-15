<#
.SYNOPSIS
  Ponta a ponta da aba Modo Prompt numa pasta temporária: anota, finaliza, salva e confere os arquivos.
  Não usa microfone nem rede; settings.json é salvo antes e restaurado.
#>
param([string]$Exe = "$PSScriptRoot\..\src-tauri\target\release\jarvis.exe")
$ErrorActionPreference = "Stop"
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes
$falhas = 0
function Check([string]$nome, [bool]$ok, [string]$det = "") { if ($ok) { "PASS  $nome $det" } else { "FAIL  $nome $det"; $script:falhas++ } }
$dir = Join-Path $env:APPDATA "JARVIS"; $cfg = Join-Path $dir "settings.json"; $bak = "$cfg.smoke-bak"
if (Test-Path $cfg) { Copy-Item $cfg $bak -Force }
$data = Join-Path $env:TEMP "jarvis-smoke-pasta"; Remove-Item $data -Recurse -Force -ErrorAction SilentlyContinue
$T = [Windows.Automation.TreeScope]::Descendants; $P = [Windows.Automation.AutomationElement]; $CT = [Windows.Automation.ControlType]
Get-Process jarvis -ErrorAction SilentlyContinue | Stop-Process -Force
try {
  [IO.File]::WriteAllText($cfg, (@{ dataDir = $data } | ConvertTo-Json))
  $j = Start-Process (Resolve-Path $Exe).Path -ArgumentList "--configuracoes" -PassThru; Start-Sleep -Seconds 4
  $cond = New-Object Windows.Automation.PropertyCondition($P::ProcessIdProperty, $j.Id)
  function Find($name, $type) {
    $c = New-Object Windows.Automation.AndCondition((New-Object Windows.Automation.PropertyCondition($P::NameProperty, $name)), (New-Object Windows.Automation.PropertyCondition($P::ControlTypeProperty, $type)))
    for ($i = 0; $i -lt 40; $i++) {
      $w = $P::RootElement.FindFirst([Windows.Automation.TreeScope]::Children, $cond)
      if ($w) { $e = $w.FindFirst($T, $c); if ($e) { return $e } }
      Start-Sleep -Milliseconds 250
    }
    return $null
  }
  function Click($name) { $b = Find $name $CT::Button; if ($b) { $b.GetCurrentPattern([Windows.Automation.InvokePattern]::Pattern).Invoke(); Start-Sleep -Milliseconds 700 }; return [bool]$b }
  # O primeiro clique automatizado logo após a janela abrir às vezes se perde: repete até a aba aparecer.
  $box = $null
  for ($vez = 0; $vez -lt 3 -and -not $box; $vez++) { Start-Sleep -Seconds 1; $null = Click "Modo Prompt"; $box = Find "Novo pedido" $CT::Edit }
  Check "aba Modo Prompt" ([bool]$box)
  Check "caixa de pedido" ([bool]$box)
  if ($box) { $box.GetCurrentPattern([Windows.Automation.ValuePattern]::Pattern).SetValue("quero criar um site de padaria com mapa"); Start-Sleep -Milliseconds 300 }
  Check "acrescentar" (Click "Acrescentar")
  Check "rascunho salvo no disco" ((Test-Path "$data\Prompts\rascunho.json") -and (Select-String -Path "$data\Prompts\rascunho.json" -SimpleMatch "padaria" -Quiet))
  Check "preferências semeadas" (Test-Path "$data\Preferencias.txt")
  Check "finalizar" (Click "Finalizar")
  Check "salvar versão" (Click "Salvar versão")
  $md = Get-ChildItem "$data\Prompts\*.md" -ErrorAction SilentlyContinue | Select-Object -First 1
  $txt = if ($md) { Get-Content $md.FullName -Raw -Encoding UTF8 } else { "" }
  Check "prompt salvo com o pedido literal e as pastas" ($txt.Contains("quero criar um site de padaria com mapa") -and $txt.Contains("$data\Referencias")) "($($md.Name))"
  Check "aba Projetos" (Click "Projetos")
  Check "projeto real listado" (Click "Onde parei em Jarvis")
  $branch = $null
  for ($i = 0; $i -lt 40 -and -not $branch; $i++) {
    $w = $P::RootElement.FindFirst([Windows.Automation.TreeScope]::Children, $cond)
    $branch = $w.FindAll($T, (New-Object Windows.Automation.PropertyCondition($P::ControlTypeProperty, $CT::Text))) | Where-Object { $_.Current.Name -like "*arquivo(s) sem commit*" -or $_.Current.Name -like "Branch*" } | Select-Object -First 1
    Start-Sleep -Milliseconds 250
  }
  Check "situação do projeto vem do git" ([bool]$branch)
  Check "app continua respondendo" ((Get-Process -Id $j.Id).Responding)
}
finally {
  Get-Process jarvis -ErrorAction SilentlyContinue | Stop-Process -Force
  if (Test-Path $bak) { Move-Item $bak $cfg -Force } else { Remove-Item $cfg -ErrorAction SilentlyContinue }
  Remove-Item $data -Recurse -Force -ErrorAction SilentlyContinue
}
"Falhas: $falhas"
exit $falhas
