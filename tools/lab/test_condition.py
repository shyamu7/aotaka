"""Contract checks with artificial candidate rows. No arena, replays or optimizer runs."""
from io import BytesIO
import json
import unittest

from .condition import fit, metrics, read_pairs, score, validate
from .matches import MatchError, restrict_decision_views, setting
from .optimize import CONDITIONS, _initial, _overrides

WEIGHTS = (10,) * 4


def pair(phase, group, amount):
    def row(action, base, x):
        basis = [x, 0, 0, 0]
        return dict(input=action, base=base, basis=basis, delta=x // 100, score=base+x//100)
    return dict(group=group, split=phase, preferred=0, alternative=1, digest="abc", seat="left",
                conditioning=dict(active=True, strength=10, weights=WEIGHTS,
                                  rows=[row("PH", 0, amount), row("LRH", 14, 0)]))


def parse(*items):
    data = BytesIO(b"\n".join(json.dumps(i).encode() for i in items))
    return read_pairs(data, "abc", 10, WEIGHTS)


class Conditioning(unittest.TestCase):
    def test_integer_training_only_sees_its_partition(self):
        train = pair("train", "first", 1000)
        held = pair("holdout", "last", 2000)
        data = parse(train, held)
        weights = fit(data["train"], 10, WEIGHTS)
        self.assertEqual(weights, (15, 10, 10, 10))
        held.update(preferred=1, alternative=0)
        self.assertEqual(weights, fit(parse(train, held)["train"], 10, WEIGHTS))
        self.assertEqual(metrics(data["holdout"], 10, weights)["correct"], 1)
        self.assertEqual(score(dict(base=2, basis=[-105, 0, 0, 0]), 10, WEIGHTS), 1)

    def test_rejects_cross_split_leakage_and_wrong_observations(self):
        train = pair("train", "first", 1000)
        held = pair("holdout", "last", 2000)
        for change in ({"digest": "x"}, {"seat": "right"}, {"group": "first"}, {"preferred": 1},
                       {"alternative": False}, {"conditioning": train["conditioning"]}):
            with self.assertRaises(ValueError):
                parse(train, dict(held, **change))
        held["conditioning"]["active"] = False
        with self.assertRaises(ValueError):
            parse(train, held)
        row = train["conditioning"]["rows"][0]
        with self.assertRaises(ValueError):
            validate(dict(row, delta=200), 10, WEIGHTS)

    def test_condition_controls_are_independent_of_adaptive_scoring(self):
        cfg = dict(game={"visibility": "both"}, capabilities={"decision_defaults": {
            "conditioning": 0, **dict.fromkeys(CONDITIONS, 10)}},
            left=dict(decision=dict(conditioning=10), opponent=dict(enabled=True)))
        for k in CONDITIONS:
            self.assertEqual(_initial(cfg, "decision." + k), 10)
            self.assertEqual(_overrides({"left.decision." + k: 15})[1], "left.decision." + k + "=15")
            self.assertEqual(setting("decision." + k, 10), "10")
        cfg["game"]["visibility"] = "meter"
        with self.assertRaises(ValueError):
            _initial(cfg, "decision.conditioning")
        d = {"conditioning": {"signals": [1, 2]}}
        frame = {"player": 1, "diagnostic": {"decision": d}}
        restrict_decision_views([frame], cfg)
        self.assertNotIn("conditioning", frame["diagnostic"]["decision"])
        self.assertIn("conditioning", d)

    def test_ranges(self):
        for name, ok, bad in (("strategy.pc_samples", 5040, 5041),
                              ("exploration.ponder_expansions", 1, 0),
                              ("decision.conditioning", 0, 101)):
            self.assertEqual(setting(name, ok), str(ok))
            for v in (bad, False, -1):
                with self.assertRaises(MatchError):
                    setting(name, v)
