import json
from pathlib import Path
import sys
import tempfile
import unittest

from . import ENGINE, encode
from .assess import (analyze, budget, episodes, loss_window, measured, parser,
                     percentile, run, summarize)
from .reports import reports


def turn(ply, **kwargs):
    return dict(dict(ply=ply, channel=None, target=None, lines=0, rise=0, pc=False,
                     reset=None, cut=False), **kwargs)


class Assessment(unittest.TestCase):
    def test_repeated_route_is_one_attempt_and_final_lock_can_deliver(self):
        steps = [turn(2, target=3), turn(3, target=2), turn(4, target=1, pc=True, rise=2)]
        self.assertEqual(list(episodes(steps)),
                         [dict(kind="pc", start=2, end=4, due=4, reason="success")])
        for turn3, cause in [(turn(3, rise=1), "rise"), (turn(3, reset="meter"), "meter"),
                             (turn(3), "expired")]:
            result, = episodes([turn(2, target=2), turn3])
            self.assertEqual(result["reason"], cause)

    def test_channel_change_and_unfinished_routes(self):
        outcomes = list(episodes([turn(1, channel=0, lines=1), turn(2, channel=0),
                                  turn(3, channel=0, lines=1), turn(4, channel=2),
                                  turn(5, channel=1, target=3)]))
        self.assertEqual([e["reason"] for e in outcomes], ["success","switch","censored","censored"])
        self.assertEqual(outcomes[0]["start"], 2)
        self.assertEqual(outcomes[0]["channel"], 0)

    def test_loss_has_no_inferred_meter(self):
        view = loss_window([dict(pending=None, height=17, sent=0, rise=2, cancelled=4, fallback=False)])
        self.assertIsNone(view["peak_pending"])
        self.assertEqual((view["rises"],view["cancelled"]), (2,4))

    def test_missing_timings_and_censored_attempts_are_not_losses(self):
        self.assertEqual(percentile(range(20), 95), 18)
        seat = analyze([])
        seat["episodes"] = [dict(kind="pc", reason="censored")]
        summary = summarize([dict(result="limit", seats=dict(candidate=seat,baseline=seat))], "candidate")
        self.assertIsNone(summary["p95_us"])
        self.assertIsNone(summary["tactics"]["pc"]["success_rate"])
        self.assertEqual((summary["limit"],summary["losses"]), (1,0))

    def test_reject_unequal_caps_and_expiration(self):
        def seat(n):
            return dict(search=dict(max_expansions=n,budget_us=0), opponent=dict(enabled=False))
        with self.assertRaises(ValueError):
            budget(dict(left=seat(2),right=seat(1)))
        with self.assertRaises(TimeoutError):
            measured([sys.executable,"-c","import time; time.sleep(10)"], .04)

    @unittest.skipUnless(ENGINE.is_file(), "build release engine first")
    def test_publish_alarm_only_after_both_legs_and_never_overwrite(self):
        with tempfile.TemporaryDirectory() as work:
            folder = Path(work) / "assessment" / "20260101T110000-000000Z"
            args = parser().parse_args(["--games","s1","--algorithms","graph","--frames","48",
                                        "--pairs","1","--out",str(folder),"--max-rss-mib",".01"])
            self.assertEqual(run(args), 1)
            rows = [json.loads(r) for r in (folder / "games.jsonl").read_bytes().splitlines()]
            self.assertEqual([r["candidate"] for r in rows], ["left","right"])
            self.assertEqual(rows[0]["seed"],rows[1]["seed"])
            item, = reports(Path(work))
            self.assertEqual(item["game"], "tetrio-s1")
            self.assertIn("超限", item["title"])
            self.assertNotIn(work, str(item))
            with self.assertRaises(FileExistsError):
                run(args)
            path = folder / "summary.json"
            data = json.loads(path.read_bytes())
            data["runs"][0]["algorithm"] = "/private/bot"
            path.write_bytes(encode(data))
            self.assertFalse(reports(Path(work)))
