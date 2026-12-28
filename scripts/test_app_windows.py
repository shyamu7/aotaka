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
