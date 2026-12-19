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


if __name__ == "__main__":
    unittest.main()
