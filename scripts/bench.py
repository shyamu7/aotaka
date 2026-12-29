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
METRICS = ["turns", "passes", "reused", "overruns", "max_us", "book_hits", "rescored", "switched",
           "threads", "batches", "accepted_nodes", "width_sum", "iterations", "predicted", "overrides", "forecasts", "abs_error", "zero_error"]
TIMINGS = ("locks", "p50_us", "p95_us", "p99_us", "late", "fallback", "total_us",
           "discarded_nodes", "discarded_width")
TBP_WINDOWS = ["samples", "local_late", "request_extra_1ms",
               *[f"{step}_{metric}" for step in ("local", "request", "response")
                 for metric in ("p50_us", "p95_us", "p99_us", "us")]]
FIELDS = [*METRICS, *[f"clock{i}_{key}" for i in (1, 2) for key in TIMINGS],
          *["tbp_" + key for key in TBP_WINDOWS], "pair", "leg", "seed", "result",
          "reason", "time_ms", "wall_ms", "resync", "tbp_bag",
          *[f"p{i}_{key}" for i in (1, 2) for key in ("locks", "attack", "app", "tsd", "sent", "last_ms")],
          "file", "replay_sha256", "error"]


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


def parse_replay(path, expected_seed=None):
    data = path.read_bytes()
    text = data.decode()
    lines = text.splitlines()
    if len(lines) < 3 or not lines[-1].startswith("end "):
        raise ValueError(f"Incomplete replay in {path}")
    if expected_seed is not None and int(lines[0].split()[1]) != expected_seed:
        raise ValueError(f"Replay seed mismatch in {path}")
    end, p1, p2 = lines[-1].split(" | ")
    meta = dict(token.split("=", 1) for token in end.split()[1:])
    winner = meta["winner"]
    result = {"P1": "W", "P2": "L", "draw-limit": "D", "draw-double": "D"}[winner]
    reason = meta.get("reason", winner if result == "D" else "topout")
    stats = dict(result="F" if "forfeit" in reason else result, reason=reason,
                 time_ms=int(meta["time"].removesuffix("ms")))
    if expected_seed is not None:
        stats["replay_sha256"] = hashlib.sha256(data).hexdigest()
    last, count = [0, 0], [0, 0]
    for line in lines[1:-1]:
        if " forfeit " in line:
            continue
        when, *actions = line.split(" | ", 1)[0].split()
        if len(actions) != 2:
            raise ValueError(f"Invalid event in {path}")
        for index, action in enumerate(actions):
            if action != "-":
                count[index] += 1
                last[index] = int(when)
    for i, side in enumerate((p1, p2), 1):
        totals = dict(token.split("=", 1) for token in side.split()[1:])
        locks = int(totals["locks"])
        if not side.startswith(f"P{i} ") or locks != count[i-1]:
            raise ValueError(f"Replay lock count mismatch in {path}")
        attack = int(totals["attack"])
        for key, value in dict(locks=locks, attack=attack, sent=int(totals["sent"]), last_ms=last[i-1],
                               tsd=text.count(f"| P{i} T/Full lines=2 "),
                               app=round(attack / locks, 5) if locks else None).items():
            stats[f"p{i}_{key}"] = value
    return stats


def game(args, pair, leg):
    seed = pair ^ (SWAP if leg else 0)
    path = args.out / f"{pair}-{leg}.tmr"
    row = dict(pair=pair, leg=leg, seed=seed, file=path.name)
    cmd = [args.engine, "duel", args.opponent, str(seed), path]
    if args.lab_against:
        cmd = [args.engine, "lab", args.style, args.lab_against, str(seed), path]
        if args.p2_pps is not None:
            cmd[1:1] = ["--p2-pps", str(args.p2_pps)]
        if args.lab_ms is not None:
            cmd[1:1] = ["--lab-ms", str(args.lab_ms)]
    elif args.budget_ms:
        cmd = [args.engine, "timed", args.opponent, args.style, str(args.budget_ms), str(seed), path]
    if args.weights:
        cmd[1:1] = ["--weights", args.weights]
    if args.pps != 2:
        cmd[1:1] = ["--pps", str(args.pps)]
    if args.threads > 1:
        cmd[1:1] = ["--threads", str(args.threads)]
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
        # The caller may be comparing old frozen binaries. Record the
        # actual arena handshake rather than the version of this script.
        if match := re.search(r"\bresync=\d+ tbp_bag=(\w+)", output):
            row["tbp_bag"] = match[1]
        if match := re.search(r"^tbp_clock (.*)$", output, re.M):
            samples = dict(re.findall(r"(\w+)=(\d+)", match[1]))
            row.update({"tbp_" + k: int(samples[k]) for k in TBP_WINDOWS})
        for side, fields in re.findall(r"^clock([12]) (.*)$", output, re.M):
            for name, value in re.findall(r"(\w+)=(\d+)", fields):
                if name in TIMINGS:
                    row[f"clock{side}_{name}"] = int(value)
        for key in METRICS:
            if match := re.search(rf"\b{key}=(\d+)", output):
                row[key] = int(match[1])
        invoke([args.engine, "replay", path], args.timeout)
        row.update(parse_replay(path, seed))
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
    totals["reasons"] = dict(Counter(r.get("reason") or "unknown" for r in rows))
    totals["paired_clean"] = paired_score(scores)
    totals["excluded_pairs"] = len(pairs) - len(scores)
    measured = [r for r in clean if int(r.get("turns") or 0) > 0 and r.get("accepted_nodes") not in ("", None)]
    if measured:
        def total(key):
            return sum(int(r[key]) for r in measured)
        turns = total("turns")
        totals["search"] = dict(turns=turns, batches=total("batches"),
                                overrun_pct=round(100 * total("overruns") / turns, 3),
                                mean_nodes=round(total("accepted_nodes") / turns, 2),
                                mean_width=round(total("width_sum") / turns, 2))
        if all(r.get("forecasts") not in (None, "") for r in measured):
            windows = total("forecasts")
            if windows:
                totals["forecast"] = dict(windows=windows,
                    mae=round(total("abs_error") / windows, 5),
                    zero_mae=round(total("zero_error") / windows, 5))
    for i in (1, 2):
        stats = {k: sum(r[f"p{i}_{k}"] for r in clean)
                 for k in ("locks", "attack", "tsd", "sent")}
        if stats["locks"]:
            stats["app"] = round(stats["attack"] / stats["locks"], 5)
            stats["tsd_per_100"] = round(100 * stats["tsd"] / stats["locks"], 4)
        totals[f"p{i}_clean_games"] = stats
        active = [r for r in clean if r[f"p{i}_locks"]]
        if active and all(r.get(f"p{i}_last_ms") not in (None, "") for r in active):
            elapsed = sum(int(r[f"p{i}_last_ms"]) for r in active)
            if elapsed:
                stats["simulated_pps"] = round(1000 * stats["locks"] / elapsed, 6)
        if active and all(r.get(f"clock{i}_locks") not in (None, "") for r in active):
            clock = {k: sum(int(r[f"clock{i}_{k}"]) for r in active)
                     for k in ("locks", "late", "fallback", "total_us")}
            for k in ("discarded_nodes", "discarded_width"):
                if all(r.get(f"clock{i}_{k}") not in (None, "") for r in active):
                    clock[k] = sum(int(r[f"clock{i}_{k}"]) for r in active)
            if clock["locks"] != stats["locks"]:
                raise ValueError("Decision count differs from actual locks")
            totals[f"clock{i}"] = dict(clock, mean_us=round(clock["total_us"] / clock["locks"], 2),
                                      late_pct=round(100 * clock["late"] / clock["locks"], 3))
    # A forfeit may contain a suggestion without a corresponding recorded lock.
    # Only normal, synchronous games contribute. Never average per-game quantiles.
    if clean and all(r.get("tbp_samples") not in (None, "") for r in clean):
        if any(int(r["tbp_samples"]) != r["p1_locks"] or r["p1_locks"] != r["p2_locks"]
               for r in clean):
            raise ValueError("TBP sample count differs from actual locks")
        keys = ("samples", "local_late", "request_extra_1ms", "local_us", "request_us", "response_us")
        tbp = {k: sum(int(r["tbp_" + k]) for r in clean) for k in keys}
        if tbp["samples"]:
            totals["tbp_window"] = tbp
    return totals


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--engine", type=Path, default=Path("target/release/tetrisbot"))
    parser.add_argument("--opponent", default="target/opponents/cc-tbp")
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--start", type=int, default=1000)
    parser.add_argument("--pairs", type=int, default=10)
    parser.add_argument("--pps", type=float, default=2.0)
    parser.add_argument("--p2-pps", type=float, help="second lock clock for lab, defaults to --pps")
    parser.add_argument("--lab-ms", type=int, help="common real decision budget for both lab players")
    parser.add_argument("--threads", type=int, choices=range(1, 9), default=1, help="Search threads per engine process")
    parser.add_argument("--jobs", type=int, default=1)
    parser.add_argument("--timeout", type=float, default=90, help="Seconds per subprocess")
    parser.add_argument("--weights", type=Path, help="P1 profile from tune.py")
    parser.add_argument("--width", type=int)
    parser.add_argument("--depth", type=int)
    styles = ("fixed", "adaptive", "pressure", "book", "neural", "full", "bag", "rescue", "nnue", "tree", "nova", "pc", "tempo", "tactics", "coach", "app", "power", "chain", "spin", "spin-180", "spin-180-gate", "spin-180-dig", "spin-180-cover", "tdpc", "pc-watch", "pc-scout", "pc-rush", "pc-guard", "pc-forecast", "spin-fifo", "spin-clean", "spin-ren", "spin-flow", "pc-risk", "spin-check", "spin-tie")
    parser.add_argument("--style", choices=styles, default="fixed")
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--budget-ms", type=int)
    mode.add_argument("--lab-against", choices=styles)
    args = parser.parse_args()
    if (args.p2_pps is not None or args.lab_ms is not None) and not args.lab_against:
        parser.error("--p2-pps and --lab-ms require --lab-against")
    rates = [args.pps, args.pps if args.p2_pps is None else args.p2_pps]
    if not all(1 / 180 <= rate <= 1000 for rate in rates):
        parser.error("--pps must give 1..180000 ms")
    if args.lab_ms is not None and not 1 <= args.lab_ms <= int(1_000_000_000 / max(rates) + .5) // 1_000_000:
        parser.error("--lab-ms must fit both lock periods")
    if args.budget_ms is not None and not 1 <= args.budget_ms <= int(1_000_000_000 / args.pps + .5) // 1_000_000:
        parser.error("budget must fit the lock period")
    if args.lab_against or args.budget_ms:
        if args.width is not None or args.depth is not None:
            parser.error("lab/timed use style-defined search parameters")
    elif args.style != "fixed":
        parser.error("--style requires --lab-against or --budget-ms")
    if min(args.pairs, args.jobs, args.timeout) <= 0 or not 0 <= args.start <= 2**63 - args.pairs:
        parser.error("Use positive counts/timeouts and nonnegative 63-bit base seeds")
    if args.depth is not None and args.width is None:
        parser.error("--depth requires --width (positional duel CLI)")
    args.engine = args.engine.resolve(strict=True)
    files = [args.engine]
    if args.lab_against:
        args.opponent = args.engine
    elif args.opponent not in ("greedy", "self"):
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
    handshakes = {row.get("tbp_bag") for row in rows if row["result"] != "E"}
    if len(handshakes) > 1:
        raise ValueError("Inconsistent TBP randomizer across games")
    if handshakes:
        manifest["tbp_bag"] = handshakes.pop()
        (args.out / "run.json").write_text(json.dumps(manifest, default=str, indent=2)+"\n")
    totals = summarize(rows)
    report = json.dumps(totals, indent=2)
    print(report)
    (args.out / "summary.json").write_text(report+"\n")
    return int(totals["E"] > 0)


if __name__ == "__main__":
    raise SystemExit(main())
