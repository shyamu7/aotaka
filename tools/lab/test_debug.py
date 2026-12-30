import unittest

from . import encode
from .debug import candidates, journal_link, validate_plan
from .projection import parse
from .test_training import row


class DebugTests(unittest.TestCase):
    def test_current_type_filter_includes_matching_hold_and_masks_old_fields(self):
        r = row()
        r["observation"].update(visible="IT", hold=None)
        old = list(candidates(r, True))
        self.assertEqual([c[3] for c in old], ["PH", "PLH"])
        self.assertIsNone(old[0][-2])
        r["observation"]["hold"] = "I"
        trace = r["training"]
        trace.update(score_unit="native_integer", scale=1)
        a, b, masked = trace["candidates"]
        for c in (a, b, masked):
            c.update(hold=c["input"].startswith("S"), immediate=7, gain=12, position=9988)
        masked.update(gain=None, position=None)
        self.assertEqual(len(list(candidates(r, True))), 3)
        b["gain"] += 1
        with self.assertRaises(ValueError):
            list(candidates(r, False))

    def test_plan_must_begin_with_actual_placement(self):
        step = dict(piece="T", cells=[[4, 1], [3, 0], [4, 0], [5, 0]], hold=True, lines=1)
        plan = dict(steps=[step], target=1, available=3)
        action = dict(piece="T", cells=step["cells"][::-1], input="SH")
        validate_plan(plan, action)
        with self.assertRaises(ValueError):
            validate_plan(plan, dict(action, input="PH"))
        with self.assertRaises(ValueError):
            validate_plan(dict(plan, target=2), action)

    def test_session_link_uses_recording_and_config_not_just_seed(self):
        rows = [dict(event=kind, data=data, seq=i, elapsed_us=10 * i)
                for i, (kind, data) in enumerate([
                    ("start", dict(schema=1)), ("match", dict(digest="cfg")),
                    ("recorded", dict(record_sha256="r", digest="cfg")), ("stop", dict(ok=True))])]
        raw = b"\n".join(map(encode, rows))
        source = dict(config_digest="cfg", recording_sha256="r")
        self.assertEqual(journal_link(raw, source)["elapsed_us"], 30)
        with self.assertRaises(ValueError):
            journal_link(raw, dict(source, recording_sha256="other"))
        with self.assertRaises(ValueError):
            journal_link(raw.splitlines()[0], source)

    def test_projection_totals_are_complete_and_later_experiments_are_excluded(self):
        text = "".join(f"[{k}] root_value=1.2 missing_keys=0\n[{k}] branches: 4L 209 | 2L 0 | dead 1\n"
                       for k in ("base", "base+ext"))
        self.assertEqual(parse(text, False)["branches"]["base"]["dead"], 1)
        with self.assertRaises(ValueError):
            parse(text.replace("209", "210"), False)
        with self.assertRaises(ValueError):
            parse("[H1]" + text, False)
        with self.assertRaises(ValueError):
            parse(text, True)
        info = parse("member scan: 9 fields | base FN = 3 | ext-only FN = 1\n" + text, True)
        self.assertEqual(info["membership"]["base_misses"], 3)
