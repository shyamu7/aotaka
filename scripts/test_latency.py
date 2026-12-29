import json
import unittest
from pathlib import Path
import tempfile

from latency import advance_wait, openers, positions, remaining_bag, telemetry
from replay_clock import replay_clock, stamp, synchronized


class BagTests(unittest.TestCase):
    def test_all_first_bags_use_only_six_visible_pieces(self):
        orders = set()
        for message in openers():
            start = json.loads(message.splitlines()[0])
            self.assertEqual(len(start["queue"]), 6)
            orders.add("".join(start["queue"] + start["randomizer"]["bag_state"]))
        self.assertEqual(len(orders), 5040)

    def test_initial_preview_and_refill(self):
        q = list("IOLTJS")
        self.assertEqual(remaining_bag(q, 0, False), ["Z"])
        self.assertEqual(len(remaining_bag(q, 1, False)), 7)
        self.assertEqual(remaining_bag(q, 1, True), sorted("IOLTJZ"))

    def test_duplicates_only_across_bags(self):
        q = list("IOLTSS")
        self.assertEqual(len(remaining_bag(q, 2, False)), 6)
        with self.assertRaises(ValueError):
            remaining_bag(q, 3, False)


class MeterTests(unittest.TestCase):
    def test_enemy_has_a_bounded_prefix_but_full_meter_is_verified(self):
        full = [(3, 0)] * 70 + [(1, 120)] * 100
        side = "pending=310 packets=carry"
        me = telemetry(side, 100, 100, full)
        enemy = telemetry(side, 100, 100, full, limit=128)
        self.assertEqual((me["tm_due"], len(me["tm_delayed"])), (210, 100))
        self.assertEqual((enemy["tm_due"], len(enemy["tm_delayed"])), (210, 58))
        with self.assertRaisesRegex(ValueError, "Incomplete"):
            telemetry(side, 100, 100, full[:-1], limit=128)

    def test_carry_requires_a_wait_and_preserves_original_due_times(self):
        carry = "P1 wait pending=3 packets=carry cols=0"
        packets = advance_wait(carry, "P2 I/None send=2 ", [(1, 720)], 401)
        self.assertEqual(telemetry(carry, 800, 500, packets)["tm_delayed"], [[2, 101]])
        self.assertEqual(advance_wait(carry, "P2 T/None send=0 ", packets, 480), packets)
        with self.assertRaisesRegex(ValueError, "compact"):
            advance_wait(carry.replace("wait", "I/None"), "P2 T/None send=1", packets, 500)

    def test_only_public_packets_at_next_lock(self):
        side = "pending=9 packets=[(2, 500), (4, 700), (3, 900)]"
        self.assertEqual(telemetry(side, 700, 200), dict(
            tm_period_ms=200, tm_packets=[2, 4], tm_due=6, tm_delayed=[[3, 200]]))
        self.assertEqual(telemetry("pending=0 packets=[]", 500, 500)["tm_due"], 0)
        with self.assertRaises(ValueError):
            telemetry("pending=5 packets=[]", 700, 200)


class ClockTests(unittest.TestCase):
    def test_nearest_millisecond_is_from_origin(self):
        for header, valid in [("tm-local-v1 8 27", False), ("tm-local-v2 8 0 200", True),
                              ("tm-local-v3 8 83.333333 83.333333", True),
                              ("tm-local-v3 8 123.7 123.8", False)]:
            self.assertEqual(synchronized(header), valid)
        (ns, _), _ = replay_clock("tm-local-v3 55 83.333333 333.333333")
        self.assertEqual(stamp(ns, 6), 500)
        self.assertEqual(stamp(ns, 2160), 180000)
        for bad in ["tm-local-v3 44 nan 500", "tm-local-v1 7 500", "tm-local-v2 1 5 1"]:
            with self.assertRaises(ValueError):
                replay_clock(bad)

    def test_waits_do_not_advance_bags_or_leak_upper_rows(self):
        side = "held=None queue=[T, O, I, L, S, Z] b2b=false streak=0 pending=0 packets=[] cols=" + "0"*100
        rival = side[:-100] + "0000100001" + "0"*90
        log = ["tm-local-v3 8 333.333333 200"]
        for t, a, b in [(200, "-", "PH"), (333, "PH", "-"), (400, "-", "PH"),
                        (600, "-", "PH"), (667, "PH", "-"), (800, "-", "PH")]:
            log.append(f"{t} {a} {b} | P1 {side} | P2 {rival}")
        with tempfile.TemporaryDirectory() as root:
            path = Path(root) / "small.tmr"
            path.write_text("\n".join(log))
            initial, a, b = [json.loads(row.splitlines()[0])
                    for row in positions([path], meter=True, enemy=True)]
            self.assertEqual(initial["tm_lock_index"], 1)
            self.assertEqual(initial["tm_enemy"]["tm_lock_index"], 2)
            self.assertEqual([a["tm_lock_index"], b["tm_lock_index"]], [2, 3])
            self.assertEqual(a["tm_interval_ns"], 333333333)
            self.assertEqual(a["tm_enemy"]["tm_lock_index"], 4)
            self.assertEqual(a["tm_enemy"]["tm_next_ms"], 133)
            self.assertEqual(b["tm_enemy"]["tm_next_ms"], 0)
            self.assertIsNone(a["tm_enemy"]["board"][20][0])
            self.assertEqual(a["tm_enemy"]["board"][0][0], "G")
            guest = json.loads(list(positions([path], meter=True, enemy=True,
                                               guest_clock=True))[1].splitlines()[0])
            self.assertEqual(guest["tm_interval_ns"], a["tm_interval_ns"])
            self.assertEqual(guest["tm_enemy"], {
                k: v for k, v in a["tm_enemy"].items()
                if k not in ("tm_interval_ns", "tm_lock_index", "tm_next_ms", "tm_phase_ms")
            })
            self.assertNotIn("tm_180", a["tm_enemy"])
            for mask in (1, 2, 3):
                log[0] = f"tm-local-v4 8 333.333333 200 0 {mask}"
                path.write_text("\n".join(log))
                row = next(positions([path], meter=True, enemy=True))
                sample = json.loads(row.splitlines()[0])
                self.assertNotIn("tm_180", sample)
                self.assertEqual(sample["tm_enemy"].get("tm_180", False), bool(mask & 2))
            path.write_text(path.read_text().replace("667 PH", "666 PH"))
            with self.assertRaisesRegex(ValueError, "clock"):
                list(positions([path]))
