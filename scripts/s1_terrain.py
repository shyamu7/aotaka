"""Count visible overhangs and first-bag occupancies in the S1 placement CSV.

The counts need no preview. Optionally extract local practice positions from
the start of a donation. Only public five-piece previews are used for drills.
"""
import argparse
from collections import Counter, defaultdict
from contextlib import nullcontext
from itertools import groupby
import json
from pathlib import Path

from s1_profile import COLUMNS, complete_games, read_csv


# SRS offsets about the T's pivot, with y increasing upwards.
ARMS = {"N": (0, 1), "E": (1, 0), "S": (0, -1), "W": (-1, 0)}


def columns(field):
    values = [0] * 10
    for i, block in enumerate(field):
        if block != "N":
            values[i % 10] |= 1 << (i // 10)
    return tuple(values)


def apply_t(field, x, y, facing, expected):
    dx, dy = ARMS[facing]
    cells = [(x, y), (x + dx, y + dy), (x + dy, y - dx), (x - dy, y + dx)]
    if any(not (0 <= a < 10 and 0 <= b < 40) for a, b in cells):
        return None
    size = max((len(field) + 9) // 10, max(b for _, b in cells) + 1)
    full = list(field.ljust(size * 10, "N"))
    for a, b in cells:
        if full[b * 10 + a] != "N":
            return None
        full[b * 10 + a] = "T"
    rows = ["".join(full[i:i + 10]) for i in range(0, len(full), 10)]
    kept = [r for r in rows if "N" in r]
    if len(rows) - len(kept) != expected:
        return None
    return "".join(kept).rstrip("N")


def gap(before, after):
    """Return the column and bottom of a newly uncovered four-line run."""
    for x, col in enumerate(after):
        y = col.bit_length()
        if before[x] == col or before[x] & ((1 << y) - 1) != col:
            continue
        mask = 15 << y
        if before[x] & mask:
            continue
        if all(before[j] & after[j] & mask == mask for j in range(10) if j != x):
            return x, y
    return None


def cover_length(game, i, x, y):
    # Require the same open well within five locks, with no change of
    # level caused by clears or inserted garbage between then and the T.
    prev = game[i][3]
    for j in range(i - 1, max(-1, i - 6), -1):
        old = game[j][3]
        if game[j][10] != "0" or len(old) - old.count("N") + 4 != len(prev) - prev.count("N"):
            break
        cols = columns(old)
        if cols[x] >> y == 0:
            if cols[x].bit_length() == y and all(
                    (c >> y) & 15 == 15 for k, c in enumerate(cols) if k != x):
                return i - j
            break
        prev = old
    return 0


def opening(game, openings):
    # After seven locks and before the eighth. Ignore colours and reflect
    # the field, without inferring an opener from attack timing alone.
    if len(game) <= 7 or "G" in game[7][3] or any(r[10] != "0" for r in game[:7]):
        return
    cols = columns(game[7][3])
    counts = openings[min(cols, cols[::-1])]
    counts["cases"] += 1
    triple = double = False
    for k, row in enumerate(game[7:20], 8):
        n = int(row[10])
        if row[7] == "T" and row[13] == "F":
            triple |= n == 3
            double |= triple and n == 2
        if k in (10, 14, 17, 20):
            counts[f"reached_{k}"] += 1
            if triple:
                counts[f"tst_by_{k}"] += 1
            if len(row[3]) - row[3].count("N") + 4 == 10 * n:
                counts[f"pc_{k}"] += 1
                if double:
                    counts[f"td_pc_{k}"] += 1


def drill(game, start, n):
    """Extract six locks with an occupied hold and no new garbage.

    next starts AFTER the piece played, hold is AFTER a possible swap.
    Read the previous row for the original current piece and hold. With an
    occupied hold, swapping never consumes an extra preview. Keep only one
    newly revealed piece each turn, discarding the CSV's extended queue.
    """
    if start < 1 or start + 6 >= len(game):
        return None
    board = columns(game[start][3])
    hold = game[start - 1][8]
    if max(board) >= 1 << 14 or hold not in set("IJLOSTZ"):
        return None
    queue = game[start - 1][9][:1]
    for k in range(start, start + 6):
        old, now, new = game[k-1:k+2]
        prev, preview = old[9][:5], now[9][:5]
        if (len(prev) != 5 or len(preview) != 5 or prev[1:] != preview[:4]
                or (now[7], now[8]) not in ((prev[0], old[8]), (old[8], prev[0]))):
            return None
        if len(now[3]) - now[3].count("N") + 4 - 10 * int(now[10]) != (
                len(new[3]) - new[3].count("N")):
            return None
        queue += preview if k == start else preview[-1]
    if set(queue) - set("IJLOSTZ"):
        return None
    streak, b2b = 0, False
    for row in game[:start]:
        if int(row[10]):
            b2b = row[10] == "4" or row[13] != "N"
            streak += 1
        else:
            streak = 0
    # Labels are for grouping results only. They never enter the planner.
    follow = next((r for r in game[start+n+1:start+6] if int(r[10])), None)
    return dict(board=board, hold=hold, queue=queue, b2b=b2b, streak=streak,
                cover=n, quad=bool(follow and follow[7] == "I" and follow[10] == "4"))


def motifs(game, counts, drills=None):
    counts["games"] += 1
    for i, row in enumerate(game):
        if row[7] != "T" or row[13] != "F" or row[10] != "2":
            continue
        counts["tsd"] += 1
        field = row[3]
        x, y, facing = int(row[4]), int(row[5]), row[6]
        after = apply_t(field, x, y, facing, 2)
        if after is None:
            counts["bad_t"] += 1
            continue
        if i + 1 == len(game):
            counts["last"] += 1
            continue
        if after != game[i + 1][3]:
            counts["mismatch"] += 1
            continue
        counts["verified"] += 1
        if facing == "S" and y >= 2 and field[(y - 2) * 10 + x] == "N":
            counts["floating"] += 1
        slot = gap(columns(field), columns(after))
        if not slot:
            continue
        x, y = slot
        counts["opened"] += 1
        n = cover_length(game, i, x, y)
        if not n:
            continue
        counts["donation"] += 1
        if drills is not None and (case := drill(game, i - n, n)):
            print(json.dumps(case, separators=(",", ":")), file=drills)
            counts["drills"] += 1
        counts[f"cover_{n}"] += 1
        counts["cover_kind_" + game[i - n][7]] += 1
        counts["garbage"] += "G" in field[10 * y:10 * (y + 4)]
        for k in range(i + 1, min(i + 5, len(game))):
            f = game[k]
            if f[10] != "0":
                if f[7] == "I" and f[10] == "4":
                    counts["quad"] += 1
                    counts[f"quad_{k - i}"] += 1
                break


def survey(rows, drills=None):
    if next(rows, []) != COLUMNS:
        raise ValueError("Unexpected data.csv columns")
    excluded = Counter()
    counts = defaultdict(Counter)
    openings = [defaultdict(Counter) for _ in range(3)]
    for _, group in groupby(complete_games(rows, excluded), key=lambda r: r[0]):
        block = list(group)
        rating = float(block[0][19])
        cohort = int(rating >= 3500) + int(rating >= 4000)
        opening(block, openings[cohort])
        motifs(block, counts[cohort], drills)
    result = {"excluded": dict(excluded)}
    for i, label in enumerate(["all", "3500", "4000"]):
        totals = sum((counts[k] for k in range(i, 3)), Counter())
        shapes = defaultdict(Counter)
        for table in openings[i:]:
            for mask, stats in table.items():
                shapes[mask].update(stats)
        totals["setup7"] = sum(c["cases"] for c in shapes.values())
        top = sorted(shapes, key=lambda m: (-shapes[m]["cases"], m))[:30]
        result[label] = dict(counts=totals, shapes=[(m, shapes[m]) for m in top])
    return result


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("input", type=Path)
    parser.add_argument("--drills", type=Path, help="write anonymous six-lock practice positions")
    args = parser.parse_args()
    with (args.drills.open("x", encoding="utf-8") if args.drills else nullcontext()) as out:
        print(json.dumps(survey(read_csv(args.input), out), indent=2))
