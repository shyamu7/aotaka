"""Check two visible dig estimates against the referee's real garbage rows."""
import argparse
from collections import Counter
import json
from pathlib import Path
import subprocess


def gaps(rows):
    """Only read occupancy. Return holes from the floor to the first non-well row."""
    holes = []
    for row in rows:
        if row.count(".") != 1:
            break
        holes.append(row.index("."))
    changes = [i for i in range(1, len(holes)) if holes[i] != holes[i-1]]
    return (changes[1] if len(changes) >= 2 else len(holes)), len(holes)


def observe(before, move, counts):
    counts["locks"] += 1
    board = before.get("board", "").ljust(400, ".")
    rows = [board[i:i+10] for i in range(0, 400, 10)]
    two, full = gaps(rows)
    counts["long_stack"] += full > two
    if not move["lines"]:
        return
    occupied = Counter(y for x, y in move["cells"])
    cleared = {y for y, n in occupied.items() if n == rows[y].count(".")}
    # Color is used only to label the old recording after both estimates.
    actual = {y for y in cleared if "G" in rows[y]}
    if len(cleared) != move["lines"] or len(actual) != move["dug"]:
        raise ValueError("Lock or garbage labels do not agree with the referee")
    counts["clears"] += 1
    counts["actual"] += bool(actual)
    counts["actual_rows"] += len(actual)
    for name, limit in [("two", two), ("full", full)]:
        predicted = {y for y in cleared if y < limit}
        counts[name+"_hit"] += bool(predicted and actual)
        counts[name+"_false"] += bool(predicted and not actual)
        counts[name+"_hit_rows"] += len(actual & predicted)
        counts[name+"_false_rows"] += len(predicted - actual)
    if any(two <= y < full for y in cleared):
        counts["additional"] += 1
        counts["additional_single"] += move["lines"] == 1
        counts["additional_break"] += move["broke_b2b"]
        counts["additional_ren"] += before["streak"] > 0


def audit(files, watch):
    seen, totals = set(), [Counter(), Counter()]
    for path in files:
        raw = subprocess.check_output([watch.resolve(), "--replay", path.resolve()])
        game = json.loads(raw)
        key = game["seed"], tuple(game["periods"]), game["phase_ms"]
        if game["forfeit"] or key in seen:
            raise ValueError(f"Forfeit or duplicate seed/clock in {path}")
        seen.add(key)
        for before, after in zip(game["frames"], game["frames"][1:]):
            for p, q, counts in zip(before, after, totals):
                if q["move"]:
                    observe(p, q["move"], counts)
    return dict(games=len(seen), sides=totals)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--watch", type=Path, default=Path("target/release/examples/watch"),
                        help="Trusted local watch example executable")
    parser.add_argument("files", type=Path, nargs="+", help="Verified replays for a single style")
    args = parser.parse_args()
    print(json.dumps(audit(args.files, args.watch), indent=2))
