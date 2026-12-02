<#
  Phase 0 measurements on Windows (release build).
  Usage: powershell -File scripts\measure-windows.ps1 -BigFile <path to 100k-line file> [-Runs 5]
  Prints startup times (5 launches) and memory (1 window; then 2 windows), all processes included (WebView2).
#>
param(
  [Parameter(Mandatory = $true)][string]$BigFile,
  [string]$Exe = "",
  [int]$Runs = 5,
  [int]$SettleSec = 10
)
$ErrorActionPreference = "Stop"
# $PSScriptRoot is empty in param defaults on Windows PowerShell 5.1.
if (-not $Exe) { $Exe = Join-Path (Split-Path $PSScriptRoot) "src-tauri/target/release/phase0.exe" }
$Exe = (Resolve-Path $Exe).Path
$csv = Join-Path $env:APPDATA "dev.coresys.absinthe.spike/metrics.csv"

function Stop-App { Get-Process phase0 -ErrorAction SilentlyContinue | Stop-Process -Force; Start-Sleep -Milliseconds 800 }

function Get-TreePids([int]$root) {
  $all = Get-CimInstance Win32_Process | Select-Object ProcessId, ParentProcessId
  $set = [System.Collections.Generic.HashSet[int]]::new(); [void]$set.Add($root)
  do { $added = 0; foreach ($p in $all) { if ($set.Contains([int]$p.ParentProcessId) -and $set.Add([int]$p.ProcessId)) { $added++ } } } while ($added -gt 0)
  return $set
}

# Private working set = the "Memory" column of Task Manager.
function Get-TreeMemoryMB([int]$root) {
  $pids = Get-TreePids $root
  $perf = Get-CimInstance Win32_PerfFormattedData_PerfProc_Process | Where-Object { $pids.Contains([int]$_.IDProcess) }
  [math]::Round((($perf | Measure-Object WorkingSetPrivate -Sum).Sum) / 1MB, 1), $pids.Count
}

function Start-App([hashtable]$envs) {
  foreach ($k in "SPIKE_OPEN", "SPIKE_TERMINAL", "SPIKE_EXTRA_WINDOWS") { Remove-Item "env:$k" -ErrorAction SilentlyContinue }
  foreach ($k in $envs.Keys) { Set-Item "env:$k" $envs[$k] }
  Start-Process -FilePath $Exe -PassThru
}

function Lines { if (Test-Path $csv) { @(Get-Content $csv).Count } else { 0 } }

Stop-App
"== Démarrage ($Runs lancements, fenêtre vide) =="
$results = @()
for ($i = 1; $i -le $Runs; $i++) {
  $before = Lines
  $sw = [Diagnostics.Stopwatch]::StartNew()
  $p = Start-App @{}
  while ((Lines) -le $before -and $sw.ElapsedMilliseconds -lt 20000) { Start-Sleep -Milliseconds 10 }
  $wall = $sw.ElapsedMilliseconds
  $rust = (Get-Content $csv | Select-Object -Last 1).Split(",")[1]
  $results += [pscustomobject]@{ Run = $i; WallMs = $wall; SinceMainMs = [math]::Round([double]$rust) }
  Stop-App
}
$results | Format-Table -AutoSize | Out-String
$sorted = $results.WallMs | Sort-Object
"Médiane (lancement → première image interactive) : $($sorted[[int][math]::Floor($Runs / 2)]) ms  (budget < 1500)"

"== Mémoire : 1 fenêtre, 1 fichier ($BigFile), 1 terminal =="
$p = Start-App @{ SPIKE_OPEN = $BigFile; SPIKE_TERMINAL = "1" }
Start-Sleep -Seconds $SettleSec
$m1, $n1 = Get-TreeMemoryMB $p.Id
"Total : $m1 Mo sur $n1 processus  (budget < 300)"
Stop-App

"== Mémoire : même chose + 1 fenêtre vide =="
$p = Start-App @{ SPIKE_OPEN = $BigFile; SPIKE_TERMINAL = "1"; SPIKE_EXTRA_WINDOWS = "1" }
Start-Sleep -Seconds $SettleSec
$m2, $n2 = Get-TreeMemoryMB $p.Id
"Total : $m2 Mo sur $n2 processus ; fenêtre supplémentaire : $([math]::Round($m2 - $m1, 1)) Mo  (budget < 80)"
Stop-App
