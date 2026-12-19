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
    "floor-sweep",
)
PHASES = ("baseline", "episode", "return", "washout")
EVENTS = ("", "trim", "cap", "trim-and-cap", "release", "residual-cap",
          "audio-glitch", "track-skip", "error")
COLUMNS = [
    "run_id", "session", "timestamp_ms", "tick", "arm", "scenario",
    "cache", "block", "sequence", "phase", "pid", "creation_time",
    "process_name", "role", "tag", "sweep_role", "sweep_level_mb",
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


def plan(blocks, seed, scenarios, caches):
    """Williams-balanced arm order (all 6 permutations cycle, shuffled by
    the recorded seed), cells interleaved so scenario/cache do not align
    with time. B/C install swaps happen between sessions; the schedule
    records the session each arm belongs to."""
    rng = random.Random(seed)
    orders = list(itertools.permutations(ARMS))
    rng.shuffle(orders)
    cells = [(s, c) for s in scenarios for c in caches]
    rows = []
    for block in range(1, blocks + 1):
        for scenario, cache in cells:
            order = orders[(block - 1) % len(orders)]
            for sequence, arm in enumerate(order, 1):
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
    for number, row in enumerate(rows, 2):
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


def summarize(values, seed=0):
    if not values:
        return None
    result = {
        "n": len(values), "median": statistics.median(values),
        "iqr": quantile(values, 0.75) - quantile(values, 0.25),
        "p95": quantile(values, 0.95),
        "min": min(values), "max": max(values),
    }
    if len(values) >= 3:  # deterministic bootstrap CI for the median
        rng = random.Random(seed)
        medians = sorted(
            statistics.median(rng.choices(values, k=len(values)))
            for _ in range(2000))
        result["median_ci95"] = [quantile(medians, 0.025),
                                 quantile(medians, 0.975)]
    return result


def _delta_rate(rows, column):
    """Per-minute delta of a cumulative counter, first to last sample.
    None when any process lacks two samples: partial totals are not
    comparable to complete ones."""
    by_process = defaultdict(list)
    for row in rows:
        if row[column] != "":
            by_process[(row["pid"], row["creation_time"])].append(row)
    if not by_process:
        return None
    total = 0.0
    for process_rows in by_process.values():
        process_rows.sort(key=lambda r: float(r["timestamp_ms"]))
        if len(process_rows) < 2:
            return None
        first, last = process_rows[0], process_rows[-1]
        minutes = (float(last["timestamp_ms"])
                   - float(first["timestamp_ms"])) / 60000
        if minutes <= 0:
            return None
        delta = float(last[column]) - float(first[column])
        if delta < 0:  # counter reset or wrap: not a measurement
            return None
        total += delta / minutes
    return total


def run_metrics(rows):
    runs = {}
    for row in rows:
        run = runs.setdefault(row["run_id"], {
            "session": row["session"], "arm": row["arm"],
            "scenario": row["scenario"], "cache": row["cache"],
            "block": int(float(row["block"])),
            "sweep_role": row["sweep_role"],
            "sweep_level_mb": row["sweep_level_mb"],
            "excluded": row["excluded"] == "1",
            "exclusion_reason": row["exclusion_reason"],
            "release_latency_ms": [], "residual_caps": 0, "returns": 0,
            "audio_glitches": 0, "track_skip_latency_ms": [],
            "actions": 0, "errors": 0, "_samples": [],
        })
        if row["excluded"] == "1":
            run["excluded"] = True
            run["exclusion_reason"] = row["exclusion_reason"]
            continue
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
        if row["phase"] == "episode" and row["pid"]:
            run["_samples"].append(row)

    for run in runs.values():
        samples = run.pop("_samples")
        spotify = [r for r in samples if r["process_name"] == "Spotify"]
        server = [r for r in samples if r["process_name"] == "MemorySentry"]
        compression = [r for r in samples
                       if r["process_name"] == "Memory Compression"]
        by_tick = defaultdict(float)
        ticks_seen = defaultdict(set)
        for row in spotify:
            if row["private_ws_mb"]:
                by_tick[row["tick"]] += float(row["private_ws_mb"])
                ticks_seen[row["tick"]].add(row["pid"])
        run["private_ws_mb"] = (statistics.median(by_tick.values())
                                if by_tick else None)
        run["tree_cpu_s_per_min"] = _delta_rate(spotify, "cpu_seconds")
        run["server_cpu_s_per_min"] = _delta_rate(server, "cpu_seconds")
        run["compression_cpu_s_per_min"] = _delta_rate(
            compression, "cpu_seconds")
        parts = [run["tree_cpu_s_per_min"], run["server_cpu_s_per_min"],
                 run["compression_cpu_s_per_min"]]
        # Arm A has no server/compression witness requirement: absent
        # witness counts as zero only when the arm cannot have one.
        # No Memory Compression process means compression is off: zero.
        # A missing server in B/C stays missing; in A it cannot exist.
        parts[2] = parts[2] or 0.0
        if run["arm"] == "A":
            parts[1] = parts[1] or 0.0
        run["induced_cpu_s_per_min"] = (sum(parts)
                                        if None not in parts else None)
        run["page_faults_per_min"] = _delta_rate(spotify, "page_faults")
        server_ticks = defaultdict(float)
        for row in server:
            if row["private_ws_mb"]:
                server_ticks[row["tick"]] += float(row["private_ws_mb"])
        run["server_private_ws_mb"] = (
            statistics.median(server_ticks.values()) if server_ticks else None)
        for name in ("release_latency_ms", "track_skip_latency_ms"):
            run[name] = (statistics.median(run[name]) if run[name] else None)
    return runs


METRICS = ("private_ws_mb", "induced_cpu_s_per_min", "page_faults_per_min",
           "track_skip_latency_ms")


def analyze(rows, synthetic=False):
    runs = run_metrics(rows)
    excluded = [{"run_id": run_id, "reason": run["exclusion_reason"]}
                for run_id, run in sorted(runs.items()) if run["excluded"]]
    live = {k: v for k, v in runs.items() if not v["excluded"]}

    cells = defaultdict(dict)
    for run in live.values():
        if run["scenario"] == "floor-sweep":
            continue
        cells[(run["scenario"], run["cache"], run["block"])][run["arm"]] = run

    paired = defaultdict(lambda: defaultdict(list))
    incomplete = []
    for (scenario, cache, block), arms in sorted(cells.items()):
        missing = [arm for arm in ARMS if arm not in arms]
        if missing:
            incomplete.append({"scenario": scenario, "cache": cache,
                               "block": block, "missing_arms": missing})
            continue
        for metric in METRICS:
            if metric == "track_skip_latency_ms" and scenario != "track-skip":
                continue
            for left, right in (("C", "A"), ("B", "A"), ("C", "B")):
                a, b = arms[left][metric], arms[right][metric]
                if a is None or b is None:
                    incomplete.append({
                        "scenario": scenario, "cache": cache, "block": block,
                        "missing_metric": metric,
                        "contrast": f"{left}-{right}"})
                else:
                    paired[(scenario, cache, metric)][f"{left}-{right}"].append(a - b)

    sweep = defaultdict(lambda: defaultdict(list))
    for run in live.values():
        if run["scenario"] != "floor-sweep":
            continue
        key = (run["sweep_role"], run["sweep_level_mb"], run["cache"])
        for metric in METRICS + ("release_latency_ms",):
            if run[metric] is not None:
                sweep[key][metric].append(run[metric])
        sweep[key]["residual_caps"].append(run["residual_caps"])
        sweep[key]["audio_glitches"].append(run["audio_glitches"])

    guardrails = {}
    for arm in ARMS:
        arm_runs = [r for r in live.values() if r["arm"] == arm]
        guardrails[arm] = {
            "runs": len(arm_runs),
            "returns": sum(r["returns"] for r in arm_runs),
            "residual_caps": sum(r["residual_caps"] for r in arm_runs),
            "audio_glitches": sum(r["audio_glitches"] for r in arm_runs),
            "actions_per_run": summarize([r["actions"] for r in arm_runs]),
            "errors": sum(r["errors"] for r in arm_runs),
            "release_latency_ms": summarize(
                [r["release_latency_ms"] for r in arm_runs
                 if r["release_latency_ms"] is not None]),
            "server_private_ws_mb": summarize(
                [r["server_private_ws_mb"] for r in arm_runs
                 if r["server_private_ws_mb"] is not None]),
        }

    return {
        "synthetic": synthetic,
        "runs": len(live),
        "excluded_runs": excluded,
        "incomplete": incomplete,
        "paired_deltas": {
            f"{scenario}|{cache}|{metric}": {
                name: summarize(values)
                for name, values in sorted(contrasts.items())}
            for (scenario, cache, metric), contrasts in sorted(paired.items())
        },
        "floor_sweep": {
            f"{role}|{level}|{cache}": {
                metric: summarize(values)
                for metric, values in sorted(metrics.items())}
            for (role, level, cache), metrics in sorted(sweep.items())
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
    for name in ("validate", "analyze"):
        p = sub.add_parser(name)
        p.add_argument("csv")
        if name == "analyze":
            p.add_argument("--require-complete", action="store_true",
                           help="exit 2 when a block or metric is missing")
            p.add_argument("--synthetic", action="store_true",
                           help="label the output as synthetic test data")
    args = parser.parse_args(argv)
    try:
        if args.command == "plan":
            if args.blocks < 1:
                parser.error("--blocks must be at least 1")
            rows = plan(args.blocks, args.seed,
                        args.scenario or [s for s in SCENARIOS
                                          if s != "floor-sweep"],
                        args.cache or list(CACHES))
            writer = csv.DictWriter(sys.stdout, fieldnames=list(rows[0]))
            writer.writeheader()
            writer.writerows(rows)
            return 0
        rows = read_rows(args.csv)
        if args.command == "validate":
            print(f"ok: {len(rows)} rows")
            return 0
        result = analyze(rows, synthetic=args.synthetic)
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
