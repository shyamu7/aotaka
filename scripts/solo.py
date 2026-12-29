"""Measure aggregate attack on independent, empty 7-bag boards."""
import argparse
from concurrent.futures import ThreadPoolExecutor
import json
from pathlib import Path
from bench import invoke


def summarize(rows):
    keys = ("locks lines attack remaining topout quad pc zero t tss tsd tst tsd_pairs "
            "b2b_bonus combo_bonus").split()
    totals = {k: sum(row[k] for row in rows) for k in keys}
    if all("tsd_tst" in row for row in rows):
        totals["tsd_tst"] = sum(row["tsd_tst"] for row in rows)
    app = totals["attack"] / totals["locks"]
    apl = totals["attack"] / totals["lines"] if totals["lines"] else None
    return dict(totals, app=app, apl=apl, apm_at_2pps=120 * app)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--engine", type=Path, default=Path("target/release/tetrisbot"))
    parser.add_argument("--weights", type=Path)
    parser.add_argument("--style", help="use a named lab planner instead of the default search")
    parser.add_argument("--start", type=int, default=70000)
    parser.add_argument("--games", type=int, default=32)
    parser.add_argument("--locks", type=int, default=500)
    parser.add_argument("--jobs", type=int, default=4)
    parser.add_argument("--out", type=Path, required=True)
    args = parser.parse_args()
    if min(args.games, args.locks, args.jobs) <= 0 or not 0 <= args.start <= 2**64-args.games:
        parser.error("Invalid seed range or counts")
    cmd = [args.engine.resolve()]
    if args.weights:
        cmd.extend(["--weights", args.weights.resolve()])

    def run(seed):
        policy = [args.style] if args.style else []
        return json.loads(invoke([*cmd, "solo", str(seed), str(args.locks), *policy], 300))

    with args.out.open("x") as dst, ThreadPoolExecutor(args.jobs) as pool:
        runs = list(pool.map(run, range(args.start, args.start + args.games)))
        summary = summarize(runs)
        json.dump(dict(args=vars(args), summary=summary, games=runs), dst, default=str, indent=2)
        print(json.dumps(summary))
