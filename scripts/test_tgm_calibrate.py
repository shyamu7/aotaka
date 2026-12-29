import contextlib
import io
import json
import unittest
from unittest.mock import patch

import tgm_calibrate as cal


def sample(**changes):
    return dict(dict(id="quad", mode="shirase", position={"style": "Srs", "level": 99},
                     visible=[{"piece": "I"}],
                     action={"hold": False, "path": {"entry": {"x": 0, "irs": 1},
                             "inputs": [{"x": 0, "turn": 0, "drop": "Up"}]}},
                     expected={"cells": [[5, 3], [5, 2], [5, 0], [5, 1]], "lock_frame": 44,
                               "lines": 4, "board": [0]*10, "level": 106}), **changes)


def result(frames=44, roll=0, expired=False):
    return dict(position=dict(level=106, board=[0]*10, frames=frames, roll=roll),
                event=dict(lines=4, expired=expired, lock=dict(cells=[[5, y] for y in range(4)])))


def cli(*rows):
    source = io.StringIO("".join(json.dumps(row)+"\n" for row in rows))
    out = io.StringIO()
    with patch("sys.stdin", source), contextlib.redirect_stdout(out):
        status = cal.main(["-"])
    return status, json.loads(out.getvalue())


class CalibrationTests(unittest.TestCase):
    def test_sampled_buttons_are_checked_including_release_frames(self):
        row = sample(position=dict(level=99, entry=2, frames=41, controls=dict(lead=1, arr=2)))
        row["expected"]["schedule"] = [dict(frame=42, down=[]), dict(frame=43, down=["Right", "Cw1"]),
                                      dict(frame=44, down=["Down"])]
        actual = result()
        actual["schedule"] = [dict(frame=42, down=[]), dict(frame=43, down=["Cw1", "Right"]),
                              dict(frame=44, down=["Down"])]
        with patch.object(cal, "judge", return_value=actual):
            self.assertEqual(cli(row)[0], 0)
            actual["schedule"][0]["down"] = ["Down"]
            code, report = cli(row)
            self.assertEqual(code, 1)
            self.assertEqual(report["first_mismatch"]["fields"]["schedule"]["frame"], 42)
        for bad in (dict(arr=0), dict(das=33), dict(single=0), dict(lead=True), dict(dir=1)):
            with self.assertRaises(ValueError):
                cal.validate(dict(row, position=dict(controls=bad, frames=41)))
        for frames in ([dict(frame=42, down=["Cw1", "Cw1"])], [dict(frame=42, down=["unknown"])],
                       [dict(frame=43, down=[])], [dict(frame=42, down=[]), dict(frame=44, down=[])]):
            with self.assertRaises(ValueError):
                cal.validate(dict(row, expected=dict(schedule=frames)))

    @patch.object(cal, "judge", return_value=result())
    def test_capture_header_pins_the_settings_and_preserves_physical_line_numbers(self, judge):
        profile = dict(source="synthetic", build=27666943, mode="ae-master", style="Ars",
                       start_level=0, vsync=True, previews=1, legacy=True, diagonals=False, no_hold=False)
        row = sample(mode="ae-master", position={"level": 99}, expected={"level": 105})
        code, report = cli(dict(capture=profile), row, dict(row, action=None))
        self.assertEqual((code, report["capture"], report["checked"], report["unknown"]), (1, profile, 1, 1))
        self.assertEqual(report["first_mismatch"]["line"], 2)
        self.assertEqual(judge.call_args.args[1]["position"],
                         dict(level=99, style="Ars", legacy=True, diagonals=False, no_hold=False))

    def test_header_cannot_mix_builds_modes_or_settings_or_hide_an_empty_capture(self):
        profile = dict(source="manual", build=27666943, mode="shirase", style="Srs",
                       start_level=0, vsync=None, previews=0)
        row = sample(action=None)
        header = dict(capture=profile)
        for changes in [dict(build=0), dict(vsync=1), dict(legacy=False), dict(previews=4),
                        dict(start_level=-1), dict(source="made-up"), dict(mode="ae-master")]:
            with self.assertRaises(ValueError):
                cal.compare([json.dumps(dict(capture=dict(profile, **changes))), json.dumps(row)], "unused")
        for rows in [[header], [row, header], [header, header, row],
                     [header, dict(row, mode="ti-master")], [header, dict(row, position={"style": "Ars"})],
                     [header, dict(row, visible=row["visible"]*2)]]:
            with self.assertRaises(ValueError):
                cal.compare(map(json.dumps, rows), "unused")
        code, report = cli(header, row)
        self.assertEqual((code, report["unknown"], report["capture"]), (3, 1, profile))

    def test_sparse_frames_detect_a_wrong_approach_even_when_the_lock_matches(self):
        ans = result()
        cells = [[5, i] for i in range(4)]
        ans["frames"] = [dict(frame=i, cells=cells, block=dict(piece="I", turn=1)) for i in (43, 44)]
        row = sample()
        row["expected"]["frames"] = [
            dict(frame=43, cells=[[4, i] for i in range(4)]),
            dict(frame=44, cells=cells[::-1], block=dict(piece="I", turn=1)),
            dict(frame=45, cells=cells)]
        with patch.object(cal, "judge", return_value=ans):
            code, report = cli(row, dict(row, action=None))
        self.assertEqual((code, report["mismatched"], report["unknown"]), (1, 1, 1))
        self.assertEqual(report["poses"], {"checked": 3, "mismatched": 2})
        first = report["first_mismatch"]["fields"]["frames"]
        self.assertEqual((first["frame"], first["actual"]["cells"]), (43, cells))

    def test_checks_hold_turn_entry_and_mechanics_only_when_annotated(self):
        ans = result()
        ans["position"].update(entry=8, hold=dict(piece="J", turn=1), phase="Playing")
        ans["event"].update(consumed=1, pikii=0, shaved=False, partial=1, thawed=0, raised=False, attack=0)
        exp = dict(entry=8, hold=dict(piece="J", turn=0), phase="Playing", consumed=1, pikii=0,
                   shaved=False, partial=1, thawed=0, raised=False, attack=0)
        with patch.object(cal, "judge", return_value=ans):
            code, report = cli(sample(mode="ae-master", position={"level": 1500}, expected=exp),
                               sample(mode="ae-master", position={"level": 1500}, expected={"hold": {"piece": "J"}}))
        self.assertEqual((code, report["matched"]), (1, 1))
        self.assertEqual(set(report["first_mismatch"]["fields"]), {"hold"})

    @patch.object(cal, "judge", return_value=result())
    def test_mixed_unknown_order_independent_cells_and_partial_observations(self, judge):
        code, r = cli(sample(action=None), sample(), sample(expected={"board": [0]*10}))
        self.assertEqual(code, 0)
        self.assertEqual((r["checked"], r["matched"], r["unknown"], judge.call_count), (2, 2, 1, 2))
        self.assertEqual(r["timing"]["samples"], 1)

    @patch.object(cal, "judge")
    def test_entirely_unknown_is_not_a_pass(self, judge):
        code, r = cli(sample(action=None))
        self.assertEqual((code, r["unknown"], r["first_mismatch"]), (3, 1, None))
        self.assertIsNone(r["timing"]["mean_abs"])
        judge.assert_not_called()

    @patch.object(cal, "judge", side_effect=[result(46), result(40)])
    def test_first_mismatch_keeps_all_different_fields_and_later_times(self, _):
        code, r = cli(sample(action=None), sample(id=7, expected={"level": 105, "lock_frame": 44}), sample())
        self.assertEqual((code, r["mismatched"]), (1, 2))
        first = r["first_mismatch"]
        self.assertEqual((first["id"], first["line"]), (7, 2))
        self.assertEqual(first["fields"]["level"], {"expected": 105, "actual": 106})
        self.assertEqual(first["fields"]["lock_frame"]["actual"], 46)
        self.assertEqual(r["timing"], dict(samples=2, mean_signed=-1, mean_abs=3, max_abs=4))

    @patch.object(cal, "judge", side_effect=[result(41, 3), result(44, 3), result(expired=True)])
    def test_roll_time_does_not_double_count_encore_or_fabricate_locks(self, _):
        code, r = cli(sample(), sample(mode="ae-master"), sample())
        self.assertEqual((code, r["matched"], r["timing"]["samples"]), (1, 2, 2))
        fields = r["first_mismatch"]["fields"]
        self.assertIsNone(fields["lock_frame"]["actual"])
        self.assertIsNone(fields["cells"]["actual"])

    def test_bad_manual_data_is_rejected_even_if_inputs_are_unknown(self):
        bad = [sample(expected=e) for e in [
            {}, {"activ": 4}, {"lines": True}, {"lines": 5}, {"lock_frame": -1},
            {"level": 1301}, {"board": [0]*9}, {"board": [1 << 21]*10},
            {"cells": [[0, 0]]*4}, {"cells": [[10, i] for i in range(4)]},
            {"entry": -1}, {"shaved": 0}, {"hold": {"piece": "P"}}, {"phase": "won"},
            {"frames": []}, {"frames": [{"frame": 10}]},
            {"frames": [{"frame": 10, "cells": [[1, 0]]*4}]},
            {"frames": [{"frame": 10, "block": {"piece": "T", "turn": 4}}]},
            {"frames": [{"frame": 10, "block": {"piece": "T"}}]*2}]]
        bad.extend([sample(mode="typo"), sample(position={"levle": 1}), sample(visible=[]),
                    sample(position={"entry": 256}), sample(position={"hold": {"peice": "I"}}),
                    sample(position={"mode": "TiMaster"}), sample(position={"frames": -1}),
                    sample(visible=[{"piece": "I", "turn": 1}]), sample(version="tgm-trace-v1"),
                    sample(position={"level": 1300}, expected={"cells": [[1, 2*i] for i in range(4)]})])
        for row in bad:
            with self.subTest(row=row), self.assertRaisesRegex(ValueError, "line 1"):
                cal.compare([json.dumps(dict(row, action=None))], "unused")

    def test_empty_data_duplicate_keys_and_engine_failure(self):
        unknown = json.dumps(sample(action=None))
        for lines in ([], [" "], ['{"mode":"shirase",' + unknown[1:]],
                      [json.dumps(sample(position={"frames": float("nan")}, action=None))]):
            with self.assertRaises(ValueError):
                cal.compare(lines, "unused")
        with patch.object(cal, "judge", side_effect=ValueError("blocked spawn")), \
                contextlib.redirect_stderr(io.StringIO()), patch("sys.stdin", io.StringIO(json.dumps(sample()))):
            self.assertEqual(cal.main(["-"]), 2)
