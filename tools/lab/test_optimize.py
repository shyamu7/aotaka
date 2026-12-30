"""Deterministic tuning protocol tests with no saved experiments."""
import json
import tempfile
import unittest
from importlib.util import find_spec
from pathlib import Path
from unittest.mock import patch

from tools.lab import optimize as opt


class ArenaStub:
    def __init__(self, *args):
        pass

    def keeps_tsd(self, patch):
        return patch.get("left.scoring.floor", 0) <= 0

    def pair(self, candidate, seed):
        score = float(sum(candidate.values()) > 0)
        return [dict(score=score, net=seed, limit=False)] * 2

    def duel(self, candidate, baseline, seed):
        return self.pair(candidate, seed)


class OptimizeTests(unittest.TestCase):
    def test_guard_rejects_candidate_before_same_seed_pairs(self):
        points = {str(n): {"left.scoring.floor": n} for n in (-1, 0, 1)}
        scores, report = opt.evaluate(ArenaStub(), points, [11, 12], False, True)
        self.assertEqual(report["rejected"], ["1"])
        self.assertEqual(scores["1"], [-1.] * 4)
        self.assertEqual([(g["seed"], g["candidate"]) for g in report["games"]],
                         [(11, "-1"), (11, "0"), (12, "-1"), (12, "0")])
        with self.assertRaises(ValueError):
            opt.evaluate(ArenaStub(), {"1": points["1"]}, [4], True, True)

    def test_elites_and_round_robin(self):
        settings = dict(seed=2, particles=8)
        pop = opt.Population(settings, [.5, .5])
        points = {c.id: opt._project(c.unit, ["floor", "jeopardy"]) for c in pop.ask()}
        scores, report = opt.evaluate(ArenaStub(), points, [41], True, False)
        self.assertEqual(len(report["games"]), 28)
        self.assertTrue(all(len(row) == 14 for row in scores.values()))
        self.assertEqual(sum(map(sum, scores.values())), 56)
        expected = [c.unit for c in pop.ask()][::-1][:5]
        pop.tell({str(k): [k/8] for k in range(8)})
        self.assertEqual(pop.members[:5], expected)
        self.assertEqual(pop.best().unit, expected[0])

    def test_overrides_cannot_change_visibility_or_the_other_seat(self):
        for key, value in (("right.scoring.floor", 1), ("left.opponent.enabled", 1),
                           ("left.scoring.floor", True), ("left.scoring.floor", -101)):
            with self.assertRaises(ValueError):
                opt._overrides({key: value})
        self.assertEqual(opt._overrides({"left.scoring.floor": -1}, "right"),
                         ["--set", "right.scoring.floor=-1"])

    def run_tuner(self, args, digest="a"):
        cfg = dict(digest=digest, game=dict(rules="jstris"), capabilities=dict(scoring_defaults={
            "covered_depth": 0, "counter_cancel": 0, "rush_sent": 0}))
        cfg.update({s: dict(search=dict(budget_us=0)) for s in opt.SEATS})
        with patch.object(opt, "_run", return_value=json.dumps(cfg)), patch.object(opt, "Arena", ArenaStub):
            return opt.optimize(opt.parser().parse_args(args))

    def test_resume_and_binding(self):
        with tempfile.TemporaryDirectory() as d:
            out = Path(d) / "test"
            args = ["--match-config", "test.toml", "--engine", __file__, "--out", str(out),
                    "--optimizer", "genetic", "--rounds", "3", "--seeds", "2", "--start", "91"]
            self.run_tuner(args + ["--stop-after", "1"])
            with self.assertRaises(ValueError):
                self.run_tuner(args)
            with self.assertRaises(ValueError):
                self.run_tuner(args + ["--resume"], digest="b")
            with self.assertRaises(ValueError):
                self.run_tuner(args + ["--resume", "--fields", "covered_depth"])
            report = self.run_tuner(args + ["--resume"])
            self.assertEqual(report["tuning_seeds"], [91, 92, 93, 94, 95, 96])
            path = out / "state.json"
            broken = dict(json.loads(path.read_bytes()), completed=2)
            path.write_text(json.dumps(broken))
            with self.assertRaises(ValueError):
                self.run_tuner(args + ["--resume"])

    @unittest.skipUnless(find_spec("numpy"), "Nana optimizers need NumPy")
    def test_nana_algorithms_resume_and_reject_substitution(self):
        for method in opt.OPTIMIZERS:
            with self.subTest(method=method):
                settings = {**opt.optimizer_defaults(method), "optimizer": method, "iterations": 3,
                            "particles": 4, "seed": 28}
                initial = opt._optimizer(settings, [.5, .5])
                initial.tell({c.id: [c.unit[0], c.unit[1]] for c in initial.ask()})
                data = json.loads(json.dumps(initial.state()))
                with self.assertRaises(ValueError):
                    opt._optimizer(settings, [], dict(data, name="wrong"))
                resumed = opt._optimizer(settings, [], data)
                self.assertEqual(initial.ask(), resumed.ask())
                scores = {c.id: [c.unit[1]] for c in initial.ask()}
                initial.tell(scores)
                resumed.tell(scores)
                self.assertEqual(initial.state(), resumed.state())
