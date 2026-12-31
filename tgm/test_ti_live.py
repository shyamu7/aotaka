import io
import json
import struct
import unittest
from dataclasses import replace
from unittest.mock import Mock, patch

from ti_live import (
    SHIRASE,
    Driver,
    Menu,
    SectionClock,
    active_path,
    big_correction,
    board_match,
    chord,
    correction,
    decode,
    enter_local_buttons,
    run_session,
    select_mode,
    shape,
    shirase_lock,
    wait_for_return,
)


class LiveTest(unittest.TestCase):
    def test_memory(self):
        flags = bytearray(228)
        struct.pack_into("<I4xH", flags, 0, 4, 17)
        struct.pack_into("<H2xH", flags, 196, 123, 223)
        struct.pack_into("<H", flags, 224, 4098)
        motion = bytearray(50)
        struct.pack_into("<6I", motion, 0, 2, 9, 8, 4 << 16, 20 << 16, 3)
        struct.pack_into("<4H", motion, 42, 2, 3, 4, 5)
        grid = bytearray(2000)
        grid[0], grid[8], grid[-8] = 2, 1, 8
        s = decode(3, flags, 42, motion, grid)
        self.assertEqual((s.level, s.counter, s.remain), (123, 223, 17))
        self.assertEqual((s.piece, s.held, s.preview, s.turn), ("T", "I", "ZSJ", 1))
        self.assertEqual(s.board, (1,) + (0,) * 8 + (1 << 20,))
        self.assertTrue(s.valid)
        self.assertFalse(replace(s, frame=0).valid)
        self.assertTrue(replace(s, world=False).valid)
        self.assertFalse(
            Driver(Mock(), Mock(), Mock(), None).valid(replace(s, world=False))
        )

    def test_master_exam_spawn_and_takeover(self):
        exam = replace(
            decode(5, bytes(228), 1, bytes(50), bytes(2000)),
            phase=4,
            world=True,
            piece="T",
            preview="OLS",
        )
        reader = Mock()
        reader.sample.return_value = exam
        driver = Driver(reader, Mock(), Mock(), None)
        self.assertEqual(driver.find_game(1).mode, 5)
        reader.sample.return_value = replace(exam, level=4, frame=2450)
        self.assertEqual(driver.find_game(1, takeover=True).mode, 5)
        for other in (
            Driver(reader, Mock(), Mock(), None, SHIRASE),
            Driver(reader, Mock(), Mock(), None, classic=True),
        ):
            with self.assertRaisesRegex(RuntimeError, "unexpected Ti mode"):
                other.find_game(1, takeover=True)
        self.assertFalse(driver.valid(replace(exam, mode=6)))

    def test_spawn_guard(self):
        s = decode(3, bytes(228), 1, bytes(50), bytes(2000))
        s = replace(s, phase=4, world=True, piece="I", preview="TZJ")
        reader, pad, decide = Mock(), Mock(), Mock()
        driver = Driver(reader, pad, decide, None)
        for bad in (replace(s, mode=1), replace(s, mode=4), replace(s, world=False)):
            reader.sample.return_value = bad
            with self.assertRaises(RuntimeError):
                driver.play(1)
        pad.assert_not_called()
        decide.assert_not_called()
        reader.sample.side_effect = [replace(s, level=1), replace(s, preview="TZ"), s]
        self.assertEqual(driver.find_game(1), s)

    @patch("ti_live.time.sleep")
    def test_no_placement_observes_end_without_input(self, _):
        spawn = replace(
            decode(3, bytes(228), 1, bytes(50), bytes(2000)),
            phase=4,
            world=True,
            piece="L",
            preview="IOJ",
        )
        reader, pad, log = Mock(), Mock(), io.StringIO()
        reader.sample.side_effect = [spawn, replace(spawn, phase=10, level=1)]
        driver = Driver(reader, pad, lambda _: '{"error":"no placement"}', log)
        driver.play(1)
        pad.assert_not_called()
        stop, end = map(json.loads, log.getvalue().splitlines())
        self.assertEqual(stop["stop"], "no placement")
        self.assertEqual(end["end"]["phase"], 10)

    @patch("ti_live.time.sleep")
    def test_menu(self, _):
        idle = Menu(11, 0, False, 0, 0, 17, 0, 100)
        player = replace(idle, screen=7, remaining=900)
        rule = replace(player, screen=9, world=True)
        easy = replace(rule, screen=10, mode=1)
        second = replace(easy, mode=4, cursor=1)
        master = replace(easy, mode=3, cursor=2)
        reader = Mock()
        keys = []

        def pad(line):
            keys.append(line[0])
            return "ok"

        reader.menu.side_effect = [idle, idle, player, rule, easy, second, master]
        select_mode(reader, pad, guest=True)
        self.assertEqual(keys, list("AAADDA"))
        keys.clear()
        loading = replace(player, screen=8, cursor=2)
        name = replace(loading, screen=10, remaining=0)
        states = [
            player,
            replace(loading, cursor=1),
            loading,
            *([name] * 23),
            replace(name, screen=11),
        ]

        reader.is_ttt.return_value = True
        for target in (3, SHIRASE):
            keys.clear()
            reader.read.side_effect = [b"TTT", b"TTT!", b"TTT\0"]
            pages = [rule, easy, second, master, replace(master, mode=2, cursor=3)]
            data = replace(loading, screen=12, remaining=295)
            screen = 13 if target == 3 else 14
            reader.menu.side_effect = (
                states
                + [data, replace(data, screen=13)]
                + [replace(page, screen=screen) for page in pages]
            )
            select_mode(reader, pad, target)
            self.assertEqual(
                keys,
                list(
                    "DDA" + "R" * 19 + "AAAAA" + ("DD" if target == 3 else "DDD") + "A"
                ),
            )
        keys.clear()
        reader.is_ttt.return_value = False
        reader.menu.side_effect = [rule]
        with self.assertRaisesRegex(RuntimeError, "TTT profile"):
            select_mode(reader, pad)
        self.assertEqual(keys, [])
        reader.is_ttt.return_value = True
        for states, expected in [
            ([easy, easy], ["D"]),
            ([replace(master, world=False)], []),
            ([replace(master, mode=1)], []),
            ([replace(master, remaining=5)], []),
            ([replace(master, phase=4)], []),
        ]:
            keys.clear()
            reader.menu.side_effect = states
            with self.assertRaises(RuntimeError):
                select_mode(reader, pad)
            self.assertEqual(keys, expected)

    @patch("builtins.input", side_effect=["both", "quit"])
    def test_session_releases_between_modes(self, _):
        play, pad = Mock(), Mock(return_value="ok")
        run_session(play, pad)
        self.assertEqual([call.args[0] for call in play.call_args_list], [3, SHIRASE])
        self.assertEqual([call.args[0] for call in pad.call_args_list], ["-", "-"])

    @patch("builtins.input", return_value="quit")
    def test_session_error_cancels_second_mode(self, _):
        play, pad = (
            Mock(side_effect=RuntimeError("wrong mode")),
            Mock(return_value="ok"),
        )
        run_session(play, pad, "both")
        play.assert_called_once_with(3)
        pad.assert_called_once_with("-")

    @patch("ti_live.time.sleep")
    def test_return_ignores_countdown_and_moving_clock(self, _):
        reader = Mock()
        idle = Menu(14, 0, False, 0, 0, 17, 0, 100)
        reader.menu.side_effect = [
            replace(idle, remaining=600),
            replace(idle, tick=99),
            idle,
            idle,
            idle,
        ]
        wait_for_return(reader, 1)
        self.assertEqual(reader.menu.call_count, 5)

    @patch("ti_live.time.sleep")
    def test_entry_stops_after_page_change(self, _):
        reader, pad = Mock(), Mock()
        reader.menu.return_value = Menu(13, 0, True, 0, 650, 17, 0, 100)
        with self.assertRaisesRegex(RuntimeError, "entry closed"):
            enter_local_buttons(reader, pad, ["A"])
        pad.assert_not_called()

    def test_verify_profile_at_spawn(self):
        reader, pad, decide = Mock(), Mock(), Mock()
        reader.is_ttt.return_value = False
        driver = Driver(reader, pad, decide, None)
        with (
            patch.object(driver, "find_game"),
            self.assertRaisesRegex(RuntimeError, "TTT profile"),
        ):
            driver.play(1, require_ttt=True)
        pad.assert_not_called()
        decide.assert_not_called()

    def test_pose(self):
        for p in "ITJLOSZ":
            for turn in range(4):
                cells = [(4 + x, 10 + y) for x, y in shape(p, turn)]
                pose = (p, turn, min(x for x, y in cells), 10)
                self.assertEqual(correction(pose, cells), [])

    def test_cool_speed(self):
        c = SectionClock()
        self.assertEqual(
            [
                c.observe(level, t)
                for level, t in [(0, 0), (70, 38), (100, 54), (170, 95), (200, 111)]
            ],
            [0, 0, 1, 1, 1],
        )

    def test_buffer(self):
        self.assertEqual(chord(["Left", "Ccw1", "Hold"]), "LCS")
        self.assertEqual(chord([]), "-")

    def test_overshoot(self):
        self.assertEqual(
            correction(("O", 0, 0, 17), [(2, 0), (3, 0), (2, 1), (3, 1)]), ["R", "R"]
        )
        self.assertEqual(
            correction(("T", 0, 3, 17), [(6, 1), (6, 2), (6, 3), (7, 2)]), ["RA", "R"]
        )

    def test_charged_right_well(self):
        # Level 228, hand 151. Rotation on the first step stranded I at x=6.
        spawn = replace(
            decode(3, bytes(228), 5552, bytes(50), bytes(2000)),
            phase=4,
            world=True,
            piece="I",
            preview="LZT",
            x=4,
            y=17,
        )
        plan = {
            "gravity": 1024,
            "cells": [[9, i] for i in range(4)],
            "active": [
                {"down": v}
                for v in (["Right"], ["Right"], ["Right", "Cw1"], [], [], ["Up"])
            ],
        }
        reader, pad = Mock(), Mock(return_value="ok")
        driver = Driver(reader, pad, None, None)
        driver.last = "R"
        reader.sample.side_effect = [
            replace(spawn, frame=5553, x=5, y=13),
            replace(spawn, frame=5554, x=6, y=9),
            replace(spawn, frame=5555, x=8, y=5, turn=1),
            replace(spawn, frame=5556, phase=9),
        ]
        end, steps, trace, reason = driver.drive(spawn, plan)
        self.assertEqual([cmd for _, cmd in steps], ["R", "R", "RA", "H"])
        self.assertEqual([c.args[0] for c in pad.call_args_list], ["RA", "H", "-"])
        self.assertEqual(trace[-1], (8, 5, 1))
        self.assertIsNone(reason)
        self.assertEqual(end.phase, 9)

    def test_preserve_last_rotation(self):
        plan = {
            "gravity": 5120,
            "active": [
                {"down": v}
                for v in (
                    ["Right", "Cw1"],
                    ["Right", "Ccw1"],
                    ["Right"],
                    [],
                    ["Cw1", "Up"],
                )
            ],
        }
        self.assertEqual(active_path(plan), ["RA", "RC", "R", "-", "AH"])
        self.assertEqual(active_path({**plan, "gravity": 4}), [])

    def test_stop_schedule_on_gap(self):
        spawn = replace(
            decode(3, bytes(228), 10, bytes(50), bytes(2000)),
            phase=4,
            world=True,
            piece="O",
            preview="ZTI",
            x=4,
        )
        reader, pad = Mock(), Mock(return_value="ok")
        reader.sample.side_effect = [
            replace(spawn, frame=12, x=5),
            replace(spawn, frame=13, phase=9),
        ]
        plan = {
            "gravity": 5120,
            "cells": [[5, 0], [6, 0], [5, 1], [6, 1]],
            "active": [{"down": ["Right"]}] * 3,
        }
        _, steps, _, reason = Driver(reader, pad, None, None).drive(spawn, plan)
        self.assertEqual(reason, "frame gap")
        self.assertEqual(steps, [(10, "R"), (12, "H")])

    def test_keep_precharge_on_observed_board(self):
        old = replace(
            decode(3, bytes(228), 100, bytes(50), bytes(2000)),
            phase=4,
            world=True,
            piece="I",
            preview="JLT",
            level=320,
        )
        board = (15,) + (0,) * 9
        are = replace(old, phase=9, frame=101, board=board, count=4, remain=16)
        spawn = replace(are, phase=4, frame=117, piece="J", preview="LTS", level=321)
        reader, pad = Mock(), Mock(return_value="ok")
        reader.sample.side_effect = [are, spawn]
        driver = Driver(reader, pad, None, None)
        plan = {"entry": ["Right"], "piece": "J", "held": None, "gravity": 5120}
        driver.plan = Mock(return_value=plan)
        self.assertEqual(driver.next_piece(are, old), (spawn, plan, "R"))
        driver.plan.assert_called_once_with(are, 16, 321)
        pad.assert_called_once_with("R")
        self.assertEqual(driver.last, "R")

    def test_repeated_logical_turn_needs_physical_edge(self):
        spawn = replace(
            decode(3, bytes(228), 100, bytes(50), bytes(2000)),
            phase=4,
            world=True,
            piece="T",
            preview="JLT",
            x=4,
            turn=1,
        )
        reader, pad = Mock(), Mock(return_value="ok")
        driver = Driver(reader, pad, None, None)
        driver.last = "RA"
        reader.sample.side_effect = [
            replace(spawn, frame=101, x=5),
            replace(spawn, frame=102, phase=9),
        ]
        plan = {"gravity": 5120, "active": [{"down": ["Right", "Cw2", "Up"]}]}
        _, steps, _, _ = driver.drive(spawn, plan)
        self.assertEqual(steps, [(100, "R"), (101, "RAH")])

    def test_level_706_missed_chord(self):
        # Hand 458. The game stayed at (6, 7, 3) after RA and the release.
        spawn = replace(
            decode(3, bytes(228), 13110, bytes(50), bytes(2000)),
            phase=4,
            world=True,
            piece="L",
            preview="TOJ",
            x=4,
            y=6,
        )
        before = [[5, 5], [6, 3], [6, 4], [6, 5]]
        after = [[6, 3], [7, 3], [8, 3], [8, 4]]
        for missed in (True, False):
            plan = {
                "gravity": 5120,
                "active": [
                    {"down": v}
                    for v in (
                        ["Right"],
                        ["Ccw1"],
                        ["Right", "Cw1"],
                        [],
                        [],
                        [],
                        ["Ccw1", "Up"],
                    )
                ],
                "poses": [
                    {"cells": cells}
                    for cells in [[], [], before, after, after, after, after]
                ],
            }
            reader, pad = Mock(), Mock(return_value="ok")
            stuck = (6, 7, 3)
            moved = (7, 6, 0)
            observed = stuck if missed else moved
            reader.sample.side_effect = [
                replace(
                    spawn, frame=13110 + i, x=x, y=y, turn=t, phase=9 if i == 7 else 4
                )
                for i, (x, y, t) in enumerate(
                    [(5, 6, 0), stuck, observed, observed, moved, moved, moved], 1
                )
            ]
            _, steps, _, _ = Driver(reader, pad, None, None).drive(spawn, plan)
            self.assertEqual(
                [key for _, key in steps],
                ["R", "C", "RA", "-", "RA" if missed else "-", "-", "CH"],
            )
            self.assertEqual(plan.get("retry_frame"), 13114 if missed else None)

    def test_roll_transition_is_not_a_placement_sample(self):
        state = replace(
            decode(3, bytes(228), 15586, bytes(50), bytes(2000)), phase=15, level=999
        )
        plan = {"after": [1] * 10}
        self.assertIsNone(board_match(state, plan))
        self.assertFalse(board_match(replace(state, phase=4), plan))

    @patch("ti_live.time.sleep")
    def test_roll_restarts_on_empty_spawn_and_scene_clock(self, _):
        transition = replace(
            decode(3, bytes(228), 15586, bytes(50), bytes(2000)),
            phase=15,
            world=True,
            level=999,
            piece="I",
            preview="JZO",
            board=(3,) + (0,) * 9,
        )
        scene = replace(transition, frame=16100)
        spawn = replace(
            scene, phase=4, frame=16300, board=(0,) * 10, piece="J", preview="ZOT"
        )
        reader, pad, decide = (
            Mock(),
            Mock(return_value="ok"),
            Mock(return_value='{"piece":"J"}'),
        )
        reader.sample.side_effect = [scene, replace(scene, phase=4), spawn]
        driver = Driver(reader, pad, decide, io.StringIO())
        driver.last = "R"
        s, plan, keys = driver.next_piece(transition, replace(transition, level=998))
        self.assertEqual((s, plan, keys), (spawn, {"piece": "J"}, "-"))
        pad.assert_called_once_with("-")
        self.assertEqual(reader.clock_index, 2463880)
        req = json.loads(decide.call_args.args[0])
        self.assertEqual(
            (req["roll"], req["level"], req["visible"]), (0, 999, list("JZOT"))
        )
        driver.plan(replace(spawn, frame=16332), 5, 999)
        req = json.loads(decide.call_args.args[0])
        self.assertEqual((req["roll"], req["visible"]), (10, list("ZOT")))
        driver.plan(replace(spawn, frame=19553), 0, 999)
        self.assertEqual(json.loads(decide.call_args.args[0])["roll"], 3231)
        self.assertIsNone(driver.plan(replace(spawn, frame=19554), 6, 999))
        self.assertTrue(driver.expired)
        self.assertEqual(decide.call_count, 3)

    def test_exam_roll_keeps_master_rules(self):
        exam = replace(
            decode(5, bytes(228), 15586, bytes(50), bytes(2000)),
            phase=15,
            world=True,
            level=999,
            piece="I",
            preview="JZO",
        )
        for mode in (5, 3):
            reader, decide = Mock(), Mock(return_value='{"piece":"I"}')
            spawn = replace(exam, mode=mode, phase=4, frame=16300)
            reader.sample.return_value = spawn
            driver = Driver(reader, Mock(return_value="ok"), decide, io.StringIO())
            state, plan, _ = driver.next_piece(exam, replace(exam, level=998))
            self.assertEqual((state, plan), (spawn, {"piece": "I"}))
            req = json.loads(decide.call_args.args[0])
            self.assertEqual((req["level"], req["roll"]), (999, 0))
            self.assertFalse(req.get("shirase"))

    def test_roll_rejects_wrong_mode_or_ended_game(self):
        transition = replace(
            decode(3, bytes(228), 15586, bytes(50), bytes(2000)),
            phase=15,
            level=999,
            world=True,
        )
        for bad in [
            replace(transition, mode=1),
            replace(transition, world=False),
            replace(transition, level=0),
            replace(transition, phase=10),
        ]:
            reader, pad, decide = Mock(), Mock(), Mock()
            reader.sample.return_value = bad
            driver = Driver(reader, pad, decide, io.StringIO())
            self.assertEqual(
                driver.next_piece(transition, transition), (bad, None, "-")
            )
            pad.assert_not_called()
            decide.assert_not_called()

    def test_roll_does_not_restart(self):
        s = replace(
            decode(3, bytes(228), 17000, bytes(50), bytes(2000)),
            phase=15,
            level=999,
            world=True,
        )
        driver = Driver(Mock(), Mock(), Mock(), io.StringIO())
        driver.roll_start = 16000
        self.assertEqual(driver.next_piece(s, s), (s, None, "-"))
        driver.reader.sample.assert_not_called()

    @patch("ti_live.time.sleep")
    def test_select_shirase(self, _):
        master = Menu(10, 3, True, 2, 600, 17, 0, 100)
        reader, pad = Mock(), Mock(return_value="ok")
        reader.menu.side_effect = [master, replace(master, mode=2, cursor=3)]
        select_mode(reader, pad, SHIRASE)
        self.assertEqual(
            [c.args[0] for c in pad.call_args_list], ["D,D,D,D,-", "A,A,A,A,-"]
        )

    def test_shirase_guard(self):
        spawn = replace(
            decode(2, bytes(228), 1, bytes(50), bytes(2000)),
            world=True,
            phase=4,
            piece="T",
            preview="JZO",
        )
        reader, pad, decide = Mock(), Mock(), Mock()
        driver = Driver(reader, pad, decide, io.StringIO(), SHIRASE)
        self.assertTrue(driver.valid(spawn))
        self.assertFalse(Driver(reader, pad, decide, None).valid(spawn))
        for wrong in (replace(spawn, mode=3), replace(spawn, world=False)):
            reader.sample.return_value = wrong
            with self.assertRaises(RuntimeError):
                driver.play(1)
        pad.assert_not_called()
        decide.assert_not_called()

    def test_shirase_rising_floor(self):
        s = replace(decode(2, bytes(228), 1, bytes(50), bytes(2000)), level=500)
        self.assertEqual(
            shirase_lock(s, replace(s, board=(3,) * 4 + (0,) * 6), 19), (0, 0)
        )
        self.assertEqual(
            shirase_lock(s, replace(s, board=(1,) * 4 + (0,) * 6), 13), (0, 14)
        )
        self.assertEqual(
            shirase_lock(
                replace(s, level=1300), replace(s, board=(15,) * 4 + (0,) * 6), 0
            ),
            (0, 0),
        )

    def test_big_uses_schedule_without_normal_shape_correction(self):
        spawn = replace(
            decode(2, bytes(228), 16000, bytes(50), bytes(2000)),
            level=1300,
            x=3,
            world=True,
            phase=4,
            piece="T",
            preview="JZO",
        )
        reader, pad = Mock(), Mock(return_value="ok")
        reader.sample.return_value = replace(spawn, phase=9, frame=16001)
        plan = {
            "big": True,
            "active": [{"down": ["Up"]}],
            "cells": [[0, 0], [2, 0], [2, 2], [4, 0]],
            "gravity": 5120,
        }
        _, steps, _, _ = Driver(reader, pad, None, None, SHIRASE).drive(spawn, plan)
        self.assertEqual(steps, [(16000, "H")])

    def test_shirase_packed_count_preserves_are(self):
        flags = bytearray(228)
        struct.pack_into("<I4xH", flags, 0, 9, 4)
        struct.pack_into("<H", flags, 196, 590)
        struct.pack_into("<H", flags, 224, 4098)
        motion = bytearray(50)
        struct.pack_into("<II", motion, 0, 0x12030004, 3)
        struct.pack_into("<4H", motion, 42, 2, 3, 4, 5)
        grid = bytearray(2000)
        for x in range(4):
            grid[x * 8] = 5
        are = decode(SHIRASE, flags, 5000, motion, grid)
        self.assertEqual((are.count, are.age), (4, 3))
        reader, pad = Mock(), Mock(return_value="ok")
        spawn = replace(are, phase=4, piece="Z", preview="SJT", frame=5004)
        reader.sample.side_effect = [are, spawn]
        driver = Driver(reader, pad, None, None, SHIRASE)
        driver.plan = Mock(
            return_value={"entry": ["Left"], "piece": "Z", "held": "I", "gravity": 5120}
        )
        driver.next_piece(are, replace(are, board=(0,) * 10))
        driver.plan.assert_called_once_with(are, 4, 591)
        pad.assert_called_once_with("L")

    def test_shirase_monochrome_queue(self):
        flags = bytearray(228)
        struct.pack_into("<H", flags, 196, 1014)
        motion = bytearray(50)
        struct.pack_into("<I", motion, 8, 39)
        struct.pack_into("<4H", motion, 42, 8, 35, 38, 40)
        s = decode(SHIRASE, flags, 9277, motion, bytes(2000))
        self.assertEqual((s.piece, s.held, s.preview), ("O", "T", "ZLT"))
        self.assertFalse(decode(3, flags, 9277, motion, bytes(2000)).piece)

    def test_shirase_big_transition(self):
        scene = replace(
            decode(SHIRASE, bytes(228), 12800, bytes(50), bytes(2000)),
            level=1300,
            phase=15,
            world=True,
        )
        spawn = replace(scene, frame=12960, phase=4, piece="J", preview="OIT")
        reader, pad, decide = Mock(), Mock(), Mock(return_value='{"big":true}')
        reader.sample.return_value = spawn
        driver = Driver(reader, pad, decide, io.StringIO(), SHIRASE)
        driver.rise = 4
        _, plan, _ = driver.next_piece(scene, replace(scene, level=1299))
        self.assertTrue(plan["big"])
        req = json.loads(decide.call_args.args[0])
        self.assertEqual(
            (req["level"], req["roll"], req["cools"], req["rise"]), (1300, 0, 0, 0)
        )
        self.assertTrue(req["shirase"])
        pad.assert_not_called()

    def test_live_big_piece_flags_and_offset(self):
        flags = bytearray(228)
        struct.pack_into("<H", flags, 196, 1300)
        motion = bytearray(50)
        struct.pack_into("<II", motion, 8, 0x227, 5 << 16)
        struct.pack_into("<4H", motion, 42, 34, 34, 40, 39)
        state = decode(SHIRASE, flags, 11949, motion, bytes(2000))
        self.assertEqual((state.piece, state.held, state.preview), ("O", "I", "ITO"))
        self.assertEqual(big_correction(state, [[4, 0], [4, 2], [6, 0], [6, 2]]), [])
        self.assertEqual(big_correction(state, [[2, 0], [2, 2], [4, 0], [4, 2]]), ["L"])
        self.assertFalse(decode(3, flags, 11949, motion, bytes(2000)).piece)

    def test_big_keeps_planned_lock_delay_and_final_rotation(self):
        plan = {
            "big": True,
            "gravity": 5120,
            "active": [{"down": v} for v in [["Ccw1"]] + [[]] * 13 + [["Cw1", "Up"]]],
        }
        self.assertEqual(active_path(plan), ["C"] + ["-"] * 13 + ["AH"])
