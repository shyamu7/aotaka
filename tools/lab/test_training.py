import copy
from importlib.util import find_spec
import json
from pathlib import Path
import tempfile
import unittest

from . import training as t, opponent, promote


def row(seat="left", ply=1, tick=1, lines=0, sent=0, rise=0, cancel=0, result=None):
    features = dict(columns=[0]*10, well=[1]+[0]*9, covered_depth=0, above_floor=0, floor=0,
                    jeopardy=.6, counter_cancel=0, rush_sent=.05, tetris_wait=0)
    trace = dict(schema_version=1, depth=2, truncated=False, selected=0, features=features,
                 merged=0, unmapped=0, candidates=[
                     dict(input="PH", index=0, score=10000, visits=2),
                     dict(input="SH", index=1, score=10000, visits=1),
                     dict(input="PLH", index=2, score=None, visits=1)])
    return dict(seat=seat, lock=ply, frame=tick, rules="tetrio-s1",
                source=dict(run="round", engine_sha256="a", config_digest="b", book_sha256="c"),
                action=dict(input="PH"), observation=dict(board=[0]*10), training=trace,
                outcome=dict(result=result),
                settlement=dict(lines=lines, raw=sent+cancel, sent=sent, cancelled=cancel, rise=rise, pc=False))


class TrainingTests(unittest.TestCase):
    def test_soft_policy_masks_unscored_moves_and_rejects_wrong_actions(self):
        trace = row()["training"]
        p = t.policy(trace, "PH", 3, .3)
        self.assertEqual(p["visits"], [.5, .25, .25])
        self.assertEqual(p["target"], [.85, .15, 0])
        with self.assertRaises(ValueError):
            t.policy(dict(trace, unmapped=1), "PH", 3, .3)
        for name, value in (("index", 0), ("input", "PH"), ("score", 2.5), ("visits", -1)):
            bad = copy.deepcopy(trace)
            bad["candidates"][1][name] = value
            with self.assertRaises(ValueError):
                t.policy(bad, "PH", 3, .3)
        for cmd, temp, soft in (("SH", 3, .3), ("PH", 0, .3), ("PH", 3, float("nan"))):
            with self.assertRaises(ValueError):
                t.policy(trace, cmd, temp, soft)

    def test_compare_needs_same_decision_and_layer(self):
        left = row()
        self.assertEqual(t.compare(left, 0, left, 1)["gap"], 0)
        for r in (row("right"), row(ply=2), dict(left, rules="tetrio-s2"),
                  dict(left, training=dict(left["training"], depth=1)),
                  dict(left, source=dict(left["source"], config_digest="other"))):
            with self.assertRaises(ValueError):
                t.compare(left, 0, r, 1)
        with self.assertRaises(ValueError):
            t.compare(left, 0, left, 2)

    def test_export_preserves_lock_horizon_when_search_is_missing(self):
        a = row(sent=4, result="loss")
        b = row(ply=2, rise=1, result="loss")
        b["training"] = None
        with tempfile.TemporaryDirectory() as temp:
            out = Path(temp) / "new"
            batches = [[a, row("right", result="win"), b]]
            self.assertEqual(t.dataset(batches, out)["missing"], 1)
            first = json.loads((out / "locks.jsonl").read_bytes().splitlines()[0])
            self.assertEqual(first["value"], dict(win=0, attack_minus_rise=.3, locks=2, topout=1))
            self.assertEqual(len((out / "features.csv").read_text().splitlines()[0].split(",")), 30)
            with self.assertRaises(ValueError):
                t.dataset(batches, out)
            b["training"] = dict(a["training"], selected=1)
            with self.assertRaises(ValueError):
                t.dataset(batches, out.parent / "fail")
            self.assertFalse((out.parent / "fail").exists())

    def test_censor_limit_and_end_at_30_own_locks(self):
        locks = [row(sent=1)] * 31
        self.assertEqual(t.value(locks, 0), dict(win=None, attack_minus_rise=3, topout=0, locks=30))
        self.assertEqual(t.value(locks, 2), dict(win=None, attack_minus_rise=None, topout=None, locks=29))
        locks[-1] = row(result="draw")
        self.assertEqual(t.value(locks, 1)["topout"], 1)
        self.assertEqual(t.value(locks, 0)["win"], .5)
        self.assertEqual(t.value(locks, 0)["topout"], 0)

    def test_maximal_chains_and_lexicographic_metrics(self):
        chain = []
        for n in (6, 7, 9, 12, 13, 16):
            chain += [row(lines=1)] * n + [row()]
        chain += [row(lines=1)] * 8
        self.assertEqual(t.metrics(chain)["active_ren"], 7)
        self.assertEqual(t.metrics(chain)["ren"], {6: 1, 8: 1, 10: 1, 12: 2})
        a, b = row(sent=9, result="loss"), row("right", result="win")
        self.assertEqual(t.summary([a, b])["metric_leader"], "right")
        a["outcome"]["result"] = b["outcome"]["result"] = "draw"
        self.assertEqual(t.summary([a, b])["metric_leader"], "left")
        b["settlement"].update(raw=9, pc=True)
        self.assertEqual(t.summary([a, b])["metric_leader"], "right")

    def test_simultaneous_locks_then_two_attacks_and_terminal_event(self):
        rows = [row(sent=3, result="win"), row("right", sent=2, result="loss"),
                row(ply=2, tick=2, sent=1, rise=2, result="win"),
                row("right", ply=2, tick=3, cancel=1, result="loss")]
        seq = opponent.sequences(rows)
        self.assertEqual(seq["left"][0][-1], 0)
        self.assertEqual(seq["right"][1], (2, 4, 1, 0, 3, 0, 4))
        self.assertEqual(seq["right"][2][-2:], (1, 3))
        with self.assertRaises(ValueError):
            opponent.sequences([row(rise=1), row("right")])

    @unittest.skipUnless(find_spec("numpy"), "Nana IOHMM needs NumPy")
    def test_small_fit_and_seeded_sampling_and_corrupt_model(self):
        model = opponent.fit([[row(), row("right"), row(ply=2, tick=2)]], 42, 1)
        self.assertFalse(model["fitted_limits"])
        inputs = [(0, 0), (5, 6), (9, 12)]
        self.assertEqual(opponent.draw(model, inputs, 7), opponent.draw(model, inputs, 7))
        # Deterministic emissions identify state 1. Stay there after
        # filtering instead of drawing the current state from scratch.
        model["initial"] = [.5, .5] + [0]*6
        for i in range(8):
            model["emission"][i] = [int(i == j) for j in range(9)]
        model["transition"][0][0][0][1] = [0, 1] + [0]*6
        self.assertEqual(opponent.draw(model, [(0, 0)], 2, [(0, 0, 1)])[0]["state"], 1)
        with self.assertRaises(ValueError):
            opponent.draw(model, inputs, 7, [(0, 0, 2)])
        model["initial"][0] = -1
        with self.assertRaises(ValueError):
            opponent.draw(model, inputs, 7)


class GateTests(unittest.TestCase):
    def test_all_three_seed_splits_are_disjoint(self):
        for args in (([1], 1, 2, 4, 2), ([4], 1, 2, 4, 2), ([5], 1, 2, 2, 2), ([], 1, 0, 3, 1)):
            with self.assertRaises(ValueError):
                promote.split(*args)

    def test_independent_reserve_cannot_reverse_the_gate(self):
        class Arena:
            def duel(self, candidate, base, seed):
                return [dict(score=int(seed < 50), limit=False, net=10 + seed % 2)] * 2
        for mode in ("score", "net"):
            report = promote.evaluate(Arena(), {}, range(40), range(50, 52), mode, .5, .05, .05)
            self.assertEqual(report["gate"]["verdict"], "accept")
            self.assertLess(len(report["gate"]["pairs"]), 40)
            self.assertEqual(report["holdout"]["score"], 0)

    def test_cutoff_cannot_count_as_a_win(self):
        class Arena:
            def duel(self, candidate, base, seed):
                return [dict(score=1, limit=False, net=1), dict(score=.5, limit=True, net=0)]
        report = promote.evaluate(Arena(), {}, range(40), range(50, 52), "score", .5, .05, .05)
        self.assertEqual(report["gate"]["observations"], 0)
        self.assertIsNone(report["holdout"]["score"])
        self.assertEqual(report["gate"]["verdict"], "inconclusive")
