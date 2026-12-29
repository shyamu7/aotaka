"""Tests for the duel replay report."""
from pathlib import Path
import tempfile
import unittest

from pressure import study


class PressureTests(unittest.TestCase):
    def test_asymmetric_waits_do_not_count_as_locks_or_split_a_spin_pair(self):
        with tempfile.TemporaryDirectory() as root:
            path = Path(root)
            (path / "games.csv").write_text("pair,result,file\n1,D,game\n")
            stats = f"atk=4 send=4 combo_bonus=0 b2b=true b2b_bonus=0 rise=0 streak=1 cols={'0'*100}"
            events = [f"500 X | P1 T/Full lines=2 {stats}",
                      *(f"{t} X | P1 wait" for t in range(600, 1000, 100)),
                      f"1000 X | P1 I/None lines=4 {stats}"]
            (path / "game").write_text("\n".join(["header", *events, "end"]))
            counts = study([path])["all"]
            self.assertEqual((counts["locks"], counts["tsd_quad"], counts["windows"]), (2, 1, 0))
            self.assertEqual(counts["tsd_quad_4"], 1)

    def test_t_rates_use_locked_t_and_distinguish_clear_types(self):
        with tempfile.TemporaryDirectory() as root:
            path = Path(root)
            (path / "games.csv").write_text("pair,result,file\n1,D,game\n")
            locks = [("T/Full", i) for i in range(4)] + [
                ("T/Mini", 1), ("T/None", 2), ("T/None", 0), ("I/None", 4)]
            events = [
                f"500 X | P1 {piece} lines={lines} atk=0 send=0 combo_bonus=0 "
                f"pc={'true' if i == 5 else 'false'} b2b=false b2b_bonus=0 "
                f"rise=0 streak=0 cols={'0'*100}"
                for i, (piece, lines) in enumerate(locks)
            ]
            (path / "game").write_text("\n".join(["header", *events, "end"]))
            stats = study([path])
            counts = stats["all"]
            self.assertEqual([counts[k] for k in (
                "t", "tss", "tsd", "tst", "t_other_clear", "t_no_clear", "t_pc")],
                [7, 1, 1, 1, 2, 2, 1])
            self.assertEqual(counts["t_multi_share"], round(2/7, 5))
            self.assertEqual(counts["t_full_share"], round(3/7, 5))
            self.assertEqual(counts["t_spin_share"], round(4/7, 5))
            self.assertEqual(counts["t_mini_clear"], 1)
            self.assertEqual(counts["t_no_clear_then_pc"], 0)
            self.assertIsNone(stats["high"]["t_full_share"])

    def test_tt_is_detected_before_lock_and_pc_uses_a_four_lock_window(self):
        with tempfile.TemporaryDirectory() as root:
            path = Path(root)
            (path / "games.csv").write_text("pair,result,file\n1,D,game\n")
            events = []
            for i, piece in enumerate("ITTTIIII"):
                # A PC four locks after the TT, then another immediately.
                # The first non-clearing T is already outside the window.
                events.append(
                    f"500 X | P1 {piece}/None lines={int(i >= 6)} atk=0 send=0 "
                    f"combo_bonus=0 pc={str(i >= 6).lower()} b2b=false b2b_bonus=0 "
                    f"held={'Some(T)' if i == 1 else 'None'} queue=[T, I] "
                    f"rise=0 streak=0 cols={'0'*100}")
            (path / "game").write_text("\n".join(["header", *events, "end"]))
            counts = study([path])["all"]
            self.assertEqual((counts["tt"], counts["tt_no_clear"]), (1, 1))
            self.assertEqual(counts["t_no_clear_then_pc"], 2)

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

    def test_rolling_spikes_separate_raw_and_net_and_restart_at_match_boundary(self):
        with tempfile.TemporaryDirectory() as root:
            path = Path(root)
            (path / "games.csv").write_text("pair,result,file\n1,W,a\n1,L,b\n")
            for name, stamps in (("a", [500, 1500, 2500, 3000, 4001]), ("b", [500])):
                events = [
                    f"{t} X | P1 I/None lines=4 atk=10 send=5 combo_bonus=0 "
                    f"b2b=true b2b_bonus=0 rise=0 streak=1 cols={'0'*100}" for t in stamps]
                (path / name).write_text("\n".join(["header", *events, "end"]))
            r = study([path])["all"]
            self.assertEqual((r["raw_peak"], r["net_peak"]), (40, 20))
            self.assertEqual((r["raw_20"], r["raw_30"], r["net_20"]), (1, 1, 1))
            self.assertEqual(r["raw_20_per_game"], 0.5)
            self.assertEqual(r["raw_20_per_1k"], 166.66667)
