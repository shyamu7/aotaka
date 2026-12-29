import contextlib
import io
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import tgm_bench as bench


def solo(seed, samples):
    pos = dict(mode="TiMaster", style="Srs", level=999, phase="Complete",
               ti=dict(cools=9, internal=31, roll_points=600))
    return dict(seed=seed, start="Fresh", position=pos, grade="MM", roll_kind="Invisible", roll_survived=True,
                decisions=len(samples), depths=[len(samples)]+[0]*6, locks=len(samples), nodes=50, truncated=1,
                quads=2, latencies_us=samples, sections=[])


def series(swapped):
    rounds = []
    for i, result in enumerate([0, 0] if not swapped else [1, 0, None]):
        seeds = [10+i, 20+i]
        players = [dict(raw=6, sent=5, cancelled=1, raised=0, pending=2, survived=True,
                        locks=20, decisions=21, total_us=210, max_us=30, overrun=2, truncated=3),
                   dict(raw=5, sent=3, cancelled=2, raised=3, pending=0, survived=False,
                        locks=18, decisions=19, total_us=152, max_us=51, overrun=1, truncated=1)]
        rounds.append(dict(seeds=seeds[::-1] if swapped else seeds, players=players, winner=result))
    return dict(seed=12, swapped=swapped, styles=["Srs", "Srs"], rounds=rounds,
                wins=[1, 1] if swapped else [2, 0], winner=None if swapped else 0,
                configs=[dict(policy="Target"), dict(policy="Safe")], rules={})


class TgmBenchTests(unittest.TestCase):
    def test_rounds_keep_rewind_and_bonus_separate_and_exclude_partial_runs(self):
        def game(start, phase, x, ice, base, estimate):
            g = solo(1, [20])
            g.update(start=start, grade="GM Rounds", roll_kind="Encore",
                     roll_survived=phase == "Rounds",
                     position=dict(mode="AeMaster", level=2600, phase=phase,
                                   ae=dict(rewind_level=x, finish_ice=ice)))
            if phase == "Rounds":
                g["rounds_estimate"] = dict(base=base, estimated=estimate, rewind_level=x, finish_ice=ice)
            return g

        king = "King of Rounds"
        games = [game("Fresh", "Rounds", 1299, 35, king, king),
                 game("Fresh", "Rounds", 1600, 0, "Rounds-Nine", king),
                 game("Fresh", "Rounds", 1960, 30, "Rounds", "Rounds"),
                 game("Fresh", "Complete", 1200, 0, None, None),
                 game("Scenario", "Rounds", 1000, 0, king, king)]
        report = bench.solo_stats(games, 0)["rounds_estimates"]
        self.assertEqual((report["fresh_games"], report["cleared"], report["zero_ice"]), (4, 3, 1))
        self.assertEqual((report["base_king"], report["bonus_only_king"], report["estimated_king"]), (1, 1, 2))
        self.assertEqual(report["base"], {king: 1, "Rounds-Nine": 1, "Rounds": 1})
        self.assertEqual(report["estimated"], {king: 2, "Rounds": 1})
        del games[0]["rounds_estimate"]
        self.assertEqual(bench.solo_stats(games, 0)["rounds_estimates"]["unknown"], 1)
        self.assertNotIn("rounds_estimates", bench.solo_stats([games[0]], 0))

    def test_per_decision_nearest_rank_and_strict_budget(self):
        a, b = solo(1, [100]), solo(2, list(range(1, 20)))
        result = bench.solo_stats([a, b], 18)
        self.assertEqual([result[f"p{q}_us"] for q in (50, 95, 99)], [10, 19, 100])
        self.assertEqual((result["overrun_pct"], result["decisions"]), (10, 20))
        self.assertIsNone(bench.solo_stats([a], 0)["overrun_pct"])

    def test_potential_grade_and_rewind_have_separate_milestones(self):
        game = solo(1, [3])
        self.assertTrue(bench.milestones(game)["potential_gm"])
        game["position"]["ti"]["roll_points"] -= 1
        self.assertTrue(bench.milestones(game)["invisible_survived"])
        self.assertFalse(bench.milestones(game)["potential_gm"])
        game["position"].update(mode="AeMaster", level=1980)
        game["sections"] = [dict(level=2600, frames=17000)]
        self.assertTrue(bench.milestones(game)["reached_2600"])
        self.assertFalse(bench.milestones(game)["rounds"])
        game["position"]["phase"] = "Rounds"
        game["start"] = "Scenario"
        self.assertTrue(bench.milestones(game)["rounds"])
        self.assertFalse(bench.milestones(game)["full_rounds"])

    def test_roll_and_exam_thresholds_require_playing_the_right_roll_to_completion(self):
        game = solo(1, [1])
        game["roll_survived"] = False
        self.assertFalse(bench.milestones(game)["potential_gm"])
        game.update(roll_survived=True, roll_kind="Fading")
        self.assertFalse(bench.milestones(game)["potential_gm"])

    def test_passing_a_gate_differs_from_reaching_it_and_time_excludes_roll(self):
        game = solo(1, [1])
        game["position"].update(mode="Shirase", level=1000, phase="Torikan")
        game.update(grade="S10", roll_survived=False, roll_kind=None,
                    sections=[dict(level=500, frames=8732), dict(level=1000, frames=17899)])
        metrics = bench.milestones(game)
        self.assertTrue(metrics["passed_500"] and metrics["reached_1000"])
        self.assertFalse(metrics["passed_1000"] or metrics["big_survived"])
        game["position"].update(level=1300, phase="Complete", roll=3238)
        game.update(grade="S13", roll_survived=True, roll_kind="Big")
        game["sections"].append(dict(level=1300, frames=21234))
        stats = bench.solo_stats([game], 0)
        self.assertEqual(stats["successes"]["s13_survived"], 1)
        self.assertEqual(stats["mean_finish_frames"], 21234)

    def test_paired_supply_checks_common_rounds_and_counts_all_rounds(self):
        pair = [series(False), series(True)]
        bench.check_pair(pair, 12, "srs")
        summary = bench.versus_stats([pair])
        self.assertEqual(summary["bo3"], dict(W=1, L=0, D=1))
        self.assertEqual(summary["rounds"], dict(W=3, L=1, D=1))
        self.assertEqual(summary["target"]["sent"], 25)
        self.assertEqual(summary["safe"]["cancelled"], 10)
        self.assertEqual(summary["target"]["mean_us"], 10)
        self.assertEqual(summary["target"]["overrun"], 10)
        self.assertEqual(summary["safe"]["max_us"], 51)
        pair[1]["rounds"][0]["seeds"].reverse()
        with self.assertRaises(ValueError):
            bench.check_pair(pair, 12, "srs")

    def test_attack_and_receipt_must_both_balance(self):
        for key in ("raw", "cancelled", "pending", "raised", "sent"):
            pair = [series(False), series(True)]
            pair[1]["rounds"][-1]["players"][1][key] += 1
            with self.assertRaises(ValueError):
                bench.check_pair(pair, 12, "srs")

    def test_invalid_winner_and_unmatched_budgets_are_rejected(self):
        for k, v in [("decisions", 0), ("truncated", 999), ("overrun", 999), ("sent", -1),
                     ("raw", 6.0), ("max_us", 211), ("survived", 1)]:
            pair = [series(False), series(True)]
            pair[0]["rounds"][0]["players"][0][k] = v
            with self.assertRaises(ValueError):
                bench.check_pair(pair, 12, "srs")
        pair = [series(False), series(True)]
        pair[1]["rounds"][-1]["winner"] = 4
        with self.assertRaises(ValueError):
            bench.check_pair(pair, 12, "srs")
        pair = [series(False), series(True)]
        for match in pair:
            match["configs"][1]["width"] = 65
        with self.assertRaises(ValueError):
            bench.check_pair(pair, 12, "srs")

    def test_invalid_medals_and_non_solo_state_are_rejected_before_creation(self):
        with tempfile.TemporaryDirectory() as root:
            folder = Path(root)/"run"
            for args in (["ae-master", "--medals", "0,0,0"], ["shiranui", "--state", __file__]):
                with contextlib.redirect_stderr(io.StringIO()), self.assertRaises(SystemExit):
                    bench.arguments([*args, "--engine", __file__, "--out", str(folder)])
                self.assertFalse(folder.exists())

    def test_verifies_the_pair_and_preserves_a_supplied_scenario_level(self):
        pair = [series(False), series(True)]
        with tempfile.TemporaryDirectory() as root:
            a = bench.arguments(["shiranui", "--engine", __file__, "--trace", "--out", root])
            with patch.object(bench, "invoke", side_effect=[pair, pair]) as invoke:
                bench.game(a, 12, "srs", "target-vs-safe")
                self.assertIn("--trace", invoke.call_args_list[0].args)
                self.assertEqual(invoke.call_args_list[1].args[1], "verify")
            a = bench.arguments(["ti-master", "--engine", __file__, "--state", __file__, "--out", root])
            with patch.object(bench, "invoke", return_value=solo(12,[1])) as invoke:
                bench.game(a, 12, "srs", "target")
                self.assertIn("--state", invoke.call_args.args)
                self.assertNotIn("--level", invoke.call_args.args)

    def test_verify_mismatch_aborts_and_output_is_never_reused(self):
        with tempfile.TemporaryDirectory() as folder:
            args = ["ti-master", "--engine", __file__, "--out", folder, "--style", "srs",
                    "--policy", "target", "--count", "1", "--start", "2", "--trace"]
            with patch.object(bench, "invoke", side_effect=[solo(2, [1]), {}]):
                with self.assertRaisesRegex(ValueError, "verify"):
                    bench.main(args)
            self.assertFalse((Path(folder) / "summary.json").exists())
            with contextlib.redirect_stderr(io.StringIO()), self.assertRaises(SystemExit):
                bench.main(args)
