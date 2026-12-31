"""Native widgets with no real pad or game input. Run in the launcher environment."""

import json
import tempfile
import unittest
from contextlib import contextmanager
from pathlib import Path
from unittest.mock import Mock, patch

import launcher as ui


class Desktop(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.app = ui.QApplication.instance() or ui.QApplication([])

    def setUp(self):
        self.pad = Mock()
        self.pad.proc.poll.return_value = None
        self.game = Mock(window=123, pid=24)
        self.game.status.return_value = "标题画面"
        self.online = True

        @contextmanager
        def attach(*args):
            if not self.online:
                raise RuntimeError("请先启动 TGM4")
            yield self.game

        self.folder = self.enterContext(tempfile.TemporaryDirectory())
        self.path = Path(self.folder) / "launcher.json"
        self.enterContext(patch.object(ui, "HOME", self.path.parent))
        self.enterContext(patch.object(ui, "CONFIG", self.path))
        self.factory = self.enterContext(patch.object(ui, "Pad", return_value=self.pad))
        self.enterContext(patch.object(ui, "attach", attach))
        self.enterContext(patch.object(ui.win32gui, "FindWindow", return_value=123))
        self.enterContext(patch.object(ui.win32gui, "IsIconic", return_value=False))
        self.enterContext(patch.object(ui.win32gui, "SetForegroundWindow"))
        self.enterContext(
            patch.object(ui.win32process, "GetExitCodeProcess", return_value=259)
        )
        self.run_game = self.enterContext(patch.object(ui, "launch"))
        self.win = ui.Window()
        self.win.task.join()
        self.app.processEvents()
        self.win.refresh()
        self.addCleanup(self.win.close)

    def test_reconnect_preserves_pad(self):
        self.win.release_monitor()
        self.online = False
        self.win.refresh()
        self.assertFalse(self.win.go.isEnabled())
        self.online = True
        self.win.refresh()
        self.assertTrue(self.win.go.isEnabled())
        self.factory.assert_called_once()
        self.pad.close.assert_not_called()

    def test_guest_config_and_one_worker(self):
        self.win.user.setCurrentIndex(1)
        self.win.auto.setChecked(False)
        self.assertFalse(self.win.entry.isEnabled())
        self.assertFalse(self.win.repeat.isEnabled())
        self.win.start(False)
        self.win.start(False)
        self.win.task.join()
        self.app.processEvents()
        self.assertEqual(
            set(json.loads(self.path.read_text())), {"mode", "guest", "auto", "classic"}
        )
        self.run_game.assert_called_once()
        self.pad.arm.assert_called_once()
        self.assertFalse(self.win.running)
        self.pad.close.assert_not_called()

    def test_classic_rule_is_saved_separately(self):
        self.assertEqual(self.win.rule.currentText(), "WORLD")
        self.win.user.setCurrentIndex(1)
        self.win.rule.setCurrentText("CLASSIC")
        self.assertEqual(self.win.mode.currentText(), "MASTER")
        self.win.mode.setCurrentText("SHIRASE")
        self.assertEqual(self.win.rule.currentText(), "CLASSIC")
        self.win.start(False)
        self.win.task.join()
        self.app.processEvents()
        opts = self.run_game.call_args.args[2]
        self.assertTrue(opts.classic)
        self.assertEqual(opts.mode, ui.SHIRASE)
        self.assertTrue(json.loads(self.path.read_text())["classic"])

    def test_invalid_entry_never_starts(self):
        self.win.start(False)
        self.run_game.assert_not_called()
        self.assertFalse(self.path.exists())
        self.assertEqual(self.win.entry.echoMode(), ui.QLineEdit.Password)

    def test_stop_keeps_pad(self):
        self.win.running = True
        self.win.cancel()
        self.pad.stop.assert_called_once()
        self.pad.close.assert_not_called()
        self.win.finish()


if __name__ == "__main__":
    unittest.main()
