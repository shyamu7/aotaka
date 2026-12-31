"""Ti local player, rules and mode selection. No engine or controller creation."""

import time
from dataclasses import dataclass

MASTER = 3
SHIRASE = 2
MASTER_EXAM = 5


def play_mode(raw_mode):
    """Map active Ti states to their selected mode, leaving menu IDs untouched."""
    return MASTER if raw_mode == MASTER_EXAM else raw_mode


@dataclass(frozen=True)
class Menu:
    screen: int
    mode: int
    world: bool
    cursor: int
    remaining: int
    phase: int
    frame: int
    tick: int


def idle(m):
    return (
        m.phase == 17
        and m.frame == 0
        and m.mode == 0
        and not m.remaining
        and not m.cursor
        and m.screen in (11, 13, 14, 15, 16, 19, 20, 22)
    )


def enter_local_buttons(reader, pad, buttons):
    time.sleep(1)
    for key in buttons:
        m = reader.menu()
        if (m.screen, m.cursor, m.phase, m.mode, m.frame) != (
            11,
            2,
            17,
            0,
            0,
        ) or reader.is_ttt():
            raise RuntimeError("player entry closed")
        if pad(",".join([key] * 4 + ["-"] * 15)) != "ok":
            raise RuntimeError("controller unavailable")


def wait_for_return(reader, timeout):
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        m = reader.menu()
        if idle(m):
            time.sleep(0.55)
            if m == reader.menu():
                return
        time.sleep(0.25)
    raise TimeoutError("Ti did not return to idle")


def select_mode(
    reader,
    pad,
    target=MASTER,
    *,
    guest=False,
    classic=False,
    timeout=120,
    on_entry=None,
):
    """From the idle Ti return screen, keep the same pad through spawn."""
    if target not in (MASTER, SHIRASE):
        raise ValueError("unsupported selection")

    expected_world = not classic

    def rules(m):
        # WORLD and CLASSIC use 0 and 1. PLAYER DATA also counts down but has cursor 2.
        return (
            m.screen in (9, 13, 14, 15)
            and m.phase == 17
            and not m.frame
            and not m.mode
            and m.cursor in (0, 1)
            and m.remaining > 90
        )

    def wait_for(predicate, timeout=5):
        deadline = time.monotonic() + timeout
        while time.monotonic() < deadline:
            m = reader.menu()
            if predicate(m):
                print("Ti", m, flush=True)
                return m
            time.sleep(0.015)
        raise TimeoutError(f"Ti menu did not advance: {m}")

    def press(key):
        reader.check()
        if pad(",".join([key] * 4 + ["-"])) != "ok":
            raise RuntimeError("menu input failed")
        time.sleep(0.25)

    m = reader.menu()
    if idle(m):
        time.sleep(0.3)
        other = reader.menu()
        if not idle(other) or other.tick != m.tick:
            raise RuntimeError("wait for the Ti return screen")
        press("A")
        if m.screen != 11:
            time.sleep(2.5)
            current = reader.menu()
            if idle(current) and current.screen == m.screen and current.tick == m.tick:
                press("A")
        m = wait_for(lambda x: x.screen == 7 and x.remaining > 90)
    if m.screen in (7, 8) and m.phase == 17 and not m.mode and not m.frame:
        if (
            m.remaining <= 150
            or m.cursor not in (0, 1, 2)
            or (m.screen == 7 and m.cursor)
        ):
            raise RuntimeError("unexpected player selection")
        goal = 0 if guest else 2
        while m.cursor != goal:
            move = 1 if m.cursor < goal else -1
            choice = m.cursor + move
            press("D" if move > 0 else "H")
            m = reader.menu()
            if (
                m.screen not in (7, 8)
                or m.cursor != choice
                or m.phase != 17
                or m.mode
                or m.frame
                or m.remaining <= 60
            ):
                raise RuntimeError("unexpected player selection")
        press("A")
        if not guest:
            wait_for(
                lambda x: (
                    x.screen == 10
                    and x.cursor == 2
                    and x.phase == 17
                    and not x.mode
                    and not x.frame
                )
            )
            time.sleep(0.6)
            # The third letter and END share screen 11 during the transition.
            for key in "R" * 19 + "AAA":
                entry = reader.menu()
                if (
                    entry.screen,
                    entry.cursor,
                    entry.mode,
                    entry.phase,
                    entry.frame,
                ) != (10, 2, 0, 17, 0):
                    raise RuntimeError("unexpected name entry state")
                if pad(",".join([key] * 4 + ["-"] * 6)) != "ok":
                    raise RuntimeError("name input failed")
            wait_for(
                lambda x: (
                    x.screen == 11 and x.cursor == 2 and not x.mode and x.phase == 17
                )
            )
            time.sleep(1)
            if reader.read(2465776, 3) != b"TTT":
                raise RuntimeError("unexpected player name")
            if reader.read(2465776, 4) != b"TTT\0":
                press("A")
                time.sleep(1)
            if reader.read(2465776, 4) != b"TTT\0":
                raise RuntimeError("name entry not confirmed")
            print("Ti TTT: waiting for local player verification", flush=True)
            if on_entry:
                on_entry()
        m = wait_for(rules, timeout)

    def check_profile():
        if not guest and not reader.is_ttt():
            raise RuntimeError("TTT profile not loaded")

    if (
        m.screen in (12, 13, 14)
        and not m.mode
        and m.cursor == 2
        and m.phase == 17
        and not m.frame
    ):
        m = wait_for(rules, timeout)
    check_profile()
    if rules(m):
        if m.world != expected_world:
            press("D" if classic else "H")
            m = reader.menu()
        if not rules(m) or m.world != expected_world:
            raise RuntimeError(f"requested rule not selected: {m}")
        press("A")
        m = wait_for(
            lambda x: x.screen in (10, 13, 14, 15) and x.mode != 0 and x.remaining > 90
        )
    modes = (1, 4, MASTER, SHIRASE)
    goal = modes.index(target)
    for _ in modes:
        if (
            m.screen not in (10, 13, 14, 15)
            or m.phase != 17
            or m.frame
            or m.world != expected_world
            or m.remaining <= 45
            or not 0 <= m.cursor < len(modes)
            or modes[m.cursor] != m.mode
        ):
            raise RuntimeError(f"unexpected Ti selection: {m}")
        if m.cursor == goal:
            check_profile()
            press("A")
            return
        move = 1 if m.cursor < goal else -1
        expected = m.cursor + move
        press("D" if move > 0 else "H")
        m = reader.menu()
        if m.cursor != expected:
            raise RuntimeError(f"Ti cursor did not advance: {m}")
    raise RuntimeError(f"unknown Ti menu: {m}")
