"""Run or audit paired native Jstris games with the candidate changing seats."""
import argparse
from collections import Counter
from concurrent.futures import ThreadPoolExecutor
from itertools import pairwise
import json
from pathlib import Path
from statistics import median
import subprocess

from bench import parse_replay
from jstris_packets import game
from replay_clock import replay_clock


def play(path, seed, seat, setting):
    subprocess.run([
        "target/release/aotaka", "play", "--match-config",
        "config/matches/jstris-adaptive-pairs.toml", "--pps", "3", "--seed", str(seed),
        "--out", str(path), "--set", f"{seat}.{setting}"
    ], check=True, stdout=subprocess.DEVNULL)


def waves(events):
    """Each (incoming, rise, sent, dead) describes a simultaneous lock.

    Measure six subsequent locks. Packets sent on this lock arrive only
    after settlement. Overlapping windows are descriptive, not independent.
    """
    result = Counter()
    arrivals = (i for i, (incoming, _, _, dead) in enumerate(events) if incoming and not dead)
    for previous, i in pairwise(arrivals):
        if i - previous > 6:
            continue
        window = events[i + 1:i + 7]
        died = bool(window and window[-1][3])  # A death ends the replay.
        if len(window) < 6 and not died:
            result["censored"] += 1
            continue
        result.update(observed=1, survived=int(not died),
                      rise=sum(row[1] for row in window), sent=sum(row[2] for row in window))
    return result


def wave_stats(lines):
    seats = [[], []]
    for line in lines:
        sides = [dict(field.split("=", 1) for field in side.split() if "=" in field)
                 for side in line.split(" | ")[1:]]
        for i, own in enumerate(sides):
            seats[i].append((int(sides[1-i]["send"]), int(own["rise"]),
                             int(own["send"]), own["dead"] == "true"))
    return [waves(events) for events in seats]


def read_game(path, seed, candidate):
    replay = parse_replay(path, seed)
    lines = path.read_text().splitlines()
    if replay_clock(lines[0]) != ([333333333] * 2, 0) or replay["result"] == "F":
        raise ValueError(f"Expected a complete synchronous 3 PPS match in {path}")
    reports = game(lines[1:])
    pressure = wave_stats(lines[1:-1])
    sides = []
    for index in (candidate, 1 - candidate):
        stats = reports[index][0]
        counts = Counter({key: stats[key] for key in
                          ("locks", "attack", "sent", "cancelled", "rise", "ordinary", "pc")})
        counts["tsd"] = replay[f"p{index + 1}_tsd"]
        counts.update({"wave_" + k: v for k, v in pressure[index].items()})
        sides.append(counts)
    result = replay["result"]
    if candidate:
        result = {"W": "L", "L": "W", "D": "D"}[result]
    return result, sides


def wave_rates(stats):
    n = stats["wave_observed"]
    return {key: round(stats["wave_" + key] / n, 5) if n else None
            for key in ("rise", "sent", "survived")}


def summarize(root, seeds):
    totals = [Counter(), Counter()]
    results = Counter()
    deltas = {}
    for seed in seeds:
        pair = [Counter(), Counter()]
        for index, seat in enumerate(("left", "right")):
            result, sides = read_game(root / f"{seed}-{seat}.tmr", seed, index)
            results[result] += 1
            for stats, total, local in zip(sides, totals, pair):
                total.update(stats)
                local.update(stats)
        if not pair[0]["locks"] or pair[0]["locks"] != pair[1]["locks"]:
            raise ValueError(f"Unmatched locks for seed {seed}")
        deltas[seed] = 100 * (pair[0]["sent"] - pair[1]["sent"]) / pair[0]["locks"]
    return dict(results=results, candidate=totals[0], control=totals[1],
                waves=dict(candidate=wave_rates(totals[0]), control=wave_rates(totals[1])),
                sent_delta_per_100={k: round(v, 2) for k, v in deltas.items()},
                median=round(median(deltas.values()), 2))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path)
    parser.add_argument("start", type=int)
    parser.add_argument("--setting", help="one candidate override, omit to audit existing games")
    args = parser.parse_args()
    seeds = range(args.start, args.start + 5)
    if args.setting:
        args.root.mkdir(parents=True, exist_ok=False)
        (args.root / "candidate.txt").write_text(args.setting + "\n")
        with ThreadPoolExecutor(3) as pool:
            jobs = [pool.submit(play, args.root / f"{seed}-{seat}.tmr", seed, seat, args.setting)
                    for seed in seeds for seat in ("left", "right")]
            for job in jobs:
                job.result()
    print(json.dumps(summarize(args.root, seeds), indent=2))


if __name__ == "__main__":
    main()
