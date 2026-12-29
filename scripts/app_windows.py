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
        if all("t_usage" in row for row in rows):
            usage = {k: sum(row["t_usage"][i][k] for row in rows)
                     for k in ("t", "tss", "tst", "no_clear", "tt", "tt_no_clear")}
            t = usage["t"]
            multi = tsd + usage["tst"]
            sides[-1].update(usage, t_multi_share=round(multi/t, 6) if t else None,
                             t_full_share=round((multi+usage["tss"])/t, 6) if t else None)
            if all("mini" in row["t_usage"][i] for row in rows):
                mini = sum(row["t_usage"][i]["mini"] for row in rows)
                sides[-1].update(t_mini_clear=mini,
                                 t_spin_share=round((multi+usage["tss"]+mini)/t, 6) if t else None)
    return dict(**result, sides=sides)


def paired_intervals(rows):
    # Re-sample supply pairs, never individual overlapping locks or windows.
    games = {(r["period"], r["seed"]): r for r in rows}
    pairs = []
    track_t = all("t_usage" in r for r in rows)
    for (period, seed), row in games.items():
        other = games.get((period, seed ^ SWAP))
        if other is None:
            return None
        if seed < (seed ^ SWAP):
            pair = (row, other)
            counts = [sum(r["locks"] for r in pair)]
            counts.extend(sum(r["sides"][1][k] - r["sides"][0][k] for r in pair)
                          for k in (0, 1))
            if track_t:
                # Hold can change the total number of locked Ts. Bootstrap
                # both numerators and both denominators with the same pairs.
                for i in (0, 1):
                    counts.extend((sum(r["t_usage"][i]["t"] for r in pair),
                                   sum(r["sides"][i][3] + r["t_usage"][i]["tst"] for r in pair),
                                   sum(r["t_usage"][i]["tss"] for r in pair)))
            pairs.append(counts)
    if len(pairs) < 2:
        return None
    rng = random.Random(42)
    draws = [list(map(sum, zip(*rng.choices(pairs,k=len(pairs))))) for _ in range(10000)]
    def bounds(metric):
        diffs = sorted(map(metric, draws))
        return [round(diffs[i],6) for i in (250,9749)]
    result = dict(pairs=len(pairs), app=bounds(lambda r: r[1]/r[0]),
                  sent_per_piece=bounds(lambda r: r[2]/r[0]))
    if track_t and all(r[3] and r[6] for r in draws):
        result.update(t_multi_share=bounds(lambda r: r[7]/r[6] - r[4]/r[3]),
                      t_full_share=bounds(lambda r: (r[7]+r[8])/r[6] - (r[4]+r[5])/r[3]))
    return result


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
