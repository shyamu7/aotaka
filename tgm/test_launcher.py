import json
import struct
import unittest
from dataclasses import replace
from unittest.mock import Mock, patch

import launcher_core as core
from ti_live import Driver, active_path, chord, decode, shape
from ti_navigation import MASTER, SHIRASE, Menu, select_mode


class Scenes(unittest.TestCase):
    def setUp(self):
        self.base = 0x400000
        self.memory = {}
        self.root = self.obj(1, 0x18DFB0)
        self.main = self.obj(2, 0x191200)
        self.sub = self.obj(3, 0x192044)
        self.obj(4, 0x1A38AC)

    def obj(self, key, kind):
        block = bytearray(64)
        struct.pack_into("<I", block, 0, self.base + kind)
        self.memory[key] = block
        return block

    def scene(self):
        return core.inspect_scene(self.base, 1, lambda p, n: self.memory[p][:n])

    def wrapped(self):
        self.obj(5, 0x18DF68)[4] = 6
        self.obj(6, 0x18CE48)[8] = 1
        self.root[4] = 6
        return lambda: core.inspect_scene(self.base, 5, lambda p, n: self.memory[p][:n])

    def test_wrapped_pages(self):
        scene = self.wrapped()
        self.root[44] = 4
        self.assertEqual(scene(), (core.TITLE, 0))
        self.root[44], self.root[60], self.main[24] = 0, 2, 11
        self.assertEqual(scene(), (core.MAIN, 0))
        self.main[16], self.main[24] = 3, 20
        self.sub[21], self.sub[28] = 2, 5
        self.assertEqual(scene(), (core.START, 2))
        self.sub[22] = 1
        self.assertEqual(scene(), core.UNKNOWN)
        self.obj(1, 0x18E428)[4] = 6
        self.assertEqual(scene(), (core.TI, 0))

    def test_wrapped_invalid_or_changing_page(self):
        scene = self.wrapped()
        self.root[44] = 4
        for obj, offset in [(5, 4), (6, 8), (1, 4), (6, 0)]:
            saved = self.memory[obj][offset]
            self.memory[obj][offset] = 0
            self.assertEqual(scene(), core.UNKNOWN)
            self.memory[obj][offset] = saved

        def read(p, n):
            if p == 4:
                self.memory[6][8] = 0
            return self.memory[p][:n]

        self.assertEqual(core.inspect_scene(self.base, 5, read), core.UNKNOWN)

    def test_name_entry_is_observe_only(self):
        game = Mock()
        game.scene.return_value = (core.TI, 0)
        game.observe_menu.return_value = Menu(17, SHIRASE, True, 0, 0, 10, 9752, 14406)
        game.is_loaded_ttt.return_value = False
        self.assertIn("自动跳过", core.Game.status(game))
        game.is_loaded_ttt.return_value = True
        self.assertNotIn("自动跳过", core.Game.status(game))

    def test_exam_status_and_takeover(self):
        game = Mock()
        game.scene.return_value = (core.TI, 0)
        exam = Menu(18, 5, True, 0, 0, 4, 2450, 4363)
        game.observe_menu.return_value = exam
        self.assertIn("MASTER 升段考试", core.Game.status(game))
        self.assertTrue(core.Options().matches(exam))
        self.assertFalse(core.Options(classic=True).matches(exam))
        self.assertFalse(core.Options(mode=SHIRASE).matches(exam))
        with self.assertRaises(ValueError):
            core.Options(mode=5, guest=True).validate()

    def test_title_and_unknown(self):
        self.assertEqual(self.scene(), core.UNKNOWN)
        self.root[44] = 4
        self.assertEqual(self.scene(), (core.TITLE, 0))
        self.assertEqual(core.next_key(self.scene()), "A")
        self.root[60] = 2
        self.assertIsNone(core.next_key(self.scene()))
        self.obj(1, 0x18E428)
        self.assertEqual(self.scene(), (core.TI, 0))
        self.assertIsNone(core.next_key(self.scene()))

    def test_every_cursor_and_transition(self):
        self.root[60] = 2
        self.main[24] = 11
        for pos in range(5):
            self.main[21] = pos
            self.assertEqual(core.next_key(self.scene()), "H" if pos else "A")
        self.main[21] = 0
        self.main[16] = 3
        self.assertEqual(self.scene(), core.UNKNOWN)
        self.main[24] = 20
        for i, code in enumerate([1, 2, 5]):
            self.sub[21] = i
            self.sub[28] = code
            self.assertEqual(core.next_key(self.scene()), "D" if i < 2 else "A")
        self.sub[28] = 1
        self.assertEqual(self.scene(), core.UNKNOWN)
        self.sub[28] = 5
        self.sub[22] = 1
        self.assertEqual(self.scene(), core.UNKNOWN)

    @patch("launcher_core.time.sleep")
    def test_navigation_from_each_entry(self, _):
        states = [
            (core.TITLE, 0),
            (core.MAIN, 2),
            (core.MAIN, 1),
            (core.MAIN, 0),
            (core.START, 0),
            (core.START, 1),
            (core.START, 2),
            (core.TI, 0),
        ]
        for start in range(len(states)):
            game = Mock()
            game.menu.return_value = Menu(7, 0, False, 0, 900, 17, 0, 20)
            sent = []
            game.scene.side_effect = lambda start=start, sent=sent: states[
                start + len(sent)
            ]

            def send(s, sent=sent):
                sent.append(s[0])
                return "ok"

            core.navigate(game, send, lambda _: None)
            self.assertEqual("".join(sent), "AHHADDA"[start:])

    @patch("launcher_core.time.sleep")
    def test_stuck_does_not_advance(self, _):
        game, pad = Mock(), Mock(return_value="ok")
        game.scene.return_value = (core.START, 1)
        with self.assertRaises(RuntimeError):
            core.navigate(game, pad, lambda _: None)
        self.assertEqual(pad.call_count, 3)
        self.assertTrue(all(c.args[0][0] == "D" for c in pad.call_args_list))

    @patch("launcher_core.ENGINE")
    def test_mismatch_releases_and_never_starts_bot(self, engine):
        engine.is_file.return_value = True
        game, pad = Mock(), Mock(return_value="ok")
        game.scene.return_value = (core.TI, 0)
        game.menu.return_value = Menu(11, SHIRASE, True, 0, 0, 4, 12, 20)
        with self.assertRaisesRegex(RuntimeError, "匹配所选规则和模式"):
            core.launch(game, pad, core.Options(guest=True, takeover=True), print)
        pad.unbind.assert_called_once()

    def test_profile_guard(self):
        with self.assertRaises(ValueError):
            core.Options().validate()
        with self.assertRaises(ValueError):
            core.Options(auto=False, repeat=True, guest=True).validate()
        self.assertNotIn("buttons", repr(core.Options()))
        core.Options(guest=True).validate()

    @patch("ti_navigation.time.sleep")
    def test_return_from_shirase_to_master(self, _):
        game, pad = Mock(), Mock(return_value="ok")
        menu = Menu(10, SHIRASE, True, 3, 450, 17, 0, 20)
        game.menu.side_effect = [menu, replace(menu, mode=MASTER, cursor=2)]
        select_mode(game, pad, MASTER, guest=True)
        self.assertEqual([c.args[0][0] for c in pad.call_args_list], ["H", "A"])

    @patch("ti_navigation.time.sleep")
    def test_rule_and_mode_are_independent(self, _):
        for classic in [True, False]:
            for mode in [MASTER, SHIRASE]:
                for current in [True, False]:
                    with self.subTest(classic=classic, mode=mode, current=current):
                        game, pad = Mock(), Mock(return_value="ok")
                        rules = Menu(9, 0, not current, int(current), 657, 17, 0, 72)
                        chosen = replace(rules, world=not classic, cursor=int(classic))
                        states = [rules]
                        keys = ""
                        if current != classic:
                            states.append(chosen)
                            keys += "D" if classic else "H"
                        modes = [1, 4, MASTER, SHIRASE]
                        states.extend(
                            replace(chosen, screen=10, mode=m, cursor=i)
                            for i, m in enumerate(modes[: modes.index(mode) + 1])
                        )
                        game.menu.side_effect = states
                        select_mode(game, pad, mode, guest=True, classic=classic)
                        keys += "A" + "D" * modes.index(mode) + "A"
                        self.assertEqual(
                            "".join(c.args[0][0] for c in pad.call_args_list), keys
                        )

    @patch("ti_navigation.time.sleep")
    def test_rule_mismatch_stops_before_confirm(self, _):
        game, pad = Mock(), Mock(return_value="ok")
        game.menu.return_value = Menu(9, 0, True, 0, 650, 17, 0, 72)
        with self.assertRaisesRegex(RuntimeError, "rule not selected"):
            select_mode(game, pad, MASTER, classic=True, guest=True)
        self.assertEqual(pad.call_count, 1)
        self.assertEqual(pad.call_args.args[0][0], "D")

    def test_classic_spawn_rejects_world_or_wrong_mode(self):
        spawn = replace(
            decode(MASTER, bytes(228), 1, bytes(50), bytes(2000)),
            phase=4,
            world=False,
            piece="T",
            preview="IZJ",
        )
        game, pad, engine = Mock(), Mock(), Mock()
        driver = Driver(game, pad, engine, None, classic=True)
        for bad in (replace(spawn, world=True), replace(spawn, mode=SHIRASE)):
            game.sample.return_value = bad
            with self.assertRaises(RuntimeError):
                driver.play(1)
        pad.assert_not_called()
        engine.assert_not_called()
        game.sample.return_value = spawn
        self.assertEqual(driver.find_game(1), spawn)
        engine.return_value = '{"classic":false}'
        with self.assertRaisesRegex(RuntimeError, "engine rule mismatch"):
            driver.plan(spawn, 0, 0)
        self.assertTrue(json.loads(engine.call_args.args[0])["classic"])

    def test_ars_paths_preserve_sonic_drop_slide_and_lock(self):
        path = [["Up"], ["Right", "Cw1"], [], ["Down"]]
        plan = {"classic": True, "gravity": 4, "active": [{"down": k} for k in path]}
        self.assertEqual(active_path(plan), ["H", "RC", "-", "D"])
        self.assertEqual(chord(["Ccw1", "Hold"], True), "AS")
        self.assertEqual(chord(["Ccw1", "Hold"]), "CS")
        self.assertEqual(shape("T", 0, True), shape("T", 2))
        for piece in "ISZ":
            self.assertEqual(shape(piece, 1, True), shape(piece, 3, True))

    def test_midgame_is_opt_in(self):
        s = replace(
            decode(MASTER, bytes(228), 1, bytes(50), bytes(2000)),
            level=120,
            phase=4,
            world=True,
            piece="T",
            preview="OLS",
        )
        reader = Mock()
        reader.sample.return_value = s
        self.assertEqual(
            Driver(reader, Mock(), Mock(), None).find_game(1, takeover=True), s
        )


class Runs(unittest.TestCase):
    def setUp(self):
        self.game = Mock(pid=23)
        self.pad = Mock(return_value="ok")
        self.game.is_ttt.return_value = False
        self.log = Mock()
        self.player = Menu(7, 0, False, 0, 900, 17, 0, 20)
        self.spawn = Menu(10, MASTER, True, 0, 0, 4, 35, 200)

    @patch("launcher_core.Worker")
    @patch("launcher_core.select_mode")
    @patch("launcher_core.navigate")
    def test_player_only_does_not_load_engine(self, nav, select, worker):
        self.game.menu.side_effect = [self.player, self.spawn]
        core.launch(self.game, self.pad, core.Options(guest=True, auto=False), self.log)
        nav.assert_called_once()
        select.assert_called_once()
        worker.assert_not_called()
        self.pad.unbind.assert_called_once()

    @patch("launcher_core.time.sleep")
    @patch("launcher_core.Driver")
    @patch("launcher_core.Worker")
    @patch("launcher_core.select_mode")
    @patch("launcher_core.navigate")
    def test_repeats_use_one_pad_and_release_on_error(
        self, nav, select, worker, driver, sleep
    ):
        self.game.menu.return_value = self.player
        self.game.scene.side_effect = [(core.TI, 0), (core.START, 2)]
        driver.return_value.play.side_effect = [None, RuntimeError("abort")]
        with (
            patch("launcher_core.HOME") as home,
            patch("launcher_core.ENGINE") as engine,
        ):
            engine.is_file.return_value = True
            with self.assertRaisesRegex(RuntimeError, "abort"):
                core.launch(
                    self.game, self.pad, core.Options(guest=True, repeat=True), self.log
                )
            self.assertEqual(home.__truediv__.call_count, 2)
        self.assertEqual(nav.call_count, 2)
        self.assertEqual(select.call_count, 2)
        self.assertEqual(worker.return_value.close.call_count, 2)
        self.assertTrue(all(c.args[1] is self.pad for c in driver.call_args_list))
        self.assertEqual(
            [c.args[0] for c in self.pad.call_args_list], ["bind 23", "-", "-"]
        )
        self.pad.unbind.assert_called_once()

    @patch("launcher_core.time.sleep")
    def test_cancel_between_observations(self, _):
        self.game.scene.return_value = (core.START, 2)
        self.game.check.side_effect = [None, RuntimeError("cancel")]
        with self.assertRaisesRegex(RuntimeError, "cancel"):
            core.navigate(self.game, self.pad, self.log)
        self.pad.assert_not_called()

    def test_guest_cannot_take_loaded_profile(self):
        self.game.menu.return_value = self.spawn
        self.game.is_ttt.return_value = True
        with self.assertRaises(RuntimeError):
            core.check_account(self.game, core.Options(guest=True))

    @patch("ti_navigation.time.sleep")
    def test_start_at_player_loading(self, _):
        loading = replace(self.player, screen=8, cursor=2)
        self.game.menu.side_effect = [
            loading,
            replace(loading, cursor=1),
            self.player,
            replace(self.player, screen=9, world=True),
            replace(self.spawn, frame=0, phase=17, cursor=2, remaining=300),
        ]
        select_mode(self.game, self.pad, guest=True)
        self.assertEqual([c.args[0][0] for c in self.pad.call_args_list], list("HHAAA"))


if __name__ == "__main__":
    unittest.main()
