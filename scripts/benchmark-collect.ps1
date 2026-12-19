<#
.SYNOPSIS
  Observational sampler for docs/BENCHMARKING.md. Never switches arms,
  installs anything, changes limits or touches playback. The operator sets
  up arm A (no tool), B (frozen rc.11) or C (current build), performs the
  scenario, and records focus/track/glitch events as event rows in the same
  CSV schema (scripts/benchmark.py COLUMNS). Role/tag/capped stay empty:
  classification comes from the server status payload, joined by
  pid + creation_time. For arms B/C the collector saves that payload
  beside the CSV at the start and end of sampling, reading the local
  settings only to authenticate; the token is never written or printed.
.EXAMPLE
  .\scripts\benchmark-collect.ps1 -Arm C -Scenario playing-minimized `
    -Cache warm -Block 1 -Sequence 2 -RunId run-001 -Session s1 `
    -DurationSeconds 120 -Out run.csv
#>
param(
  [Parameter(Mandatory)][ValidateSet('A','B','C')][string]$Arm,
  [Parameter(Mandatory)][ValidateSet('paused-minimized','playing-minimized',
    'playing-visible-unfocused','return-to-focus','memory-pressure',
    'track-skip','soak')][string]$Scenario,
  [Parameter(Mandatory)][ValidateSet('warm','cold')][string]$Cache,
  [Parameter(Mandatory)][ValidateRange(1,100000)][int]$Block,
  [Parameter(Mandatory)][ValidateRange(1,3)][int]$Sequence,
  [Parameter(Mandatory)][string]$RunId,
  [Parameter(Mandatory)][string]$Session,
  [ValidateRange(1,86400)][int]$DurationSeconds = 120,
  [ValidateRange(100,1000)][int]$IntervalMs = 1000,
  [ValidateSet('baseline','episode','return','washout')][string]$Phase = 'episode',
  [ValidateSet('','Main','GPU','Renderer','Utility','Helper','Crashpad','Audio')][string]$SweepRole = '',
  [ValidateRange(0,256)][int]$SweepLevelMb = 0,
  [string]$SettingsPath = '',
  [Parameter(Mandatory)][string]$Out
)
$ErrorActionPreference = 'Stop'
function Format-InvariantNumber($value) {
  return [Convert]::ToString($value,
    [Globalization.CultureInfo]::InvariantCulture)
}
function Get-CpuSeconds($entry, $process) {
  # Get-Process returns a null TotalProcessorTime for the session-0
  # Memory Compression process without elevation; accessing it does
  # not throw, so the old preflight passed and the cell came out
  # empty. Win32_Process kernel+user time (100 ns units) is readable
  # for that process and is the same cumulative counter.
  if ($null -ne $process.TotalProcessorTime) {
    return $process.TotalProcessorTime.TotalSeconds
  }
  if ($null -ne $entry.KernelModeTime -and
      $null -ne $entry.UserModeTime) {
    return ([double]$entry.KernelModeTime +
      [double]$entry.UserModeTime) / 10000000
  }
  return $null
}
function Resolve-SettingsPath([string]$requested) {
  if ($requested) {
    $path = $ExecutionContext.SessionState.Path.
      GetUnresolvedProviderPathFromPSPath($requested)
    if (-not (Test-Path -LiteralPath $path -PathType Leaf)) {
      throw 'Settings file not found.'
    }
    return $path
  }
  if (-not $env:LOCALAPPDATA) { throw 'LOCALAPPDATA is unavailable.' }
  foreach ($name in 'MemorySentryForSpicetify', 'SpicetifyMemorySentry') {
    $path = Join-Path $env:LOCALAPPDATA "$name\settings.json"
    if (Test-Path -LiteralPath $path -PathType Leaf) { return $path }
  }
  throw 'Memory Sentry settings file not found.'
}
function Save-StatusSnapshot([string]$settingsPath, [string]$destination) {
  $token = $null
  $response = $null
  $reader = $null
  try {
    try {
      $settings = Get-Content -LiteralPath $settingsPath -Raw `
        -ErrorAction Stop | ConvertFrom-Json -ErrorAction Stop
    } catch { throw 'Memory Sentry settings could not be read.' }
    $port = $settings.port
    $token = [string]$settings.token
    if (($port -isnot [int] -and $port -isnot [long]) -or
        $port -lt 1 -or $port -gt 65535 -or
        $token -notmatch '^[0-9a-fA-F]{32,}$') {
      throw 'Memory Sentry settings are invalid.'
    }
    $request = [Net.HttpWebRequest]::Create(
      "http://127.0.0.1:$port/api/status")
    $request.Method = 'GET'
    $request.Proxy = $null
    $request.AllowAutoRedirect = $false
    $request.Timeout = 5000
    $request.ReadWriteTimeout = 5000
    $request.Accept = 'application/json'
    $request.Headers['Authorization'] = "Bearer $token"
    $request.Headers['Origin'] = 'https://xpui.app.spotify.com'
    try {
      $response = $request.GetResponse()
    } catch { throw 'Memory Sentry status request failed.' }
    if ([int]$response.StatusCode -ne 200) {
      throw 'Memory Sentry status request failed.'
    }
    $reader = [IO.StreamReader]::new($response.GetResponseStream(),
      [Text.Encoding]::UTF8)
    $payload = $reader.ReadToEnd()
    try {
      $status = $payload | ConvertFrom-Json -ErrorAction Stop
    } catch { throw 'Memory Sentry status payload is invalid.' }
    if ($payload.Contains($token) -or -not $status.memory -or
        $status.memory.pressureLevel -notin
          @('scarce', 'normal', 'plentiful', 'low', 'high',
            'none', 'medium', 'critical') -or
        $null -eq $status.memory.targets) {
      throw 'Memory Sentry status payload is invalid.'
    }
    $temporary = "$destination.$([Guid]::NewGuid().ToString('N')).tmp"
    try {
      [IO.File]::WriteAllText($temporary, $payload,
        [Text.UTF8Encoding]::new($false))
      if (Test-Path -LiteralPath $destination) {
        [IO.File]::Replace($temporary, $destination, $null)
      } else {
        [IO.File]::Move($temporary, $destination)
      }
    } catch {
      Remove-Item -LiteralPath $temporary -Force `
        -ErrorAction SilentlyContinue
      throw 'Memory Sentry status snapshot could not be saved.'
    }
  } finally {
    if ($reader) { $reader.Dispose() }
    if ($response) { $response.Dispose() }
    $token = $null
    $settings = $null
    $request = $null
  }
}
$columns = 'run_id,session,timestamp_ms,tick,arm,scenario,cache,block,sequence,phase,pid,creation_time,process_name,role,tag,sweep_role,sweep_level_mb,pressure,private_ws_mb,working_set_mb,commit_mb,cpu_seconds,page_faults,capped,cap_mb,available_mb,pages_input_per_sec,page_reads_per_sec,event,event_value_ms,excluded,exclusion_reason'

if ($RunId -notmatch '^[A-Za-z0-9._-]+$' -or $Session -notmatch '^[A-Za-z0-9._-]+$') {
  throw 'RunId and Session must be plain identifiers (no commas).'
}
if ([bool]$SweepRole -ne [bool]$SweepLevelMb) {
  throw 'Sweep role and level come together.'
}
if ($SweepRole) {
  $sweepLevels = @{
    Main = @(16, 24, 32, 40); GPU = @(16, 24, 32, 40)
    Renderer = @(16, 24, 32, 40); Utility = @(4, 8, 12, 16)
    Helper = @(4, 8, 12, 16); Crashpad = @(4, 8)
    Audio = @(28, 36, 40, 46)
  }
  if ($Arm -ne 'C') { throw 'Floor sweep runs on arm C only.' }
  if ($SweepLevelMb -notin $sweepLevels[$SweepRole]) {
    throw 'Sweep level is not a candidate for the role.'
  }
  if ($Scenario -notin @('playing-minimized', 'paused-minimized',
      'memory-pressure')) { throw 'Sweep scenario must be a sweep scenario.' }
  if ($Cache -ne 'warm') { throw 'Sweep runs warm cache only.' }
}
# .NET resolves relative paths against the process directory, not the
# PowerShell location; pin one absolute path for every check and write.
$Out = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Out)
# Preflight: fail loudly before writing anything.
$memory = Get-CimInstance Win32_PerfFormattedData_PerfOS_Memory -ErrorAction Stop
if ($null -eq $memory.AvailableMBytes) { throw 'Memory counters unavailable.' }
$mySession = (Get-Process -Id $PID).SessionId
$spotify = Get-Process -Name Spotify -ErrorAction SilentlyContinue |
  Where-Object { $_.SessionId -eq $mySession }
if (-not $spotify) { throw 'Spotify is not running in this session.' }
$server = Get-Process -Name MemorySentry -ErrorAction SilentlyContinue |
  Where-Object { $_.SessionId -eq $mySession }
if ($Arm -eq 'A' -and (Get-Process -Name MemorySentry -ErrorAction SilentlyContinue)) {
  throw 'Arm A must have no Memory Sentry server in any session.'
}
if ($Arm -ne 'A' -and -not $server) {
  throw "Arm $Arm needs the Memory Sentry server running."
}
# Memory Compression is a session-0 system process: if its counters
# are unreadable without elevation, fail now instead of recording no
# witness rows and letting absence read as zero induced CPU.
$compression = Get-Process -Name 'Memory Compression' -ErrorAction SilentlyContinue
if ($compression) {
  $compressionEntry = Get-CimInstance Win32_Process `
    -Filter "ProcessId=$($compression.Id)" -ErrorAction SilentlyContinue
  $compressionCpu = if ($compressionEntry) {
    Get-CpuSeconds $compressionEntry $compression } else { $null }
  if ($null -eq $compressionCpu -or
      $null -eq $compression.WorkingSet64) {
    throw 'Memory Compression CPU counters unreadable; run elevated.'
  }
  $perf = Get-CimInstance Win32_PerfFormattedData_PerfProc_Process `
    -Filter "IDProcess=$($compression.Id)" -ErrorAction SilentlyContinue
  if (-not $perf -or $null -eq $perf.WorkingSetPrivate) {
    throw 'Memory Compression private working set unreadable; run elevated.'
  }
}
if ((Test-Path -LiteralPath $Out) -and (Get-Item -LiteralPath $Out).Length -gt 0) {
  $header = Get-Content -LiteralPath $Out -TotalCount 1
  if ($header -ne $columns) { throw "Existing $Out has a different header." }
}
$statusStart = $null
$statusEnd = $null
$resolvedSettings = $null
if ($Arm -ne 'A') {
  $resolvedSettings = Resolve-SettingsPath $SettingsPath
  $outDirectory = [IO.Path]::GetDirectoryName($Out)
  $outBase = [IO.Path]::GetFileNameWithoutExtension($Out)
  $statusStart = Join-Path $outDirectory `
    "$outBase.$RunId.$Phase.status-start.json"
  $statusEnd = Join-Path $outDirectory `
    "$outBase.$RunId.$Phase.status-end.json"
  Save-StatusSnapshot $resolvedSettings $statusStart
}
$writer = [IO.StreamWriter]::new($Out, $true, [Text.UTF8Encoding]::new($false))
try {
  if ((Get-Item -LiteralPath $Out).Length -eq 0) { $writer.WriteLine($columns) }
  $watch = [Diagnostics.Stopwatch]::StartNew()
  $tick = 0
  while ($watch.Elapsed.TotalSeconds -lt $DurationSeconds) {
    $tickStart = $watch.Elapsed.TotalMilliseconds
    $timestamp = [int]$tickStart
    $memory = Get-CimInstance Win32_PerfFormattedData_PerfOS_Memory
    $all = Get-CimInstance Win32_Process
    # Arm A stays server-free for the whole run, any session: a server
    # starting mid-run aborts it instead of contaminating the baseline.
    if ($Arm -eq 'A' -and ($all | Where-Object { $_.Name -eq 'MemorySentry.exe' })) {
      throw 'Arm A must have no Memory Sentry server in any session.'
    }
    if ($Arm -ne 'A' -and -not ($all | Where-Object {
        $_.Name -eq 'MemorySentry.exe' -and $_.SessionId -eq $mySession })) {
      throw "Arm $Arm server exited mid-run; the run is inconclusive."
    }
    $byParent = @{}
    foreach ($entry in $all) {
      if (-not $byParent.ContainsKey([int]$entry.ParentProcessId)) {
        $byParent[[int]$entry.ParentProcessId] = @()
      }
      $byParent[[int]$entry.ParentProcessId] += $entry
    }
    # Spotify tree in this session: roots whose parent is not Spotify,
    # plus every descendant, whatever its image name.
    $sessionId = (Get-Process -Id $PID).SessionId
    $queue = [Collections.Queue]::new()
    foreach ($entry in $all) {
      if ($entry.Name -eq 'Spotify.exe' -and
          -not ($all | Where-Object {
            $_.ProcessId -eq $entry.ParentProcessId -and
            $_.Name -eq 'Spotify.exe' })) {
        $queue.Enqueue($entry)
      }
    }
    $targets = @()
    $visited = [Collections.Generic.HashSet[int]]::new()
    while ($queue.Count -gt 0) {
      $entry = $queue.Dequeue()
      if (-not $visited.Add([int]$entry.ProcessId)) { continue }
      $targets += [pscustomobject]@{ Entry = $entry; Name = 'Spotify' }
      foreach ($child in $byParent[[int]$entry.ProcessId]) {
        $queue.Enqueue($child)
      }
    }
    foreach ($witness in 'MemorySentry','Memory Compression') {
      foreach ($entry in $all | Where-Object { $_.Name -eq "$witness.exe" -or $_.Name -eq $witness }) {
        $targets += [pscustomobject]@{ Entry = $entry; Name = $witness }
      }
    }
    $perfByPid = @{}
    foreach ($instance in Get-CimInstance `
        Win32_PerfFormattedData_PerfProc_Process `
        -ErrorAction SilentlyContinue) {
      $perfByPid[[int]$instance.IDProcess] = $instance
    }
    foreach ($target in $targets) {
      $creation = ''
      try {
        $process = Get-Process -Id $target.Entry.ProcessId -ErrorAction Stop
        if ($process.SessionId -ne $sessionId -and $target.Name -ne 'Memory Compression') { continue }
        $perf = $perfByPid[[int]$target.Entry.ProcessId]
        $privateWs = if ($perf -and $null -ne $perf.WorkingSetPrivate) {
          $perf.WorkingSetPrivate / 1MB } else { '' }
        # Exact FILETIME from GetProcessTimes via StartTime, matching the
        # server payload; CIM CreationDate only has microsecond precision.
        $creation = try { $process.StartTime.ToFileTimeUtc() }
          catch { if ($target.Entry.CreationDate) {
            $target.Entry.CreationDate.ToFileTimeUtc() } else { '' } }
        if ($privateWs -is [string]) {
          throw 'Target private working set is unreadable.'
        }
        if (-not $creation) { throw 'Target creation time is unreadable.' }
        $cpuSeconds = Get-CpuSeconds $target.Entry $process
        if ($null -eq $cpuSeconds) {
          throw 'Target CPU time is unreadable; run elevated.'
        }
        if ($target.Entry.CreationDate -and
            [Math]::Abs($creation -
              $target.Entry.CreationDate.ToFileTimeUtc()) -gt 10) {
          continue  # PID reused between snapshots; not this process.
        }
        $capped = if ($Arm -eq 'A' -and $target.Name -eq 'Spotify') { 0 } else { '' }
        $row = @(
          $RunId, $Session,
          (Format-InvariantNumber $timestamp),
          (Format-InvariantNumber $tick), $Arm, $Scenario, $Cache,
          (Format-InvariantNumber $Block),
          (Format-InvariantNumber $Sequence), $Phase,
          (Format-InvariantNumber $target.Entry.ProcessId),
          (Format-InvariantNumber $creation),
          $target.Name, '', '', $SweepRole,
          $(if ($SweepLevelMb) {
            Format-InvariantNumber $SweepLevelMb } else { '' }), '',
          (Format-InvariantNumber $privateWs),
          (Format-InvariantNumber ($process.WorkingSet64 / 1MB)),
          (Format-InvariantNumber ($process.PrivateMemorySize64 / 1MB)),
          (Format-InvariantNumber $cpuSeconds),
          (Format-InvariantNumber $target.Entry.PageFaults),
          (Format-InvariantNumber $capped), '',
          (Format-InvariantNumber $memory.AvailableMBytes),
          (Format-InvariantNumber $memory.PagesInputPersec),
          (Format-InvariantNumber $memory.PageReadsPersec),
          '', '', (Format-InvariantNumber 0), ''
        ) -join ','
        $writer.WriteLine($row)
      } catch {
        # Exited mid-sweep: skip. Still running but unreadable: fail
        # loudly, or the tree sum silently shrinks.
        $still = Get-Process -Id $target.Entry.ProcessId `
          -ErrorAction SilentlyContinue
        if (-not $still) { continue }
        if (-not $creation) { throw }
        $stillCreation = try { $still.StartTime.ToFileTimeUtc() }
          catch { throw 'Target process is running but unreadable.' }
        # CIM fallback creation is microsecond-truncated (10 ticks).
        if ([Math]::Abs($stillCreation - $creation) -le 10) { throw }
        continue
      }
    }
    $writer.Flush()
    $tick++
    $remaining = $IntervalMs - ($watch.Elapsed.TotalMilliseconds - $tickStart)
    if ($remaining -gt 0) { Start-Sleep -Milliseconds $remaining }
  }
} finally {
  $writer.Dispose()
}
if ($Arm -ne 'A') {
  Save-StatusSnapshot $resolvedSettings $statusEnd
  Write-Host "status snapshots saved to $statusStart and $statusEnd"
}
Write-Host "samples appended to $Out"
