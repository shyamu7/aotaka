#!/usr/bin/env python3
"""Fit inclusive DAS and ARR from held-direction O-piece trials on an empty lane."""

import argparse
import json
import sys

from tgm_calibrate import check_capture, invalid_number, uint, unique


def at_frame(row, active, das, arr):
    # Closed form independent of the engine's state machine. The initial
    # press moves once only if it occurs during active play.
    pre = row["precharge"]
    if pre:
        moves = 0
        repeat = max(1, das - pre)
    else:
        moves = 1
        repeat = das if das > 1 else 1 + arr
    if active >= repeat:
        moves += 1 + (active - repeat) // arr
    return min(8, max(0, row["start_x"] + row["direction"] * moves))


def check_trial(row, ids):
    if not isinstance(row, dict) or set(row) != {"id", "direction", "start_x", "precharge", "x"}:
        raise ValueError("expected id, direction, start_x, precharge and x")
    positions = row["x"]
    if not isinstance(row["id"], str) or not row["id"].strip() or row["id"] in ids:
        raise ValueError("expected a nonempty unique trial id")
    if (type(row["direction"]) is not int or row["direction"] not in (-1, 1)
            or not uint(row["start_x"], 8) or not uint(row["precharge"], 255)
            or not isinstance(positions, list) or not any(v is not None for v in positions)
            or any(v is not None and not uint(v, 8) for v in positions)):
        raise ValueError("expected direction -1/+1, precharge 0..255 and O left columns 0..8 or null")
    ids.add(row["id"])


def fit(stream):
    profile = conflict = None
    ids = set()
    observed = missing = 0
    candidates = [(d, a) for d in range(1, 33) for a in range(1, 33)]
    for number, line in enumerate(stream, 1):
        try:
            row = json.loads(line, object_pairs_hook=unique, parse_constant=invalid_number,
                             parse_float=invalid_number)
            if number == 1:
                if (not isinstance(row, dict) or set(row) != {"capture"}
                        or not isinstance(row["capture"], dict)):
                    raise ValueError("the first line must contain a capture profile")
                profile = row["capture"]
                if not isinstance(profile.get("device"), str) or not profile["device"].strip():
                    raise ValueError("capture requires a device")
                check_capture({k: v for k, v in profile.items() if k != "device"})
                if profile["mode"] == "shirase" and profile["start_level"] == 1300:
                    raise ValueError("Big O pieces require a different lane")
                continue
            check_trial(row, ids)
            for active, x in enumerate(row["x"], 1):
                if x is None:
                    missing += 1
                    continue
                observed += 1
                if candidates:
                    candidates = [(d, a) for d, a in candidates if at_frame(row, active, d, a) == x]
                    if not candidates:
                        conflict = dict(id=row["id"], line=number, active=active, x=x)
        except (ValueError, TypeError, RecursionError) as exc:
            raise ValueError(f"line {number}: {exc}") from exc
    if not ids:
        raise ValueError("at least one held-direction trial is required")
    n = len(candidates)
    controls = dict(das=candidates[0][0], arr=candidates[0][1]) if n == 1 else None
    return dict(capture=profile, trials=len(ids), observed_frames=observed, missing_frames=missing,
                status="Unique" if n == 1 else "Ambiguous" if n else "Contradiction",
                candidates=n, controls=controls, first_conflict=conflict)


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__,
                                     epilog="Exit 0 unique, 1 inconsistent, 2 invalid, 3 ambiguous.")
    parser.add_argument("samples", help="JSONL file, or - for stdin. Use null to preserve missing ticks.")
    args = parser.parse_args(argv)
    try:
        if args.samples == "-":
            report = fit(sys.stdin)
        else:
            with open(args.samples, encoding="utf-8-sig") as stream:
                report = fit(stream)
    except (ValueError, OSError) as exc:
        print(exc, file=sys.stderr)
        return 2
    print(json.dumps(report))
    return {"Unique": 0, "Contradiction": 1, "Ambiguous": 3}[report["status"]]


if __name__ == "__main__":
    sys.exit(main())
