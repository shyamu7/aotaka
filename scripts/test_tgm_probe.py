import unittest

import tgm_probe as probe


class ProbeTests(unittest.TestCase):
    def setUp(self):
        self.state = dict(entry=3, frames=10, mode="Shirase", roll=0, controls=dict(lead=1))
        self.buttons = [dict(frame=i, down=k) for i, k in enumerate(
            [[], ["Hold"], ["Hold"], ["Down"]], 11)]
        self.turn = dict(action=dict(hold=True, path=dict(entry=dict(x=0, irs=0), inputs=[{}])),
                         visible=[dict(piece="T"), dict(piece="O")], event=dict(expired=False))

    def respond(self, op, data, *, leak=False, drift=False):
        late = data["action"]["path"]["entry"].get("late", 0)
        if op == "confirm":
            if data["observed_buttons"] == self.buttons[:3]:
                return dict(status="Match", next=self.buttons[3])
            return dict(status="Mismatch", next=self.buttons[3] if leak else None)
        actual = self.buttons.copy()
        if late:
            actual[1] = dict(frame=12, down=[])
        return dict(schedule=actual, frames=[dict(frame=13), dict(frame=14)], event=self.turn["event"],
                    position=dict(level=100-int(late and drift)))

    def test_delay_only_the_current_chord_and_confirm_the_unchanged_spawn(self):
        counts = probe.check_turn(self.state, self.turn, self.respond)
        self.assertEqual(counts["buffered"], 1)
        self.assertEqual(counts["button_frames"], 4)
        self.assertNotIn("late", self.turn["action"]["path"]["entry"])
        self.assertEqual(self.state["controls"]["lead"], 1)

    def test_stale_commands_or_post_lock_drift_are_failures(self):
        for change in [dict(leak=True), dict(drift=True)]:
            with self.assertRaises(ValueError):
                probe.check_turn(self.state, self.turn, lambda op, data: self.respond(op, data, **change))

    def test_bad_button_history_cannot_count_as_an_executable_path(self):
        for buttons in (["Left", "Right"], ["Hold", "Hold"], ["Hold"], ["Up", "Down"]):
            self.buttons[3] = dict(frame=14, down=buttons)
            with self.assertRaises(ValueError):
                probe.check_turn(self.state, self.turn, self.respond)

    def test_expiry_must_have_no_schedule(self):
        self.turn["event"]["expired"] = True
        with self.assertRaises(ValueError):
            probe.check_turn(self.state, self.turn, self.respond)
        self.buttons.clear()
        result = probe.check_turn(self.state, self.turn, self.respond)
        self.assertEqual(result["expired"], 1)
        self.assertNotIn("buffered", result)
