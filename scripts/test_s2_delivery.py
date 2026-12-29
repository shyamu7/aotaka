"""Packet attribution must survive split sends, missing tails and skewed clocks."""
import unittest

from s2_delivery import paired


def sides():
    def lock(frame, **replace):
        event = dict(fr=frame, ply=16, received=[], confirmed=[], pending=[], after_pending=[],
                     incoming=0, risen=0, rises=[], hard=True, raw=[], sent=[], cancelled=[], lines=0)
        event.update(replace)
        return event

    def side(name, *moves):
        return dict(file=1, round=3, who=name, seed=42, check=[True] * 5,
                    locks=list(moves), final={"incoming": 0})

    # Split attack. The second packet is wiped out before receipt, and the
    # last is still unobserved at the receiver's final lock.
    send = lock(100, lines=1, raw=[5, 2, 1], sent=[5, 2, 1])
    defense = lock(110, lines=1, received=[[96, 3, 5, 1], [96, 0, 2, 2]],
                   confirmed=[[100, 2, 100], [100, 1, 100]], pending=[[3, 100, 1]],
                   cancelled=[1], raw=[1], after_pending=[[2, 100, 1]])
    rise = lock(120, ply=17, incoming=2, pending=[[2, 100, 1]], rises=[1, 1], risen=2)
    return [side("a", send), side("peer1", defense, rise)]


class DeliveryTests(unittest.TestCase):
    def test_split_send_has_distinct_receipt_cancellation_rise_and_missing(self):
        selected, report = paired(sides())
        self.assertEqual(len(selected), 1)
        p, q, tail = selected[0]["locks"][0]["delivery"]["packets"]
        self.assertEqual((p["sent"], p["accepted"], p["cancelled"], p["rises"]), (5, 3, 1, [120, 120]))
        self.assertEqual(q["accepted"], 0)
        self.assertEqual(tail, {"id": 3, "sent": 1})
        self.assertEqual(report["totals"]["unobserved_lines"], 1)
        self.assertEqual(report["frame_differences"]["receipt"]["negative"], 2)

    def test_exact_activation_requires_hard_drop_or_one_more_frame(self):
        data = sides()
        rise = data[1]["locks"][-1]
        rise["hard"] = False
        with self.assertRaisesRegex(ValueError, "activation"):
            paired(data)
        rise["fr"] += 1
        self.assertEqual(paired(data)[1]["totals"]["risen"], 2)

    def test_partial_queue_is_not_counted_as_defender_cancellation(self):
        data = sides()
        data[1]["locks"].pop()
        data[1]["final"]["incoming"] = 2
        totals = paired(data)[1]["totals"]
        self.assertEqual((totals["risen"], totals["cancelled"], totals["left"]), (0, 1, 2))

    def test_reject_bad_sequence_or_totals(self):
        for problem in ("one_side", "seed", "check", "duplicate", "size", "wrong_id",
                        "missing_lock_lines", "frame", "empty", "changed_amount"):
            with self.subTest(problem=problem), self.assertRaises(ValueError):
                data = sides()
                send = data[0]["locks"][0]
                defense, rise = data[1]["locks"]
                if problem == "one_side":
                    data.pop()
                elif problem == "seed":
                    data[0]["seed"] = 1
                elif problem == "check":
                    data[1]["check"][3] = False
                elif problem == "duplicate":
                    defense["confirmed"].append([101, 1, 101])
                elif problem == "size":
                    send["raw"][0] = send["sent"][0] = 4
                elif problem == "wrong_id":
                    rise["rises"][1] = 2
                elif problem == "missing_lock_lines":
                    rise["risen"] = 1
                elif problem == "frame":
                    rise["pending"][0][1] = 75
                elif problem == "empty":
                    send["sent"][2] = 0
                elif problem == "changed_amount":
                    defense["after_pending"][0][2] = 2
                paired(data)
