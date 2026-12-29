#!/usr/bin/env python3
"""Check independent hand-annotated JSONL observations with tgm judge."""

import argparse
import json
from pathlib import Path
import subprocess
import sys

LEVELS = {"shirase": 1300, "ti-master": 999, "ae-master": 2600, "shiranui": 999}
REQUIRED = {"mode", "position", "visible", "action", "expected"}
EVENTS = {"consumed": 2, "lines": 4, "pikii": 4, "thawed": 10, "partial": 4, "attack": 255}
FLAGS = ("raised", "shaved")
CONTROLS = {"legacy", "diagonals", "no_hold"}
BUTTONS = {"Left", "Right", "Cw1", "Cw2", "Ccw1", "Ccw2", "Up", "Down", "Hold", "Extra"}
PHASES = {"Playing", "Big", "Fading", "Invisible", "Rewind", "Encore", "Rounds",
          "Complete", "Torikan", "TopOut"}


def unique(pairs):
    obj = dict(pairs)
    if len(obj) != len(pairs):
        raise ValueError("duplicate JSON key")
    return obj


def invalid_number(token):
    raise ValueError(f"expected a finite integer, got {token}")


def keys(obj, allowed, where):
    if not isinstance(obj, dict) or set(obj) - set(allowed.split()):
        raise ValueError(f"invalid object or unknown field in {where}")


def uint(value, cap):
    return type(value) is int and 0 <= value <= cap


def check_capture(c):
    required = {"source", "build", "mode", "style", "start_level", "vsync", "previews"}
    if not isinstance(c, dict) or c.get("mode") not in LEVELS:
        raise ValueError("capture needs a mode")
    ti = c["mode"] in ("shirase", "ti-master")
    if (set(c) != (required if ti else required | CONTROLS)
            or c["source"] not in ("manual", "synthetic")
            or not uint(c["build"], 2**64-1) or not c["build"]
            or c["style"] not in ("Ars", "Srs")
            or not uint(c["start_level"], LEVELS[c["mode"]])
            or c["vsync"] is not None and type(c["vsync"]) is not bool
            or not uint(c["previews"], 3 if ti else 6)
            or any(type(c[k]) is not bool for k in CONTROLS & c.keys())):
        raise ValueError("invalid capture settings")


def apply_capture(c, row):
    if row["mode"] != c["mode"] or len(row["visible"]) > c["previews"] + 1:
        raise ValueError("mode or preview count contradicts capture")
    pos = row["position"]
    for field in ("style", *sorted(CONTROLS)):
        if field not in c:
            if field in pos:
                raise ValueError(f"unexpected Ti control {field}")
        elif pos.setdefault(field, c[field]) != c[field] or type(pos[field]) is not type(c[field]):
            raise ValueError(f"{field} contradicts capture")


def check_block(block, max_turn=3):
    keys(block, "piece turn", "block")
    if block.get("piece") not in tuple("IOTSZJL") or not uint(block.get("turn", 0), max_turn):
        raise ValueError("invalid block or turn")


def check_cells(obj, big):
    cells = obj["cells"]
    if not isinstance(cells, list) or len(cells) != 4:
        raise ValueError("expected four mino coordinates")
    for pair in cells:
        if not (isinstance(pair, list) and len(pair) == 2 and uint(pair[0], 9)
                and uint(pair[1], 26 if big else 25) and (not big or all(v % 2 == 0 for v in pair))):
            raise ValueError("invalid mino coordinates")
    if len(set(map(tuple, cells))) != 4:
        raise ValueError("duplicate mino coordinates")
    obj["cells"] = sorted(cells)


def validate(row):
    if not isinstance(row, dict) or set(row) - {"id"} != REQUIRED or row["mode"] not in LEVELS:
        raise ValueError("expected mode, position, visible, action, expected and optional id")
    if "id" in row and not (type(row["id"]) is int or isinstance(row["id"], str) and row["id"].strip()):
        raise ValueError("invalid id")
    mode, p, q, exp = row["mode"], row["position"], row["visible"], row["expected"]
    ti = mode in ("shirase", "ti-master")
    # Check annotations even when no input sequence was captured. The Rust
    # judge also checks the complete mode-specific state and path on played rows.
    keys(p, "mode style legacy diagonals no_hold controls board hold charge entry level phase frames roll "
            "section_start regrets rise locks lines ti ae vs", "position")
    if p.get("controls") is not None:
        controls = p["controls"]
        keys(controls, "das arr lead single", "controls")
        for k in ("das", "arr", "lead"):
            if k in controls and not (k == "das" and controls[k] is None):
                if not uint(controls[k], 32) or not controls[k]:
                    raise ValueError(f"invalid controls.{k}")
        if type(controls.get("single", False)) is not bool:
            raise ValueError("invalid controls.single")
    keys(p.get("charge", {}), "dir ticks", "charge")
    keys(p.get("vs", {}), "combo b2b pending", "vs")
    keys(p.get("ti", {}), "internal points decay combo cools split previous after_regret "
         "roll_points enrolled qualified exam", "ti")
    ae = p.get("ae", {})
    keys(ae, "medals paid ice pending practice rewind_level finish_ice", "ae")
    keys(ae.get("medals", {}), "ac quads spins pikii", "medals")
    for batch in ae.get("pending", []):
        keys(batch, "at cells", "pending")
    if "mode" in p and p["mode"] != mode.title().replace("-", ""):
        raise ValueError("position mode mismatch")
    for field, cap in (("frames", 10_000_000), ("entry", 255), ("roll", 100_000),
                       ("section_start", p.get("frames", 0)), ("locks", 1_000_000),
                       ("lines", 4_000_000), ("rise", 20), ("regrets", 20)):
        if field in p and not uint(p[field], cap):
            raise ValueError(f"invalid position.{field}")
    level = p.get("level", 0)
    if not uint(level, LEVELS[mode]) or p.get("style", "Ars") not in ("Ars", "Srs"):
        raise ValueError("invalid position level or style")
    if not isinstance(q, list) or not 1 <= len(q) <= (4 if ti else 7):
        raise ValueError("invalid visible count")
    cyclone = mode == "ae-master" and (level >= 1000 or ae.get("rewind_level") is not None)
    for i, block in enumerate([p.get("hold"), *q], -1):
        if i == -1 and block is None:
            continue
        check_block(block, 3 if cyclone and i <= 1 else 0)
    if row["action"] is not None and not isinstance(row["action"], dict):
        raise ValueError("action must be an object or null for unrecorded inputs")
    keys(exp, "cells lock_frame board level entry phase hold frames schedule " + " ".join([*EVENTS, *FLAGS]), "expected")
    if not exp:
        raise ValueError("expected must include at least one observed field")
    for k, cap in dict(EVENTS, level=LEVELS[mode], entry=255, lock_frame=2**32-1).items():
        if k in exp and not uint(exp[k], cap):
            raise ValueError(f"invalid expected.{k}")
    if any(k in exp and type(exp[k]) is not bool for k in FLAGS):
        raise ValueError("invalid event flag")
    if "phase" in exp and exp["phase"] not in PHASES:
        raise ValueError("invalid expected.phase")
    if exp.get("hold") is not None:
        check_block(exp["hold"], 3 if cyclone else 0)
    for obj in (p, exp):
        if "board" in obj:
            board = obj["board"]
            if not (isinstance(board, list) and len(board) == 10
                    and all(uint(c, (1 << (21 if ti else 22))-1) for c in board)):
                raise ValueError("invalid board column count or bits")
    big = mode == "shirase" and level == 1300
    if "cells" in exp:
        check_cells(exp, big)
    if "schedule" in exp:
        if p.get("controls") is None or not isinstance(exp["schedule"], list):
            raise ValueError("schedule needs sampled controls and a list of button frames")
        clock = p.get("frames", 0) + (p.get("roll", 0) if ti else 0)
        for i, sample in enumerate(exp["schedule"], clock+1):
            keys(sample, "frame down", "button frame")
            down = sample.get("down")
            if (type(sample.get("frame")) is not int or sample["frame"] != i
                    or not isinstance(down, list) or any(k not in BUTTONS for k in down)
                    or len(down) != len(set(down))):
                raise ValueError("expected contiguous frames with unique known buttons")
    if "frames" in exp:
        if not isinstance(exp["frames"], list) or not exp["frames"]:
            raise ValueError("expected a nonempty list of observations")
        previous = -1
        for pose in exp["frames"]:
            keys(pose, "frame block cells", "frame observation")
            if not uint(pose.get("frame"), 2**32-1) or pose["frame"] <= previous or len(pose) < 2:
                raise ValueError("expected increasing frame numbers with block or cells")
            previous = pose["frame"]
            if "block" in pose:
                check_block(pose["block"])
            if "cells" in pose:
                check_cells(pose, big)


def judge(engine, row):
    payload = {k: row[k] for k in ("visible", "position", "action")}
    cmd = [engine, "tgm", "judge", row["mode"]]
    if "frames" in row["expected"]:
        cmd.append("--frames")
    proc = subprocess.run(cmd, input=json.dumps(payload),
                          capture_output=True, encoding="utf-8", timeout=30)
    if proc.returncode:
        raise ValueError(f"judge rejected sample: {proc.stderr.strip()}")
    return json.loads(proc.stdout)


def observed_block(actual, expected):
    # A known piece type with an unobserved orientation is partial evidence.
    if actual is not None and expected is not None and "turn" not in expected:
        return {"piece": actual["piece"]}
    return actual


def compare(stream, engine):
    total = unknown = failed = 0
    capture = None
    first = None
    errors = []
    poses = dict(checked=0, mismatched=0)
    for number, line in enumerate(stream, 1):
        try:
            row = json.loads(line, object_pairs_hook=unique, parse_constant=invalid_number,
                             parse_float=invalid_number)
            if number == 1 and isinstance(row, dict) and set(row) == {"capture"}:
                capture = row["capture"]
                check_capture(capture)
                continue
            validate(row)
            if capture is not None:
                apply_capture(capture, row)
            total += 1
            if row["action"] is None:
                unknown += 1
                continue
            result = judge(engine, row)
            event, pos = result["event"], result["position"]
            # Ti's main clock stops in the roll. AE's already includes Encore.
            frame = pos["frames"] + (pos["roll"] if row["mode"] in ("shirase", "ti-master") else 0)
            expected = row["expected"]
            actual = {k: pos[k] for k in ("board", "level", "phase", "entry") if k in expected}
            actual.update({k: event[k] for k in (*EVENTS, *FLAGS) if k in expected})
            if "hold" in expected:
                actual["hold"] = observed_block(pos["hold"], expected["hold"])
            actual["cells"] = None if event["expired"] else sorted(event["lock"]["cells"])
            actual["lock_frame"] = None if event["expired"] else frame
            if "lock_frame" in expected and not event["expired"]:
                errors.append(frame - expected["lock_frame"])
            diff = {k: dict(expected=v, actual=actual[k]) for k, v in expected.items()
                    if k not in ("frames", "schedule") and v != actual[k]}
            if "schedule" in expected:
                wanted, found = expected["schedule"], result["schedule"]
                for index in range(max(len(wanted), len(found))):
                    a = wanted[index] if index < len(wanted) else None
                    b = found[index] if index < len(found) else None
                    if a is None or b is None or a["frame"] != b["frame"] or sorted(a["down"]) != sorted(b["down"]):
                        diff["schedule"] = dict(frame=(a or b)["frame"], expected=a, actual=b)
                        break
            if "frames" in expected:
                by_frame = {v["frame"]: v for v in result["frames"]}
                for wanted in expected["frames"]:
                    poses["checked"] += 1
                    tick = wanted["frame"]
                    found = by_frame.get(tick)
                    if found is not None:
                        found = {k: found[k] for k in wanted}
                        if "block" in wanted:
                            found["block"] = observed_block(found["block"], wanted["block"])
                        if "cells" in wanted:
                            found["cells"] = sorted(found["cells"])
                    if found != wanted:
                        poses["mismatched"] += 1
                        diff.setdefault("frames", dict(frame=tick, expected=wanted, actual=found))
            if diff:
                failed += 1
                if first is None:
                    first = dict(line=number, id=row.get("id"), fields=diff)
        except (ValueError, TypeError, KeyError, RecursionError, subprocess.SubprocessError, OSError) as exc:
            raise ValueError(f"line {number}: {exc}") from exc
    if not total:
        raise ValueError("empty annotation file")
    n = len(errors)
    timing = dict(samples=n, mean_signed=sum(errors)/n if n else None,
                  mean_abs=sum(map(abs, errors))/n if n else None, max_abs=max(map(abs, errors), default=None))
    return dict(capture=capture, checked=total-unknown, unknown=unknown, matched=total-unknown-failed,
                mismatched=failed, first_mismatch=first, timing=timing, poses=poses)


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__, epilog="Exit 0 match, 1 mismatch, 2 invalid, 3 all unknown.")
    parser.add_argument("samples", help="Manual JSONL file or - for stdin. Use action:null for unknown inputs.")
    binary = "tetrisbot.exe" if sys.platform == "win32" else "tetrisbot"
    parser.add_argument("--engine", type=Path, default=Path("target/release") / binary)
    args = parser.parse_args(argv)
    try:
        if args.samples == "-":
            report = compare(sys.stdin, args.engine)
        else:
            with open(args.samples, encoding="utf-8-sig") as stream:
                report = compare(stream, args.engine)
    except (ValueError, OSError) as exc:
        print(exc, file=sys.stderr)
        return 2
    print(json.dumps(report))
    if not report["checked"]:
        return 3
    return int(report["mismatched"] > 0)


if __name__ == "__main__":
    sys.exit(main())
