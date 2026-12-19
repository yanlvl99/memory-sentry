import unittest
from pathlib import Path

from benchmark import analyze, plan, read_rows

FIXTURE = Path(__file__).parent / "fixtures" / "benchmark-synthetic.csv"


class BenchmarkTest(unittest.TestCase):
    def test_plan_counterbalances_arms_and_keeps_cache_strata(self):
        rows = plan(6, seed=42, scenarios=["playing-minimized"],
                    caches=["warm", "cold"])
        self.assertEqual(len(rows), 36)
        for cache in ("warm", "cold"):
            orders = [tuple(r["arm"] for r in rows
                            if r["cache"] == cache and r["block"] == block)
                      for block in range(1, 7)]
            self.assertTrue(all(sorted(order) == ["A", "B", "C"]
                                for order in orders))
            self.assertGreater(len(set(orders)), 1)

    def test_synthetic_fixture_paired_deltas(self):
        result = analyze(read_rows(FIXTURE))
        delta = result["paired_deltas"][
            "playing-minimized|warm|private_ws_mb"]["C-A"]
        self.assertEqual(delta["n"], 2)
        self.assertEqual(delta["median"], -40.0)
        self.assertEqual(result["incomplete_blocks"], [])

    def test_incomplete_block_is_reported(self):
        rows = [r for r in read_rows(FIXTURE)
                if not (r["block"] == "1" and r["arm"] == "B")]
        result = analyze(rows)
        self.assertEqual(len(result["incomplete_blocks"]), 1)


if __name__ == "__main__":
    unittest.main()
