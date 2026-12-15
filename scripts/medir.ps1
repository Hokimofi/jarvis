<#
.SYNOPSIS
  Mede memória privada e CPU de TODOS os processos do JARVIS (jarvis.exe + filhos WebView2).
.EXAMPLE
  ./scripts/medir.ps1 -Segundos 60 -Cenario "repouso"
#>
param([int]$Segundos = 60, [string]$Cenario = "medicao", [int]$Intervalo = 1)

function Get-Arvore([int]$Raiz) {
  $todos = Get-CimInstance Win32_Process | Select-Object ProcessId, ParentProcessId, Name
  $ids = [System.Collections.Generic.List[int]]::new(); $ids.Add($Raiz)
  for ($i = 0; $i -lt $ids.Count; $i++) {
    $todos | Where-Object { $_.ParentProcessId -eq $ids[$i] -and -not $ids.Contains([int]$_.ProcessId) } | ForEach-Object { $ids.Add([int]$_.ProcessId) }
  }
  $ids
}

$raiz = Get-Process jarvis -ErrorAction SilentlyContinue | Sort-Object StartTime | Select-Object -First 1
if (-not $raiz) { Write-Error "jarvis.exe não está rodando"; exit 1 }
$nucleos = [Environment]::ProcessorCount
$amostras = @()
$antes = @{}
foreach ($p in (Get-Arvore $raiz.Id | ForEach-Object { Get-Process -Id $_ -ErrorAction SilentlyContinue })) { $antes[$p.Id] = $p.TotalProcessorTime.TotalSeconds }
for ($t = 0; $t -lt $Segundos; $t += $Intervalo) {
  Start-Sleep -Seconds $Intervalo
  $procs = Get-Arvore $raiz.Id | ForEach-Object { Get-Process -Id $_ -ErrorAction SilentlyContinue }
  $cpu = 0
  foreach ($p in $procs) {
    $agora = $p.TotalProcessorTime.TotalSeconds
    if ($antes.ContainsKey($p.Id)) { $cpu += $agora - $antes[$p.Id] }
    $antes[$p.Id] = $agora
  }
  $amostras += [pscustomobject]@{
    MB       = [math]::Round((($procs | Measure-Object PrivateMemorySize64 -Sum).Sum) / 1MB, 1)
    CPU      = [math]::Round($cpu / ($Intervalo * $nucleos) * 100, 2)
    Processos = @($procs).Count
  }
}
$mb = $amostras | Measure-Object MB -Average -Maximum
$cp = $amostras | Measure-Object CPU -Average -Maximum
[pscustomobject]@{
  Cenario     = $Cenario
  Segundos    = $Segundos
  Processos   = ($amostras | Measure-Object Processos -Maximum).Maximum
  MB_media    = [math]::Round($mb.Average, 1)
  MB_pico     = $mb.Maximum
  CPU_media   = [math]::Round($cp.Average, 2)
  CPU_pico    = $cp.Maximum
}
