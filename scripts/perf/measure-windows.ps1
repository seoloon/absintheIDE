<#
  Phase 1 measurements on Windows (release build: pnpm tauri build --no-bundle).
  Usage: powershell -File scripts\perf\measure-windows.ps1 -BigFile <100k-line file> [-Runs 5]
  Startup (5 launches, home window), then memory: 1 window with the big file and a terminal; then + 1 window.
  Memory = private working set (Task Manager "Memory" column) of the app and all its descendants (WebView2, shell).
#>
param(
  [Parameter(Mandatory = $true)][string]$BigFile,
  [string]$Exe = "",
  [int]$Runs = 5,
  [int]$SettleSec = 10
)
$ErrorActionPreference = "Stop"
# $PSScriptRoot is empty in param defaults on Windows PowerShell 5.1.
if (-not $Exe) { $Exe = Join-Path (Split-Path (Split-Path $PSScriptRoot)) "target/release/absinthe.exe" }
$Exe = (Resolve-Path $Exe).Path
$BigFile = (Resolve-Path $BigFile).Path
$csv = Join-Path $env:APPDATA "com.seoloon.absinthe/metrics.csv"

# Wait until the process is really gone: a launch while it lingers is forwarded to it (single instance) and exits at once.
function Stop-App {
  Get-Process absinthe -ErrorAction SilentlyContinue | Stop-Process -Force
  while (Get-Process absinthe -ErrorAction SilentlyContinue) { Start-Sleep -Milliseconds 100 }
  Start-Sleep -Milliseconds 800
}

function Get-TreePids([int]$root) {
  $all = Get-CimInstance Win32_Process | Select-Object ProcessId, ParentProcessId
  $set = [System.Collections.Generic.HashSet[int]]::new(); [void]$set.Add($root)
  do { $added = 0; foreach ($p in $all) { if ($set.Contains([int]$p.ParentProcessId) -and $set.Add([int]$p.ProcessId)) { $added++ } } } while ($added -gt 0)
  return $set
}

function Get-TreeMemoryMB([int]$root) {
  $pids = Get-TreePids $root
  $perf = Get-CimInstance Win32_PerfFormattedData_PerfProc_Process | Where-Object { $pids.Contains([int]$_.IDProcess) }
  [math]::Round((($perf | Measure-Object WorkingSetPrivate -Sum).Sum) / 1MB, 1), $pids.Count
}

function Start-App([hashtable]$envs, [string]$arg) {
  foreach ($k in "ABSINTHE_PERF", "ABSINTHE_PERF_FILE", "ABSINTHE_PERF_TERMINAL", "ABSINTHE_PERF_EXTRA_WINDOWS") { Remove-Item "env:$k" -ErrorAction SilentlyContinue }
  $env:ABSINTHE_PERF = "1"
  foreach ($k in $envs.Keys) { Set-Item "env:$k" $envs[$k] }
  if ($arg) { Start-Process -FilePath $Exe -ArgumentList "`"$arg`"" -PassThru } else { Start-Process -FilePath $Exe -PassThru }
}

# A fresh project folder each time, so no saved layout changes the scenario.
function New-PerfProject {
  $dir = Join-Path $env:TEMP ("absinthe-perf-" + [guid]::NewGuid().ToString("N").Substring(0, 8))
  New-Item -ItemType Directory $dir | Out-Null
  Copy-Item $BigFile (Join-Path $dir "big.rs")
  return $dir
}

function Lines { if (Test-Path $csv) { @(Get-Content $csv).Count } else { 0 } }

Stop-App
"== Démarrage ($Runs lancements, fenêtre d'accueil) =="
$results = @()
for ($i = 1; $i -le $Runs; $i++) {
  $before = Lines
  $sw = [Diagnostics.Stopwatch]::StartNew()
  $p = Start-App @{} $null
  while ((Lines) -le $before -and $sw.ElapsedMilliseconds -lt 20000) { Start-Sleep -Milliseconds 10 }
  if ((Lines) -le $before) { throw "aucune métrique de démarrage en 20 s" }
  $wall = $sw.ElapsedMilliseconds
  $rust = (Get-Content $csv | Select-Object -Last 1).Split(",")[1]
  $results += [pscustomobject]@{ Run = $i; WallMs = $wall; SinceMainMs = [math]::Round([double]$rust) }
  Stop-App
}
$results | Format-Table -AutoSize | Out-String
$sorted = $results.WallMs | Sort-Object
"Médiane (lancement → première image) : $($sorted[[int][math]::Floor($Runs / 2)]) ms  (budget < 1500)"

"== Mémoire : 1 fenêtre, fichier de 100 000 lignes, 1 terminal =="
$proj = New-PerfProject
$p = Start-App @{ ABSINTHE_PERF_FILE = (Join-Path $proj "big.rs"); ABSINTHE_PERF_TERMINAL = "1" } $proj
Start-Sleep -Seconds $SettleSec
$m1, $n1 = Get-TreeMemoryMB $p.Id
"Total : $m1 Mo sur $n1 processus  (budget < 300)"
Stop-App

"== Mémoire : même chose + 1 fenêtre =="
$proj = New-PerfProject
$p = Start-App @{ ABSINTHE_PERF_FILE = (Join-Path $proj "big.rs"); ABSINTHE_PERF_TERMINAL = "1"; ABSINTHE_PERF_EXTRA_WINDOWS = "1" } $proj
Start-Sleep -Seconds $SettleSec
$m2, $n2 = Get-TreeMemoryMB $p.Id
"Total : $m2 Mo sur $n2 processus ; fenêtre supplémentaire : $([math]::Round($m2 - $m1, 1)) Mo  (budget < 80)"
Stop-App
