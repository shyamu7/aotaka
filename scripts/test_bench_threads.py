import json
from pathlib import Path
import tempfile
import unittest
from bench import summarize
from compare import SWAP, compare


def game(turns, nodes, overruns):
    row = dict(result="D", turns=turns, accepted_nodes=nodes, overruns=overruns,
               width_sum=turns * 24, batches=10)
    for side in (1, 2):
        for k in ("locks", "attack", "sent", "tsd"):
            row[f"p{side}_{k}"] = turns
    return row


class SearchStatsTests(unittest.TestCase):
    def test_common_tbp_window_omits_forfeits_and_checks_both_clocks(self):
        row = dict(game(2, 23, 0), tbp_samples=2, tbp_local_late=0, tbp_request_extra_1ms=1,
                   tbp_local_us=65000, tbp_request_us=101800, tbp_response_us=480)
        measured = summarize([row, dict(row, result="F", tbp_samples=3)])["tbp_window"]
        self.assertEqual(measured["samples"], 2)
        self.assertEqual(measured["response_us"], 480)
        self.assertEqual(measured["request_extra_1ms"], 1)
        self.assertNotIn("tbp_window", summarize([row, game(1, 28, 0)]))
        with self.assertRaisesRegex(ValueError, "TBP sample count"):
            summarize([row, dict(row, p2_locks=3)])

    def test_opponent_bag_is_part_of_the_control(self):
        with tempfile.TemporaryDirectory() as root:
            old, new = Path(root) / "old", Path(root) / "new"
            meta = dict(engine="a", opponent="b", sha256={"a":"h1", "b":"h2"},
                        start=0, pairs=1, width=None, depth=None)
            for path in [old, new]:
                path.mkdir()
                if path == new:
                    meta["tbp_bag"] = "seven_bag"
                (path / "run.json").write_text(json.dumps(meta))
                (path / "games.csv").write_text(
                    f"pair,leg,seed,result\n0,0,0,F\n0,1,{SWAP},F\n")
            with self.assertRaisesRegex(ValueError, "TBP randomizer"):
                compare([old], [new])

    def test_per_turn_not_per_game(self):
        a, b = game(10, 100, 1), game(90, 1800, 1)
        report = summarize([a, b, dict(a, result="F"), dict(b, result="E")])
        self.assertEqual(report["search"], dict(
            turns=100, batches=20, overrun_pct=2, mean_nodes=19, mean_width=24
        ))

    def test_legacy_csv_without_counters(self):
        old = dict(game(15, 100, 0), accepted_nodes="")
        self.assertNotIn("search", summarize([old, old]))

    def test_forecast_error_is_weighted_by_window_count(self):
        a = dict(game(5, 100, 0), forecasts=3, abs_error=6, zero_error=10)
        b = dict(game(9, 100, 0), forecasts=7, abs_error=4, zero_error=10)
        self.assertEqual(summarize([a, b])["forecast"], dict(windows=10, mae=1, zero_mae=2))

    def test_censored_slow_seat_does_not_divide_by_zero(self):
        fast = dict(game(0, 0, 0), p2_locks=12, p2_last_ms="1000", clock2_locks=12,
                    clock2_late=1, clock2_fallback=1, clock2_total_us=1200)
        result = summarize([fast, fast])
        self.assertNotIn("clock1", result)
        self.assertNotIn("search", result)
        self.assertEqual(result["p2_clean_games"]["simulated_pps"], 12.0)
        self.assertEqual(result["clock2"]["late_pct"], 8.333)

    def test_both_rates_and_shared_budget_must_match(self):
        with tempfile.TemporaryDirectory() as root:
            old, new = Path(root) / "old", Path(root) / "new"
            meta = dict(engine="a", opponent="b", sha256={"a":"h1", "b":"h2"},
                        start=0, pairs=1, width=None, depth=None, pps=3.25, p2_pps=4.5, lab_ms=25)
            for path in [old, new]:
                path.mkdir()
                (path / "games.csv").write_text(
                    f"pair,leg,seed,result\n0,0,0,F\n0,1,{SWAP},F\n")
            (old / "run.json").write_text(json.dumps(meta))
            for change in [dict(pps=3), dict(p2_pps=4.51), dict(lab_ms=None)]:
                (new / "run.json").write_text(json.dumps(dict(meta, **change)))
                with self.assertRaisesRegex(ValueError, "Opponent settings"):
                    compare([old], [new])
