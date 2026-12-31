"""TGM4 2.6.0.0 menu navigation. No screen capture or game memory writes."""

import hashlib
import os
import struct
import subprocess
import sys
import time
import uuid
from contextlib import contextmanager
from dataclasses import dataclass, field
from pathlib import Path

import win32api
import win32event
import win32gui
import win32process

from ti_live import Driver, Reader
from ti_navigation import (
    MASTER,
    MASTER_EXAM,
    SHIRASE,
    enter_local_buttons,
    play_mode,
    select_mode,
)

HERE = Path(__file__).resolve().parent
FROZEN = getattr(sys, "frozen", False)
DLL = (HERE if FROZEN else HERE.parent / "target") / "Nefarius.ViGEm.Client.dll"
ENGINE = (HERE if FROZEN else HERE / "target/release/examples") / "live.exe"
HOME = Path(os.environ["LOCALAPPDATA"]) / "Aotaka"
GAME_HASH = "04680b6ce7b6c47c6ba31fe4d2c724e6df63bccd0bca3ab2d79b0e74f4b13bb3"
UNKNOWN = ("等待菜单", -1)
TI = "Ti"
MAIN = "主菜单"
START = "开始游戏"
TITLE = "标题画面"


def word(data, offset=0):
    return struct.unpack_from("<I", data, offset)[0]


def inspect_scene(base, root, read):
    # 32-bit object pointers, verified against the executable before reading.
    if not root:
        return UNKNOWN
    header = read(root, 8)
    if word(header) != base + 0x18DF68:
        return inspect_page(base, read(root, 64), read)

    # Some launches expose a scene manager instead of the active page.
    manager = word(header, 4)
    if not manager:
        return UNKNOWN
    link = read(manager, 12)
    page = word(link, 8)
    if word(link) != base + 0x18CE48 or not page:
        return UNKNOWN
    scene = read(page, 64)
    if word(scene, 4) != manager:
        return UNKNOWN
    result = inspect_page(base, scene, read)
    if read(manager, 12) != link or read(root, 8) != header:
        return UNKNOWN
    return result


def inspect_page(base, scene, read):
    kind = word(scene) - base
    if kind == 0x18E428:
        return TI, 0
    if kind != 0x18DFB0:
        return UNKNOWN
    main = word(scene, 60)
    title = word(scene, 44)
    if not main:
        if title and word(read(title, 4)) == base + 0x1A38AC:
            return TITLE, 0
        return UNKNOWN
    menu = read(main, 32)
    if title or word(menu) != base + 0x191200 or menu[21] > 4:
        return UNKNOWN
    child = word(menu, 16)
    if not child and menu[24] == 11:
        return MAIN, menu[21]
    if child and menu[21] == 0 and menu[24] == 20:
        sub = read(child, 32)
        if (
            word(sub) == base + 0x192044
            and sub[21] < 3
            and sub[22] == 0
            and word(sub, 28) == (1, 2, 5)[sub[21]]
        ):
            return START, sub[21]
    return UNKNOWN


class Game(Reader):
    def __init__(self, pid, handle, cancel):
        super().__init__(pid, handle)
        self.cancel = cancel
        self.base = self.data - 0x1CC000

    def check(self):
        if self.cancel():
            raise RuntimeError("已停止或游戏失焦")
        super().check()

    def scene(self):
        def read(addr, size):
            return win32process.ReadProcessMemory(self.handle, addr, size)

        try:
            pointer = self.read(28120, 4)
            state = inspect_scene(self.base, word(pointer), read)
            return state if self.read(28120, 4) == pointer else UNKNOWN
        except win32api.error:
            return UNKNOWN

    def is_loaded_ttt(self):
        return self.read(2465804, 4) == b"TTT\0"

    def status(self):
        page, pos = self.scene()
        if page == TI:
            m = self.observe_menu()
            if (
                m.frame
                and m.mode
                and m.phase == 10
                and m.screen == 17
                and not self.is_loaded_ttt()
            ):
                return "Ti · 访客姓名页（等待自动跳过）"
            if m.frame and m.mode:
                mode = {
                    MASTER: "MASTER",
                    MASTER_EXAM: "MASTER 升段考试",
                    SHIRASE: "SHIRASE",
                }.get(m.mode, "其他模式")
                return (
                    ("WORLD · " if m.world else "CLASSIC · ")
                    + mode
                    + (" · 结算" if m.phase in (10, 17) else " · 进行中")
                )
            if m.screen in (7, 8) and not m.mode:
                return "Ti · 账户选择"
            if m.mode:
                return "Ti · 模式选择"
            if m.screen in (9, 13, 14, 15) and m.remaining and m.cursor in (0, 1):
                return "Ti · 规则选择"
            return "Ti · 资料 / 过场"
        if page == MAIN:
            return "主菜单 · " + ("开始游戏", "练习", "记录", "选项", "退出")[pos]
        if page == START:
            return "开始游戏 · " + ("街机模式", "对战模式", "额外模式")[pos]
        return page


@contextmanager
def attach(cancel=lambda: False):
    window = win32gui.FindWindow(None, "TGM4")
    if not window:
        raise RuntimeError("请先启动 TGM4")
    pid = win32process.GetWindowThreadProcessId(window)[1]
    handle = win32api.OpenProcess(0x410, False, pid)
    try:
        game = Game(pid, handle, cancel)
        exe = Path(win32process.GetModuleFileNameEx(handle, game.base))
        if (
            exe.name.lower() != "tgm4.exe"
            or hashlib.sha256(exe.read_bytes()).hexdigest() != GAME_HASH
        ):
            raise RuntimeError("游戏版本不匹配，已禁用输入")
        yield game
    finally:
        handle.Close()


class Worker:
    def __init__(self, command):
        self.proc = subprocess.Popen(
            command,
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=subprocess.DEVNULL,
            encoding="utf8",
            creationflags=subprocess.CREATE_NO_WINDOW,
        )

    def __call__(self, line=None):
        if line is not None:
            print(line, file=self.proc.stdin, flush=True)
        answer = self.proc.stdout.readline()
        if not answer:
            raise RuntimeError("子进程已退出，请检查驱动和程序文件")
        return answer.strip()

    def close(self):
        try:
            self.proc.stdin.close()
            self.proc.wait(timeout=3)
        except (subprocess.TimeoutExpired, OSError):
            self.proc.kill()
            self.proc.wait()
        finally:
            self.proc.stdout.close()


class Pad(Worker):
    def __init__(self):
        name = "Local\\Aotaka-" + uuid.uuid4().hex
        self.event = win32event.CreateEvent(None, True, True, name)
        pwsh = Path(os.environ["ProgramFiles"]) / "PowerShell/7/pwsh.exe"
        super().__init__(
            [
                str(pwsh),
                "-NoProfile",
                "-NonInteractive",
                "-File",
                str(HERE / "ti_frames.ps1"),
                "0",
                str(DLL),
                "-StayConnected",
                "-StopEvent",
                name,
            ]
        )
        try:
            if self() != "ready":
                raise RuntimeError("虚拟手柄未就绪")
        except Exception:
            self.close()
            raise

    def stop(self):
        win32event.SetEvent(self.event)

    def stopped(self):
        return win32event.WaitForSingleObject(self.event, 0) == 0

    def arm(self):
        win32event.ResetEvent(self.event)

    def unbind(self):
        self.stop()
        if self("bind 0") != "ok":
            raise RuntimeError("手柄复位失败")


def next_key(state):
    page, pos = state
    if page == TITLE and pos == 0:
        return "A"
    if page == MAIN and 0 <= pos <= 4:
        return "H" if pos else "A"
    if page == START and 0 <= pos <= 2:
        return "D" if pos < 2 else "A"
    return None


def navigate(game, pad, report, timeout=28):
    deadline = time.monotonic() + timeout
    prior = None
    attempts = 0
    while time.monotonic() < deadline:
        game.check()
        state = game.scene()
        if state[0] == TI:
            m = game.menu()
            if m.frame:
                raise RuntimeError("已有对局，请使用仅接管")
            if (
                m.phase == 17
                and m.remaining > 90
                and m.screen in (7, 8, 9, 10, 12, 13, 14, 15)
            ):
                return
        key = next_key(state)
        time.sleep(0.13)
        game.check()
        if not key or game.scene() != state:
            continue
        attempts = attempts + 1 if prior == state else 1
        prior = state
        if attempts > 3:
            raise RuntimeError("菜单未响应，已暂停")
        report(game.status())
        if game.scene() != state:
            continue
        if pad(",".join([key] * 4 + ["-"])) != "ok":
            raise RuntimeError("游戏失焦或手柄不可用")
        time.sleep(0.85 if key == "A" else 0.22)
    raise TimeoutError("未识别到可操作菜单，已停止")


@dataclass(frozen=True)
class Options:
    mode: int = MASTER
    guest: bool = False
    buttons: str = field(default="", repr=False)
    auto: bool = True
    repeat: bool = False
    takeover: bool = False
    classic: bool = False

    @property
    def rule(self):
        return "CLASSIC" if self.classic else "WORLD"

    def matches(self, menu):
        return play_mode(menu.mode) == self.mode and menu.world == (not self.classic)

    def validate(self):
        if self.mode not in (MASTER, SHIRASE):
            raise ValueError("模式无效")
        if (
            not self.guest
            and (not self.takeover or self.repeat)
            and (len(self.buttons) != 6 or set(self.buttons) - set("AC"))
        ):
            raise ValueError("请在本机填写六个档案按键（A / C）")
        if self.repeat and not self.auto:
            raise ValueError("连续对局需要自动接管")


def check_account(game, options):
    m = game.menu()
    if m.screen in (7, 8) and not m.mode and not m.frame:
        return
    if options.guest and game.is_ttt():
        raise RuntimeError("已加载 TTT，无法改用访客")


def launch(game, pad, options, report):
    options.validate()
    game.check()
    if options.auto and not ENGINE.is_file():
        raise RuntimeError("缺少 live.exe，无法接管")
    if pad("bind " + str(game.pid)) != "ok":
        raise RuntimeError("无法绑定游戏")
    takeover = options.takeover
    try:
        while True:
            if takeover:
                m = game.menu()
                if game.scene()[0] != TI or not m.frame or not options.matches(m):
                    raise RuntimeError("仅接管需要匹配所选规则和模式")
                check_account(game, options)
            else:
                navigate(game, pad, report)
                check_account(game, options)
                report(f"Ti · 选择档案和 {options.rule} 规则")
                select_mode(
                    game,
                    pad,
                    options.mode,
                    guest=options.guest,
                    classic=options.classic,
                    timeout=32,
                    on_entry=lambda: enter_local_buttons(game, pad, options.buttons),
                )
                if not options.auto:
                    deadline = time.monotonic() + 10
                    while True:
                        m = game.menu()
                        if m.frame and options.matches(m):
                            break
                        if time.monotonic() >= deadline:
                            raise TimeoutError("未确认对局已开始")
                        time.sleep(0.03)
                    report("已确认模式，交给玩家")
                    return
            game.check()
            report("Aotaka · 正在接管")
            out = HOME / "runs" / time.strftime("%Y%m%d-%H%M%S")
            out.mkdir(parents=True, exist_ok=False)
            bot = Worker([str(ENGINE)])
            try:
                with (out / "game.jsonl").open("x", encoding="utf8") as log:
                    Driver(
                        game, pad, bot, log, options.mode, classic=options.classic
                    ).play(15, require_ttt=not options.guest, takeover=takeover)
            finally:
                try:
                    pad("-")
                finally:
                    bot.close()
            report("本局接管结束")
            if not options.repeat:
                if options.guest:
                    report("访客姓名页会自行跳过，无需按键")
                return
            takeover = False
            report("等待返回外层菜单")
            deadline = time.monotonic() + 120
            while next_key(game.scene()) is None:
                game.check()
                if time.monotonic() > deadline:
                    raise TimeoutError("等待结算超时")
                time.sleep(0.25)
    finally:
        pad.unbind()
