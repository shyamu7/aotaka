"""Weighted schedules, control integrity, projection and promotion vetoes."""
import json
import unittest

from . import ENGINE, ROOT, optimize, pool, promote


class PoolTests(unittest.TestCase):
    def test_weighted_cycle_is_exact_and_repeatable(self):
        rows = [dict(id="a", weight=4), dict(id="b", weight=2)]
        self.assertEqual(pool.schedule(rows), ["a", "b", "a"])
        for bad in ([], rows * 2, [dict(rows[0], weight=True)], [dict(rows[0], path="a")],
                    [dict(rows[0], external=True, overrides={})]):
            with self.assertRaises(ValueError):
                pool.schedule(bad)

    def test_program_is_bound_explicitly(self):
        for bindings in ([], ["a=relative"], ["not-a=/tmp"], ["a=/tmp"]):
            with self.assertRaises(ValueError):
                pool.programs(bindings, {"a"})

    def test_score_and_decision_weights_do_not_share_ranges(self):
        fields = ["jeopardy", "decision.offense", "decision.danger"]
        values = optimize._project([0, .05, 1], fields)
        self.assertEqual(values, {"left.scoring.jeopardy": -100, "left.decision.offense": 5,
                                  "left.decision.danger": 20})
        self.assertIn("right.decision.offense=5", optimize._overrides(values, "right"))
        for key, value in (("left.decision.offense", -1), ("left.decision.danger", 3),
                           ("left.decision.adaptive", 1), ("left.scoring.decision.offense", 5)):
            with self.assertRaises(ValueError):
                optimize._overrides({key: value})
        with self.assertRaises(ValueError):
            optimize._initial({"left": {}}, "decision.offense")

    def test_control_compares_actions_not_only_scores_and_clips_at_bounds(self):
        class Controlled:
            def pair(self, candidate, seed):
                return [dict(score=.5, limit=bool(i), opponent="baseline",
                             net=seed, action_sha256=str(candidate)) for i in (0, 1)]
        cfg = dict(left=dict(decision=dict(adaptive=True, offense=0)),
                   capabilities=dict(decision_defaults=dict(offense=5)))
        result = pool.experiment(Controlled(), [42], cfg, "decision.offense", 5)
        self.assertFalse(result["control_ok"])
        self.assertIsNone(result["summary"]["base"]["score"])
        self.assertEqual(result["summary"]["control"]["changed_legs"], 2)
        self.assertNotIn("minus", result["variants"])
        self.assertEqual(result["variants"]["plus"], {"left.decision.offense": 5})

    def test_score_receipt_excludes_clocks_and_tracks_offense(self):
        def receipt(us, offense):
            row = dict(input="L", offense=offense, total=offense+10)
            return optimize.score_trace([dict(us=us,decision=dict(adaptive=dict(rows=[row])))])
        self.assertEqual(receipt(1,7),receipt(22,7))
        self.assertNotEqual(receipt(1,7),receipt(1,8))
        self.assertEqual(receipt(3,2)["rows"],1)

    def test_pool_keeps_effective_search_limits_across_styles(self):
        template = ROOT / "config/matches/s2-continuous.toml"
        config = json.loads(pool._run(ENGINE, "config", "--match-config", template))
        for overrides in ({"exploration.algorithm": "graph", "exploration.expansions": 4096,
                           "exploration.width": 64}, {"exploration.background": True,
                           "exploration.algorithm": "dag", "exploration.persistent": True},
                          {"strategy.pc_samples": 50}, {"strategy.pc_overlap": True},
                          {"campaign.reserve": 4}, {"search.width": 2}, {"opponent.enabled": False}):
            with self.subTest(overrides=overrides), self.assertRaisesRegex(ValueError, "池内"):
                pool._resolve_member(ENGINE, template, config, overrides)
        allowed = {"tactics.pc": "off", "scoring.floor": 2, "campaign.donation": 1}
        resolved = pool._resolve_member(ENGINE, template, config, allowed)
        self.assertEqual(resolved["right"]["tactics"]["pc"], "off")

    def test_score_receipt_separates_conditional_rows_from_evaluation_and_timing(self):
        def receipt(score, delta, elapsed):
            row = dict(input="L", score=score, delta=delta, elapsed_us=elapsed)
            return optimize.score_trace([dict(decision=dict(conditioning=dict(rows=[row])),
                                              evaluation=dict(score=42, elapsed_us=elapsed))])
        base = receipt(7, 2, 1)
        self.assertEqual(base, receipt(7, 2, 3))
        self.assertIsNone(base["stages"]["adaptive"])
        self.assertEqual(base["stages"]["conditioning"]["rows"], 1)
        self.assertEqual(base["stages"]["evaluation"]["rows"], 1)
        self.assertNotEqual(base["sha256"], receipt(8, 2, 1)["sha256"])
        self.assertNotEqual(base["sha256"], receipt(7, 3, 1)["sha256"])

    def test_control_with_no_score_evidence_is_inconclusive(self):
        class Missing:
            def pair(self, candidate, seed):
                return [dict(score=.5, limit=False, net=0, opponent="base", action_sha256="same",
                             scoring=optimize.score_trace([]))] * 2
        config = dict(capabilities=dict(scoring_defaults=dict(floor=0)), left={})
        result = pool.experiment(Missing(), [42], config, "floor", 1)
        control = result["summary"]["control"]
        self.assertEqual(control["scoring_changed_legs"], 0)
        self.assertEqual(control["scoring_unavailable_legs"], 2)
        self.assertFalse(result["control_ok"])

    def test_pool_detects_score_changes_without_an_action_change(self):
        class Controlled:
            def pair(self, candidate, seed):
                row = dict(input="P", score=int(bool(candidate)))
                trace = optimize.score_trace([dict(decision=dict(conditioning=dict(rows=[row])))])
                return [dict(score=.5, limit=False, net=0, opponent="base",
                             action_sha256="unchanged", scoring=trace)] * 2
        config = dict(game=dict(visibility="both"), capabilities=dict(decision_defaults=dict(conditioning=5)),
                      left=dict(opponent=dict(enabled=True), decision=dict(adaptive=False)))
        result = pool.experiment(Controlled(), [42], config, "decision.conditioning", 1)
        self.assertFalse(result["control_ok"])
        self.assertEqual(result["summary"]["control"]["scoring_changed_legs"], 2)
        self.assertEqual(result["summary"]["control"]["changed_legs"], 0)

    def test_net_fitness_keeps_raw_margin_and_complements_both_legs(self):
        class Duel:
            def duel(self, *args):
                return [dict(score=.5, net=v, limit=True) for v in (1, -1)]
        scores, audit = optimize.evaluate(Duel(), {"a": {}, "b": {}}, [42], True, False, "net")
        self.assertEqual(scores, {"a": [.75, .25], "b": [.25, .75]})
        self.assertEqual(audit["games"][0]["results"][1]["net"], -1)

    def test_loss_tail_is_bounded_to_actual_loser_locks(self):
        move = dict(action="P", rise=1, sent=2, attack=5)
        record = dict(times=list(range(8)),frames=[[{},dict(locks=n,board="."+10*"#",move=move)]
                                                  for n in range(8)])
        tail = optimize.loss_tail(record, 1, True)
        self.assertEqual([t["ply"] for t in tail], list(range(2,8)))
        self.assertEqual((tail[-1]["cancelled"],tail[-1]["height"]), (3,2))
        event = dict(side=0,board=[1,4],frame=8,input="R",risen=[[0,1,3]],sent=[2,4],cancelled=2)
        record = dict(events=[dict(event,side=1), event])
        self.assertEqual(optimize.loss_tail(record,0,False), [
            dict(ply=1,frame=8,height=3,input="R",rise=3,sent=6,cancelled=2)])

    def test_holdout_can_only_veto(self):
        candidate = {"left.decision.offense": 4}
        reserve = dict(score=.75, mean_net=1, limits=0, complete_pairs=2)
        report = dict(mode="score", gate=dict(verdict="accept"), holdout=reserve)
        self.assertEqual(promote.decide(report, candidate, {}, True)["overrides"], candidate)
        for bad in (dict(limits=1), dict(score=.5), dict(mean_net=-1)):
            veto = promote.decide(dict(report, holdout=dict(reserve, **bad)), candidate, {}, True)
            self.assertFalse(veto["promoted"])
            self.assertIsNone(veto["overrides"])
        self.assertFalse(promote.decide(report, candidate, candidate, True)["promoted"])
        self.assertFalse(promote.decide(report, candidate, {}, False)["promoted"])
        report["gate"]["verdict"] = "inconclusive"
        self.assertFalse(promote.decide(report, candidate, {}, True)["promoted"])

    def test_pool_veto_detects_losses_to_a_low_weight_opponent(self):
        class Opponents:
            cycle = ["a", "b", "a"]
            manifest = {}

            def pair(self, candidate, seed):
                opp = self.cycle[seed % 3]
                margin = (2 if opp == "a" else -1) if candidate else 0
                return [dict(score=.5, limit=False, net=margin, opponent=opp)] * 2

            def verify(self):
                pass

        with self.assertRaises(ValueError):
            promote.regression(Opponents(), {"x": 1}, range(2))
        result = promote.regression(Opponents(), {"x": 1}, range(3))
        self.assertFalse(result["passed"])
        self.assertTrue(result["opponents"]["a"]["passed"])
        self.assertFalse(result["opponents"]["b"]["passed"])
