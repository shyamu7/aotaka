import unittest

from latency import remaining_bag, telemetry


class BagTests(unittest.TestCase):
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
    def test_only_public_packets_at_next_lock(self):
        side = "pending=9 packets=[(2, 500), (4, 700), (3, 900)]"
        self.assertEqual(telemetry(side, 700, 200), dict(
            tm_period_ms=200, tm_packets=[2, 4], tm_due=6, tm_delayed=[[3, 200]]))
        self.assertEqual(telemetry("pending=0 packets=[]", 500, 500)["tm_due"], 0)
        with self.assertRaises(ValueError):
            telemetry("pending=5 packets=[]", 700, 200)
