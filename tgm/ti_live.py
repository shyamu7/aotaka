"""Local TGM4 2.6.0.0 Ti MASTER or SHIRASE 1P. Memory in, controller out."""

import argparse
import getpass
import json
import struct
import sys
import time
from dataclasses import asdict, dataclass
from pathlib import Path

import win32api
import win32gui
import win32process

from ti_navigation import (
    MASTER,
    SHIRASE,
    Menu,
    enter_local_buttons,
    play_mode,
    select_mode,
    wait_for_return,
)

BUTTON = {
    "Left": "L",
    "Right": "R",
    "Hold": "S",
    "Cw1": "A",
    "Cw2": "A",
    "Ccw1": "C",
    "Ccw2": "C",
    "Up": "H",
    "Down": "D",
}
NORTH = {
    "I": [(-1, 0), (0, 0), (1, 0), (2, 0)],
    "O": [(0, 0), (1, 0), (0, 1), (1, 1)],
    "T": [(-1, 0), (0, 0), (1, 0), (0, 1)],
    "S": [(-1, 0), (0, 0), (0, 1), (1, 1)],
    "Z": [(-1, 1), (0, 1), (0, 0), (1, 0)],
    "J": [(-1, 1), (-1, 0), (0, 0), (1, 0)],
    "L": [(1, 1), (-1, 0), (0, 0), (1, 0)],
}


def shape(piece, turn, classic=False):
    if classic:
        # Same pivot as src/motion/rotation.rs. ARS has two states for I/S/Z.
        turn %= 4
        state = {
            "I": (0, 1, 0, 1),
            "S": (0, 3, 0, 3),
            "Z": (0, 1, 0, 1),
            "O": (0, 0, 0, 0),
        }.get(piece, (2, 3, 0, 1))[turn]
        down = piece != "I" and state == 0
        return [(x, y - int(down)) for x, y in shape(piece, state)]
    cells = NORTH[piece]
    if piece != "O":
        for _ in range(turn % 4):
            cells = [(y + int(piece == "I"), -x) for x, y in cells]
    return cells


def norm(cells):
    x0 = min(x for x, y in cells)
    y0 = min(y for x, y in cells)
    return tuple(sorted((x - x0, y - y0) for x, y in cells))


# Only in-game rotations reverse. Menu confirmation and profile input never swap.
CLASSIC_BUTTONS = str.maketrans("AC", "CA")


def physical(keys, classic):
    return keys.translate(CLASSIC_BUTTONS) if classic else keys


def chord(buttons, classic=False):
    return physical("".join(BUTTON[b] for b in buttons or []) or "-", classic)


def correction(pose, goal, classic=False):
    """Use the detected pose, including any DAS overshoot or failed IRS."""
    piece, turn, left, _ = pose
    target = norm(goal)
    for delta in (0, 1, -1, 2):
        if norm(shape(piece, turn + delta, classic)) != target:
            continue
        anchor = left - min(x for x, y in shape(piece, turn, classic))
        offset = (
            min(x for x, y in goal)
            - anchor
            - min(x for x, y in shape(piece, turn + delta, classic))
        )
        moves = ["R" if offset > 0 else "L"] * abs(offset)
        turns = [physical("A" if delta > 0 else "C", classic)] * abs(delta)
        return [
            (moves[i] if i < len(moves) else "") + (turns[i] if i < len(turns) else "")
            for i in range(max(len(moves), len(turns)))
        ]
    raise ValueError("wrong active piece")


class SectionClock:
    """Estimate section COOL from observed boundary times, not a game flag."""

    limits = (52, 52, 49, 45, 45, 42, 42, 38, 38)

    def __init__(self):
        self.start = None
        self.section = self.cools = 0
        self.split = self.previous = None
        self.sampled = False

    def observe(self, level, now):
        if self.start is None:
            self.start = now
        if level // 100 > self.section:
            self.cools += int(self.split is not None)
            self.previous, self.split = self.split, None
            self.section = level // 100
            self.sampled = False
            self.start = now
        if level % 100 >= 70 and not self.sampled and self.section < len(self.limits):
            limit = self.limits[self.section]
            if self.previous is not None:
                limit = min(limit, self.previous + 2)
            elapsed = now - self.start
            self.split = elapsed if elapsed <= limit else None
            self.sampled = True
        return self.cools


PIECES = "..IZSJLOT"
ACTIVE = 4
ARE = 9
ROLL_TRANSITION = 15
ENGINE_ROLL_FRAMES = 3238
# TGM4 2.6.0.0 WORLD MASTER, first active frame to phase 17 (16026 -> 19286).
SCENE_ROLL_FRAMES = 3260


@dataclass(frozen=True)
class State:
    frame: int
    phase: int
    remain: int
    level: int
    counter: int
    mode: int
    world: bool
    count: int
    age: int
    piece: str
    held: str | None
    preview: str
    x: int
    y: int
    turn: int
    board: tuple[int, ...]

    @property
    def valid(self):
        # Rule matching belongs to the driver selected for this run.
        return play_mode(self.mode) in (MASTER, SHIRASE) and self.frame > 0

    @property
    def pose(self):
        return (
            self.piece,
            self.turn,
            self.x + min(x for x, y in shape(self.piece, self.turn, not self.world)),
            self.y,
        )


def piece(code):
    return PIECES[code] if 2 <= code <= 8 else ""


def decode(mode, flags, clock, motion, grid):
    # Integer indexes relative to the checked build's data section.
    phase = struct.unpack_from("<I", flags)[0]
    remain = struct.unpack_from("<H", flags, 8)[0]
    level, counter = struct.unpack_from("<H2xH", flags, 49 * 4)
    world = bool(struct.unpack_from("<H", flags, 56 * 4)[0] & 4096)
    # At SHIRASE 500+ the high bytes carry independent counters.
    count, age, cur, xy, fy, rot = struct.unpack_from("<H2x5I", motion)
    hold, a, b, c = struct.unpack_from("<4H", motion, 42)
    if mode == SHIRASE and level >= 1000:
        # Monochrome blocks coexist with ordinary pieces already in Hold/NEXT.
        cur, hold, a, b, c = (value & ~0x20 for value in (cur, hold, a, b, c))
    if mode == SHIRASE and level == 1300:
        cur &= ~0x200
    board = [0] * 10
    for y in range(21):
        for x in range(10):
            if grid[y * 96 + x * 8] > 1:
                board[x] |= 1 << y
    return State(
        clock,
        phase,
        remain,
        level,
        counter,
        mode,
        world,
        count,
        age,
        piece(cur & 65535),
        piece(hold) or None,
        "".join(map(piece, (a, b, c))),
        xy >> 16,
        fy >> 16,
        -rot & 3,
        tuple(board),
    )


class Reader:
    def __init__(self, pid, handle):
        self.pid = pid
        self.handle = handle
        self.window = win32gui.FindWindow(None, "TGM4")
        self.clock_index = 2465863
        self.data = win32process.EnumProcessModules(handle)[0] + 0x1CC000

    def read(self, index, length):
        return win32process.ReadProcessMemory(
            self.handle, self.data + index * 4, length
        )

    def check(self):
        if (
            win32gui.GetForegroundWindow() != self.window
            or win32process.GetWindowThreadProcessId(self.window)[1] != self.pid
            or win32api.GetAsyncKeyState(123) & 32768
        ):
            raise RuntimeError("focus lost or F12")

    def is_ttt(self):
        self.check()
        # The name editor retains the previous entry even after logout.
        return self.read(2465804, 4) == b"TTT\0"

    def menu(self):
        self.check()
        return self.observe_menu()

    def observe_menu(self):

        def field(index):
            return int.from_bytes(self.read(index, 4), "little")

        screen = field(2435411)
        timer = field(2465801)
        return Menu(
            screen,
            field(2463324),
            bool(field(2465855) & 4096),
            timer >> 16,
            timer & 65535,
            field(2465799),
            field(2465863),
            field(2463880),
        )

    def sample(self):
        self.check()
        for _ in range(6):
            tick = self.read(self.clock_index, 4)
            mode = int.from_bytes(self.read(2463324, 4), "little")
            flags = self.read(2465799, 228)
            # End at the third NEXT. Do not sample the hidden queue.
            motion = self.read(2466867, 50)
            grid = self.read(2469526, 96 * 20 + 80)
            if tick == self.read(self.clock_index, 4) and motion == self.read(
                2466867, 50
            ):
                return decode(mode, flags, int.from_bytes(tick, "little"), motion, grid)
        raise RuntimeError("unstable game clock")


def delta(a, b):
    return sum(x.bit_count() for x in a) + 4 - sum(x.bit_count() for x in b)


def shirase_lock(old, state, rise):
    """Return ten units per logical clear, plus the inferred rise counter."""
    diff = delta(old.board, state.board)
    if old.level == 1300:
        return (diff + 12) // 2, 0
    if not 500 <= old.level < 1000:
        return diff, 0
    # One copied bottom row leaves a non-multiple of ten occupied cells.
    if diff % 10:
        return diff + sum(col & 1 for col in state.board), 0
    return diff, max(0, rise + 1 - diff // 10)


def big_correction(state, cells):
    # The live BIG pivot is at physical column 5, with 2x2 minos.
    left = state.x // 2 + min(
        x for x, y in shape(state.piece, state.turn, not state.world)
    )
    return correction(
        (state.piece, state.turn, left, state.y // 2),
        [(x // 2, y // 2) for x, y in cells],
        not state.world,
    )


def active_path(plan):
    """Preserve charged movement and turns. Only trim idle time before a plain drop."""
    # ARS can slide and turn after Up. Preserve those exact frames and the
    # neutral release before Down, even when gravity is below 1G.
    if plan.get("classic"):
        return [chord(frame["down"], True) for frame in plan["active"]]
    if plan["gravity"] < 256:
        return []
    keys = [chord(frame["down"]) for frame in plan["active"]]
    # In BIG the engine deliberately uses the lock delay to survive the roll.
    # It already plans from the live pivot. Do not inject a left tap.
    if plan.get("big"):
        return keys
    if keys and keys[-1] == "H":
        keys.pop()
        while keys and keys[-1] == "-":
            keys.pop()
    return keys


def footprint(cells):
    """Compare absolute columns and orientation without the game's vertical offset."""
    bottom = min(y for _, y in cells)
    return sorted((x, y - bottom) for x, y in cells)


def retry_chord(plan, path, index, trace, state):
    # Require two unchanged samples around a release. Use only an existing
    # idle slot, never extend the schedule or replay a drop or Hold.
    if (
        plan["gravity"] != 5120
        or index < 2
        or len(trace) != index
        or path[index - 1 : index + 2] != ["-", "-", "-"]
    ):
        return None
    key = path[index - 2]
    if set(key) not in ({"R", "A"}, {"R", "C"}, {"L", "A"}, {"L", "C"}):
        return None
    if trace[-2] != trace[-1] or trace[-1] != (state.x, state.y, state.turn):
        return None
    expected = plan["poses"]
    actual = footprint(
        [(state.x + x, y) for x, y in shape(state.piece, state.turn, not state.world)]
    )
    if (
        footprint(expected[index - 2]["cells"]) == actual
        and footprint(expected[index - 1]["cells"]) != actual
        and expected[index - 1]["cells"]
        == expected[index]["cells"]
        == expected[index + 1]["cells"]
    ):
        return key
    return None


def board_match(state, plan):
    # At the 999 transition the engine already shows the cleared roll board.
    if state.phase == 15 and state.level == 999:
        return None
    return list(state.board) == plan["after"]


class Driver:
    def __init__(self, reader, pad, decide, log, mode=MASTER, *, classic=False):
        self.classic = classic
        if mode not in (MASTER, SHIRASE):
            raise ValueError("unsupported mode")
        self.mode = mode
        self.limit = 1300 if mode == SHIRASE else 999
        self.rise = 0
        self.reader = reader
        self.pad = pad
        self.decide = decide
        self.log = log
        self.speed = SectionClock()
        self.roll_start = None
        self.expired = False
        self.last = "-"
        self.start = time.perf_counter()
        self.think = 0

    def valid(self, state):
        return (
            play_mode(state.mode) == self.mode
            and state.world != self.classic
            and state.valid
        )

    def send(self, keys):
        if keys != self.last:
            self.reader.check()
            if self.pad(keys) != "ok":
                raise RuntimeError("controller failed")
            self.last = keys

    def sample(self):
        return self.reader.sample()

    def wait(self, prior, frames=1):
        until = time.perf_counter() + 0.8
        while time.perf_counter() < until:
            s = self.sample()
            if (
                s.frame - prior.frame >= frames
                or s.phase != prior.phase
                or s.frame < prior.frame
            ):
                return s
            time.sleep(0.001)
        raise TimeoutError("game clock stopped")

    def plan(self, s, entry, level):
        if len(s.preview) != 3 or (not entry and not s.piece):
            raise RuntimeError(
                f"incomplete Ti observation at {s.level}: {s.piece}/{s.preview}"
            )
        visible = s.preview if entry else s.piece + s.preview
        req = {
            "board": s.board,
            "visible": list(visible),
            "held": s.held,
            "level": level,
            "entry": entry,
            "cools": self.speed.observe(level, s.frame / 60)
            if self.mode == MASTER
            else 0,
        }
        if self.classic:
            req["classic"] = True
        if self.mode == SHIRASE:
            req.update(
                shirase=True,
                rise=self.rise,
                frames=s.frame if self.roll_start is None else 0,
            )
        if self.roll_start is not None:
            elapsed = s.frame - self.roll_start
            if elapsed < 0 or s.level != self.limit:
                raise RuntimeError("lost staff roll clock")
            if elapsed + entry >= SCENE_ROLL_FRAMES:
                self.expired = True
                return None
            # Preserve remaining time at the deadline without changing engine rules.
            req["roll"] = max(0, elapsed + ENGINE_ROLL_FRAMES - SCENE_ROLL_FRAMES)
        start = time.perf_counter()
        result = json.loads(self.decide(json.dumps(req)))
        self.think += (time.perf_counter() - start) * 1000
        if result.get("expired"):
            self.expired = True
            return None
        if result.get("error") == "no placement":
            return None
        if "error" in result:
            raise RuntimeError(result["error"])
        if result.get("classic", False) != self.classic:
            raise RuntimeError("engine rule mismatch")
        return result

    def find_game(self, timeout, *, takeover=False):
        end = time.monotonic() + timeout
        while time.monotonic() < end:
            s = self.sample()
            if s.phase == ACTIVE and s.frame > 0 and not self.valid(s):
                raise RuntimeError(
                    f"refusing unexpected Ti mode: mode={s.mode}, world={s.world}"
                )
            if (
                self.valid(s)
                and s.phase == ACTIVE
                and (
                    takeover
                    or (
                        s.count == 0
                        and s.level == 0
                        and not any(s.board)
                        and not s.held
                    )
                )
                and s.piece
                and len(s.preview) == 3
            ):
                return s
            time.sleep(0.01)
        raise TimeoutError("no fresh matching Ti 1P spawn")

    def drive(self, s, plan):
        # Keep a chord until the game clock advances, not a fixed wall-clock delay.
        start = s
        steps = []
        trace = []
        path = active_path(plan)
        previous = None
        blocked = 0
        index = 0
        fallback = None
        retried = False
        while (
            self.valid(s)
            and s.phase == ACTIVE
            and s.piece == start.piece
            and s.preview == start.preview
            and s.frame >= start.frame
        ):
            if index < len(path) and fallback is None:
                cmd = path[index]
                if cmd == "-" and not retried and not plan.get("big"):
                    retry = retry_chord(plan, path, index, trace, s)
                    if retry:
                        cmd = retry
                        retried = True
                        plan["retry_frame"] = s.frame
                index += 1
                # Both logical keys for each rotation map to one physical button.
                if set(cmd) & set(self.last) & {"A", "C"}:
                    index -= 1
                    cmd = "".join(k for k in cmd if k in "LR") or "-"
            else:
                moves = (
                    big_correction(s, plan["cells"])
                    if plan.get("big")
                    else correction(s.pose, plan["cells"], self.classic)
                )
                if not moves or blocked >= 6 or s.frame - start.frame >= 26:
                    cmd = "H"
                    if self.classic and (
                        plan["gravity"] == 5120 or any("H" in key for _, key in steps)
                    ):
                        cmd = "D"
                else:
                    cmd = moves[0]
                    if (
                        set(self.last) & set(cmd)
                        or self.last in ("L", "R")
                        and cmd in ("L", "R")
                    ):
                        cmd = "-"
                if previous == (s.x, s.turn) and self.last != "-":
                    blocked += 1
                elif previous != (s.x, s.turn):
                    blocked = 0
                previous = (s.x, s.turn)
            self.send(cmd)
            steps.append((s.frame, cmd))
            trace.append((s.x, s.y, s.turn))
            prior = s
            s = self.wait(s)
            if s.frame != prior.frame + 1 and index < len(path):
                fallback = "frame gap"
            if not self.classic and "H" in cmd and s.phase == ACTIVE and self.valid(s):
                self.send("-")
                s = self.wait(s)
        self.send("-")
        return s, steps, trace, fallback

    def enter_roll(self):
        # The level timer freezes at the roll. The Ti scene counter keeps advancing.
        self.send("-")
        self.reader.clock_index = 2463880
        deadline = time.monotonic() + 15
        previous = None
        while time.monotonic() < deadline:
            s = self.sample()
            if previous != s.phase:
                print(json.dumps({"transition": asdict(s)}), file=self.log, flush=True)
                print(
                    "transition", s.phase, s.frame, s.level, s.mode, s.world, flush=True
                )
                previous = s.phase
            if not self.valid(s) or s.level != self.limit or s.phase in (10, 17):
                return s, None, "-"
            if (
                s.phase == ACTIVE
                and s.piece
                and len(s.preview) == 3
                and not any(s.board)
            ):
                self.rise = 0
                self.roll_start = s.frame
                return s, self.plan(s, 0, self.limit), "-"
            time.sleep(0.001)
        raise TimeoutError("no confirmed staff roll spawn")

    def next_piece(self, s, old):
        buffered = None
        chord_sent = "-"
        planned_board = None
        attempted = False
        previous_rise = self.rise
        start = s.frame
        while (
            self.valid(s)
            and s.phase != ACTIVE
            and s.phase not in (10, 11, 12, 13, 14, 15, 16, 17)
        ):
            if (
                s.phase == ARE
                and s.remain >= 3
                and not attempted
                and len(s.preview) == 3
            ):
                diff = delta(old.board, s.board)
                if self.mode == SHIRASE:
                    diff, self.rise = shirase_lock(old, s, previous_rise)
                if diff in (0, 10, 20, 30, 40) and s.count == sum(
                    v.bit_count() for v in s.board
                ):
                    level = min(self.limit, old.level + (0, 1, 2, 4, 6)[diff // 10])
                    if level % 100 != 99 and level < (
                        1299 if self.mode == SHIRASE else 998
                    ):
                        level += 1
                    attempted = True
                    planned_board = s.board
                    buffered = self.plan(s, min(67, s.remain), level)
                    check = self.sample()
                    if (
                        buffered is not None
                        and self.valid(check)
                        and check.phase == ARE
                        and check.board == s.board
                        and check.preview == s.preview
                        and check.remain > 1
                        and check.held == s.held
                    ):
                        chord_sent = chord(buffered["entry"], self.classic)
                        self.send(chord_sent)
                    else:
                        buffered = None
            if s.frame - start > 160:
                raise TimeoutError("unexpected inter-piece wait")
            s = self.wait(s)
        if (
            self.valid(s)
            and s.level == self.limit
            and s.phase == ROLL_TRANSITION
            and self.roll_start is None
        ):
            return self.enter_roll()
        if s.phase != ACTIVE or not self.valid(s):
            self.send("-")
            return s, None, chord_sent
        if self.mode == SHIRASE:
            _, self.rise = shirase_lock(old, s, previous_rise)
        if self.expired:
            self.send("-")
            return s, None, "-"
        if (
            buffered is None
            or buffered["piece"] != s.piece
            or buffered["held"] != s.held
            or planned_board != s.board
        ):
            self.send("-")
            buffered = self.plan(s, 0, s.level)
        elif not self.classic and buffered["gravity"] < 256:
            self.send("-")
        return s, buffered, chord_sent

    def play(self, timeout, *, require_ttt=False, takeover=False):
        s = (
            self.find_game(timeout, takeover=True)
            if takeover
            else self.find_game(timeout)
        )
        if require_ttt:
            if not self.reader.is_ttt():
                raise RuntimeError("TTT profile missing at spawn")
            print("Ti TTT spawn", s.mode, s.world, flush=True)
        plan = self.plan(s, 0, s.level)
        buf = "-"
        for n in range(1500):
            if not self.valid(s) or s.phase != ACTIVE or not plan:
                break
            old = s
            thinking = self.think
            self.think = 0
            rise = self.rise
            roll_frame = (
                None if self.roll_start is None else old.frame - self.roll_start
            )
            end, steps, trace, fallback = self.drive(s, plan)
            s, next_plan, next_buf = self.next_piece(end, old)
            record = {
                "n": n,
                "rise": rise,
                "raised": plan.get("raised"),
                "big": plan.get("big"),
                "roll_frame": roll_frame,
                "at": round(time.perf_counter() - self.start, 5),
                "state": asdict(old),
                "think_ms": round(thinking, 3),
                "entry": buf,
                "inputs": steps,
                "xyz": trace,
                "fallback": fallback,
                "retry_frame": plan.get("retry_frame"),
                "schedule": [chord(f["down"], self.classic) for f in plan["active"]],
                "expected": [pose["cells"] for pose in plan["poses"]],
                "goal": plan["cells"],
                "gravity": plan["gravity"],
                "das": plan["das"],
                "after": plan["after"],
                "match": None
                if old.level < self.limit and s.level == self.limit or s.phase != ACTIVE
                else board_match(s, plan),
                "phase": s.phase,
                "level": s.level,
                "frame": s.frame,
            }
            print(json.dumps(record), file=self.log, flush=True)
            if n % 20 == 0 or not record["match"] or n < 4:
                print(
                    n,
                    old.level,
                    old.piece,
                    old.preview,
                    old.held,
                    buf,
                    old.x,
                    old.turn,
                    s.phase,
                    s.level,
                    s.counter,
                    record["match"],
                    steps[:6],
                    flush=True,
                )
            plan, buf = next_plan, next_buf
        if self.valid(s) and s.phase == ACTIVE and plan is None:
            self.send("-")
            reason = "roll deadline" if self.expired else "no placement"
            print(
                json.dumps({"stop": reason, "state": asdict(s)}),
                file=self.log,
                flush=True,
            )
            print(reason, "observing only", s.level, flush=True)
            deadline = time.monotonic() + 30
            while self.valid(s) and s.phase < 10:
                if time.monotonic() >= deadline:
                    raise TimeoutError("no terminal phase after input stopped")
                time.sleep(0.01)
                s = self.sample()
        print("end", s.phase, s.level, s.counter, s.frame, s.mode, s.world, flush=True)
        result = {"end": asdict(s)}
        if self.roll_start is not None:
            result["roll_elapsed"] = s.frame - self.roll_start
        print(json.dumps(result), file=self.log, flush=True)


def run_session(play, pad, first=""):
    modes = {"master": (MASTER,), "shirase": (SHIRASE,), "both": (MASTER, SHIRASE)}
    while True:
        try:
            choice = first or input("Ti [master/shirase/both/quit] ").strip().lower()
        except EOFError:
            return
        first = ""
        if choice == "quit":
            return
        if choice not in modes:
            print("Unknown Ti command", file=sys.stderr)
            continue
        for mode in modes[choice]:
            try:
                play(mode)
            except (RuntimeError, TimeoutError) as error:
                print(error, file=sys.stderr)
                break
            finally:
                if pad("-") != "ok":
                    raise RuntimeError("pad unavailable")


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument(
        "scripts", type=Path, help="trusted local MARATHON scripts directory"
    )
    parser.add_argument("--timeout", type=int, default=120)
    parser.add_argument(
        "--guest",
        action="store_true",
        help="confirm the default guest option instead of loading TTT",
    )
    parser.add_argument(
        "--session",
        action="store_true",
        help="keep one pad connected for master, shirase, both or quit",
    )
    modes = parser.add_mutually_exclusive_group()
    modes.add_argument(
        "--select-shirase", action="store_true", help="select WORLD SHIRASE from Ti"
    )
    modes.add_argument(
        "--shirase",
        action="store_true",
        help="wait for a manually selected WORLD SHIRASE",
    )
    modes.add_argument(
        "--select-master",
        action="store_true",
        help="select WORLD MASTER from the idle Ti return screen",
    )
    args = parser.parse_args()
    if args.session and args.shirase:
        parser.error("--session requires automatic selection")
    buttons = None
    if args.session and not args.guest:
        if not sys.stdin.isatty():
            parser.error("session requires an interactive console")
        buttons = getpass.getpass("Ti TTT local gamepad sequence: ").upper()
        if len(buttons) != 6 or not set(buttons) <= {"A", "C"}:
            parser.error("expected six supported local game buttons (A or C)")
    sys.path.insert(0, str(args.scripts.resolve()))
    import tgm4

    dll = args.scripts.resolve().parent / "target/Nefarius.ViGEm.Client.dll"
    with tgm4.attach() as (pid, _):
        handle = win32api.OpenProcess(0x410, False, pid)
        try:
            reader = Reader(pid, handle)
            command = [
                "pwsh",
                "-NoProfile",
                "-File",
                "ti_frames.ps1",
                str(pid),
                str(dll),
            ]
            if args.session:
                command.append("-StayConnected")

            def focus():
                deadline = time.monotonic() + args.timeout
                while win32gui.GetForegroundWindow() != reader.window:
                    if (
                        time.monotonic() >= deadline
                        or win32api.GetAsyncKeyState(123) & 32768
                    ):
                        raise RuntimeError("TGM4 not focused or F12")
                    time.sleep(0.05)
                reader.check()

            if not args.session:
                focus()
            with tgm4.worker(command) as pad:
                if pad() != "ready":
                    raise RuntimeError("pad unavailable")

                def play(mode):
                    focus()
                    if args.session:
                        wait_for_return(reader, args.timeout)
                    out = Path("target") / time.strftime("memory-%Y%m%d-%H%M%S")
                    out.mkdir()
                    print(out, flush=True)
                    with (
                        tgm4.worker(["target/release/examples/live.exe"]) as decide,
                        (out / "game.jsonl").open("x") as log,
                    ):
                        if args.session or args.select_master or args.select_shirase:
                            select_mode(
                                reader,
                                pad,
                                mode,
                                guest=args.guest,
                                timeout=args.timeout,
                                on_entry=(
                                    lambda: enter_local_buttons(reader, pad, buttons)
                                )
                                if buttons
                                else None,
                            )
                        Driver(reader, pad, decide, log, mode).play(
                            args.timeout, require_ttt=not args.guest
                        )

                if not args.session:
                    pad("-")
                    play(SHIRASE if args.shirase or args.select_shirase else MASTER)
                    return
                first = ""
                if args.select_master:
                    first = "master"
                elif args.select_shirase:
                    first = "shirase"
                run_session(play, pad, first)
        finally:
            handle.Close()


if __name__ == "__main__":
    main()
