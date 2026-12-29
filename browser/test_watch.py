"""Run with python3 -B browser/test_watch.py from the repository root."""
import unittest
from watch import CC_STYLES, comparison, match_args, render, requested_match


def replay(action):
    start = dict(locks=0)
    lock = dict(locks=1, move=dict(action=action))
    return dict(seed="42", periods=[500, 700], phase_ms=20, forfeit=False,
                times=[0, 500, 720], frames=[[start, start], [lock, start],
                                             [dict(locks=1, move=None), lock]])


class WatchTest(unittest.TestCase):
    def test_timed_cc_style_is_optional_and_allowlisted(self):
        headers = {"X-Mode": "cc", "X-PPS": "3.25"}
        original = requested_match(headers)
        self.assertEqual(len(original), 3)
        self.assertEqual(original[2], str(1000/3.25))
        for style in CC_STYLES:
            command = requested_match({**headers, "X-Style": style})
            self.assertEqual(command[1:3], original[1:])
            self.assertEqual(command[3:], () if style == "duel" else (style,))
        with self.assertRaises(ValueError):
            requested_match({**headers, "X-Style": "--replay"})

    def test_configured_timeout_only_changes_the_viewer_label(self):
        match = replay("PH")
        short = render(match)
        extended = render(match, 300)
        self.assertIn("生成限时 60 秒", short.decode())
        self.assertEqual(short.replace("生成限时 60 秒".encode(), "生成限时 300 秒".encode()), extended)

    def test_compare_aligns_the_first_real_lock_and_one_seat(self):
        a, b = replay("PH"), replay("SRH")
        match = comparison(a, b)
        self.assertEqual((match["divergence"], match["seat"]), (1, 0))
        b["frames"][1] = a["frames"][1]
        self.assertEqual(comparison(a, b)["seat"], 1)
        with self.assertRaises(ValueError):
            comparison(a, a)
        for changed in [dict(seed="43"), dict(periods=[500, 690]), dict(phase_ms=30),
                        dict(times=[0, 500, 721]), dict(forfeit=True)]:
            with self.assertRaises(ValueError):
                comparison(a, dict(b, **changed))
        b["frames"][2][0]["move"] = dict(action="PH")
        with self.assertRaises(ValueError):
            comparison(a, b)

    def test_export_escapes_script_tags_and_honors_fractional_clocks(self):
        self.assertNotIn(b"</script><script>", render(replay("</script><script>")))
        self.assertEqual(match_args(1, 3.25, ["spin", "spin-ren"], 4.25),
                         ("--lab", "1", "spin", "spin-ren", str(1000/3.25), str(1000/4.25)))
        for rate in [0, -1, 1001, float("nan")]:
            with self.assertRaises(ValueError):
                match_args(1, 2, ["spin", "spin-ren"], rate)

    def test_shorter_equivalent_rotation_does_not_hide_a_later_real_change(self):
        a, b = replay("PCCH"), replay("PFH")
        a["frames"][1][0]["move"].update(cells=[1], spin="None")
        b["frames"][1][0]["move"].update(cells=[1], spin="None", requires_180=False,
                                         steps=[["F",1,1,[1]]], dig_needs="F", ren_needs="")
        b["frames"][2][1] = dict(locks=1, move=dict(action="PFH", cells=[2], spin="None"))
        self.assertEqual(comparison(a, b)["divergence"], 2)
        b["frames"][1][0]["move"]["action"] = "SFH"
        self.assertEqual(comparison(a, b)["divergence"], 1)
        b["frames"][1][0]["move"]["action"] = "PFH"
        b["frames"][1][0]["move"]["spin"] = "Mini"
        self.assertEqual(comparison(a, b)["divergence"], 1)


if __name__ == "__main__":
    unittest.main()
