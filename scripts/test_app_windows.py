import unittest

from app_windows import paired_intervals, summarize
from bench import SWAP


class AppWindowTests(unittest.TestCase):
    def test_matched_prefix_and_incomplete_pairs(self):
        rows = [dict(seed=s, period=500, locks=10, windows=1,
                     sides=[[8,5,0,0,0,0,0],[9,5,0,0,0,0,0]])
                for s in [1, 1 ^ SWAP, 2, 2 ^ SWAP]]
        self.assertIsNone(paired_intervals(rows[:-1]))
        self.assertEqual(paired_intervals(rows)["app"], [.1,.1])
        rows[1]["locks"] = 20
        summary = summarize(rows)
        self.assertEqual(summary["sides"][1]["app"], 36/50)
        self.assertEqual(summary["sides"][1]["cancelled"], 16)
        self.assertNotIn("t_multi_share", summary["sides"][0])

    def test_spin_rates_are_weighted_by_locks_and_defined_only_for_t(self):
        empty = dict(t=0, tss=0, tst=0, no_clear=0, tt=0, tt_no_clear=0)
        rows = [
            dict(locks=20, windows=1, sides=[[8, 5, 0, 1, 0, 0, 0], [0]*7],
                 t_usage=[dict(empty, t=1), empty]),
            dict(locks=30, windows=1, sides=[[8, 5, 0, 0, 0, 0, 0], [0]*7],
                 t_usage=[dict(empty, t=3, tss=1, tst=1, no_clear=1, tt=1, tt_no_clear=1), empty])
        ]
        first, second = summarize(rows)["sides"]
        self.assertEqual((first["t_multi_share"], first["t_full_share"]), (.5, .75))
        self.assertEqual((first["tt"], first["tt_no_clear"]), (1, 1))
        self.assertIsNone(second["t_full_share"])

    def test_paired_t_shares_resample_separate_denominators(self):
        rows = [dict(seed=s, period=200, locks=20, windows=1,
                     sides=[[0,0,0,1,0,0,0], [0,0,0,2,0,0,0]],
                     t_usage=[dict(t=2, tss=1, tst=0), dict(t=4, tss=0, tst=1)])
                for s in [1, 1 ^ SWAP, 2, 2 ^ SWAP]]
        intervals = paired_intervals(rows)
        self.assertEqual(intervals["t_multi_share"], [.25, .25])
        self.assertEqual(intervals["t_full_share"], [-.25, -.25])
        for row in rows:
            row["t_usage"][1]["t"] = 0
        self.assertNotIn("t_multi_share", paired_intervals(rows))
