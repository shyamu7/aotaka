"""Compare APP on identical checkpoints, public snapshots and frozen attacks."""
import argparse
from concurrent.futures import ThreadPoolExecutor
import json
import random
from pathlib import Path

from bench import SWAP, invoke


def summarize(rows):
    locks = sum(row["locks"] for row in rows)
    result = dict(replays=len(rows), windows=sum(r['windows'] for r in rows), locks=locks)
    if locks == 0:
        raise ValueError("Need at least one shared lock")
    sides = []
    for i in range(2):
        attack, sent, deaths, tsd, zero, breaks, pc = map(sum,zip(*(row["sides"][i] for row in rows)))
        sides.append(dict(attack=attack, sent=sent, cancelled=attack-sent, deaths=deaths,
                          tsd=tsd, zero_attack_clears=zero, b2b_breaks=breaks, pc=pc,
                          app=round(attack/locks, 6), sent_per_piece=round(sent/locks, 6)))
    return dict(**result, sides=sides)


def paired_intervals(rows):
    # Re-sample supply pairs, never individual overlapping locks or windows.
    games = {(r["period"], r["seed"]): r for r in rows}
    pairs = []
    for (period, seed), row in games.items():
        other = games.get((period, seed ^ SWAP))
        if other is None:
            return None
        if seed < (seed ^ SWAP):
            pairs.append((row["locks"] + other["locks"],
                          *(sum(r["sides"][1][k] - r["sides"][0][k] for r in (row,other))
                            for k in (0, 1))))
    if len(pairs) < 2:
        return None
    rng = random.Random(42)
    draws = [list(map(sum, zip(*rng.choices(pairs,k=len(pairs))))) for _ in range(10000)]
    def bounds(k):
        diffs = sorted(row[k]/row[0] for row in draws)
        return [round(diffs[i],6) for i in (250,9749)]
    return dict(pairs=len(pairs), app=bounds(1), sent_per_piece=bounds(2))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--engine", type=Path, default=Path("target/release/examples/app"))
    parser.add_argument("--styles", nargs=2, default=["tactics", "app"])
    parser.add_argument("--span", type=int, default=40)
    parser.add_argument("--width", type=int, help="override beam width equally for both styles")
    parser.add_argument("--jobs", type=int, default=1)
    parser.add_argument("paths", type=Path, nargs="+")
    args = parser.parse_args()
    if not 1 <= args.span <= 360 or args.jobs < 1:
        parser.error("Use 1..360 locks per window and positive jobs")

    def run(path):
        width = [] if args.width is None else ["--width", str(args.width)]
        return json.loads(invoke([args.engine,*args.styles,str(args.span),*width,path],120))

    with ThreadPoolExecutor(args.jobs) as pool:
        rows = list(pool.map(run,args.paths))
    if len({(r['seed'],r['period']) for r in rows}) != len(rows):
        parser.error("Duplicate seed and clock")
    groups = {period: summarize([r for r in rows if r['period'] == period])
              for period in sorted({r['period'] for r in rows})}
    print(json.dumps(dict(styles=args.styles, span=args.span, width=args.width, periods=groups,
                          overall=summarize(rows), paired_delta95=paired_intervals(rows), observations=rows),indent=2))


if __name__ == "__main__":
    main()
