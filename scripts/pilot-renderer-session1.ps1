<#
Guided first pilot sweep session: Renderer, one repetition per level/scenario.
Seed 2026121901; schedule below is Python random.Random(seed).shuffle over
[(16,playing),(16,paused),(24,playing),(24,paused),(32,playing),
 (32,paused),(40,playing),(40,paused)] with full scenario names.

This script never changes a limit or playback. Yan does that in the dashboard
and Spotify when prompted. It only waits, invokes the observational collector,
joins/validates, and appends operator-observed return/glitch event rows.
Run from the repository root on branch bench/floor-calibration-pilot.
#>
param(
  [string]$OutputDir = 'pilot-renderer-20261219-session1',
  [switch]$DryRun
)
$ErrorActionPreference = 'Stop'
$Seed = 2026121901
$Schedule = @(
  @{ Level = 40; Scenario = 'paused-minimized' }
  @{ Level = 32; Scenario = 'paused-minimized' }
  @{ Level = 40; Scenario = 'playing-minimized' }
  @{ Level = 16; Scenario = 'playing-minimized' }
  @{ Level = 16; Scenario = 'paused-minimized' }
  @{ Level = 24; Scenario = 'playing-minimized' }
  @{ Level = 24; Scenario = 'paused-minimized' }
  @{ Level = 32; Scenario = 'playing-minimized' }
)

function Confirm-Step([string]$Text) {
  Write-Host ''
  Write-Host $Text -ForegroundColor Cyan
  $answer = Read-Host 'Enter = feito; q = parar a sessao'
  if ($answer -eq 'q') { throw 'Session stopped by operator.' }
}
function Ask-YesNo([string]$Text) {
  while ($true) {
    $answer = Read-Host "$Text [s/n]"
    if ($answer -in @('s','S')) { return $true }
    if ($answer -in @('n','N')) { return $false }
  }
}
function Add-EventRow($Run, [string]$Phase, [int]$Tick, [int]$TimestampMs,
                      [string]$Event, [string]$EventValueMs,
                      [int]$Excluded = 0, [string]$Reason = '') {
  $pressure = (Import-Csv -LiteralPath $script:JoinedCsv |
    Where-Object { $_.run_id -eq $Run.RunId } |
    Select-Object -First 1).pressure
  if (-not $pressure) { throw "Joined pressure missing for $($Run.RunId)." }
  # Same 32-column schema as scripts/benchmark.py. Event rows carry no pid.
  # A pid-less Spotify episode row would fail capped-state validation;
  # glitch is a run event, not a process sample.
  $processName = if ($Event -in @('audio-glitch','error')) { '' } else { 'Spotify' }
  $row = @($Run.RunId, $Run.Session, $TimestampMs, $Tick, 'C', $Run.Scenario,
           'warm', $Run.Block, 1, $Phase, '', '', $processName, 'Renderer', '',
           'Renderer', $Run.Level, $pressure, '', '', '', '', '', '', '',
           '', '', '', $Event, $EventValueMs, $Excluded, $Reason) -join ','
  Add-Content -LiteralPath $script:JoinedCsv -Value $row -Encoding utf8
}
function Test-Dose([string]$SnapshotPath, [int]$Level) {
  $status = Get-Content -LiteralPath $SnapshotPath -Raw | ConvertFrom-Json
  $targets = @($status.memory.targets)
  $renderers = @($targets | Where-Object { $_.role -eq 'Renderer' })
  $ok = $targets.Count -gt 0 -and $renderers.Count -gt 0 -and
        [bool]$status.config.enabled -and
        [string]$status.spotify.windowState -eq 'minimized' -and
        @($targets | Where-Object { -not $_.capped }).Count -eq 0 -and
        @($renderers | Where-Object { $_.limitMB -ne $Level }).Count -eq 0 -and
        @($targets | Where-Object {
          $_.role -ne 'Renderer' -and $_.manual }).Count -eq 0 -and
        @($renderers | Where-Object {
          $_.roleManualCapMB -ne $Level -or $null -ne $_.tagManualCapMB
          }).Count -eq 0 -and
        [bool]$status.config.optimizeWhenMinimized -and
        -not [bool]$status.config.optimizeWhenBackground -and
        -not [bool]$status.config.optimizeWhenHidden
  $counts = ($targets | Group-Object role | ForEach-Object {
    "$($_.Name)=$($_.Count)" }) -join ' '
  return @{ Ok = $ok; Pressure = [string]$status.memory.pressureLevel;
            Counts = $counts }
}

function Mark-Excluded([string]$Csv, [string]$Reason, [string]$RunId = '') {
  $rows = @(Import-Csv -LiteralPath $Csv)
  foreach ($row in $rows | Where-Object { -not $RunId -or $_.run_id -eq $RunId }) {
    $row.excluded = '1'; $row.exclusion_reason = $Reason }
  $rows | Export-Csv -LiteralPath $Csv -NoTypeInformation -Encoding utf8
}

if ($DryRun) {
  if (-not (Test-Path -LiteralPath 'scripts\benchmark-collect.ps1') -or
      -not (Test-Path -LiteralPath 'scripts\benchmark.py')) {
    throw 'Run from the Memory Sentry repository root.' }
  python --version | Out-Host
  if ($LASTEXITCODE -ne 0) { throw 'python is not usable from PATH.' }
  $branch = git branch --show-current
  if ($LASTEXITCODE -ne 0) { throw 'git is not usable here.' }
  Write-Host "Branch: $branch  Commit: $(git rev-parse --short HEAD)"
  if (git status --porcelain) { Write-Warning 'Working tree is dirty.' }
  if (Test-Path -LiteralPath $OutputDir) {
    Write-Warning "Output directory already exists: $OutputDir" }
  Write-Host "Seed $Seed - Renderer session 1 (dry run, nothing collected)"
  for ($i = 0; $i -lt $Schedule.Count; $i++) {
    $n = $i + 1
    Write-Host ("{0}. Renderer {1} MB - {2} - run pilot-renderer-s1-{3:d2}" -f
      $n, $Schedule[$i].Level, $Schedule[$i].Scenario, $n)
  }
  Write-Host 'Per run: washout 60s foreground + 10s after minimize + 120s episode + return.'
  return
}
if (-not (Test-Path -LiteralPath 'scripts\benchmark-collect.ps1')) {
  throw 'Run from the Memory Sentry repository root.' }
if (Test-Path -LiteralPath $OutputDir) {
  throw "Output directory already exists: $OutputDir (run IDs are never reused)." }
New-Item -ItemType Directory -Path $OutputDir | Out-Null
$script:JoinedCsv = Join-Path $OutputDir 'joined.csv'
$Notes = Join-Path $OutputDir 'operator-notes.txt'
$Record = Join-Path $OutputDir 'run-record.json'
Write-Host 'SESSAO 1 - Renderer - seed 2026121901' -ForegroundColor Green
Write-Host 'Tempo estimado: 40-50 min. Nao feche esta janela.'
Confirm-Step @'
Preparacao fixa (anote qualquer desvio nas notas ao final):
1. Memory Sentry ATIVADO; SO o trigger Minimizado ligado (fora de foco e
   bandeja DESLIGADOS, senao clicar no PowerShell capa o washout);
   delay abaixo de 10 s.
2. Apague limite manual de TODOS os roles e tags, exceto o Renderer que o
   roteiro mandar. Nenhum limite por tag Renderer (tag vence role).
3. Spotify aberto e ja usado (cache quente), mesma faixa longa ou
   repeat-one, mesma qualidade/volume/dispositivo/crossfade/autoplay.
4. Feche o que der de carga externa; nao atualize Spotify nem troque
   dispositivo de audio.
5. Dashboard acessivel para trocar o limite do ROLE Renderer.
'@
$fixed = [ordered]@{
  seed = $Seed; role = 'Renderer'; session = 1; repetition = 1
  branch = (git branch --show-current)
  commit = (git rev-parse HEAD)
  dirty_tree = [bool](git status --porcelain)
  started_local = (Get-Date).ToString('o')
  spotify_version = Read-Host 'Versao do Spotify'
  spicetify_version = Read-Host 'Versao do Spicetify'
  server_artifact = Read-Host 'Versao/hash do servidor instalado'
  track_playlist = Read-Host 'Faixa/playlist fixa'
  track_position = Read-Host 'Posicao inicial da faixa'
  audio_quality_volume_device = Read-Host 'Qualidade, volume e dispositivo'
  crossfade_autoplay = Read-Host 'Crossfade e autoplay'
  hardware_acceleration = Read-Host 'Hardware acceleration ligada?'
  extensions_network = Read-Host 'Extensoes e rede'
  update_check = Read-Host 'Update check do Spotify ligado?'
  triggers_delay = Read-Host 'Triggers ligados e delay exato (s)'
  windows_power = Read-Host 'Windows build e plano de energia'
  machine = Read-Host 'CPU, RAM, pagefile e compressao de memoria'
}
$fixed | ConvertTo-Json | Set-Content -LiteralPath $Record -Encoding utf8

$stopSession = $false
try {
for ($i = 0; $i -lt $Schedule.Count -and -not $stopSession; $i++) {
  $n = $i + 1
  $level = $Schedule[$i].Level
  $scenario = $Schedule[$i].Scenario
  $run = @{
    RunId = ('pilot-renderer-s1-{0:d2}' -f $n)
    Session = ('pilot-renderer-s1-{0:d2}' -f $n)
    Scenario = $scenario; Level = $level; Block = $n
  }
  $playback = if ($scenario -eq 'playing-minimized') {
    'TOCANDO' } else { 'PAUSADO na mesma faixa/posicao combinada' }
  Write-Host ''
  Write-Host "=== Run $n/8 - Renderer $level MB - $scenario ===" -ForegroundColor Green
  Confirm-Step @"
No dashboard: limite manual do ROLE Renderer = $level MB (nao por tag).
Confira que nenhum outro role/tag tem limite manual.
Spotify em primeiro plano, $playback, sem cap.
Ao fim do washout de 60 s eu peco para minimizar: esteja pronto.
"@
  Write-Host 'Washout: 60 s em primeiro plano. Nao minimize ainda.'
  Start-Sleep -Seconds 60
  Confirm-Step @"
Agora minimize o Spotify ($playback) e pressione Enter IMEDIATAMENTE.
O coletor comeca 10 s depois deste Enter e grava 120 s.
Durante o episodio: nao clique, nao troque faixa, nao mexa no volume.
Se houver glitch de audio, travamento ou crash, memorize e responda no fim.
"@
  Start-Sleep -Seconds 10
  $rawCsv = Join-Path $OutputDir "$($run.RunId).raw.csv"
  try {
    & .\scripts\benchmark-collect.ps1 -Arm C -Scenario $scenario -Cache warm `
      -Block $n -Sequence 1 -RunId $run.RunId -Session $run.Session `
      -DurationSeconds 120 -SweepRole Renderer -SweepLevelMb $level `
      -Out $rawCsv
  } catch {
    Add-Content -LiteralPath $Notes -Encoding utf8 -Value `
      "$($run.RunId): collector failed: $($_.Exception.Message)"
    Write-Warning "Coletor falhou em $($run.RunId); registrado, substituido em outra sessao."
    Confirm-Step 'Volte o Spotify ao primeiro plano e confira liberacao total antes do proximo run.'
    if (Ask-YesNo 'Isso foi crash/hang do Spotify ou do Memory Sentry?') {
      Add-Content -LiteralPath $Notes -Encoding utf8 -Value `
        "$($run.RunId): GUARDRAIL crash/hang during collection; session stopped, level $level MB not rerun."
      Write-Warning 'Guardrail registrado; sessao para aqui. Restante vai para sessao substituta, mesma ordem.'
      $stopSession = $true
    }
    continue
  }

  # Return first: join/glitch questions must not extend the capped episode.
  # Binary check at a fixed 10 s; no release latency is claimed here.
  Confirm-Step 'Retorno: traga o Spotify para primeiro plano focado e pressione Enter.'
  Start-Sleep -Seconds 10
  $released = Ask-YesNo 'Apos 10 s, dashboard mostra TODOS liberados (sem capped)?'
  if (-not $released) {
    Write-Warning "Cap residual: Renderer $level MB rejeitado. Libere manualmente antes de continuar."
    Confirm-Step 'So continue quando estiver tudo liberado em primeiro plano.'
  }

  $snapshotStart = Join-Path $OutputDir `
    "$($run.RunId).raw.$($run.RunId).episode.status-start.json"
  $snapshotEnd = Join-Path $OutputDir `
    "$($run.RunId).raw.$($run.RunId).episode.status-end.json"
  try {
    $doseStart = Test-Dose $snapshotStart $level
    $doseEnd = Test-Dose $snapshotEnd $level
  } catch {
    Add-Content -LiteralPath $Notes -Encoding utf8 -Value `
      "$($run.RunId): status snapshot unreadable: $($_.Exception.Message)"
    Write-Warning "Snapshot ilegivel em $($run.RunId); registrado, seguindo."
    continue
  }
  Add-Content -LiteralPath $Notes -Encoding utf8 -Value `
    "$($run.RunId): roles start [$($doseStart.Counts)] end [$($doseEnd.Counts)] pressure $($doseStart.Pressure)/$($doseEnd.Pressure)"
  # Stratum is the entry snapshot only; end pressure can be an effect.
  $reason = ''
  if (-not $doseStart.Ok -or -not $doseEnd.Ok -or
      $doseStart.Counts -ne $doseEnd.Counts) { $reason = 'dose failure' }
  elseif ($doseStart.Pressure -notin @('normal','plentiful')) {
    $reason = 'wrong pressure stratum' }
  if ($reason) {
    Write-Warning "$($run.RunId): $reason; registrado excluido, substituido em outra sessao; nao repita agora."
  }

  $runJoined = Join-Path $OutputDir "$($run.RunId).joined.csv"
  python scripts/benchmark.py join-status $rawCsv $snapshotStart `
    --run-id $run.RunId | Out-File -Encoding utf8 $runJoined
  if ($LASTEXITCODE -ne 0) {
    Add-Content -LiteralPath $Notes -Encoding utf8 -Value `
      "$($run.RunId): join-status failed (process born mid-episode?); excluded, replaced later."
    Write-Warning "join falhou em $($run.RunId); registrado, seguindo."
    continue
  }
  if ($reason) { Mark-Excluded $runJoined $reason }
  if (Test-Path -LiteralPath $script:JoinedCsv) {
    Get-Content -LiteralPath $runJoined | Select-Object -Skip 1 |
      Add-Content -LiteralPath $script:JoinedCsv -Encoding utf8
  } else {
    Copy-Item -LiteralPath $runJoined -Destination $script:JoinedCsv
  }
  $excluded = if ($reason) { 1 } else { 0 }
  if ($released) {
    Add-EventRow $run 'return' 0 0 'release' '' $excluded $reason
  } else {
    if (-not $reason) { $reason = 'residual cap'; $excluded = 1
      Mark-Excluded $script:JoinedCsv $reason $run.RunId }
    Add-EventRow $run 'return' 0 0 'residual-cap' '' $excluded $reason
  }

  if ($scenario -eq 'playing-minimized' -and
      (Ask-YesNo 'Houve glitch/interrupcao de audio neste episodio?')) {
    if (-not $reason) { $reason = 'audio glitch'; $excluded = 1
      Mark-Excluded $script:JoinedCsv $reason $run.RunId }
    Add-EventRow $run 'episode' 999 120000 'audio-glitch' '' $excluded $reason
    Write-Warning "Glitch registrado: Renderer $level MB rejeitado, independente da RAM."
  }
  python scripts/benchmark.py validate $script:JoinedCsv
  if ($LASTEXITCODE -ne 0) {
    Add-Content -LiteralPath $Notes -Encoding utf8 -Value `
      "$($run.RunId): validate failed; run excluded from analysis."
    Write-Warning "validate falhou em $($run.RunId); registrado." }

  if (Ask-YesNo 'Houve crash, hang persistente ou interacao fora do roteiro?') {
    $note = Read-Host 'Descreva em uma linha'
    Add-Content -LiteralPath $Notes -Encoding utf8 -Value "$($run.RunId): $note"
    if (Ask-YesNo 'Isso foi crash/hang do Spotify ou do Memory Sentry?') {
      if (-not $reason) { $reason = 'crash or hang'; $excluded = 1
        Mark-Excluded $script:JoinedCsv $reason $run.RunId }
      Add-EventRow $run 'episode' 1000 120000 'error' '' $excluded $reason
      python scripts/benchmark.py validate $script:JoinedCsv
      Write-Warning 'Guardrail registrado; sessao para aqui. Combinacoes restantes vao para sessao substituta, mesma ordem, sem rerodar este nivel.'
      $stopSession = $true
    }
  }
}
} finally {
  Write-Host ''
  Write-Host 'RESTAURACAO: apague o limite manual do Renderer, Spotify em primeiro plano sem cap, triggers como estavam.' -ForegroundColor Yellow
  Read-Host 'Enter quando restaurado' | Out-Null
}
if (Test-Path -LiteralPath $script:JoinedCsv) {
  python scripts/benchmark.py validate $script:JoinedCsv
  if ($LASTEXITCODE -ne 0) { throw 'Final validate failed.' }
}
Write-Host ''
Write-Host "Sessao 1 encerrada. Arquivos em $OutputDir" -ForegroundColor Green
Write-Host 'Isto e 1 de 3 repeticoes por nivel/cenario; ainda nao escolhe piso.'
Write-Host 'Envie: joined.csv, run-record.json e operator-notes.txt (snapshots locais ate redacao).'
