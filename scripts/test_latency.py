import unittest

from latency import remaining_bag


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
