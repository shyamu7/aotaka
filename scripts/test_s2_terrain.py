"""Cross-check the S2 terrain report independently of external replay files."""
from copy import deepcopy
import unittest

import s2_terrain as study


def spin_double():
    # Adapted from the two-lock example 495 / 1 / 90. Rows run bottom-up.
    identity = dict(who="test", file=1, round=1)
    prev = dict(ply=1, piece="T", visible="JSTJZL", held="T", swap=True, spin="none",
                lines=0, risen=0, board=["SZZ...ZZOO", "ZZ.....ZOO"],
                cells=[[3, 0], [2, 1], [3, 1], [4, 1]])
    cells = [[4, 0], [5, 0], [5, 1], [6, 1]]
    current = dict(ply=2, piece="S", visible="STJZLO", held="J", swap=False,
                   board=["SZZT..ZZOO", "ZZTTT..ZOO"], cells=cells, fr=1411,
                   spin="mini", lines=2, risen=0, incoming=0, dig=0, pc=True,
                   raw=[2, 5], sent=[2, 5], ren=0, b2b=8, btb=9, released=0,
                   turn=dict(key="C", post=cells[::-1]))
    side = dict(**identity, check=[True] * 5, locks=[prev, current], final={"board": []})
    opt = dict(piece="S", hold=False, spin="mini", lines=2, raw=[2, 5], dig=0,
               cells=cells[::-1], holes=0, pc=True)
    other = dict(opt, piece="J", hold=True, cells=[[4, 0], [5, 0], [5, 1], [5, 2]],
                 lines=1, pc=False, raw=[1])
    audit = [dict(**identity, ply=1, witness="LFH", equal=True, options=[]),
             dict(**identity, ply=2, witness="SCCH", equal=True,
                  options=[opt, deepcopy(opt), other])]
    return side, audit


class TerrainTest(unittest.TestCase):
    def test_use_decisions_as_the_denominator(self):
        side, audit = spin_double()
        stats, (case,) = study.collect([side], audit)
        self.assertEqual((case["prev"]["holes"], case["holes"], case["end"]), (0, 1, 0))
        self.assertEqual(case["roof"], [[4, 1]])
        self.assertTrue(case["capped"])
        n = stats["players"]["test"]
        self.assertEqual([n[k] for k in ("rounds", "locks", "possible", "spins", "used",
                                         "capped", "repaired_added", "SZ_clean", "SZ_clean_used",
                                         "JL_clean", "JL_clean_used")],
                         [1, 2, 1, 1, 1, 1, 1, 1, 1, 1, 0])
        self.assertEqual([a["selected"] for a in case["options"]], [True, True, False])

    def test_ignore_new_caps_if_coordinates_were_shifted_or_already_blocked(self):
        side, _ = spin_double()
        p, m = side["locks"]
        for kwargs in ({"lines": 1}, {"risen": 1}, {"board": m["board"]}):
            self.assertFalse(study.capped(dict(p, **kwargs), m["cells"]))
        self.assertFalse(study.capped(None, m["cells"]))
        self.assertEqual(study.holes([]), 0)

    def test_missing_or_repeated_records_cannot_shift_the_pairing(self):
        side, a = spin_double()
        for rounds, choices, error in [
                ([side], a[1:], "mismatched"), ([side], a[:1], "mismatched"),
                ([side], a * 2, "extra candidates"), ([side] * 2, a * 2, "duplicate"),
                ([dict(side, check=[False] * 5)], a, "round totals")]:
            with self.assertRaisesRegex(ValueError, error):
                study.collect(rounds, choices)
        a[0]["witness"] = None
        self.assertEqual(study.collect([side], a)[0]["missing"][0]["ply"], 1)
        a[1]["witness"] = None
        with self.assertRaisesRegex(ValueError, "missing observed spin"):
            study.collect([side], a)

    def test_reject_disagreement_on_the_lock(self):
        for kind, msg in [("lines", "line count"), ("cell", "overlapping"),
                          ("raw", "missing observed spin"), ("equal", "raw attack"),
                          ("post", "moved after rotation"), ("holes", "field after spin")]:
            side, a = spin_double()
            m = side["locks"][1]
            if kind == "lines":
                m["lines"] = 1
            elif kind == "cell":
                m["cells"][0] = [2, 0]
            elif kind == "raw":
                m["raw"] = [7]
            elif kind == "post":
                m["turn"]["post"] = []
            elif kind == "equal":
                a[1]["equal"] = False
            else:
                a[1]["options"][0]["holes"] = 1
            with self.subTest(kind=kind), self.assertRaisesRegex(ValueError, msg):
                study.collect([side], a)

    def test_replay_text_stays_inside_json_script(self):
        page = study.page({"who": "</script><script>example()"})
        self.assertNotIn("__S2_CASES__", page)
        self.assertNotIn("<script>example()", page)
        self.assertIn(r"\u003c/script>", page)


if __name__ == "__main__":
    unittest.main()
