#!/usr/bin/env python3
"""Paired supply benchmark for the local duel CLI (POSIX, Python 3.10+)."""

import argparse
from collections import Counter
from concurrent.futures import ThreadPoolExecutor
import csv
import hashlib
import json
import os
from pathlib import Path
import random
import re
import signal
import subprocess
import time

# arena::run gives P2 this XOR of P1's seed, for both bags and garbage.
SWAP = 0xD1B54A32D192ED03
SCORE = {"W": 1, "L": 0, "D": .5}
FIELDS = ["pair", "leg", "seed", "result", "reason", "time_ms", "wall_ms", "resync",
          *[f"p{i}_{key}" for i in (1, 2) for key in ("locks", "attack", "app", "tsd", "sent")],
          "file", "error"]


def invoke(cmd, timeout):
    proc = subprocess.Popen(cmd, start_new_session=True, stdout=subprocess.PIPE,
                            stderr=subprocess.STDOUT, text=True, errors="replace")
    try:
        output, _ = proc.communicate(timeout=timeout)
    except subprocess.TimeoutExpired:
        # Kill the engine *and* its TBP child, including inherited output pipes.
        try:
            os.killpg(proc.pid, signal.SIGKILL)
        except ProcessLookupError:
            pass
        proc.communicate()
        raise RuntimeError(f"{cmd[1]} timeout ({timeout}s)") from None
    if proc.returncode:
        raise RuntimeError(f"{cmd[1]} exit={proc.returncode} {output[-500:].strip()}")
    return output


def parse_replay(path):
    text = path.read_text()
    end, p1, p2 = text.splitlines()[-1].split(" | ")
    meta = dict(token.split("=", 1) for token in end.split()[1:])
    winner = meta["winner"]
    result = {"P1": "W", "P2": "L", "draw-limit": "D", "draw-double": "D"}[winner]
    reason = meta.get("reason", winner if result == "D" else "topout")
    stats = dict(result="F" if "forfeit" in reason else result, reason=reason,
                 time_ms=int(meta["time"].removesuffix("ms")))
    for i, side in enumerate((p1, p2), 1):
        totals = dict(token.split("=", 1) for token in side.split()[1:])
        locks = int(totals["locks"])
        attack = int(totals["attack"])
        for key, value in dict(locks=locks, attack=attack, sent=int(totals["sent"]),
                               tsd=text.count(f"| P{i} T/Full lines=2 "),
                               app=round(attack / locks, 5) if locks else None).items():
            stats[f"p{i}_{key}"] = value
    return stats


def game(args, pair, leg):
    seed = pair ^ (SWAP if leg else 0)
    path = args.out / f"{pair}-{leg}.tmr"
    row = dict(pair=pair, leg=leg, seed=seed, file=path.name)
    cmd = [args.engine, "duel", args.opponent, str(seed), path]
    if args.weights:
        cmd[1:1] = ["--weights", args.weights]
    if args.width is not None:
        cmd.append(str(args.width))
    if args.depth is not None:
        cmd.append(str(args.depth))
    start = time.monotonic()
    try:
        output = invoke(cmd, args.timeout)
        row["wall_ms"] = round(1000 * (time.monotonic() - start))
        if match := re.search(r"resync=(\d+)", output):
            row["resync"] = int(match[1])
        invoke([args.engine, "replay", path], args.timeout)
        row.update(parse_replay(path))
    except (OSError, RuntimeError, ValueError, KeyError, IndexError) as ex:
        row.update(result="E", error=str(ex))
    return row


def paired_score(scores):
    if not scores:
        return None
    n = len(scores)
    result = {"pairs": n, "mean": round(sum(scores) / n, 5)}
    if n >= 2:
        rng = random.Random(42)
        samples = sorted(sum(rng.choices(scores, k=n)) / n for _ in range(10000))
        result["bootstrap95"] = [round(samples[i], 5) for i in (250, 9749)]
    return result


def summarize(rows):
    # Keep individual W/L/D, forfeits and failures separate. Only complete
    # non-forfeit pairs contribute to the conditional score and its interval.
    counts = Counter(r["result"] for r in rows)
    clean = [r for r in rows if r["result"] in SCORE]
    pairs = [[r["result"], s["result"]] for r, s in zip(rows[::2], rows[1::2])]
    scores = [(SCORE[a] + SCORE[b]) / 2 for a, b in pairs if a in SCORE and b in SCORE]
    totals = {k: counts[k] for k in "WLDFE"}
    totals["paired_clean"] = paired_score(scores)
    totals["excluded_pairs"] = len(pairs) - len(scores)
    for i in (1, 2):
        stats = {k: sum(r[f"p{i}_{k}"] for r in clean)
                 for k in ("locks", "attack", "tsd", "sent")}
        if stats["locks"]:
            stats["app"] = round(stats["attack"] / stats["locks"], 5)
            stats["tsd_per_100"] = round(100 * stats["tsd"] / stats["locks"], 4)
        totals[f"p{i}_clean_games"] = stats
    return totals


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--engine", type=Path, default=Path("target/release/tetrisbot"))
    parser.add_argument("--opponent", default="target/opponents/cc-tbp")
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--start", type=int, default=1000)
    parser.add_argument("--pairs", type=int, default=10)
    parser.add_argument("--jobs", type=int, default=1)
    parser.add_argument("--timeout", type=float, default=90, help="Seconds per subprocess")
    parser.add_argument("--weights", type=Path, help="P1 profile from tune.py")
    parser.add_argument("--width", type=int)
    parser.add_argument("--depth", type=int)
    args = parser.parse_args()
    if min(args.pairs, args.jobs, args.timeout) <= 0 or not 0 <= args.start <= 2**63 - args.pairs:
        parser.error("Use positive counts/timeouts and nonnegative 63-bit base seeds")
    if args.depth is not None and args.width is None:
        parser.error("--depth requires --width (positional duel CLI)")
    args.engine = args.engine.resolve(strict=True)
    files = [args.engine]
    if args.opponent not in ("greedy", "self"):
        args.opponent = Path(args.opponent).resolve(strict=True)
        files.append(args.opponent)
    args.out.mkdir(parents=True, exist_ok=True)
    if any(args.out.iterdir()):
        parser.error("Supply a new or empty --out directory to avoid mixing runs")
    if args.weights:
        profile = args.weights.read_bytes()
        args.weights = (args.out / "weights.json").resolve()
        args.weights.write_bytes(profile)
        files.append(args.weights)
    manifest = dict(vars(args), sha256={str(f): hashlib.sha256(f.read_bytes()).hexdigest()
                                      for f in files})
    (args.out / "run.json").write_text(json.dumps(manifest, default=str, indent=2)+"\n")
    rows = []
    with (args.out / "games.csv").open("x", newline="") as file, ThreadPoolExecutor(args.jobs) as pool:
        writer = csv.DictWriter(file, fieldnames=FIELDS)
        writer.writeheader()
        jobs = [pool.submit(game, args, pair, leg)
                for pair in range(args.start, args.start + args.pairs) for leg in (0, 1)]
        for job in jobs:
            row = job.result()
            rows.append(row)
            writer.writerow(row)
            file.flush()
            if len(rows) % 2 == 0:
                print(f"{len(rows)//2}/{args.pairs} pairs", dict(Counter(r["result"] for r in rows)), flush=True)
    totals = summarize(rows)
    report = json.dumps(totals, indent=2)
    print(report)
    (args.out / "summary.json").write_text(report+"\n")
    return int(totals["E"] > 0)


if __name__ == "__main__":
    raise SystemExit(main())
