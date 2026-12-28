"""Generate verified P1 loss drills from a benchmark directory."""

import argparse
from collections import Counter
import csv
import json
from pathlib import Path

from bench import invoke


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("runs", type=Path, nargs="+")
    parser.add_argument("--engine", type=Path, default=Path("target/release/tetrisbot"))
    parser.add_argument("--width", type=int, default=96)
    parser.add_argument("--out", type=Path, required=True)
    args = parser.parse_args()
    rows = []
    survived = Counter()
    trials = Counter()
    for run in args.runs:
        with (run / "games.csv").open() as f:
            for game in csv.DictReader(f):
                if game["result"] != "L":
                    continue
                path = run / game["file"]
                d = json.loads(
                    invoke([args.engine, "diagnose", path, str(args.width)], 90)
                )
                if d["seed"] != int(game["seed"]):
                    raise ValueError(f"seed mismatch in {path}")
                d["source"] = str(path)
                rows.append(d)
                for w in d["windows"]:
                    back = w["back"]
                    trials[back] += 1
                    for mode in ("blind", "meter", "bag", "rescue", "tactics", "coach"):
                        survived[back, mode] += int(w[mode]["alive"])
    if not rows:
        parser.error("No normal P1 losses")
    with args.out.open("x") as out:
        for row in rows:
            print(json.dumps(row, separators=(",", ":")), file=out)
    print("back trials blind meter bag rescue tactics coach")
    for n in sorted(trials):
        print(
            n, trials[n], *[survived[n, m] for m in ("blind", "meter", "bag", "rescue", "tactics", "coach")]
        )
    print(
        "Last lock with at least one survival action:",
        sum(bool(r["last_survivors"]) for r in rows),
    )


if __name__ == "__main__":
    main()
