import contextlib
import io
import json
import unittest
from unittest.mock import patch

import tgm_timing as timing


PROFILE = dict(source="synthetic", build=27666943, mode="ae-master", style="Ars",
               start_level=900, vsync=True, device="keyboard", previews=6,
               legacy=False, diagonals=False, no_hold=False)
COLD = dict(id="right", direction=1, start_x=4, precharge=0, x=[5, 5, 5, 6, 6, 7])
WARM = dict(id="left", direction=-1, start_x=4, precharge=2, x=[4, 3, None, 2, 2, 1, 1, 0, 0])


def fit(*rows, header=PROFILE):
    stream = [dict(capture=header), *rows]
    return timing.fit(map(json.dumps, stream))


class TimingTests(unittest.TestCase):
    def test_cold_tap_and_charged_repeat_agree_even_with_missing_cells_and_walls(self):
        report = fit(COLD, WARM)
        self.assertEqual(report["status"], "Unique")
        self.assertEqual(report["controls"], dict(das=4, arr=2))
        self.assertEqual(report["capture"], PROFILE)
        self.assertEqual(report["observed_frames"], 14)
        self.assertEqual(report["missing_frames"], 1)
        self.assertEqual(report["trials"], 2)

    def test_sparse_or_saturated_data_does_not_invent_a_profile(self):
        result = fit(dict(COLD, start_x=7, x=[8, 8, 8, 8]))
        self.assertEqual(result["status"], "Ambiguous")
        self.assertIsNone(result["controls"])
        self.assertEqual(result["candidates"], 1024)
        self.assertGreater(fit(dict(COLD, precharge=9, x=[5, 5, 6]))["candidates"], 1)
        self.assertEqual(fit(dict(COLD, x=[5, 5, 6, 6, 7]))["candidates"], 2)
        self.assertEqual(fit(dict(COLD, x=[5, 5, 6, 6, 7]),
                             dict(WARM, precharge=1, x=[3, 3, 2]))["controls"], dict(das=1, arr=2))

    def test_contradiction_is_reported_at_the_first_impossible_observation(self):
        report = fit(COLD, dict(WARM, x=[4, 3, 2, 2]))
        self.assertIsNone(report["controls"])
        self.assertEqual(report["status"], "Contradiction")
        self.assertEqual(report["first_conflict"], dict(id="left", line=3, active=3, x=2))

    def test_filters_bad_annotations_instead_of_treating_them_as_unknown(self):
        for change in (dict(x=[]), dict(x=[None]), dict(x=[True]), dict(x=[9]),
                       dict(direction=0), dict(direction=True), dict(start_x=-1),
                       dict(precharge=256), dict(id=""), dict(das=5)):
            with self.subTest(change=change), self.assertRaises(ValueError):
                fit(dict(COLD, **change))
        for profile in (dict(PROFILE, device=""), dict(PROFILE, build=0),
                        dict(PROFILE, vsync=1), dict(PROFILE, start_level=True)):
            with self.assertRaises(ValueError):
                fit(COLD, header=profile)
        with self.assertRaises(ValueError):
            fit(COLD, COLD)
        with self.assertRaises(ValueError):
            fit()
        with self.assertRaises(ValueError):
            timing.fit(['{"capture":{},"capture":{}}'])
        with self.assertRaises(ValueError):
            timing.fit([json.dumps(COLD)])

    def test_exit_codes_separate_unknown_bad_and_contradictory_data(self):
        for rows, code in (([COLD], 0), ([dict(COLD, x=[4])], 1), ([], 2), ([dict(COLD, x=[5])], 3)):
            stream = io.StringIO("\n".join(map(json.dumps, [dict(capture=PROFILE), *rows])))
            with patch("sys.stdin", stream), contextlib.redirect_stdout(io.StringIO()), \
                    contextlib.redirect_stderr(io.StringIO()):
                self.assertEqual(timing.main(["-"]), code)
