import unittest
from bench import summarize


def game(turns, nodes, overruns):
    row = dict(result="D", turns=turns, accepted_nodes=nodes, overruns=overruns,
               width_sum=turns * 24, batches=10)
    for side in (1, 2):
        for k in ("locks", "attack", "sent", "tsd"):
            row[f"p{side}_{k}"] = turns
    return row


class SearchStatsTests(unittest.TestCase):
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
