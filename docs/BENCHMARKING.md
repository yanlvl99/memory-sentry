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

The pilot also runs 12 paired A/C blocks in the primary cell
(`benchmark.py plan --arms AC --blocks 12`, six blocks in each order)
purely to estimate paired-difference variance; sweep variance alone
cannot size stage 2, and 12 pairs give a crude variance, which the
sizing simulation must not pretend is precise. After the pilot: freeze
candidate floors, guardrail thresholds and their decision rule (point
estimate or interval bound, per guardrail), the meaningful effect size
and the analyzer
commit hash in this document, with Yan's approval, **before** stage 2
starts. Block count is the smallest multiple of six such that, resampling
the pilot paired differences with replacement to that many blocks
(10,000 simulations, recorded seed; each simulation's interval by
percentile bootstrap of the median, 2,000 resamples), the mean interval
half-width is below the effect size **and** at least 80% of simulations
exclude zero in the favorable direction. Stage 2 succeeds when the
primary interval excludes zero in the favorable direction and every
guardrail holds; residual caps and glitches report count/denominator
with the rule-of-three upper bound when the count is zero.

### Stage 2 — confirmatory benchmark (A/B/C)

Arms:

- **A — no tool:** the Custom App stays installed and the server is
  stopped after a foreground release, so no cap can exist. That single
  variant is arm A; uninstalled and disabled-but-running are different
  counterfactuals and are not arm A, because mixing variants mixes
  estimands. The sampler verifies no server process exists in any
  session, at preflight and on every tick, which is what lets it record
  Spotify samples as uncapped. Claims scope to "server stopped, app
  installed", never to a machine that never had the product.
- **B — frozen rc.11:** the exact released artifact, hash recorded.
- **C — current build:** exact commit and MSI hash recorded.

Primary estimand, singular: the paired C−A difference in attributable
private working set in the playing-minimized, warm-cache cell, where a
run's private working set is the median of its per-tick tree sums and a
CPU rate is the counter delta between first and last episode sample over
the episode window. Induced CPU is a guardrail with a frozen threshold,
not a co-primary: a cost that must exclude zero in the favorable
direction would fail by construction. Release latency and residual-cap
rate on return are co-primary safety outcomes for B and C (arm A has no
cap to release, so no A contrast). Every other scenario, cache stratum,
metric and contrast is secondary or exploratory and labelled as such;
the favorable cell is never picked after the fact. Guardrails: induced
CPU, audio glitches, induced faults, server overhead. A failed guardrail
makes the result negative even if resident memory falls. Memory
Compression CPU is system-wide, so its paired difference carries other
apps' noise; that limitation is recorded with any CPU claim. B is the old product whole, not a floor-only variant, so
C−B describes product generations, never the effect of a floor alone.

## Design

- **Blocks and counterbalancing.** A block is one run of each arm in the
  same scenario and cache stratum, each run in its own session
  (`session` column) so install swaps never share a run identity. Arm
  order cycles through all six permutations, shuffled by the recorded
  seed (`scripts/benchmark.py plan`), so each arm occupies each position
  equally over six blocks; cells interleave instead of running scenario
  by scenario. A is server-not-running only, declared in the run record.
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
  sample recorded with a cap applied makes the run inconclusive, not a
  baseline, and the validator rejects it; in the normal flow baseline
  capped state is the operator's washout declaration, since the join
  only classifies the episode.
- **Scenarios:** paused minimized/tray; playing minimized; playing
  visible but unfocused (that trigger is opt-in, so enable it explicitly
  for this cell and record it); return to focus after a declared time
  out; memory pressure, meaning playing-minimized Spotify plus a declared
  external allocator holding a fixed commit so available memory stays in
  the scarce band for the whole episode, the same workload at every sweep
  level; rapid track skipping while playing; long dormant soak for
  actions-per-episode and overhead. Pressure in the status payload is a
  snapshot at episode start and is the entry stratum; a sweep run whose
  observed stratum is not the intended one lands in its own cell, is
  reported there, does not count toward the intended cell, and is replaced
  by another run. It is never deleted: reaching scarce depends on the
  level tested, so deleting wrong-stratum runs would select on dose.
  The same stratum rule pairs stage 2 and the pilot: B/C payloads must
  report the intended stratum (scarce only in the pressure scenario,
  normal otherwise) or the block is wrong-stratum and replaced. Arm A
  has no payload, so its stratum is inferred from the recorded
  available-memory band and the fixed workload, a declared limitation
  of the control.
- **Fixed state per run, recorded:** Spotify and Spicetify versions,
  playlist/track and position, audio quality, volume, crossfade/autoplay,
  hardware acceleration, extensions, network, audio device, selected
  triggers and delay, manual limits, update check on/off. Windows build,
  CPU, RAM, pagefile, compression on/off, power plan and pressure at run
  start go in the run record too.
- **Exclusions declared before running:** Spotify update mid-run,
  audio-device switch, user interaction outside the script. Crash, hang,
  audio glitch and residual cap are guardrail outcomes, never exclusions,
  and safety counts include excluded runs so nothing leaves a denominator
  by being excluded. External load is recorded as context, not an
  exclusion: load can be induced by the treatment itself, so excluding
  on it would bias toward C. A block that loses a run — exclusion,
  crash, hang, glitch, dose failure or wrong pressure stratum — is
  marked excluded as a whole for pairing, safety counts retained, listed
  with its reason, and replaced by an appended block with the same arm
  order and a new block number. A sweep run in the wrong stratum is
  marked excluded the same way and replaced. Replacement is declared
  before stage 2 and happens once per failed block; a replacement that
  also fails on a guardrail makes the result negative or inconclusive,
  never a third try. None of this is decided after seeing the paired
  difference, and no block is rerun until it passes.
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
  completeness, and excluded runs are listed with reasons. Completeness
  is judged over the cells present in the CSV; the planned block count
  lives in the run record and is checked against it by the operator, so
  a short file cannot pass as a finished design. Bootstrap intervals in
  the pilot, at sweep repetition counts, are descriptive only.

## Collecting

`scripts/benchmark-collect.ps1` is an observational sampler: it records
the Spotify tree, the server and Memory Compression (private working set,
working set, commit, CPU seconds, cumulative page faults) plus system
available memory and hard-fault counters, in the analyzer schema. It never
switches arms, installs anything, changes limits or touches playback; the
operator sets up the arm and the scenario. Focus, release, residual-cap,
glitch and track-skip events are recorded as event rows in the same CSV
(`event`/`event_value_ms`); role/tag classification comes from the server
status payload the collector saves at episode start beside the CSV,
joined by pid + creation_time. For arms B/C it reads the installed
settings file only to authenticate that loopback request and writes
`<csv-base>.<run-id>.<phase>.status-start.json` plus the matching
`status-end.json`; the token is never written to the CSV, snapshots or
console. Arm A has no server and saves no snapshot. Pass
`-SettingsPath` only for a nonstandard settings location. It is a
snapshot: role/capped/pressure describe
episode start, and a process born later stays unclassified and fails
validation rather than inheriting a label.

Smoke check first, in PowerShell at the repository root on the operator
machine. With Memory Sentry enabled and the Minimized trigger on, start
playback, minimize Spotify and wait until the dashboard shows the
processes capped (the configured background delay has passed). Then
collect ten seconds and join the start snapshot the collector saved:

```powershell
Remove-Item smoke.csv, smoke.smoke-001.episode.status-*.json `
  -ErrorAction SilentlyContinue
.\scripts\benchmark-collect.ps1 -Arm C -Scenario playing-minimized `
  -Cache warm -Block 1 -Sequence 1 -RunId smoke-001 -Session smoke `
  -DurationSeconds 10 -Out smoke.csv
python scripts/benchmark.py join-status smoke.csv `
  smoke.smoke-001.episode.status-start.json --run-id smoke-001 |
  Out-File -Encoding utf8 smoke-joined.csv
python scripts/benchmark.py validate smoke-joined.csv
```

The smoke passes only when the collector prints both snapshot paths,
validation accepts the joined rows, `smoke-joined.csv` contains capped
Spotify rows (`capped` = 1), and the end snapshot shows the same capped
state as the start snapshot. It is too short for `analyze
--require-complete`, which must still call it incomplete. Never copy,
paste or commit `settings.json` to obtain a payload, and treat the
snapshots as local run data: a full status payload can carry recent
events and window state, so do not publish it without redaction. If the
end snapshot fails, the collector throws after sampling; the CSV exists
but the run is inconclusive.

First pilot session (Renderer, repetition 1 of 3): levels
16/24/32/40 MB as a manual role limit, playing/paused minimized, warm
cache, order shuffled by recorded seed 2026121901. The guided script
never changes a limit or playback; it prompts, waits the 60 s washout,
collects 120 s starting 10 s after minimize, checks the return as a
binary released-within-10 s observation (no release latency claimed),
then joins, validates and marks dose/stratum/glitch/residual/crash runs
excluded with the reason, safety counts retained. Only the Minimized
trigger stays on, so clicking the terminal cannot cap the washout.
Preflight first:

```powershell
git pull
powershell -ExecutionPolicy Bypass -File scripts\pilot-renderer-session1.ps1 -DryRun
powershell -ExecutionPolicy Bypass -File scripts\pilot-renderer-session1.ps1
```

Output lands in `pilot-renderer-20261219-session1\` (git-ignored):
`joined.csv`, per-run raw/joined CSVs and status snapshots,
`run-record.json`, `operator-notes.txt`. One session chooses no floor;
the same design repeats in two more distinct sessions with new seeds.

One pilot or stage-2 episode uses the same flow at full duration,
after the operator has set up the arm and scenario. This collects and
joins one run only; it is not yet an analyzable block:

```powershell
.\scripts\benchmark-collect.ps1 -Arm C -Scenario playing-minimized `
  -Cache warm -Block 1 -Sequence 2 -RunId run-001 -Session s1 `
  -DurationSeconds 120 -Out run.csv
python scripts/benchmark.py join-status run.csv `
  run.run-001.episode.status-start.json --run-id run-001 |
  Out-File -Encoding utf8 joined.csv
python scripts/benchmark.py validate joined.csv
```

Repeat collect for every run in the block, appending to the same
`run.csv`, then join each B/C run with its own start snapshot, feeding
the previous joined CSV back in through a temporary file so joins
accumulate instead of overwriting (arm A has no snapshot and is
already recorded uncapped). Keep each end snapshot
with the run record, checking it shows the same capped state as the
start or the run is dose-failed. Only when every arm of the block is
joined does analysis run: `analyze --arms AC --require-complete
joined.csv` for the pilot, `analyze --require-complete joined.csv` for
stage 2.

One collector invocation per run and phase; `run_id` is never reused,
and sweep repetitions need distinct sessions. The episode starts at a
fixed offset, 10 s after the scenario action (minimize, tray, unfocus),
the same clock in every arm including A, which has no cap to wait for;
starting C after its trim and A whenever would mix product effect with
clock offset while resident memory decays on its own. The configured
background delay is fixed state, recorded, and below that offset.
Episode duration is 120 s for every arm of a block, sampled every
second; the analyzer marks a run incomplete when the sampled window is
outside 110–130 s (soak excepted), when sampling is sparser than 60
ticks or a gap over 5 s, when a C episode has any Spotify sample
uncapped, when a B episode shows no cap at all (the frozen old product
may cap a subset; that is its declared dose), or when a sweep run's
swept role is not capped at exactly the declared level on every sample
(a residual tag limit beating the role limit fails there, not in the
Pareto picture). Dose is the episode-start status snapshot replicated
over the window; a second payload saved at episode end goes in the run
record and must show the same capped state, or the run is dose-failed
and replaced. An Audio sweep run also needs its track-skip
latency recorded. Return-to-focus runs declare their time out (10 min
default cell) in the run record. The pressure scenario records the
external workload and the observed available-memory band.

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
- **Track-skip latency:** skip command to audible next track, measured
  by loopback silence analysis, fixed before the pilot so Audio levels
  stay comparable; playback-position timing is exploratory only. The
  method and its limit go in the report.

The behavior under test is the [episode policy](SERVER.md#current-behavior).
Any audio interruption, residual cap or persistent hang stops the run and
is recorded as a guardrail failure, not retried away.
