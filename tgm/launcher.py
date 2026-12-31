"""Desktop controller for Ti. All game input runs on one background thread."""

import json
import sys
import time
from threading import Thread

import win32api
import win32event
import win32gui
import win32process
from PySide6.QtCore import Qt, QTimer, Signal
from PySide6.QtGui import QColor, QIcon, QPainter, QPixmap
from PySide6.QtWidgets import (
    QApplication,
    QCheckBox,
    QComboBox,
    QFormLayout,
    QHBoxLayout,
    QLabel,
    QLineEdit,
    QMenu,
    QPlainTextEdit,
    QPushButton,
    QSystemTrayIcon,
    QVBoxLayout,
    QWidget,
)

from launcher_core import HOME, MASTER, SHIRASE, Options, Pad, attach, launch

CONFIG = HOME / "launcher.json"


def config():
    try:
        data = json.loads(CONFIG.read_text(encoding="utf8"))
        return data if isinstance(data, dict) else {}
    except (ValueError, OSError):
        return {}


def icon():
    image = QPixmap(64, 64)
    image.fill(Qt.transparent)
    p = QPainter(image)
    p.setRenderHint(QPainter.Antialiasing)
    p.setPen(Qt.NoPen)
    p.setBrush(QColor("#123349"))
    p.drawRoundedRect(0, 0, 64, 64, 14, 14)
    for x, y in [(11, 32), (26, 32), (41, 32), (26, 17)]:
        p.setBrush(QColor("#41dcbb" if y == 32 else "#f8c55e"))
        p.drawRoundedRect(x, y, 13, 13, 3, 3)
    p.end()
    return QIcon(image)


class Window(QWidget):
    message = Signal(str)
    connected = Signal(object)
    finished = Signal()

    def __init__(self):
        super().__init__()
        self.setWindowTitle("Aotaka Launcher")
        self.setMinimumWidth(406)
        self.pad = None
        self.running = False
        self.closing = False
        self.monitor = None
        self.game = None
        self.last_page = ""
        self.task = None
        self.setStyleSheet("""
            QWidget {background:#101e2a;color:#e9f0f4;font:10pt 'Microsoft YaHei UI'}
            QLabel#hero {font-size:22px;font-weight:700}
            QLabel#status {color:#68dfc4}
            QLabel#muted {color:#aec1d0;font-size:12px}
            QLineEdit,QComboBox,QPlainTextEdit {background:#182e40;border:1px solid #345064;border-radius:6px;padding:7px}
            QComboBox QAbstractItemView {selection-background-color:#27615e}
            QPushButton {background:#274256;border-radius:7px;padding:10px;font-weight:600}
            QPushButton:hover {background:#355972}
            QPushButton#go:enabled {background:#54dec1;color:#082a2d}
            QPushButton#go:hover {background:#79ecd4}
            QPushButton#stop:enabled {background:#a0394c}
            QPushButton:disabled,QLineEdit:disabled,QComboBox:disabled {color:#7990a2}
            QMenu::item:selected {background:#355972}
        """)
        saved = config()
        layout = QVBoxLayout(self)
        layout.setContentsMargins(22, 20, 22, 18)
        layout.setSpacing(12)
        layout.addWidget(QLabel("Aotaka   /   TGM3 Ti", objectName="hero"))
        self.status = QLabel("正在检测游戏", objectName="status")
        self.progress = QLabel("", objectName="muted")
        self.device = QLabel("Xbox 360   ·   正在连接", objectName="muted")
        line = QHBoxLayout()
        line.addWidget(self.status)
        line.addStretch()
        line.addWidget(self.progress)
        layout.addLayout(line)
        layout.addWidget(self.device)
        form = QFormLayout()
        form.setSpacing(10)
        layout.addLayout(form)
        self.user = QComboBox()
        self.user.addItems(["TTT", "访客"])
        self.user.setCurrentIndex(int(saved.get("guest") is True))
        form.addRow("玩家档案", self.user)
        self.entry = QLineEdit()
        self.entry.setMaxLength(6)
        self.entry.setToolTip("Xbox A 对应 A，Xbox B 对应 C。档案按键不会保存到磁盘。")
        self.entry.setEchoMode(QLineEdit.Password)
        self.entry.setPlaceholderText("六个按键 A / C，仅本次运行有效")
        form.addRow("档案按键", self.entry)
        self.rule = QComboBox()
        self.rule.addItems(["WORLD", "CLASSIC"])
        self.rule.setCurrentIndex(int(saved.get("classic") is True))
        form.addRow("操作规则", self.rule)
        self.mode = QComboBox()
        self.mode.addItems(["MASTER", "SHIRASE"])
        self.mode.setCurrentIndex(int(saved.get("mode") == SHIRASE))
        form.addRow("游戏模式", self.mode)
        row = QHBoxLayout()
        self.auto = QCheckBox("Aotaka 自动接管")
        self.auto.setChecked(saved.get("auto") is not False)
        self.repeat = QCheckBox("连续对局")
        row.addWidget(self.auto)
        row.addWidget(self.repeat)
        layout.addLayout(row)
        actions = QHBoxLayout()
        self.go = QPushButton("一键开始", objectName="go")
        self.take = QPushButton("仅接管")
        self.stop = QPushButton("停止  F12", objectName="stop")
        for btn in (self.go, self.take, self.stop):
            actions.addWidget(btn)
        layout.addLayout(actions)
        self.logs = QPlainTextEdit()
        self.logs.setReadOnly(True)
        self.logs.setMaximumBlockCount(100)
        self.logs.setFixedHeight(128)
        layout.addWidget(self.logs)
        layout.addWidget(
            QLabel("停止会松开按键，游戏继续。最小化可收至托盘。", objectName="muted")
        )
        self.tray = QSystemTrayIcon(self.windowIcon(), self)
        self.tray.setToolTip("Aotaka Launcher")
        menu = QMenu(self)
        menu.addAction("打开", self.restore_window)
        menu.addAction("停止输入", self.cancel)
        menu.addAction("退出", self.close)
        self.tray.setContextMenu(menu)
        self.tray.activated.connect(self.restore_window)
        self.tray.show()
        self.message.connect(self.log)
        self.connected.connect(self.ready)
        self.finished.connect(self.finish)
        self.go.clicked.connect(lambda: self.start(False))
        self.take.clicked.connect(lambda: self.start(True))
        self.stop.clicked.connect(self.cancel)
        self.user.currentIndexChanged.connect(self.controls)
        self.entry.returnPressed.connect(self.go.click)
        self.auto.toggled.connect(self.controls)
        self.timer = QTimer(self)
        self.timer.timeout.connect(self.refresh)
        self.timer.start(450)
        self.refresh()
        self.task = Thread(target=self.connect_pad)
        self.task.start()

    def restore_window(self, reason=None):
        if reason is None or reason in (
            False,
            QSystemTrayIcon.Trigger,
            QSystemTrayIcon.DoubleClick,
        ):
            self.showNormal()
            self.raise_()
            self.activateWindow()

    def changeEvent(self, event):
        super().changeEvent(event)
        if (
            event.type() == event.Type.WindowStateChange
            and self.isMinimized()
            and QSystemTrayIcon.isSystemTrayAvailable()
        ):
            QTimer.singleShot(0, self.hide)

    def connect_pad(self):
        try:
            self.connected.emit(Pad())
        except (OSError, RuntimeError, ValueError, win32api.error) as e:
            self.message.emit(str(e))
            self.connected.emit(None)

    def ready(self, pad):
        self.pad = pad
        self.device.setText(
            "Xbox 360   ·   已连接"
            if pad
            else "连接失败，请检查 ViGEmBus 和 PowerShell 7 后重启"
        )
        self.controls()
        if self.closing:
            self.close()

    def log(self, text):
        self.logs.appendPlainText(time.strftime("%H:%M:%S   ") + text)

    def controls(self):
        enabled = not self.running and not self.closing
        self.user.setEnabled(enabled)
        self.entry.setEnabled(enabled and not self.user.currentIndex())
        self.rule.setEnabled(enabled)
        self.mode.setEnabled(enabled)
        self.auto.setEnabled(enabled)
        if not self.auto.isChecked():
            self.repeat.setChecked(False)
        self.repeat.setEnabled(enabled and self.auto.isChecked())
        self.go.setText("一键开始" if self.auto.isChecked() else "仅开局")
        self.stop.setEnabled(self.running)
        for btn in (self.go, self.take):
            btn.setEnabled(
                bool(
                    enabled and self.game and self.pad and self.pad.proc.poll() is None
                )
            )

    def release_monitor(self):
        if self.monitor:
            self.monitor.__exit__(None, None, None)
            self.monitor = self.game = None

    def refresh(self):
        try:
            if self.game and (
                win32gui.FindWindow(None, "TGM4") != self.game.window
                or win32process.GetExitCodeProcess(self.game.handle) != 259
            ):
                self.release_monitor()
            if not self.game:
                monitor = attach()
                self.game = monitor.__enter__()
                self.monitor = monitor
            label = self.game.status()
            self.status.setText("TGM4   ·   " + label)
            if "进行中" in label or "结算" in label:
                level = int.from_bytes(self.game.read(2465848, 2), "little")
                self.progress.setText(f"Lv. {level}" if level <= 1300 else "")
            else:
                self.progress.clear()
            if (
                self.running
                and label != self.last_page
                and label.startswith(("Ti", "CLASSIC", "WORLD"))
            ):
                self.log(label)
            self.last_page = label
        except (OSError, RuntimeError, ValueError, win32api.error) as e:
            self.release_monitor()
            self.progress.clear()
            self.status.setText(str(e))
        if self.pad and self.pad.proc.poll() is not None:
            self.device.setText("手柄服务已退出，请重启程序")
        self.controls()

    def start(self, takeover):
        if self.running or self.closing or not self.game or not self.pad:
            return
        opts = Options(
            SHIRASE if self.mode.currentIndex() else MASTER,
            bool(self.user.currentIndex()),
            self.entry.text().upper(),
            takeover or self.auto.isChecked(),
            self.repeat.isChecked(),
            takeover,
            classic=bool(self.rule.currentIndex()),
        )
        try:
            opts.validate()
            HOME.mkdir(parents=True, exist_ok=True)
            CONFIG.write_text(
                json.dumps(
                    {
                        "guest": opts.guest,
                        "mode": opts.mode,
                        "classic": opts.classic,
                        "auto": self.auto.isChecked(),
                    }
                ),
                encoding="utf8",
            )
            if win32gui.IsIconic(self.game.window):
                win32gui.ShowWindow(self.game.window, 9)
            win32gui.SetForegroundWindow(self.game.window)
        except (OSError, RuntimeError, ValueError, win32api.error) as e:
            self.log(str(e) or "无法聚焦游戏，请先恢复游戏窗口")
            return
        self.running = True
        self.controls()
        self.pad.arm()
        self.log(
            ("仅接管" if takeover else "开始导航")
            + " · "
            + self.user.currentText()
            + " · "
            + self.rule.currentText()
            + " / "
            + self.mode.currentText()
        )
        self.task = Thread(target=self.run, args=(opts, self.game.pid))
        self.task.start()

    def run(self, opts, pid):
        try:
            with attach(self.pad.stopped) as game:
                if game.pid != pid:
                    raise RuntimeError("游戏进程已变化，请重试")
                launch(game, self.pad, opts, self.message.emit)
        except (OSError, RuntimeError, ValueError, win32api.error) as e:
            self.message.emit(str(e))
        finally:
            self.finished.emit()

    def cancel(self):
        if self.pad and self.running:
            self.pad.stop()
            self.log("正在停止输入")

    def finish(self):
        self.running = False
        self.log("已释放按键")
        self.controls()
        if self.closing:
            self.close()

    def closeEvent(self, event):
        self.closing = True
        self.timer.stop()
        self.cancel()
        if self.running or (not self.pad and self.task and self.task.is_alive()):
            event.ignore()
            QTimer.singleShot(150, self.close)
            return
        self.tray.hide()
        self.release_monitor()
        if self.pad:
            self.pad.close()
            self.pad = None
        event.accept()
        QApplication.quit()


if __name__ == "__main__":
    lock = win32event.CreateMutex(None, False, "Local\\AotakaLauncherTi")
    if win32api.GetLastError() == 183:
        existing = win32gui.FindWindow(None, "Aotaka Launcher")
        if existing:
            win32gui.ShowWindow(existing, 9)
            win32gui.SetForegroundWindow(existing)
        sys.exit()
    app = QApplication(sys.argv)
    app.setQuitOnLastWindowClosed(False)
    app.setWindowIcon(icon())
    window = Window()
    window.show()
    sys.exit(app.exec())
