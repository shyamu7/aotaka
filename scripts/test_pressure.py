"""Tests for the synchronous, two-pieces-per-second replay report."""
from pathlib import Path
import tempfile
import unittest

from pressure import study


class PressureTests(unittest.TestCase):
    def test_send_windows_reset_and_exclude_forfeits(self):
        with tempfile.TemporaryDirectory() as root:
            path = Path(root)
            (path / "games.csv").write_text(
                "pair,result,file\n1,W,a\n1,L,b\n2,F,missing\n")
            for name, sends in (("a", [4, 4, 0]), ("b", [0, 0, 4, 4, 0, 0, 0])):
                events = [
                    f"500 X | P1 I/None lines=4 atk=4 send={sent} combo_bonus=0 "
                    f"pc={str(sent == 0).lower()} cancel={4-sent} dead=false b2b=true b2b_bonus=0 rise=0 streak=1 cols={'0'*100}"
                    for sent in sends
                ]
                (path / name).write_text("\n".join(["header", *events, "end"]))
            totals = study([path])["all"]
            self.assertEqual(totals["pc"], 6)
            self.assertEqual(totals["cancelled"], 24)
            self.assertEqual(totals["windows"], 4)
            self.assertEqual(totals["bursts"], 3)
            self.assertEqual(totals["burst_rate"], 0.75)
