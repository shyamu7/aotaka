from pathlib import Path
from tempfile import TemporaryDirectory
import unittest

from adaptive_pairs import summarize, waves, wave_rates, wave_stats


def match(seed, seat):
    sides = [
        "T/Full lines=2 pc=false atk=4 cancel=0 send=4 rise=0 dead=false",
        "I/None lines=0 pc=false atk=0 cancel=0 send=0 rise=0 dead=true",
    ]
    ends = ["locks=1 attack=4 sent=4", "locks=1 attack=0 sent=0"]
    return (f"tm-local-v3 {seed} 333.333333 333.333333\n"
            f"333 PH PH | P1 {sides[seat]} | P2 {sides[1-seat]}\n"
            f"end winner=P{seat+1} time=333ms | P1 {ends[seat]} | P2 {ends[1-seat]}\n")


class AdaptivePairs(unittest.TestCase):
    def test_swapped_seats_and_invalid_inputs(self):
        with TemporaryDirectory() as directory:
            root = Path(directory)
            (root / "7-left.tmr").write_text(match(7, 0))
            right = root / "7-right.tmr"
            with self.assertRaises(FileNotFoundError):
                summarize(root, [7])
            for invalid in (match(8, 1), match(7, 1).replace("333.333333", "250.250000"),
                            match(7, 1).replace("send=4", "send=3")):
                right.write_text(invalid)
                with self.assertRaises(ValueError):
                    summarize(root, [7])
            right.write_text(match(7, 1))
            result = summarize(root, [7])
            self.assertEqual(result["results"], {"W": 2})
            self.assertEqual(result["candidate"]["tsd"], 2)
            self.assertEqual(result["control"]["sent"], 0)
            self.assertEqual(result["median"], 400)

    def test_wave_measurement_begins_after_receipt(self):
        quiet = (0, 0, 0, False)
        packet = (4, 5, 2, False)
        prefix = [packet] + [quiet] * 5 + [packet]
        self.assertEqual(waves(prefix), {"censored": 1})
        self.assertEqual(waves(prefix + [quiet] * 6)["survived"], 1)
        self.assertEqual(waves(prefix + [(0, 3, 1, True)]),
                         {"observed": 1, "survived": 0, "rise": 3, "sent": 1})
        self.assertFalse(waves([packet] + [quiet] * 6 + [packet]))
        self.assertFalse(waves([packet, (3, 1, 0, True)]))

    def test_wave_receipts_are_opponent_sends(self):
        def event(send, rise):
            return (f"333 PH PH | P1 send={send} rise=0 dead=false"
                    f" | P2 send=0 rise={rise} dead=false")

        first, second = wave_stats([event(3, 0), event(2, 3), event(0, 2)] + [event(0, 0)] * 5)
        self.assertFalse(first)
        self.assertEqual(second, {"observed": 1, "survived": 1, "rise": 2, "sent": 0})
        self.assertIsNone(wave_rates(first)["rise"])
