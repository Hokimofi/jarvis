<#
.SYNOPSIS
  Build release sem LTO, em pasta separada (src-tauri\target-rapido), para iterar e rodar o smoke test.
  Medições oficiais de RAM/CPU usam sempre o build release normal (npx tauri build --no-bundle).
#>
param([switch]$Teste)
$feat = if ($Teste) { @("--features", "teste-wav") } else { @() }
$env:Path = "$env:USERPROFILE\.cargo\bin;$env:Path"
$env:CARGO_TARGET_DIR = Join-Path $PSScriptRoot "..\src-tauri\target-rapido"
$env:CARGO_PROFILE_RELEASE_LTO = "false"
$env:CARGO_PROFILE_RELEASE_CODEGEN_UNITS = "16"
Push-Location (Join-Path $PSScriptRoot "..")
try { npx tauri build --no-bundle @feat 2>&1 | Select-String "^error|Built application" | ForEach-Object { $_.Line } }
finally { Pop-Location }
