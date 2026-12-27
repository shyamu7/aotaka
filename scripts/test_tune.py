"""Run with python3 -B -m unittest discover -s scripts."""
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
import random
import unittest
from unittest.mock import patch

from tune import SWAP, mutate, tournament


class EvolutionTests(unittest.TestCase):
    def test_mutation_reproducibility_and_clamping(self):
        base = {"a": 140, "b": 100}

        def variants():
            return list(mutate(base, base, random.Random(14), .45))

        a, b = variants()
        self.assertEqual([a, b], variants())
        for k in base:
            self.assertLess((a[k] - base[k]) * (b[k] - base[k]), 0)
        for profile in mutate(base, base, random.Random(42), 10):
            for k in base:
                self.assertTrue(base[k] // 2 <= profile[k] <= base[k] * 2)

    def test_all_profiles_share_both_legs(self):
        played = []
        def record(engine, candidate, champion, seed):
            played.append((candidate.name, seed))
            return 1 if seed < SWAP else 0

        with patch("tune.match", record), ThreadPoolExecutor(2) as pool:
            scores = tournament(pool, "engine", [Path("a"), Path("b")], "champ", 4, 2)
        self.assertCountEqual(played, [(c, s) for c in "ab" for s in (4, 4 ^ SWAP, 5, 5 ^ SWAP)])
        self.assertEqual([r["mean"] for r in scores], [.5, .5])


if __name__ == "__main__":
    unittest.main()
