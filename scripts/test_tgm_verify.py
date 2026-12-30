import argparse
import json
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import tgm_bench as bench
import tgm_verify as verify
from test_tgm_bench import solo


class VerifyBatchTests(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.path = Path(folder.name)
        self.options = argparse.Namespace(engine="my-local-engine", timeout=10)
        self.manifest = self.path / "run.json"
        self.manifest.write_text(json.dumps(dict(engine="do-not-run-this-path", mode="ti-master", trace=True,
                        start=2, count=1, style="srs", policy="target", budget_us=0,
                        level=0, limit=2, previews=3, width=8, depth=3, nodes=0, adaptive=False,
                        legacy=False, diagonals=False, no_hold=False, practice=False, medals=None)))
        game = solo(2, [100, 200])
        self.row = json.dumps(dict(seed=2, style="srs", policy="target", data=game))+"\n"
        self.rows = self.path / "games.jsonl"
        self.rows.write_text(self.row)
        summary = dict(srs=dict(target=bench.solo_stats([game], 0)))
        self.report = self.path / "summary.json"
        self.report.write_text(json.dumps(summary))
        self.trace = self.path / "srs-target-2.jsonl"
        header = dict(seed=2, initial=dict(mode="TiMaster", style="Srs", level=0, legacy=False,
                      diagonals=False, no_hold=False, ae=dict(practice=False)), max_locks=2,
                      previews=3, config=dict(policy="Target", width=8, depth=3, nodes=0,
                      budget_us=0, adaptive=False))
        header["initial"]["entry"] = 0
        turns = [dict(search=dict(latency_us=t), event=dict(expired=False), position=dict(entry=5),
                      action=dict(hold=i == 1, path=dict(entry=dict(x=0, irs=0),
                                  inputs=[dict(x=0, turn=0, drop="Down")])))
                 for i, t in enumerate((100, 200))]
        self.trace.write_text("".join(json.dumps(r)+"\n" for r in (header, *turns, {})))
        game.pop("latencies_us")
        call = patch.object(bench, "invoke", return_value=game)
        self.invoke = call.start()
        self.addCleanup(call.stop)

    def test_only_measured_top_out_contributes_a_sample(self):
        for measured, expected in [(False, []), (True, [0])]:
            search = {"latency_us": 0}
            if measured:
                search["measured_no_action"] = True
            turns = [json.dumps(dict(action=None, search=search)), "{}"]
            self.assertEqual(verify.solo_timings(turns, {}, None, "srs", "target"), expected)

    def test_uses_explicit_engine_checks_every_record_and_leaves_no_new_files(self):
        before = {p: p.read_bytes() for p in self.path.iterdir()}
        stats = verify.audit(self.path, self.options)
        self.invoke.assert_called_once_with(self.options, "verify", self.trace)
        self.assertEqual((stats["traces"], stats["decisions"]), (1, 2))
        self.assertEqual(stats["latency"]["srs"]["target"]["p95_us"], 200)
        self.assertEqual(before, {p: p.read_bytes() for p in self.path.iterdir()})

    def test_missing_swapped_or_duplicate_rows_and_mixed_budgets_are_rejected(self):
        for lines in ("", self.row*2, self.row.replace("target", "safe"),
                      self.row.replace("100, 200", "200, 100")):
            self.rows.write_text(lines)
            with self.assertRaises(ValueError):
                verify.audit(self.path, self.options)
        self.rows.write_text(self.row)
        self.manifest.write_text(self.manifest.read_text().replace('"width": 8', '"width": 16'))
        with self.assertRaises(ValueError):
            verify.audit(self.path, self.options)

    def test_summary_and_raw_report_must_be_reproducible(self):
        self.invoke.return_value["grade"] = "GM"
        with self.assertRaisesRegex(ValueError, "result"):
            verify.audit(self.path, self.options)
        self.invoke.return_value["grade"] = "MM"
        self.report.write_text("{}")
        with self.assertRaisesRegex(ValueError, "summary"):
            verify.audit(self.path, self.options)

    def test_button_profile_is_part_of_the_recorded_rules(self):
        p = dict(das=9, arr=2, lead=1, single=True)
        args = bench.arguments(["ti-master", "--engine", __file__, "--controls", "--das", "9",
                               "--arr", "2", "--single-turn", "--out", str(self.path/"new")])
        self.assertEqual(args.controls, p)
        manifest = json.loads(self.manifest.read_text())
        self.manifest.write_text(json.dumps(dict(manifest, controls=p)))
        with self.assertRaisesRegex(ValueError, "controls"):
            verify.audit(self.path, self.options)
        h, *lines = self.trace.read_text().splitlines()
        h = json.loads(h)
        h["initial"]["controls"] = p
        self.trace.write_text("\n".join([json.dumps(h), *lines])+"\n")
        self.options.input_lag_us = 16600
        summary = verify.audit(self.path, self.options)
        self.assertEqual(summary["traces"], 1)
        info = summary["latency"]["srs"]["target"]["first_press"]
        self.assertEqual((info["plans"], info["buffered"], info["compute_late"],
                          info["with_lag_late"], info["lag_us"]), (2, 1, 0, 1, 16600))
        p["lead"] = 2
        self.manifest.write_text(json.dumps(dict(manifest, controls=p)))
        with self.assertRaisesRegex(ValueError, "controls"):
            verify.audit(self.path, self.options)

    def test_first_press_keeps_neutral_samples_and_arrival_at_a_new_round(self):
        key = dict(x=0, turn=0, drop="None")
        action = dict(hold=False, path=dict(entry=dict(x=0, irs=0), inputs=[key, dict(key, x=1)]))
        self.assertEqual(verify.first_press(action, 4, 1), 6)
        self.assertIsNone(verify.first_press(dict(action, path=dict(action["path"], inputs=[key])), 0, 1))
        action["path"]["entry"]["irs"] = 1
        self.assertEqual(verify.first_press(action, 4, 2), 3)
        stats = verify.press_stats([(16666, 1, False), (16667, 1, False), (33333, 2, True)], 1)
        self.assertEqual((stats["compute_late"], stats["with_lag_late"]), (1, 3))
        rounds = [dict(players=[dict(decisions=2), dict(decisions=1)]),
                  dict(players=[dict(decisions=1), dict(decisions=1)])]
        tape = [dict(seat=s, at=t, action=action) for s, t in ((0, 5), (1, 6), (0, 11), (0, 7), (1, 8))]
        self.assertEqual([entry for _, entry in verify.versus_entries(tape, [dict(rounds=rounds)])],
                         [3, 4, 4, 5, 6])

    def test_old_batches_are_rated_without_rewriting_them_or_masking_tampering(self):
        def amend(path, **changes):
            path.write_text(json.dumps(dict(json.loads(path.read_bytes()), **changes)))
        amend(self.manifest, mode="ae-master")
        header, *tail = self.trace.read_text().splitlines()
        header = json.loads(header)
        header["initial"]["mode"] = "AeMaster"
        self.trace.write_text("\n".join([json.dumps(header), *tail])+"\n")
        data = json.loads(self.row)["data"]
        data.update(position=dict(mode="AeMaster", phase="Rounds", level=2600,
                                  ae=dict(rewind_level=1776, finish_ice=1)),
                    grade="GM Rounds", roll_kind="Encore", roll_survived=True)
        amend(self.rows, data=data)
        self.report.write_text(json.dumps(dict(srs=dict(target=bench.solo_stats([data], 0)))))
        rank = dict(base="Rounds-Six", estimated="King of Rounds", rewind_level=1776,
                    finish_ice=1, ice_bonus=29, applied_bonus=8)
        self.invoke.return_value = dict(data, rounds_estimate=rank)
        del self.invoke.return_value["latencies_us"]
        old = {p: p.read_bytes() for p in self.path.iterdir()}
        result = verify.audit(self.path, self.options)
        self.assertEqual(result["rounds_estimates"]["srs"]["target"]["bonus_only_king"], 1)
        self.assertEqual(old, {p: p.read_bytes() for p in self.path.iterdir()})
        amend(self.rows, data=dict(data, rounds_estimate=dict(rank, estimated="Rounds")))
        with self.assertRaisesRegex(ValueError, "result"):
            verify.audit(self.path, self.options)
        self.invoke.return_value["grade"] = "GM"
        amend(self.rows, data=data)
        with self.assertRaisesRegex(ValueError, "result"):
            verify.audit(self.path, self.options)
