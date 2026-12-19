<#
.SYNOPSIS
  Observational sampler for docs/BENCHMARKING.md. It never switches arms,
  installs anything, changes limits or touches Spotify playback. The
  operator sets up arm A (no tool), B (frozen rc.11) or C (current build),
  performs the scenario, and records focus/track/glitch events in the same
  CSV schema (see scripts/benchmark.py COLUMNS).
.EXAMPLE
  .\scripts\benchmark-collect.ps1 -Arm C -Scenario playing-minimized `
    -Cache warm -Block 1 -Sequence 2 -DurationSeconds 120 -Out run.csv
#>
param(
  [Parameter(Mandatory)][ValidateSet('A','B','C')][string]$Arm,
  [Parameter(Mandatory)][string]$Scenario,
  [Parameter(Mandatory)][ValidateSet('warm','cold')][string]$Cache,
  [Parameter(Mandatory)][int]$Block,
  [Parameter(Mandatory)][int]$Sequence,
  [int]$DurationSeconds = 60,
  [int]$IntervalMs = 1000,
  [string]$Phase = 'episode',
  [Parameter(Mandatory)][string]$Out
)
$ErrorActionPreference = 'Stop'
$columns = 'timestamp_ms,arm,scenario,cache,block,sequence,phase,pid,role,tag,private_ws_mb,working_set_mb,commit_mb,cpu_seconds,page_faults,capped,cap_mb,available_mb,pages_input_per_sec,page_reads_per_sec,event,event_value_ms,excluded,exclusion_reason'
if (-not (Test-Path $Out)) { Set-Content -Path $Out -Value $columns -Encoding utf8 }
$watch = [Diagnostics.Stopwatch]::StartNew()
while ($watch.Elapsed.TotalSeconds -lt $DurationSeconds) {
  $system = Get-Counter '\Memory\Available MBytes','\Memory\Pages Input/sec','\Memory\Page Reads/sec' -ErrorAction SilentlyContinue
  $available = $pagesIn = $pageReads = ''
  if ($system) {
    foreach ($sample in $system.CounterSamples) {
      if ($sample.Path -like '*available mbytes') { $available = $sample.CookedValue }
      if ($sample.Path -like '*pages input/sec') { $pagesIn = $sample.CookedValue }
      if ($sample.Path -like '*page reads/sec') { $pageReads = $sample.CookedValue }
    }
  }
  # Spotify tree plus the two overhead witnesses. Role/tag stay empty here:
  # classification belongs to the server status payload, recorded separately.
  $names = 'Spotify','MemorySentry','Memory Compression'
  foreach ($name in $names) {
    foreach ($process in Get-Process -Name $name -ErrorAction SilentlyContinue) {
      $perf = Get-CimInstance Win32_PerfFormattedData_PerfProc_Process `
        -Filter "IDProcess=$($process.Id)" -ErrorAction SilentlyContinue
      $privateWs = if ($perf) { $perf.WorkingSetPrivate / 1MB } else { '' }
      $cim = Get-CimInstance Win32_Process -Filter "ProcessId=$($process.Id)" -ErrorAction SilentlyContinue
      $faults = if ($cim) { $cim.PageFaults } else { '' }
      $row = @(
        [int]$watch.Elapsed.TotalMilliseconds, $Arm, $Scenario, $Cache,
        $Block, $Sequence, $Phase, $process.Id, $name, '',
        $privateWs, ($process.WorkingSet64 / 1MB),
        ($process.PrivateMemorySize64 / 1MB),
        $process.TotalProcessorTime.TotalSeconds, $faults, '', '',
        $available, $pagesIn, $pageReads, '', '', 0, ''
      ) -join ','
      Add-Content -Path $Out -Value $row -Encoding utf8
    }
  }
  Start-Sleep -Milliseconds $IntervalMs
}
Write-Host "samples appended to $Out"
