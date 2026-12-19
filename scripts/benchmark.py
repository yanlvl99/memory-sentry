#!/usr/bin/env python3
"""Plan, validate and analyze Memory Sentry benchmark CSV files.

Stdlib only. This tool never switches arms, installs anything or talks to
Spotify: collection on Windows is scripts/benchmark-collect.ps1, and the
operator follows docs/BENCHMARKING.md. Synthetic fixtures under
scripts/fixtures/ exist only to test this code; they are not results.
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
    "paused-minimized",
    "playing-minimized",
    "playing-visible-unfocused",
    "return-to-focus",
    "memory-pressure",
    "track-skip",
    "soak",
)
COLUMNS = [
    "timestamp_ms", "arm", "scenario", "cache", "block", "sequence",
    "phase", "pid", "role", "tag", "private_ws_mb", "working_set_mb",
    "commit_mb", "cpu_seconds", "page_faults", "capped", "cap_mb",
    "available_mb", "pages_input_per_sec", "page_reads_per_sec",
    "event", "event_value_ms", "excluded", "exclusion_reason",
]
NUMERIC = {
    "timestamp_ms", "block", "sequence", "pid", "private_ws_mb",
    "working_set_mb", "commit_mb", "cpu_seconds", "page_faults", "cap_mb",
    "available_mb", "pages_input_per_sec", "page_reads_per_sec",
    "event_value_ms",
}


def plan(blocks, seed, scenarios, caches):
    """Counterbalanced arm order: every block is a permutation of A/B/C,
    shuffled by the recorded seed; cache strata stay separate."""
    rng = random.Random(seed)
    orders = list(itertools.permutations(ARMS))
    rows = []
    for scenario in scenarios:
        for cache in caches:
            for block in range(1, blocks + 1):
                order = orders[rng.randrange(len(orders))]
                for sequence, arm in enumerate(order, 1):
                    rows.append({
                        "scenario": scenario, "cache": cache,
                        "block": block, "sequence": sequence, "arm": arm,
                        "washout_before": "release-confirmed+foreground+settle",
                    })
    return rows


def read_rows(path):
    with open(path, newline="", encoding="utf-8") as handle:
        reader = csv.DictReader(handle)
        if reader.fieldnames != COLUMNS:
            raise ValueError(
                f"header must be exactly: {','.join(COLUMNS)}")
        rows = list(reader)
    for number, row in enumerate(rows, 2):
        if row["arm"] not in ARMS:
            raise ValueError(f"line {number}: arm must be one of {ARMS}")
        if row["cache"] not in CACHES:
            raise ValueError(f"line {number}: cache must be one of {CACHES}")
        if row["scenario"] not in SCENARIOS:
            raise ValueError(f"line {number}: unknown scenario")
        if row["excluded"] not in ("", "0", "1"):
            raise ValueError(f"line {number}: excluded must be 0 or 1")
        if row["excluded"] == "1" and not row["exclusion_reason"]:
            raise ValueError(f"line {number}: exclusion needs a reason")
        for column in NUMERIC:
            if row[column] != "":
                try:
                    value = float(row[column])
                except ValueError:
                    raise ValueError(
                        f"line {number}: {column} is not numeric") from None
                if not math.isfinite(value):
                    raise ValueError(f"line {number}: {column} is not finite")
    return rows


def quantile(values, q):
    ordered = sorted(values)
    index = min(len(ordered) - 1, math.ceil(q * len(ordered)) - 1)
    return ordered[max(0, index)]


def summarize(values):
    if not values:
        return None
    return {
        "n": len(values),
        "median": statistics.median(values),
        "iqr": quantile(values, 0.75) - quantile(values, 0.25),
        "p95": quantile(values, 0.95),
        "min": min(values),
        "max": max(values),
    }


def run_metrics(rows):
    """One metric set per (scenario, cache, block, arm) run."""
    runs = {}
    samples = defaultdict(list)
    for row in rows:
        if row["excluded"] == "1":
            continue
        key = (row["scenario"], row["cache"], int(float(row["block"])),
               row["arm"])
        run = runs.setdefault(key, {
            "release_latency_ms": [], "residual_caps": 0,
            "audio_glitches": 0, "track_skip_latency_ms": [],
            "actions": 0,
        })
        if row["event"] == "release":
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
        if row["phase"] == "episode" and row["pid"]:
            samples[key].append(row)

    for key, run in runs.items():
        by_time = defaultdict(float)
        by_process = defaultdict(list)
        for row in samples.get(key, []):
            if row["private_ws_mb"]:
                by_time[row["timestamp_ms"]] += float(row["private_ws_mb"])
            by_process[(row["pid"], row["role"])].append(row)
        run["private_ws_mb"] = (statistics.median(by_time.values())
                                if by_time else None)
        cpu = faults = 0.0
        seen = False
        for process_rows in by_process.values():
            for column, total in (("cpu_seconds", "cpu"),
                                  ("page_faults", "faults")):
                values = [float(r[column]) for r in process_rows
                           if r[column] != ""]
                if len(values) >= 2:
                    seen = True
                    if total == "cpu":
                        cpu += max(values) - min(values)
                    else:
                        faults += max(values) - min(values)
        run["cpu_seconds"] = cpu if seen else None
        run["page_faults"] = faults if seen else None
        for name in ("release_latency_ms", "track_skip_latency_ms"):
            run[name] = (statistics.median(run[name]) if run[name] else None)
    return runs


def analyze(rows):
    runs = run_metrics(rows)
    cells = defaultdict(dict)
    for (scenario, cache, block, arm), metrics in runs.items():
        cells[(scenario, cache, block)][arm] = metrics

    paired = defaultdict(lambda: defaultdict(list))
    incomplete = []
    for (scenario, cache, block), arms in sorted(cells.items()):
        if set(arms) != set(ARMS):
            incomplete.append(
                {"scenario": scenario, "cache": cache, "block": block,
                 "arms_present": sorted(arms)})
            continue
        for metric in ("private_ws_mb", "cpu_seconds", "page_faults",
                       "release_latency_ms", "track_skip_latency_ms"):
            for left, right in (("C", "A"), ("B", "A"), ("C", "B")):
                a, b = arms[left][metric], arms[right][metric]
                if a is not None and b is not None:
                    paired[(scenario, cache, metric)][f"{left}-{right}"].append(a - b)

    result = {
        "runs": len(runs),
        "incomplete_blocks": incomplete,
        "paired_deltas": {},
        "guardrails": {
            "residual_caps_total": sum(r["residual_caps"] for r in runs.values()),
            "audio_glitches_total": sum(r["audio_glitches"] for r in runs.values()),
            "actions_per_run": summarize([r["actions"] for r in runs.values()]),
        },
        "note": "Descriptive only. Thresholds are frozen after the pilot, "
                "before any confirmatory run; none are baked into this tool.",
    }
    for (scenario, cache, metric), contrasts in sorted(paired.items()):
        result["paired_deltas"][f"{scenario}|{cache}|{metric}"] = {
            name: summarize(values) for name, values in sorted(contrasts.items())
        }
    return result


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
                           help="exit 2 when any block lacks an arm")

    p = sub.add_parser("self-test", help="analyze the synthetic fixture")
    p.add_argument("--fixture", default=str(
        Path(__file__).parent / "fixtures" / "benchmark-synthetic.csv"))

    args = parser.parse_args(argv)
    try:
        if args.command == "plan":
            if args.blocks < 1:
                parser.error("--blocks must be at least 1")
            rows = plan(args.blocks, args.seed,
                        args.scenario or list(SCENARIOS),
                        args.cache or list(CACHES))
            writer = csv.DictWriter(sys.stdout, fieldnames=list(rows[0]))
            writer.writeheader()
            writer.writerows(rows)
            return 0
        path = args.fixture if args.command == "self-test" else args.csv
        rows = read_rows(path)
        if args.command == "validate":
            print(f"ok: {len(rows)} rows")
            return 0
        result = analyze(rows)
        print(json.dumps(result, indent=2, sort_keys=True))
        if getattr(args, "require_complete", False) and result["incomplete_blocks"]:
            print("inconclusive: incomplete blocks", file=sys.stderr)
            return 2
        return 0
    except (OSError, ValueError) as error:
        print(f"error: {error}", file=sys.stderr)
        return 2


if __name__ == "__main__":
    raise SystemExit(main())
