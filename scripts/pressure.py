"""Break verified synchronous duel logs into pre-lock height bands."""
import argparse
import csv
from collections import Counter, deque
import json
from pathlib import Path

from compare import SCORE, read_runs


def matched_pairs(before, after):
    left, opponent = read_runs(before)
    right, other = read_runs(after)
    if opponent != other or left.keys() != right.keys():
        raise ValueError("Opponent binaries or seed sets differ")
    return {pair for pair, _ in left
            if all(rows[pair, leg]["result"] in SCORE
                   for rows in (left, right) for leg in (0, 1))}


def study(paths, seat=1, pairs=None):
    counts = {key: Counter() for key in ("low", "middle", "high", "all")}
    for path in paths:
        with (path / "games.csv").open() as stream:
            for row in csv.DictReader(stream):
                if row["result"] not in SCORE or (pairs is not None and int(row["pair"]) not in pairs):
                    continue
                height, chain, streak = 0, False, 0
                # Four consecutive locks regardless of PPS. Never span match boundaries.
                recent = deque(maxlen=4)
                for event in (path / row["file"]).read_text().splitlines()[1:-1]:
                    side = event.split(" | ")[seat]
                    parts = side.split()
                    stats = dict(p.split("=", 1) for p in parts[2:] if "=" in p)
                    lines = int(stats["lines"])
                    tsd = parts[1] == "T/Full" and lines == 2
                    recent.append(int(stats["send"]))
                    record = dict(windows=int(len(recent) == 4),
                                  bursts=int(len(recent) == 4 and sum(recent) >= 8),
                                  ren_chances=int(streak >= 4), continued=int(streak >= 4 and lines > 0),
                                  pc=int(stats.get("pc") == "true"), cancelled=int(stats.get("cancel", 0)),
                                  deaths=int(stats.get("dead") == "true"),
                                  combo=int(stats["combo_bonus"]), locks=1, lines=lines, attack=int(stats["atk"]),
                                  sent=int(stats["send"]), t=int(parts[1].startswith("T/")),
                                  tsd=int(tsd), singles=int(lines == 1),
                                  broken=int(chain and stats["b2b"] == "false"),
                                  bonus=int(stats["b2b_bonus"]), rise=int(stats["rise"]))
                    key = "low" if height <= 8 else "middle" if height <= 13 else "high"
                    counts[key].update(record)
                    counts["all"].update(record)
                    chain = stats["b2b"] == "true"
                    streak = int(stats["streak"])
                    cols = stats["cols"]
                    height = max(int(cols[i:i+10], 16).bit_length() for i in range(0,100,10))
    for c in counts.values():
        for label, n, d in (("burst_rate","bursts","windows"),
                            ("sent_per_piece","sent","locks"),
                            ("continuation","continued","ren_chances"),
                            ("app","attack","locks"),("apl","attack","lines"),
                            ("tsd_share","tsd","t"),("single_rate","singles","locks")):
            c[label] = round(c[n]/c[d], 5) if c[d] else None
    return counts


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("paths", nargs="+", type=Path)
    parser.add_argument("--seat", type=int, choices=[1,2], default=1)
    parser.add_argument("--against", nargs="+", type=Path, help="restrict both reports to complete shared pairs")
    args = parser.parse_args()
    if args.against:
        pairs = matched_pairs(args.paths, args.against)
        if not pairs:
            parser.error("No complete matched pairs")
        result = dict(pairs=len(pairs), before=study(args.paths, args.seat, pairs),
                      after=study(args.against, args.seat, pairs))
    else:
        result = study(args.paths, args.seat)
    print(json.dumps(result, indent=2))
