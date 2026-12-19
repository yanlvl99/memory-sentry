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
| Main | 16, 24, 32, 40 |
| GPU | 16, 24, 32, 40 |
| Renderer | 16, 24, 32, 40 |
| Utility | 4, 8, 12, 16 |
| Helper | 4, 8, 12, 16 |
| Crashpad | 4, 8 |
| Audio (active session) | 28, 36, 40, 46 |

The Audio sweep sets the manual Audio role limit; a process with an
active audio session is classified Audio whatever its label, so in
playing scenarios the Renderer sweep does not reach the playing renderer
and the run record states the role composition actually observed.

Levels above the automatic ceiling (46 MB) are not candidates: adopting
one would reopen that decision, so the sweep does not test them. Each
level runs in the playing-minimized and paused-minimized scenarios, warm
cache, at least three repetitions per level in randomized order. The
pilot output is a Pareto picture per role (resident saved against induced
CPU/faults and return cost), not an automatic choice: Yan freezes the
acceptable trade-off margins after seeing pilot variance, the candidate
combination is then run as a whole, and only that combination enters
stage 2. One-role-at-a-time results alone never freeze a floor.

Scarcity floors are swept second, under the declared pressure scenario,
for every role; conditional selection on pilot outcomes would bias the
choice. Per level, record episode CPU/faults for that role and the tree,
return-to-focus latency and residual caps, and for Audio also track-skip
latency and glitches. A level that produces a residual cap, an audio
glitch or a hang is rejected outright, whatever RAM it saves.

The pilot also runs paired A/C blocks in the primary cell (same design
as stage 2, fewer blocks) purely to estimate paired-difference variance;
sweep variance alone cannot size stage 2. After the pilot: freeze
candidate floors, guardrail thresholds (induced CPU, faults, release
latency, server overhead) and the meaningful effect size in this
document, with Yan's approval, **before** stage 2 starts. Block count is
the smallest multiple of six whose expected bootstrap interval half-width
for the primary median difference, simulated from pilot paired
differences, is below that effect size. Stage 2 succeeds when the
primary interval excludes zero in the favorable direction and every
guardrail holds; residual caps and glitches report count/denominator
with the rule-of-three upper bound when the count is zero.

### Stage 2 — confirmatory benchmark (A/B/C)

Arms:

- **A — no tool:** Memory Sentry not running (uninstalled or stopped
  after a foreground release), verified by the sampler preflight, which
  is what lets it record Spotify samples as uncapped. The disabled-but-
  running variant is not arm A; mixing variants would mix estimands.
- **B — frozen rc.11:** the exact released artifact, hash recorded.
- **C — current build:** exact commit and MSI hash recorded.

Primary estimand: the paired C−A difference in attributable private
working set and induced CPU in the playing-minimized, warm-cache cell.
Release latency and residual-cap rate on return are co-primary safety
outcomes for B and C (arm A has no cap to release, so no A contrast).
Every other scenario, cache stratum, metric and contrast is secondary or
exploratory and labelled as such; the favorable cell is never picked
after the fact. Guardrails: audio glitches, induced faults, server
overhead. A failed guardrail makes the result negative even if resident
memory falls. B is the old product whole, not a floor-only variant, so
C−B describes product generations, never the effect of a floor alone.

## Design

- **Blocks and counterbalancing.** A block is one run of each arm in the
  same scenario and cache stratum, each run in its own session
  (`session` column) so install swaps never share a run identity. Arm
  order cycles through all six permutations, shuffled by the recorded
  seed (`scripts/benchmark.py plan`), so each arm occupies each position
  equally over six blocks; cells interleave instead of running scenario
  by scenario. A is one variant per dataset (disabled-and-verified or
  uninstalled, declared in the run record), never mixed.
- **Cache strata, never mixed.** Warm: Spotify already open and used in
  the scenario state. Cold: Spotify process restarted before the run,
  first playback of that process, no standby purge (purging would move
  the platform to flatter the number); OS cache staying warm is recorded
  as a limit of the stratum, not hidden. Warm and cold are analyzed
  separately.
- **Washout between runs, fixed now for the pilot too.** Foreground
  return, release confirmed uncapped, arm for the next run in place,
  Spotify restarted when the next run is cold, then a fixed 60 s settle
  in the foreground. Fixed time, never "wait until resident memory looks
  normal": conditioning on the outcome variable selects runs. A baseline
  sample with a cap applied makes the run inconclusive, not a baseline;
  the validator rejects it.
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
  (C−A, B−A, C−B) as median, IQR, p95, bootstrap 95% interval for the
  median and n, per scenario and cache stratum. Block count for stage 2
  comes from pilot paired-difference variance: enough blocks that the
  interval half-width is below the frozen meaningful effect, computed
  and recorded before stage 2. No mean alone, no best run, no outlier
  removal without a pre-registered rule. Residual caps and glitches are
  counts with denominators per arm, never averaged away. CPU and faults
  are per-minute rates over the episode window; a process without two
  samples makes the run's rate missing, not zero.
- **Raw data.** One CSV in the schema owned by `scripts/benchmark.py`,
  plus a run-record JSON beside it carrying plan seed, artifact hashes,
  versions, fixed state and environment for every `run_id`. A number
  that does not come out of the published CSV and run record does not
  get published. Inconclusive is a result: the analyzer exits non-zero
  on incomplete blocks or missing metrics when asked to require
  completeness, and excluded runs are listed with reasons.

## Collecting

`scripts/benchmark-collect.ps1` is an observational sampler: it records
the Spotify tree, the server and Memory Compression (private working set,
working set, commit, CPU seconds, cumulative page faults) plus system
available memory and hard-fault counters, in the analyzer schema. It never
switches arms, installs anything, changes limits or touches playback; the
operator sets up the arm and the scenario. Focus, release, residual-cap,
glitch and track-skip events are recorded as event rows in the same CSV
(`event`/`event_value_ms`); role/tag classification comes from the server
status payload saved at episode start beside the run, joined by
pid + creation_time. It is a snapshot: role/capped/pressure describe
episode start, and a process born later stays unclassified and fails
validation rather than inheriting a label.

```powershell
.\scripts\benchmark-collect.ps1 -Arm C -Scenario playing-minimized `
  -Cache warm -Block 1 -Sequence 2 -RunId run-001 -Session s1 `
  -DurationSeconds 120 -Out run.csv
# Save the dashboard status payload beside the run, then join role/tag/capped:
python scripts/benchmark.py join-status run.csv status.json --run-id run-001 | Out-File -Encoding utf8 joined.csv
python scripts/benchmark.py validate joined.csv
python scripts/benchmark.py analyze --require-complete joined.csv
```

One collector invocation per run and phase; `run_id` is never reused.
Episode duration is 120 s for every arm of a block, starting after the
background delay has elapsed and the cap state is visible in the status
payload. Return-to-focus runs declare their time out (10 min default
cell) in the run record. The pressure scenario records the external
workload and the observed available-memory band; a scarcity sweep run
only counts when the joined status payload reports `scarce`.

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
