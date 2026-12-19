#!/usr/bin/env python3
"""Plan, validate and analyze Memory Sentry benchmark CSV files.

Stdlib only. Never switches arms, installs anything or talks to Spotify:
collection is scripts/benchmark-collect.ps1 and the operator follows
docs/BENCHMARKING.md. The fixture under scripts/fixtures/ is synthetic test
data, not a result, and analyze() says so when fed it via --synthetic.
"""

import argparse
import csv
import itertools
import json
import math
import random
import statistics
import sys
from collections import defaultdict
from pathlib import Path

ARMS = ("A", "B", "C")  # A: no tool, B: frozen rc.11, C: current build
CACHES = ("warm", "cold")
SCENARIOS = (
    "paused-minimized", "playing-minimized", "playing-visible-unfocused",
    "return-to-focus", "memory-pressure", "track-skip", "soak",
)
PHASES = ("baseline", "episode", "return", "washout")
ROLES = ("Main", "GPU", "Renderer", "Utility", "Helper", "Crashpad", "Audio")
PROCESS_NAMES = ("Spotify", "MemorySentry", "Memory Compression")
SWEEP_LEVELS = {"Main": (16, 24, 32, 40), "GPU": (16, 24, 32, 40),
                "Renderer": (16, 24, 32, 40), "Utility": (4, 8, 12, 16),
                "Helper": (4, 8, 12, 16), "Crashpad": (4, 8),
                "Audio": (28, 36, 40, 46)}
EVENTS = ("", "trim", "cap", "trim-and-cap", "release", "residual-cap",
          "audio-glitch", "track-skip", "error")
COLUMNS = [
    "run_id", "session", "timestamp_ms", "tick", "arm", "scenario",
    "cache", "block", "sequence", "phase", "pid", "creation_time",
    "process_name", "role", "tag", "sweep_role", "sweep_level_mb", "pressure",
    "private_ws_mb", "working_set_mb", "commit_mb", "cpu_seconds",
    "page_faults", "capped", "cap_mb", "available_mb",
    "pages_input_per_sec", "page_reads_per_sec", "event",
    "event_value_ms", "excluded", "exclusion_reason",
]
NUMERIC = {
    "timestamp_ms", "tick", "block", "sequence", "pid", "creation_time",
    "sweep_level_mb", "private_ws_mb", "working_set_mb", "commit_mb",
    "cpu_seconds", "page_faults", "cap_mb", "available_mb",
    "pages_input_per_sec", "page_reads_per_sec", "event_value_ms",
}
INTEGER = {"tick", "block", "sequence"}


def plan(blocks, seed, scenarios, caches, arms=ARMS):
    """Williams-balanced arm order (all 6 permutations cycle, shuffled by
    the recorded seed), cells interleaved so scenario/cache do not align
    with time. B/C install swaps happen between sessions; the schedule
    records the session each arm belongs to."""
    rng = random.Random(seed)
    orders = list(itertools.permutations(arms))
    rng.shuffle(orders)
    cells = [(s, c) for s in scenarios for c in caches]
    rows = []
    for block in range(1, blocks + 1):
        order = orders[(block - 1) % len(orders)]
        rotated = cells[block % len(cells):] + cells[:block % len(cells)]
        for sequence, arm in enumerate(order, 1):
            for scenario, cache in rotated:
                rows.append({
                    "scenario": scenario, "cache": cache, "block": block,
                    "sequence": sequence, "arm": arm,
                    "session": f"{scenario}-{cache}-b{block}-{arm}",
                })
    return rows


def read_rows(path):
    with open(path, newline="", encoding="utf-8-sig") as handle:
        reader = csv.DictReader(handle)
        if reader.fieldnames != COLUMNS:
            raise ValueError(f"header must be exactly: {','.join(COLUMNS)}")
        rows = list(reader)
    run_meta = {}
    run_pressure = {}
    session_run = {}
    process_class = {}
    run_excluded = {}
    seen_samples = set()
    seen_events = set()
    tick_stamps = {}
    for number, row in enumerate(rows, 2):
        if None in row or row.get(None):
            raise ValueError(f"line {number}: extra fields")
        sample_key = (row["run_id"], row["phase"], row["tick"],
                      row["pid"], row["creation_time"])
        if row["pid"] and sample_key in seen_samples:
            raise ValueError(f"line {number}: duplicate sample {sample_key}")
        seen_samples.add(sample_key)
        event_key = (row["run_id"], row["tick"], row["phase"],
                     row["event"], row["timestamp_ms"],
                     row["event_value_ms"])
        if row["event"] and event_key in seen_events:
            raise ValueError(f"line {number}: duplicate event {event_key}")
        seen_events.add(event_key)
        def fail(message):
            raise ValueError(f"line {number}: {message}")
        if row["arm"] not in ARMS:
            fail(f"arm must be one of {ARMS}")
        if row["cache"] not in CACHES:
            fail(f"cache must be one of {CACHES}")
        if row["scenario"] not in SCENARIOS:
            fail("unknown scenario")
        if row["phase"] not in PHASES:
            fail(f"phase must be one of {PHASES}")
        if row["event"] not in EVENTS:
            fail(f"event must be one of {EVENTS}")
        if row["capped"] not in ("", "0", "1"):
            fail("capped must be 0, 1 or empty (unknown)")
        if row["arm"] == "A" and row["capped"] == "1":
            fail("arm A sample is capped; baseline is not a baseline")
        if row["phase"] == "baseline" and row["capped"] == "1":
            fail("baseline sample is capped")
        if row["pressure"] not in ("", "normal", "scarce"):
            fail("pressure must be normal, scarce or empty")
        if row["role"] and row["role"] not in ROLES:
            fail(f"role must be one of {ROLES} or empty")
        if bool(row["sweep_role"]) != bool(row["sweep_level_mb"]):
            fail("sweep_role and sweep_level_mb come together")
        if row["sweep_role"] and row["arm"] != "C":
            fail("floor sweep runs on arm C only")
        if row["sweep_role"]:
            if row["sweep_role"] not in SWEEP_LEVELS:
                fail("unknown sweep_role")
            if float(row["sweep_level_mb"]) \
                    not in SWEEP_LEVELS[row["sweep_role"]]:
                fail("sweep level is not a candidate for the role")
            if row["scenario"] not in ("playing-minimized",
                                       "paused-minimized",
                                       "memory-pressure"):
                fail("sweep scenario must be a sweep scenario")
            if row["cache"] != "warm":
                fail("sweep runs warm cache only")
            # Observed pressure is the stratum: a run in the wrong
            # stratum lands in its own sweep cell and never counts
            # toward the intended one. Rejecting it here would force
            # deleting a dose-dependent outcome from the record.
            if not row["pressure"]:
                fail("sweep row needs joined pressure")
        if row["arm"] == "A" and row["process_name"] == "MemorySentry":
            fail("arm A has no Memory Sentry server")
        if row["pid"] and row["process_name"] not in PROCESS_NAMES:
            fail(f"process_name must be one of {PROCESS_NAMES}")
        if run_pressure.setdefault(row["run_id"], row["pressure"]) \
                != row["pressure"]:
            fail("pressure is one stratum per run")
        if run_excluded.setdefault(row["run_id"], row["excluded"]) \
                != row["excluded"]:
            fail("excluded is uniform per run")
        if session_run.setdefault(row["session"], row["run_id"]) \
                != row["run_id"]:
            fail("each run has its own session")
        if float(row["block"]) < 1 or not 1 <= float(row["sequence"]) <= 3:
            fail("block and sequence out of range")
        if row["event"] in ("release", "residual-cap") \
                and row["phase"] != "return":
            fail("release events belong to the return phase")
        if row["phase"] == "episode" and row["pid"]:
            # Classification is the episode-start snapshot replicated
            # by the join; it cannot change mid-episode.
            key = (row["run_id"], row["pid"], row["creation_time"])
            label = (row["process_name"], row["role"], row["tag"],
                     row["capped"], row["cap_mb"])
            if process_class.setdefault(key, label) != label:
                fail("classification changes mid-episode")
        if row["phase"] == "episode" and row["pid"]:
            for column in ("timestamp_ms", "cpu_seconds", "page_faults",
                           "private_ws_mb"):
                if row[column] == "":
                    fail(f"episode sample needs {column}")
            stamp_key = (row["run_id"], row["tick"])
            if tick_stamps.setdefault(stamp_key, row["timestamp_ms"]) \
                    != row["timestamp_ms"]:
                fail("one tick, one timestamp")
        if row["phase"] == "episode" and row["process_name"] == "Spotify" \
                and row["capped"] not in ("0", "1"):
            fail("Spotify episode sample needs known capped state; "
                 "join the server status payload first")
        if row["phase"] == "episode" and row["process_name"] == "Spotify" \
                and row["arm"] in ("B", "C") and not row["role"]:
            fail("B/C Spotify episode sample needs a joined role; "
                 "arm A has no payload and stays unclassified")
        # event_value_ms may be empty: a binary released-by-T check
        # claims no latency.
        if row["excluded"] not in ("0", "1"):
            fail("excluded must be 0 or 1")
        if row["excluded"] == "1" and not row["exclusion_reason"]:
            fail("exclusion needs a reason")
        if not row["run_id"] or not row["session"]:
            fail("run_id and session are required")
        meta = (row["session"], row["arm"], row["scenario"], row["cache"],
                row["block"], row["sequence"], row["sweep_role"],
                row["sweep_level_mb"])
        if run_meta.setdefault(row["run_id"], meta) != meta:
            fail(f"run_id {row['run_id']} mixes run metadata")
        for column in NUMERIC:
            if row[column] == "":
                if column in INTEGER:
                    fail(f"{column} is required")
                continue
            try:
                value = float(row[column])
            except ValueError:
                fail(f"{column} is not numeric")
            if not math.isfinite(value) or value < 0:
                fail(f"{column} must be finite and non-negative")
            if column in INTEGER and value != int(value):
                fail(f"{column} must be an integer")
    return rows


def quantile(values, q):
    """Nearest-rank quantile; with small n, p95 is near the maximum."""
    ordered = sorted(values)
    return ordered[max(0, min(len(ordered) - 1,
                              math.ceil(q * len(ordered)) - 1))]


def summarize(values):
    if not values:
        return None
    result = {
        "n": len(values), "median": statistics.median(values),
        "iqr": quantile(values, 0.75) - quantile(values, 0.25),
        "p95": quantile(values, 0.95),
        "min": min(values), "max": max(values),
    }
    if len(values) >= 3:  # deterministic bootstrap CI for the median
        rng = random.Random(0)  # deterministic
        medians = sorted(
            statistics.median(rng.choices(values, k=len(values)))
            for _ in range(2000))
        result["median_ci95"] = [quantile(medians, 0.025),
                                 quantile(medians, 0.975)]
    return result


def _delta_rate(rows, column, window_minutes):
    """Counter delta over the common episode window, per minute.
    None when any process lacks two samples or a counter resets."""
    by_process = defaultdict(list)
    for row in rows:
        if row[column] != "":
            by_process[(row["pid"], row["creation_time"])].append(row)
    if not by_process or window_minutes <= 0:
        return None
    total = 0.0
    for process_rows in by_process.values():
        process_rows.sort(key=lambda r: float(r["timestamp_ms"]))
        if len(process_rows) < 2:
            return None
        values = [float(r[column]) for r in process_rows]
        if any(b < a for a, b in zip(values, values[1:])):
            return None
        delta = values[-1] - values[0]
        total += delta
    return total / window_minutes


def run_metrics(rows):
    runs = {}
    for row in rows:
        run = runs.setdefault(row["run_id"], {
            "session": row["session"], "arm": row["arm"],
            "scenario": row["scenario"], "cache": row["cache"],
            "block": int(float(row["block"])),
            "sweep_role": row["sweep_role"],
            "sweep_level_mb": row["sweep_level_mb"], "pressure": row["pressure"],
            "excluded": row["excluded"] == "1",
            "exclusion_reason": row["exclusion_reason"],
            "release_latency_ms": [], "residual_caps": 0, "returns": 0,
            "audio_glitches": 0, "track_skip_latency_ms": [],
            "actions": 0, "errors": 0, "_samples": [],
        })
        if row["excluded"] == "1":
            run["excluded"] = True
            run["exclusion_reason"] = row["exclusion_reason"]
        # Events count even in excluded runs: exclusion removes a run
        # from pairing, never from safety denominators.
        if row["event"] == "release":
            run["returns"] += 1
            if row["event_value_ms"]:
                run["release_latency_ms"].append(float(row["event_value_ms"]))
        elif row["event"] == "residual-cap":
            run["residual_caps"] += 1
        elif row["event"] == "audio-glitch":
            run["audio_glitches"] += 1
        elif row["event"] == "track-skip" and row["event_value_ms"]:
            run["track_skip_latency_ms"].append(float(row["event_value_ms"]))
        elif row["event"] in ("trim", "cap", "trim-and-cap"):
            run["actions"] += 1
        elif row["event"] == "error":
            run["errors"] += 1
        # Samples are kept for excluded runs too: pairing filters to
        # live runs, but witness overhead stays in guardrails.
        if row["phase"] == "episode" and row["pid"]:
            run["_samples"].append(row)

    for run in runs.values():
        samples = run.pop("_samples")
        spotify = [r for r in samples if r["process_name"] == "Spotify"]
        server = [r for r in samples if r["process_name"] == "MemorySentry"]
        compression = [r for r in samples
                       if r["process_name"] == "Memory Compression"]
        by_tick = defaultdict(float)
        tick_pids = defaultdict(set)
        for row in spotify:
            tick_pids[row["tick"]].add((row["pid"], row["creation_time"]))
            if row["private_ws_mb"]:
                by_tick[row["tick"]] += float(row["private_ws_mb"])
        pid_sets = list(tick_pids.values())
        complete_ticks = bool(pid_sets) and all(
            pids == pid_sets[0] for pids in pid_sets) and all(
            row["private_ws_mb"] for row in spotify)
        run["private_ws_mb"] = (statistics.median(by_tick.values())
                                if complete_ticks else None)
        role_ticks = defaultdict(float)
        for row in spotify:
            if run["sweep_role"] and row["role"] == run["sweep_role"] \
                    and row["private_ws_mb"]:
                role_ticks[row["tick"]] += float(row["private_ws_mb"])
        run["sweep_role_ws_mb"] = (statistics.median(role_ticks.values())
                                   if role_ticks and complete_ticks else None)
        stamps = [float(r["timestamp_ms"]) for r in spotify
                  if r["timestamp_ms"]]
        window = (max(stamps) - min(stamps)) / 60000 if len(stamps) >= 2 else 0
        run["episode_minutes"] = window or None
        ticks = sorted({float(r["timestamp_ms"]) for r in spotify})
        run["sampling_ok"] = len(ticks) >= 60 and all(
            b - a <= 5000 for a, b in zip(ticks, ticks[1:]))
        # Dose actually delivered: a sweep run counts only when every
        # sample of the swept role is capped at the declared level
        # (a tag limit beating the role limit shows up here), and a
        # B/C background episode only when something was capped.
        if run["sweep_role"]:
            swept = [r for r in spotify if r["role"] == run["sweep_role"]]
            run["dose_ok"] = bool(swept) and all(
                r["capped"] == "1" and r["cap_mb"]
                and float(r["cap_mb"]) == float(run["sweep_level_mb"])
                for r in swept) and all(
                r["capped"] == "1" for r in spotify)
        elif run["arm"] == "C":
            run["dose_ok"] = bool(spotify) and all(
                r["capped"] == "1" for r in spotify)
        elif run["arm"] == "B":
            # The frozen old product may cap a subset; its dose is
            # that something was capped, declared as such.
            run["dose_ok"] = any(r["capped"] == "1" for r in spotify)
        else:
            run["dose_ok"] = True
        def rate(group, column):
            if stamps:
                group = [r for r in group if r["timestamp_ms"]
                         and min(stamps) <= float(r["timestamp_ms"])
                         <= max(stamps)]
            return _delta_rate(group, column, window) if group else None
        run["tree_cpu_s_per_min"] = rate(spotify, "cpu_seconds")
        run["server_cpu_s_per_min"] = rate(server, "cpu_seconds")
        run["compression_cpu_s_per_min"] = rate(compression, "cpu_seconds")
        # Absent witness = zero only when it cannot exist: no server in
        # arm A, no compression process means compression is off.
        # Present but unmeasured stays missing.
        server_cpu = run["server_cpu_s_per_min"]
        if not server and run["arm"] == "A":
            server_cpu = 0.0
        compression_cpu = run["compression_cpu_s_per_min"]
        if not compression:
            compression_cpu = 0.0
        parts = [run["tree_cpu_s_per_min"], server_cpu, compression_cpu]
        run["induced_cpu_s_per_min"] = (sum(parts)
                                        if None not in parts else None)
        fault_parts = [rate(spotify, "page_faults"),
                       rate(server, "page_faults") if server else
                       (0.0 if run["arm"] == "A" else None),
                       rate(compression, "page_faults")
                       if compression else 0.0]
        run["page_faults_per_min"] = (sum(fault_parts)
                                      if None not in fault_parts else None)
        server_ticks = defaultdict(float)
        for row in server:
            if row["private_ws_mb"] and stamps and row["timestamp_ms"] \
                    and min(stamps) <= float(row["timestamp_ms"]) \
                    <= max(stamps):
                server_ticks[row["tick"]] += float(row["private_ws_mb"])
        run["server_private_ws_mb"] = (
            statistics.median(server_ticks.values()) if server_ticks else None)
        for name in ("release_latency_ms", "track_skip_latency_ms"):
            run[name] = (statistics.median(run[name]) if run[name] else None)
    return runs


METRICS = ("private_ws_mb", "induced_cpu_s_per_min", "page_faults_per_min",
           "track_skip_latency_ms")


def analyze(rows, synthetic=False, arms=ARMS):
    runs = run_metrics(rows)
    excluded = [{"run_id": run_id, "reason": run["exclusion_reason"]}
                for run_id, run in sorted(runs.items()) if run["excluded"]]
    live = {k: v for k, v in runs.items() if not v["excluded"]}

    cells = defaultdict(dict)
    excluded_cells = {(r["scenario"], r["cache"], r["block"])
                      for r in runs.values() if r["excluded"]
                      and not r["sweep_role"]}
    duplicate_cells = []
    for run in live.values():
        if run["sweep_role"]:
            continue
        cell = cells[(run["scenario"], run["cache"], run["block"])]
        if run["arm"] in cell:
            duplicate_cells.append({
                "scenario": run["scenario"], "cache": run["cache"],
                "block": run["block"], "duplicate_arm": run["arm"]})
        cell[run["arm"]] = run

    paired = defaultdict(lambda: defaultdict(list))
    incomplete = []
    for (scenario, cache, block), arms_present in sorted(cells.items()):
        missing = [arm for arm in arms if arm not in arms_present]
        if missing and (scenario, cache, block) not in excluded_cells:
            incomplete.append({"scenario": scenario, "cache": cache,
                               "block": block, "missing_arms": missing})
            continue
        if missing:
            continue  # replaced block: excluded whole, safety kept
        pressures = {r["pressure"] for a, r in arms_present.items()
                     if a != "A"}
        intended = "scarce" if scenario == "memory-pressure" else "normal"
        if pressures and pressures != {intended}:
            incomplete.append({"scenario": scenario, "cache": cache,
                               "block": block,
                               "wrong_pressure_stratum": sorted(pressures)})
            continue
        for metric in METRICS:
            if metric == "track_skip_latency_ms" and scenario != "track-skip":
                continue
            for left, right in (("C", "A"), ("B", "A"), ("C", "B")):
                if left not in arms or right not in arms:
                    continue
                a, b = arms_present[left][metric], arms_present[right][metric]
                if a is None or b is None:
                    incomplete.append({
                        "scenario": scenario, "cache": cache, "block": block,
                        "missing_metric": metric,
                        "contrast": f"{left}-{right}"})
                else:
                    paired[(scenario, cache, metric)][f"{left}-{right}"].append(a - b)

    for run in live.values():
        seconds = (run["episode_minutes"] or 0) * 60
        if seconds < 110 or (run["scenario"] != "soak" and seconds > 130) \
                or not run["sampling_ok"]:
            incomplete.append({"run_dose": run["scenario"],
                               "missing": "120 s episode window at 1 Hz"})
        if not run["dose_ok"]:
            incomplete.append({"run_dose": run["sweep_role"]
                               or run["scenario"],
                               "missing": "cap at the declared level"})
        if run["sweep_role"] == "Audio" \
                and run["track_skip_latency_ms"] is None:
            incomplete.append({"sweep_run": "Audio",
                               "level": run["sweep_level_mb"],
                               "missing": "track-skip latency"})
    sweep = defaultdict(lambda: defaultdict(list))
    sweep_counts = defaultdict(set)
    for run in live.values():
        if not run["sweep_role"]:
            continue
        key = (run["scenario"], run["pressure"], run["sweep_role"],
               run["sweep_level_mb"], run["cache"])
        sweep[key]  # dose-failed cell stays visible as incomplete
        if not run["dose_ok"]:
            continue
        sweep_counts[key].add(run["session"])
        for metric in METRICS + ("release_latency_ms", "sweep_role_ws_mb"):
            if run[metric] is not None:
                sweep[key][metric].append(run[metric])
        sweep[key]["residual_caps"].append(run["residual_caps"])
        sweep[key]["audio_glitches"].append(run["audio_glitches"])
        sweep[key]["returns"].append(run["returns"])
    for run in runs.values():
        if run["excluded"] and run["sweep_role"]:
            key = (run["scenario"], run["pressure"], run["sweep_role"],
                   run["sweep_level_mb"], run["cache"])
            sweep[key]["residual_caps"].append(run["residual_caps"])
            sweep[key]["audio_glitches"].append(run["audio_glitches"])
            sweep[key]["returns"].append(run["returns"])
    sweep_incomplete = [
        {"sweep": "|".join(key), "repetitions": len(sessions),
         "required": 3}
        for key, sessions in sorted(
            {**{k: set() for k in sweep}, **sweep_counts}.items())
        if len(sessions) < 3 and key[1] == (
            "scarce" if key[0] == "memory-pressure" else "normal")]
    for run in live.values():
        if run["sweep_role"] and (run["returns"] == 0 or any(
                run[m] is None for m in
                ("private_ws_mb", "sweep_role_ws_mb",
                 "induced_cpu_s_per_min", "page_faults_per_min"))):
            sweep_incomplete.append({
                "sweep_run": run["sweep_role"],
                "level": run["sweep_level_mb"],
                "missing": "metric or return"})

    for run in live.values():
        if run["arm"] in arms and run["arm"] in ("B", "C") \
                and not run["sweep_role"] \
                and run["returns"] == 0:
            incomplete.append({"scenario": run["scenario"],
                               "cache": run["cache"], "block": run["block"],
                               "missing_returns": run["arm"]})
    guardrails = {}
    for arm in ARMS:
        # Safety counts include excluded runs: a crash or glitch is a
        # guardrail outcome, never excluded out of its denominator.
        safety = [r for r in runs.values() if r["arm"] == arm]
        guardrails[arm] = {
            "runs": len(safety),
            "returns": sum(r["returns"] for r in safety),
            "residual_caps": sum(r["residual_caps"] for r in safety),
            "audio_glitches": sum(r["audio_glitches"] for r in safety),
            "actions_per_run": summarize([r["actions"] for r in safety]),
            "errors": sum(r["errors"] for r in safety),
            "release_latency_ms": summarize(
                [r["release_latency_ms"] for r in safety
                 if r["release_latency_ms"] is not None]),
            "server_private_ws_mb": summarize(
                [r["server_private_ws_mb"] for r in safety
                 if r["server_private_ws_mb"] is not None]),
        }

    return {
        "synthetic": synthetic,
        "runs": len(live),
        "excluded_runs": excluded,
        "incomplete": incomplete + duplicate_cells + sweep_incomplete,
        "paired_deltas": {
            f"{scenario}|{cache}|{metric}": {
                name: summarize(values)
                for name, values in sorted(contrasts.items())}
            for (scenario, cache, metric), contrasts in sorted(paired.items())
        },
        "floor_sweep": {
            "|".join(key): {
                metric: summarize(values)
                for metric, values in sorted(metrics.items())}
            for key, metrics in sorted(sweep.items())
        },
        "guardrails_by_arm": guardrails,
        "note": "Descriptive only. Thresholds freeze after the pilot, "
                "before any confirmatory run; none are baked in here.",
    }


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest="command", required=True)
    p = sub.add_parser("plan", help="print a counterbalanced schedule as CSV")
    p.add_argument("--blocks", type=int, required=True)
    p.add_argument("--seed", type=int, required=True)
    p.add_argument("--scenario", action="append", choices=SCENARIOS)
    p.add_argument("--cache", action="append", choices=CACHES)
    p.add_argument("--arms", choices=("ABC", "AC"), default="ABC",
                   help="AC for the pilot paired blocks")
    p = sub.add_parser("join-status",
                       help="fill role/tag/capped from a saved status payload")
    p.add_argument("csv")
    p.add_argument("status_json")
    p.add_argument("--run-id", required=True)
    for name in ("validate", "analyze"):
        p = sub.add_parser(name)
        p.add_argument("csv")
        if name == "analyze":
            p.add_argument("--arms", choices=("ABC", "AC"), default="ABC",
                           help="AC for the pilot paired blocks")
            p.add_argument("--require-complete", action="store_true",
                           help="exit 2 when a block or metric is missing")
            p.add_argument("--synthetic", action="store_true",
                           help="label the output as synthetic test data")
    args = parser.parse_args(argv)
    try:
        if args.command == "plan":
            if args.blocks < 1:
                parser.error("--blocks must be at least 1")
            cycle = 6 if args.arms == "ABC" else 2
            if args.blocks % cycle:
                parser.error(f"--blocks must be a multiple of {cycle} "
                             "for position balance")
            rows = plan(args.blocks, args.seed,
                        list(dict.fromkeys(args.scenario
                                           or ["playing-minimized"])),
                        list(dict.fromkeys(args.cache or ["warm"])),
                        arms=tuple(args.arms))
            writer = csv.DictWriter(sys.stdout, fieldnames=list(rows[0]))
            writer.writeheader()
            writer.writerows(rows)
            return 0
        if args.command == "join-status":
            # Raw read: episode rows are invalid until capped is known.
            with open(args.csv, newline="", encoding="utf-8-sig") as handle:
                reader = csv.DictReader(handle)
                if reader.fieldnames != COLUMNS:
                    raise ValueError("header must match the benchmark schema")
                rows = list(reader)
            try:
                status = json.loads(Path(args.status_json).read_text("utf-8"))
                # Binary stratum. Current payloads say scarce/normal/
                # plentiful; frozen rc.11 says low/normal/high for
                # availability, or none/low/medium/critical when its
                # pressure sample is missing. Its "low" is therefore
                # read as scarce availability, matching the enum path
                # that is set once the monitor has sampled pressure.
                pressure = {
                    "scarce": "scarce", "low": "scarce",
                    "medium": "scarce", "critical": "scarce",
                    "normal": "normal", "plentiful": "normal",
                    "high": "normal", "none": "normal",
                }.get(status["memory"]["pressureLevel"])
                if pressure is None:
                    raise ValueError(
                        f"pressureLevel {status['memory']['pressureLevel']!r}")
                targets = {}
                for t in status["memory"]["targets"]:
                    if t["role"] not in ROLES \
                            or not isinstance(t["capped"], bool) \
                            or not (t.get("limitMB") is None or (
                                isinstance(t["limitMB"], (int, float))
                                and not isinstance(t["limitMB"], bool)
                                and math.isfinite(t["limitMB"])
                                and 0 < t["limitMB"] <= 4096)) \
                            or not (t.get("subLabel") is None or isinstance(
                                t["subLabel"], str)):
                        raise ValueError(f"target {t!r}")
                    key = (str(t["pid"]), str(t["creation"]))
                    if key in targets:
                        raise ValueError(f"duplicate target {key}")
                    targets[key] = t
            except (KeyError, TypeError, ValueError,
                    json.JSONDecodeError) as error:
                raise ValueError(f"malformed status payload: {error}")
            if not any(r["run_id"] == args.run_id for r in rows):
                raise ValueError(f"run_id {args.run_id} not in CSV")
            for row in rows:
                if row["run_id"] != args.run_id:
                    continue
                row["pressure"] = pressure
                target = targets.get((row["pid"], row["creation_time"]))
                if target and row["process_name"] == "Spotify" \
                        and row["phase"] == "episode":
                    row["role"] = target["role"]
                    row["tag"] = target.get("subLabel") or ""
                    row["capped"] = "1" if target["capped"] else "0"
                    row["cap_mb"] = ("" if target.get("limitMB") is None
                                     else str(target["limitMB"]))
            unmatched = [r["pid"] for r in rows
                         if r["run_id"] == args.run_id
                         and r["process_name"] == "Spotify"
                         and r["phase"] == "episode"
                         and (r["pid"], r["creation_time"]) not in targets]
            if unmatched:
                raise ValueError(
                    f"no status target for Spotify pids {sorted(set(unmatched))}")
            writer = csv.DictWriter(sys.stdout, fieldnames=COLUMNS)
            writer.writeheader()
            writer.writerows(rows)
            return 0
        rows = read_rows(args.csv)
        if args.command == "validate":
            print(f"ok: {len(rows)} rows")
            return 0
        result = analyze(rows, synthetic=args.synthetic,
                         arms=tuple(args.arms))
        print(json.dumps(result, indent=2, sort_keys=True))
        if args.require_complete and result["incomplete"]:
            print("inconclusive: incomplete blocks or metrics",
                  file=sys.stderr)
            return 2
        return 0
    except (OSError, ValueError) as error:
        print(f"error: {error}", file=sys.stderr)
        return 2


if __name__ == "__main__":
    raise SystemExit(main())
