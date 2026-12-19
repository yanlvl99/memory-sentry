# Benchmark and floor-calibration protocol

Status: **pilot protocol, pre-registered before any pilot run.** No number in
this document is a result. Role floors in `docs/SERVER.md#current-behavior`
are provisional starting points; this protocol is how they stop being
provisional. Changing this protocol after seeing results creates a new
protocol version, with the reason recorded, and earlier runs stay published
as they were.

## What is ours to measure

Working set, standby, compression and pagefile behavior belong to Windows.
The product is responsible for its decisions and their cost:

- actions per background episode (trim/cap/release, retries, errors);
- attributable resident memory: paired difference in the tree's private
  working set against the no-tool arm in the same scenario;
- induced CPU and page faults (Spotify tree + Memory Compression + the
  Memory Sentry server itself), paired against the same control;
- return to focus: release latency and residual caps after the return;
- audio continuity and track-skip latency while playing;
- server overhead while it exists.

Absolute working set, available memory, commit and pagefile readings are
environment context. They are recorded to describe pressure and detect
harm, never reported as product achievement. A public claim needs a
recorded measurement, its scope (machine, Windows build, Spotify/Spicetify
and server versions, scenario, n, date) and Yan's approval.

## Two stages, kept apart

### Stage 1 — pilot and floor calibration (exploratory)

The pilot estimates variance and picks candidate floors. Pilot runs never
enter confirmatory results, and no threshold is fixed before the pilot.

Floor sweep, one role at a time through a manual role/tag limit while the
other roles stay automatic, order randomized with the recorded seed and a
washout between levels. Candidate levels bracket the current provisional
floor; they are experimental levels, not claims:

| Role | Candidate levels (MB) |
|---|---|
| Main, GPU, Renderer | 16, 24, 32, 40, 48 |
| Utility, Helper | 4, 8, 12, 16 |
| Crashpad | 4, 8 |
| Audio (active session) | 36, 40, 46, 52, 60 |

Scarcity floors are swept second, only under the declared pressure
scenario, and only for roles whose normal floor moved or whose cost was
unclear. Per level, record episode CPU/faults for that role and the tree,
return-to-focus latency and residual caps, and for Audio also track-skip
latency and glitches. A level that produces a residual cap, an audio
glitch or a hang is rejected outright, whatever RAM it saves.

After the pilot: freeze candidate floors, block count and guardrail
thresholds (induced CPU, faults, release latency, server overhead) in this
document, with Yan's approval, **before** stage 2 starts.

### Stage 2 — confirmatory benchmark (A/B/C)

Arms:

- **A — no tool:** Memory Sentry disabled with caps released and verified
  uncapped in every sample, or uninstalled; declare which.
- **B — frozen rc.11:** the exact released artifact, hash recorded.
- **C — current build:** exact commit and MSI hash recorded.

Primary outcomes: attributable private working set, induced CPU outside
focus, release latency and residual-cap rate on return. Guardrails: audio
glitches, induced faults, server overhead. A failed guardrail makes the
result negative even if resident memory falls.

## Design

- **Blocks and counterbalancing.** A block is one run of each arm in the
  same scenario and cache stratum. Arm order inside a block is a
  permutation drawn from the recorded seed
  (`scripts/benchmark.py plan`); never all A, then all B, then all C.
  Installing B and C is itself a disturbance, so B/C swaps happen between
  sessions whose order is also counterbalanced across days; A runs inside
  each session with the tool disabled and release verified.
- **Cache strata, never mixed.** Warm: Spotify already open and used in
  the scenario state. Cold: freshly started Spotify process, first
  playback, no standby purge (purging would move the platform to flatter
  the number). Warm and cold are analyzed separately.
- **Washout between runs.** Foreground return, release confirmed uncapped,
  arm for the next run in place, then settle until the tree's resident
  memory is back in the pre-registered band or the declared minimum wait
  passes, whichever the frozen protocol states. A baseline sample with a
  cap applied makes the run inconclusive, not a baseline.
- **Scenarios:** paused minimized/tray; playing minimized; playing
  visible but unfocused (that trigger is opt-in, so enable it explicitly
  for this cell and record it); return to focus after a declared time
  out; declared external memory pressure; rapid track skipping while
  playing; long dormant soak for actions-per-episode and overhead.
- **Fixed state per run, recorded:** Spotify and Spicetify versions,
  playlist/track and position, audio quality, volume, crossfade/autoplay,
  hardware acceleration, extensions, network, audio device, selected
  triggers and delay, manual limits, update check on/off. Windows build,
  CPU, RAM, pagefile, compression on/off, power plan and pressure at run
  start go in the run record too.
- **Exclusions declared before running:** Spotify update mid-run, crash,
  audio-device switch, user interaction outside the script, external load
  above the frozen threshold. Excluded runs are listed with reasons;
  excluding silently is choosing the result.
- **Statistics.** The paired block is the unit. Report paired differences
  (C−A, B−A, C−B) as median, IQR, p95 and n, per scenario and cache
  stratum. No mean alone, no best run, no outlier removal without a
  pre-registered rule. Residual caps and glitches are counts with
  denominators, never averaged away.
- **Raw data.** One CSV in the schema owned by `scripts/benchmark.py`,
  plus the plan seed, artifact hashes and the analysis command. A number
  that does not come out of the published CSV does not get published.
  Inconclusive is a result: the analyzer exits non-zero on incomplete
  blocks when asked to require completeness.

## Collecting

`scripts/benchmark-collect.ps1` is an observational sampler: it records
the Spotify tree, the server and Memory Compression (private working set,
working set, commit, CPU seconds, cumulative page faults) plus system
available memory and hard-fault counters, in the analyzer schema. It never
switches arms, installs anything, changes limits or touches playback; the
operator sets up the arm and the scenario. Focus, release, residual-cap,
glitch and track-skip events are recorded as event rows in the same CSV
(`event`/`event_value_ms`); role/tag classification comes from the server
status payload, not from the sampler.

```powershell
.\scripts\benchmark-collect.ps1 -Arm C -Scenario playing-minimized `
  -Cache warm -Block 1 -Sequence 2 -DurationSeconds 120 -Out run.csv
python scripts/benchmark.py validate run.csv
python scripts/benchmark.py analyze --require-complete run.csv
```

CI runs only the harness tests and the synthetic fixture
(`scripts/fixtures/benchmark-synthetic.csv`, test data, not a result).
Nothing in CI logs into Spotify or measures a real episode; that happens
on a Windows desktop with Spotify, by hand, under this protocol.

## Reading the metrics

- **Private working set:** private pages resident in RAM. Summing plain
  working sets double-counts shared pages; a falling working set does not
  mean pages were freed or decommitted.
- **Commit size:** committed virtual memory. Trimming should not reduce
  it; if it falls, something else changed.
- **Page faults:** soft and hard together in the process counter; system
  Pages Input/sec and Page Reads/sec are the hard-fault witnesses.
- **CPU seconds:** cumulative process CPU time; deltas over the episode,
  paired against control. Percentages hide the window; seconds do not.
- **Release latency:** focus event to caps released. It is not
  restore-to-interaction, which also pays Spotify's fault-in and repaint
  and is recorded separately when measured.
- **Track-skip latency:** skip command to audible next track, by the
  declared operational method (playback position vs wall clock and/or
  loopback silence analysis); the method and its limit go in the report.

The behavior under test is the [episode policy](SERVER.md#current-behavior).
Any audio interruption, residual cap or persistent hang stops the run and
is recorded as a guardrail failure, not retried away.
