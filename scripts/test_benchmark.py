import unittest
from pathlib import Path

from benchmark import analyze, plan, read_rows

FIXTURE = Path(__file__).parent / "fixtures" / "benchmark-synthetic.csv"


class BenchmarkTest(unittest.TestCase):
    def test_plan_balances_arm_positions(self):
        rows = plan(6, seed=42, scenarios=["playing-minimized"],
                    caches=["warm"])
        orders = [tuple(r["arm"] for r in rows if r["block"] == block)
                  for block in range(1, 7)]
        self.assertEqual(len(set(orders)), 6)
        for position in range(3):
            for arm in "ABC":
                self.assertEqual(
                    sum(order[position] == arm for order in orders), 2)

    def test_tree_sum_excludes_witnesses(self):
        result = analyze(read_rows(FIXTURE), synthetic=True)
        self.assertTrue(result["synthetic"])
        delta = result["paired_deltas"][
            "playing-minimized|warm|private_ws_mb"]
        self.assertEqual(delta["C-A"]["median"], -40.0)
        self.assertEqual(delta["B-A"]["median"], -20.0)
        self.assertEqual(delta["C-B"]["median"], -20.0)
        self.assertEqual(
            result["guardrails_by_arm"]["C"]["server_private_ws_mb"]
            ["median"], 30.0)
        self.assertEqual(result["incomplete"], [])

    def test_incomplete_and_excluded_are_reported(self):
        rows = read_rows(FIXTURE)
        rows = [r for r in rows
                if not (r["block"] == "1" and r["arm"] == "B")]
        for row in rows:
            if row["run_id"] == "r2A":
                row["excluded"] = "1"
                row["exclusion_reason"] = "synthetic exclusion"
        result = analyze(rows)
        self.assertTrue(result["incomplete"])
        self.assertEqual(result["excluded_runs"],
                         [{"run_id": "r2A", "reason": "synthetic exclusion"}])

    def test_validate_rejects_unknown_event_and_capped_baseline(self):
        import csv
        import tempfile
        from benchmark import COLUMNS
        rows = read_rows(FIXTURE)
        rows[0]["capped"] = "1"  # arm A capped is not a baseline
        with tempfile.NamedTemporaryFile(
                "w", newline="", suffix=".csv", delete=False) as handle:
            writer = csv.DictWriter(handle, fieldnames=COLUMNS)
            writer.writeheader()
            writer.writerows(rows)
            path = handle.name
        with self.assertRaises(ValueError):
            read_rows(path)



class GuardrailTest(unittest.TestCase):
    def test_guardrails_and_server_cpu_are_counted(self):
        rows = read_rows(FIXTURE)
        for row in rows:
            if row["run_id"] == "r1C" and row["event"] == "release":
                row["event"] = "residual-cap"
                row["event_value_ms"] = ""
        result = analyze(rows)
        self.assertEqual(result["guardrails_by_arm"]["C"]["residual_caps"], 1)
        self.assertEqual(result["guardrails_by_arm"]["C"]["returns"], 2)
        cpu = result["paired_deltas"][
            "playing-minimized|warm|induced_cpu_s_per_min"]["C-A"]
        # Tree 2 s/min both arms; server adds 0.5 s/min in C only.
        self.assertEqual(cpu["median"], 0.5)

    def test_partial_tick_is_missing_not_savings(self):
        rows = [r for r in read_rows(FIXTURE)
                if not (r["run_id"] == "r1C" and r["pid"] == "11"
                        and r["tick"] == "1")]
        result = analyze(rows)
        self.assertTrue(any(
            item.get("missing_metric") == "private_ws_mb"
            for item in result["incomplete"]))

    def test_duplicate_cell_is_incomplete(self):
        rows = read_rows(FIXTURE)
        clone = [dict(r, run_id="r1C-copy") for r in rows
                 if r["run_id"] == "r1C"]
        result = analyze(rows + clone)
        self.assertTrue(any("duplicate_arm" in item
                            for item in result["incomplete"]))


class CollectorSchemaTest(unittest.TestCase):
    def test_collector_header_matches_schema(self):
        import re
        from benchmark import COLUMNS
        text = (Path(__file__).parent / "benchmark-collect.ps1").read_text()
        header = re.search(r"\$columns = '([^']+)'", text).group(1)
        self.assertEqual(header.split(","), COLUMNS)

    def test_collector_saves_status_without_exposing_token(self):
        text = (Path(__file__).parent / "benchmark-collect.ps1").read_text()
        for required in (
                "[string]$SettingsPath = ''",
                "'MemorySentryForSpicetify', 'SpicetifyMemorySentry'",
                '"http://127.0.0.1:$port/api/status"',
                "$request.Proxy = $null",
                "$request.AllowAutoRedirect = $false",
                "Save-StatusSnapshot $resolvedSettings $statusStart",
                "Save-StatusSnapshot $resolvedSettings $statusEnd",
                "if ($Arm -ne 'A') {"):
            self.assertIn(required, text)
        self.assertNotIn("Write-Host $token", text)
        self.assertNotIn("Write-Output $token", text)
        self.assertNotIn("$token,", text.split("$row = @(", 1)[1])

    def test_collector_numbers_are_culture_invariant(self):
        # pt-BR writes 108,9375 for a double; in a comma CSV that is
        # an extra field. Every numeric cell must go through the
        # invariant formatter, never bare interpolation.
        text = (Path(__file__).parent / "benchmark-collect.ps1").read_text()
        self.assertIn("[Globalization.CultureInfo]::InvariantCulture", text)
        row = text.split("$row = @(", 1)[1].split(") -join ','", 1)[0]
        # The whole 32-cell sequence, in column order: swapping,
        # dropping or adding a cell must fail, not just unwrapping.
        self.assertEqual(" ".join(row.split()), (
            "$RunId, $Session, (Format-InvariantNumber $timestamp), "
            "(Format-InvariantNumber $tick), $Arm, $Scenario, $Cache, "
            "(Format-InvariantNumber $Block), "
            "(Format-InvariantNumber $Sequence), $Phase, "
            "(Format-InvariantNumber $target.Entry.ProcessId), "
            "(Format-InvariantNumber $creation), $target.Name, '', '', "
            "$SweepRole, $(if ($SweepLevelMb) { "
            "Format-InvariantNumber $SweepLevelMb } else { '' }), '', "
            "(Format-InvariantNumber $privateWs), "
            "(Format-InvariantNumber ($process.WorkingSet64 / 1MB)), "
            "(Format-InvariantNumber ($process.PrivateMemorySize64 / 1MB)), "
            "(Format-InvariantNumber $cpuSeconds), "
            "(Format-InvariantNumber $target.Entry.PageFaults), "
            "(Format-InvariantNumber $capped), '', "
            "(Format-InvariantNumber $memory.AvailableMBytes), "
            "(Format-InvariantNumber $memory.PagesInputPersec), "
            "(Format-InvariantNumber $memory.PageReadsPersec), "
            "'', '', (Format-InvariantNumber 0), ''"))
        # Sources feeding the cells, each assigned exactly once.
        for assignment in (
                "$process = Get-Process -Id $target.Entry.ProcessId "
                "-ErrorAction Stop",
                "Win32_PerfFormattedData_PerfProc_Process",
                "$perfByPid[[int]$instance.IDProcess] = $instance",
                "$perf = $perfByPid[[int]$target.Entry.ProcessId]",
                "$privateWs = if ($perf -and "
                "$null -ne $perf.WorkingSetPrivate)",
                "$perf.WorkingSetPrivate / 1MB } else { '' }",
                "$creation = ''",
                "$creation = try { $process.StartTime.ToFileTimeUtc() }",
                "if ($target.Entry.CreationDate)",
                "$target.Entry.CreationDate.ToFileTimeUtc()",
                "$capped = if ($Arm -eq 'A' -and "
                "$target.Name -eq 'Spotify') { 0 } else { '' }",
                "if (-not $still) { continue }",
                "if (-not $creation) { throw }",
                "$stillCreation = try { $still.StartTime.ToFileTimeUtc() }",
                "if ([Math]::Abs($stillCreation - $creation) -le 10) "
                "{ throw }",
                "$still = Get-Process -Id $target.Entry.ProcessId `\n"
                "          -ErrorAction SilentlyContinue",
                "catch { throw 'Target process is running but "
                "unreadable.' }",
                "if ([bool]$SweepRole -ne [bool]$SweepLevelMb) { "
                "throw 'Sweep role and level come together.' }",
                "if ($Arm -ne 'C') { throw 'Floor sweep runs on arm C "
                "only.' }",
                "if ($SweepLevelMb -notin $sweepLevels[$SweepRole]) { "
                "throw 'Sweep level is not a candidate for the role.' }",
                "if ($Scenario -notin @('playing-minimized', "
                "'paused-minimized', 'memory-pressure')) { throw 'Sweep "
                "scenario must be a sweep scenario.' }",
                "if ($Cache -ne 'warm') { throw 'Sweep runs warm cache "
                "only.' }",
                "if ($privateWs -is [string]) { throw 'Target private "
                "working set is unreadable.' }",
                "if (-not $creation) { throw 'Target creation time "
                "is unreadable.' }",
                "$cpuSeconds = Get-CpuSeconds $target.Entry $process",
                "if ($null -eq $cpuSeconds) {",
                "throw 'Target CPU time is unreadable; run elevated.'",
                "function Get-CpuSeconds($entry, $process) {",
                "if ($null -ne $process.TotalProcessorTime) {",
                "$entry.KernelModeTime",
                "$entry.UserModeTime) / 10000000",
                "Get-CpuSeconds $compressionEntry $compression",
                "if ($null -eq $compressionCpu -or",
                "return $null",
                "throw 'Memory Compression CPU counters unreadable; "
                "run elevated.'",
                "$target.Entry.CreationDate.ToFileTimeUtc()) -gt 10) { "
                "continue"):
            self.assertIn(" ".join(assignment.split()), " ".join(text.split()))
        self.assertEqual(text.count("$privateWs ="), 1)
        self.assertEqual(text.count("$creation = try"), 1)
        # The collector's sweep table must match the analyzer's.
        import re
        from benchmark import SWEEP_LEVELS
        table = text.split("$sweepLevels = @{", 1)[1].split("}", 1)[0]
        parsed = {role: tuple(int(n) for n in levels.split(","))
                  for role, levels in re.findall(
                      r"(\w+) = @\(([\d, ]+)\)", table)}
        self.assertEqual(parsed, SWEEP_LEVELS)


class IntegrityTest(unittest.TestCase):
    def _write(self, rows):
        import csv
        import tempfile
        from benchmark import COLUMNS
        handle = tempfile.NamedTemporaryFile(
            "w", newline="", suffix=".csv", delete=False)
        writer = csv.DictWriter(handle, fieldnames=COLUMNS)
        writer.writeheader()
        writer.writerows(rows)
        handle.close()
        return handle.name

    def test_duplicate_event_and_bogus_sweep_rejected(self):
        rows = read_rows(FIXTURE)
        event = next(r for r in rows if r["event"] == "release")
        with self.assertRaises(ValueError):
            read_rows(self._write(rows + [dict(event)]))
        rows = read_rows(FIXTURE)
        for row in rows:
            if row["run_id"] == "r1C":
                row["sweep_role"] = "Bogus"
                row["sweep_level_mb"] = "999"
        with self.assertRaises(ValueError):
            read_rows(self._write(rows))

    def test_sweep_level_pressure_and_role_are_exact(self):
        def mutated(**changes):
            rows = read_rows(FIXTURE)
            for row in rows:
                if row["run_id"] == "r1C":
                    row.update(sweep_role="Main", sweep_level_mb="32")
                    row.update(changes)
            return rows
        read_rows(self._write(mutated()))  # candidate level validates
        # Scarce outside the pressure scenario is its own stratum
        # cell, recorded, never deleted and never counted as normal.
        read_rows(self._write(mutated(pressure="scarce")))
        for changes in ({"sweep_level_mb": "20"},   # not a candidate
                        {"pressure": ""},           # unjoined stratum
                        {"role": "Bogus"}):
            with self.assertRaises(ValueError):
                read_rows(self._write(mutated(**changes)))

    def test_join_overwrites_labels_and_rejects_unmatched(self):
        import io
        import json
        import tempfile
        from contextlib import redirect_stderr, redirect_stdout
        from benchmark import main
        status = {"memory": {"pressureLevel": "normal", "targets": [
            {"pid": 10, "creation": 1, "role": "Renderer",
             "subLabel": "#3", "capped": True, "limitMB": 32},
            {"pid": 11, "creation": 1, "role": "Utility",
             "subLabel": "network", "capped": True, "limitMB": 8}]}}
        with tempfile.NamedTemporaryFile(
                "w", suffix=".json", delete=False) as handle:
            json.dump(status, handle)
            status_path = handle.name
        def join(rows):
            out = io.StringIO()
            with redirect_stdout(out), redirect_stderr(io.StringIO()):
                code = main(["join-status", self._write(rows), status_path,
                             "--run-id", "r1C"])
            return code, out.getvalue()
        rows = read_rows(FIXTURE)
        for row in rows:
            if row["run_id"] == "r1C" and row["process_name"] == "Spotify":
                row.update(role="Bogus", cap_mb="999")
        code, joined = join(rows)
        self.assertEqual(code, 0)
        self.assertNotIn("Bogus", joined)
        self.assertIn("Renderer,#3", joined)
        # Frozen rc.11 pressure words join to the same binary stratum.
        for label, expected in (("low", "scarce"), ("medium", "scarce"),
                                ("critical", "scarce"), ("high", "normal"),
                                ("none", "normal"), ("plentiful", "normal")):
            status["memory"]["pressureLevel"] = label
            Path(status_path).write_text(json.dumps(status))
            code, joined = join(read_rows(FIXTURE))
            self.assertEqual(code, 0, label)
            self.assertIn(f",{expected},", joined)
        for row in rows:  # prefilled label, creation no target matches
            if row["run_id"] == "r1C" and row["pid"] == "10":
                row["creation_time"] = "2"
        self.assertEqual(join(rows)[0], 2)

    def test_dose_window_and_sessions_gate_completeness(self):
        rows = read_rows(FIXTURE)
        sweep = []
        for i in range(3):  # same session, never capped at the level
            sweep += [dict(r, run_id=f"s{i}", sweep_role="Renderer",
                           sweep_level_mb="16", capped="0", cap_mb="")
                      for r in rows if r["run_id"] == "r1C"]
        result = analyze(sweep)
        self.assertTrue(any("cap at the declared level" in str(i)
                            for i in result["incomplete"]))
        # Dose-failed runs count no repetition and enter no metric.
        self.assertTrue(any(i.get("repetitions") == 0
                            for i in result["incomplete"]))
        cell = result["floor_sweep"][
            "playing-minimized|normal|Renderer|16|warm"]
        self.assertNotIn("private_ws_mb", cell)
        rows = read_rows(FIXTURE)
        for row in rows:  # compress every episode to one second
            if row["timestamp_ms"] not in ("0", ""):
                row["timestamp_ms"] = "1000"
        result = analyze(rows)
        self.assertTrue(any("120 s episode window" in str(i)
                            for i in result["incomplete"]))

    def test_bogus_payload_and_unclassified_bc_rejected(self):
        import io
        import json
        import tempfile
        from contextlib import redirect_stderr, redirect_stdout
        from benchmark import main
        rows = read_rows(FIXTURE)
        for payload in (
                {"pressureLevel": "banana", "targets": []},
                {"pressureLevel": "normal", "targets": [
                    {"pid": 10, "creation": 1, "role": "Renderer",
                     "capped": "false", "limitMB": 32}]},
                {"pressureLevel": "normal", "targets": [
                    {"pid": 10, "creation": 1, "role": "Renderer",
                     "capped": True, "limitMB": 32},
                    {"pid": 10, "creation": 1, "role": "Main",
                     "capped": False, "limitMB": None}]}):
            with tempfile.NamedTemporaryFile(
                    "w", suffix=".json", delete=False) as handle:
                json.dump({"memory": payload}, handle)
                path = handle.name
            with redirect_stdout(io.StringIO()), \
                    redirect_stderr(io.StringIO()):
                self.assertEqual(main(["join-status", self._write(rows),
                                       path, "--run-id", "r1C"]), 2)
        for row in rows:
            if row["arm"] == "C":
                row["role"] = ""
        with self.assertRaises(ValueError):
            read_rows(self._write(rows))

    def test_plan_ac_balances_pilot_pairs(self):
        rows = plan(12, seed=7, scenarios=["playing-minimized"],
                    caches=["warm"], arms=("A", "C"))
        orders = [tuple(r["arm"] for r in rows if r["block"] == b)
                  for b in range(1, 13)]
        self.assertEqual(orders.count(("A", "C")), 6)
        self.assertEqual(orders.count(("C", "A")), 6)
        other = plan(12, seed=8, scenarios=["playing-minimized"],
                     caches=["warm"], arms=("A", "C"))
        self.assertNotEqual([r["arm"] for r in rows],
                            [r["arm"] for r in other])

    def test_pilot_ac_and_excluded_safety(self):
        rows = [r for r in read_rows(FIXTURE) if r["arm"] != "B"]
        result = analyze(rows, arms=("A", "C"))
        delta = result["paired_deltas"][
            "playing-minimized|warm|private_ws_mb"]["C-A"]
        self.assertEqual(delta["median"], -40.0)
        self.assertEqual(result["incomplete"], [])
        rows = read_rows(FIXTURE)
        for row in rows:
            if row["run_id"] == "r1C":
                row["excluded"] = "1"
                row["exclusion_reason"] = "guardrail failure, replaced"
                if row["event"] == "release":
                    row["event"] = "residual-cap"
                    row["event_value_ms"] = ""
        result = analyze(rows)
        self.assertEqual(result["guardrails_by_arm"]["C"]
                         ["residual_caps"], 1)
        # Replaced block is not missing-arm debt.
        self.assertFalse(any(i.get("block") == 1 and "missing_arms" in i
                             for i in result["incomplete"]))

    def test_session_unique_and_dose_every_scenario(self):
        rows = read_rows(FIXTURE)
        for row in rows:
            row["session"] = "same"
        with self.assertRaises(ValueError):
            read_rows(self._write(rows))
        rows = read_rows(FIXTURE)
        for row in rows:
            if row["arm"] == "C":
                row["scenario"] = "soak"
                if row["process_name"] == "Spotify":
                    row["capped"] = "0"
        result = analyze(rows)
        self.assertTrue(any("cap at the declared level" in str(i)
                            for i in result["incomplete"]))

    def test_binary_release_and_error_events_validate(self):
        rows = read_rows(FIXTURE)
        base = dict(rows[0], run_id="ev1", session="ev1", phase="return",
                    arm="C", scenario="playing-minimized", cache="warm",
                    pid="", creation_time="", process_name="Spotify",
                    role="Renderer", sweep_role="Renderer",
                    sweep_level_mb="32", capped="", cap_mb="",
                    private_ws_mb="", working_set_mb="", commit_mb="",
                    cpu_seconds="", page_faults="", available_mb="",
                    pages_input_per_sec="", page_reads_per_sec="",
                    event="release", event_value_ms="")
        error = dict(base, phase="episode", process_name="",
                     event="error", tick="1000", timestamp_ms="120000")
        import csv
        import tempfile
        from benchmark import COLUMNS
        with tempfile.NamedTemporaryFile(
                "w", newline="", suffix=".csv", delete=False) as handle:
            writer = csv.DictWriter(handle, fieldnames=COLUMNS)
            writer.writeheader()
            writer.writerows([base, error])
            path = handle.name
        self.assertEqual(len(read_rows(path)), 2)

    def test_excluded_sweep_safety_stays_on_the_level(self):
        rows = read_rows(FIXTURE)
        sweep = []
        for i in range(4):
            for r in rows:
                if r["run_id"] != "r1C":
                    continue
                row = dict(r, run_id=f"s{i}", session=f"ss{i}",
                           sweep_role="Renderer", sweep_level_mb="32")
                if i == 0:
                    row["excluded"] = "1"
                    row["exclusion_reason"] = "residual cap, replaced"
                    if row["event"] == "release":
                        row["event"] = "residual-cap"
                        row["event_value_ms"] = ""
                sweep.append(row)
        result = analyze(sweep)
        cell = result["floor_sweep"][
            "playing-minimized|normal|Renderer|32|warm"]
        self.assertEqual(cell["residual_caps"]["max"], 1)
        self.assertEqual(result["incomplete"], [])

    def test_classification_cannot_change_mid_episode(self):
        rows = read_rows(FIXTURE)
        for row in rows:
            if row["run_id"] == "r1C" and row["pid"] == "10" \
                    and row["tick"] == "60":
                row["role"] = "Main"
        with self.assertRaises(ValueError):
            read_rows(self._write(rows))

    def test_safety_population_and_witness_window(self):
        rows = read_rows(FIXTURE)
        for row in rows:
            if row["run_id"] == "r1C":
                row["excluded"] = "1"
                row["exclusion_reason"] = "replaced"
                if row["event"] == "release":
                    row["event"] = "error"
                    row["event_value_ms"] = ""
            if row["run_id"] == "r2C" and row["process_name"] == "MemorySentry":
                row["timestamp_ms"] = "999999"
                row["private_ws_mb"] = "999"
        result = analyze(rows)
        guard = result["guardrails_by_arm"]["C"]
        self.assertEqual((guard["runs"], guard["errors"]), (3, 1))
        self.assertLess(guard["server_private_ws_mb"]["max"], 999)
        rows = read_rows(FIXTURE)
        for row in rows:  # sweep with another role uncapped: dose fails
            if row["run_id"] == "r1C":
                row.update(sweep_role="Renderer", sweep_level_mb="32")
                if row["role"] == "Utility":
                    row["capped"] = "0"
        self.assertTrue(any("cap at the declared level" in str(i)
                            for i in analyze(rows)["incomplete"]))
        rows = read_rows(FIXTURE)
        for row in rows:  # cap changes mid-episode
            if row["run_id"] == "r1C" and row["pid"] == "10" \
                    and row["tick"] == "60":
                row["cap_mb"] = "16"
        with self.assertRaises(ValueError):
            read_rows(self._write(rows))

    def test_sweep_only_excluded_is_incomplete(self):
        rows = [dict(r, sweep_role="Renderer", sweep_level_mb="32",
                     excluded="1", exclusion_reason="replaced")
                for r in read_rows(FIXTURE) if r["run_id"] == "r1C"]
        result = analyze(rows)
        self.assertTrue(any(i.get("repetitions") == 0
                            for i in result["incomplete"]))

    def test_phases_baseline_and_excluded_uniform(self):
        import io
        import json
        import tempfile
        from contextlib import redirect_stderr, redirect_stdout
        from benchmark import main
        rows = read_rows(FIXTURE)
        extra = []
        for row in rows:
            if row["run_id"] == "r1C" and row["tick"] == "0" and row["pid"]:
                extra.append(dict(row, phase="baseline", role="",
                                  capped="", cap_mb=""))
                extra.append(dict(row, phase="return", role="",
                                  capped="", cap_mb=""))
        read_rows(self._write(rows + extra))  # same tick, other phases
        with self.assertRaises(ValueError):  # duplicate within a phase
            read_rows(self._write(rows + extra + [extra[0]]))
        bad = [dict(r) for r in rows]
        bad[0]["excluded"] = "1"
        bad[0]["exclusion_reason"] = "mixed"
        with self.assertRaises(ValueError):
            read_rows(self._write(bad))
        capped = rows + [dict(extra[0], capped="1")]
        with self.assertRaises(ValueError):
            read_rows(self._write(capped))
        status = {"memory": {"pressureLevel": "normal", "targets": [
            {"pid": 10, "creation": 1, "role": "Renderer",
             "subLabel": "#3", "capped": True, "limitMB": 32},
            {"pid": 11, "creation": 1, "role": "Utility",
             "subLabel": "network", "capped": True, "limitMB": 8}]}}
        with tempfile.NamedTemporaryFile(
                "w", suffix=".json", delete=False) as handle:
            json.dump(status, handle)
            path = handle.name
        out = io.StringIO()
        with redirect_stdout(out), redirect_stderr(io.StringIO()):
            self.assertEqual(main(["join-status",
                                   self._write(rows + extra), path,
                                   "--run-id", "r1C"]), 0)
        joined = [line for line in out.getvalue().splitlines()
                  if ",baseline," in line or ",return," in line]
        self.assertTrue(joined)
        self.assertTrue(all(",Renderer," not in line for line in joined))
        rows = read_rows(FIXTURE)
        for row in rows:
            if row["run_id"] == "r1C":
                row["excluded"] = "1"
                row["exclusion_reason"] = "replaced"
        guard = analyze(rows)["guardrails_by_arm"]["C"]
        self.assertEqual(guard["actions_per_run"]["n"], 3)
        self.assertEqual(guard["server_private_ws_mb"]["n"], 3)

    def test_plan_default_is_primary_cell(self):
        from benchmark import main
        import io
        from contextlib import redirect_stdout
        out = io.StringIO()
        with redirect_stdout(out):
            self.assertEqual(main(["plan", "--blocks", "6", "--seed", "1"]), 0)
        lines = out.getvalue().strip().splitlines()
        self.assertEqual(len(lines), 1 + 18)
        self.assertTrue(all("playing-minimized,warm" in line
                            for line in lines[1:]))


if __name__ == "__main__":
    unittest.main()
