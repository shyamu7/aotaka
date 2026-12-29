"""Match S2 replays with local alternatives and build a standalone terrain study."""
import argparse
from collections import Counter, defaultdict
import json
from pathlib import Path

from s2_delivery import paired


def holes(board):
    """Empty cells under the top occupied cell of each column, bottom first."""
    total = 0
    for col in zip(*reversed(board), strict=True):
        top = False
        for c in col:
            if c != ".":
                top = True
            elif top:
                total += 1
    return total


def occupied(board, x, y):
    return x < 0 or x >= 10 or y < 0 or (y < len(board) and board[y][x] != ".")


def roof(board, cells):
    return [[x, y + 1] for x, y in cells if occupied(board, x, y + 1)]


def verify(before, cells, lines):
    if len({tuple(p) for p in cells}) != 4 or any(occupied(before, *p) for p in cells):
        raise ValueError("overlapping cells")
    rows = {p[1] for p in cells}
    full = [y for y in rows if all(occupied(before, x, y) or [x, y] in cells for x in range(10))]
    if len(full) != lines:
        raise ValueError("line count differs")


def capped(previous, cells):
    # These two boards have identical coordinates. The previous placement
    # alone added an obstruction above the final placement.
    return bool(previous and not previous["lines"] and not previous["risen"]
                and not roof(previous["board"], cells))


def matching(m, alt):
    return (m["piece"] == alt["piece"] and m["swap"] == alt["hold"] and m["spin"] == alt["spin"]
            and sorted(m["cells"]) == sorted(alt["cells"])
            and m["raw"] == alt["raw"] and m["lines"] == alt["lines"]
            and m["dig"] == alt["dig"] and m["pc"] == alt["pc"])


def classify(m, previous, after, audit, count):
    b = m["board"]
    cells = m["cells"]
    verify(b, cells, m["lines"])
    count["locks"] += 1
    if not audit["equal"]:
        raise ValueError("local raw attack or counters differ")
    spin = m["spin"] != "none" and m["lines"] > 0
    non_t = spin and m["piece"] != "T"
    opts = audit["options"]
    have_t = any(a["piece"] == "T" for a in opts)
    have_other = any(a["piece"] != "T" for a in opts)
    if not spin and not have_other and not m.get("released"):
        return None
    if spin:
        count["spins"] += 1
        if not audit["witness"] or not any(matching(m, a) for a in opts):
            raise ValueError("missing observed spin")
        if sorted(m["turn"]["post"]) != sorted(cells):
            raise ValueError("observed spin moved after rotation")
    if have_other:
        count["possible"] += 1
        count["both"] += int(have_t)
        count["both_non_t"] += int(have_t and non_t)
        count["both_t"] += int(have_t and spin and not non_t)
        if not non_t:
            action = ("t" if spin else "quad" if m["lines"] == 4 else "release" if m["released"]
                      else "ordinary" if m["lines"] else "wait")
            count["other_" + action] += 1
    if non_t:
        if m["spin"] != "mini":
            raise ValueError("unexpected non-T classification")
        for dx, dy in [(0, 1), (1, 0), (0, -1), (-1, 0)]:
            if not any(occupied(b, x + dx, y + dy) for x, y in cells):
                raise ValueError("mobile non-T spin")
        for key in ["used", m["piece"], "turn_" + m["turn"]["key"]]:
            count[key] += 1
        count["held"] += int(m["swap"])
        count["wide"] += int(len({x for x, _ in cells}) >= 3)
        count["one_roof"] += int(len(roof(b, cells)) == 1)
        for label, test in [("continued", m["btb"] > 0), ("charged", m["b2b"] >= 4),
                            ("dig", m["dig"]), ("ren", m["ren"] > 0),
                            ("dig_ren", m["dig"] and m["ren"] > 0),
                            ("raw", m["raw"]), ("sent", m["sent"])]:
            count[label] += int(bool(test))
            if m["lines"] == 1:
                count["single_" + label] += int(bool(test))
        count["single"] += int(m["lines"] == 1)
        if previous and not previous["lines"] and not previous["risen"]:
            count["aligned"] += 1

    after_holes = holes(after)
    prev_holes = holes(previous["board"]) if previous else 0
    new_roof = non_t and capped(previous, cells)
    if new_roof:
        count["capped"] += 1
        count["capped_added"] += int(holes(b) > prev_holes)
        count["repaired"] += int(after_holes <= prev_holes)
        count["repaired_added"] += int(holes(b) > prev_holes >= after_holes)
    possible, chosen = set(), set()
    for a in opts:
        verify(b, a["cells"], a["lines"])
        a["selected"] = spin and matching(m, a)
        if a["selected"] and a["holes"] != after_holes:
            raise ValueError("field after spin disagrees")
        a["capped"] = a["piece"] != "T" and capped(previous, a["cells"])
        if not a["capped"]:
            continue
        a["clean"] = a["holes"] <= prev_holes
        fam = "SZ" if a["piece"] in "SZ" else "JL" if a["piece"] in "JL" else a["piece"]
        key = fam + ("_clean" if a["clean"] else "_cost")
        possible.add(key)
        if a["selected"]:
            chosen.add(key)
    if possible:
        count["cap_possible"] += 1
    for key in possible:
        # At most one opportunity per (position, family, hole outcome).
        count[key] += 1
        count[key + "_used"] += int(key in chosen)
    item = {k: m[k] for k in ("ply", "piece", "visible", "held", "swap", "cells", "board",
                              "fr", "incoming", "spin", "b2b", "btb", "lines", "dig", "pc",
                              "raw", "sent", "ren", "released", "risen")}
    item.update(turn=m["turn"] if spin else None, capped=new_roof, after=after, holes=holes(b),
                end=after_holes, roof=roof(b, cells) if non_t else [], options=opts,
                path=audit["witness"])
    if "delivery" in m:
        item["delivery"] = m["delivery"]
        if m["released"]:
            count["release"] += 1
            count["release_sent"] += sum(m["sent"])
            for p in m["delivery"]["packets"]:
                if "accepted" not in p:
                    count["release_unobserved"] += p["sent"]
                else:
                    count["release_accepted"] += p["accepted"]
                    count["release_risen"] += len(p["rises"])
    if "plans" in audit:
        if not new_roof or previous["incoming"] or len(previous["board"]) > 12:
            raise ValueError("plan label does not match the root")
        item["plans"] = audit["plans"]
    if previous:
        item["prev"] = {k: previous[k] for k in ("piece", "board", "cells", "visible", "held",
                                                  "swap", "lines", "risen")}
        item["prev"]["holes"] = prev_holes
    return item


def read(path):
    with path.open() as src:
        for line in src:
            yield json.loads(line)


def collect(rounds, choices, include_packets=False):
    samples, missing, seen = [], [], set()
    counts = defaultdict(Counter)
    delivery = {}
    if include_packets:
        rounds, delivery = paired(list(rounds))
    choices = iter(choices)
    for side in rounds:
        if len(side["check"]) != 5 or not all(side["check"]):
            raise ValueError("round totals differ")
        identity = {k: side[k] for k in ("who", "file", "round")}
        key = tuple(identity.values())
        if key in seen:
            raise ValueError("duplicate round")
        seen.add(key)
        count = counts[side["who"]]
        count["rounds"] += 1
        moves = side["locks"]
        for i, m in enumerate(moves):
            audit = next(choices, None)
            if not audit or any(audit[k] != v for k, v in identity.items()) or m["ply"] != audit["ply"] or i + 1 != m["ply"]:
                raise ValueError(f"mismatched records for {key}, placement {i + 1}")
            if not audit["witness"]:
                missing.append({**identity, "ply": i + 1, "piece": m["piece"]})
            prev = moves[i - 1] if i else None
            after = moves[i + 1] if i + 1 < len(moves) else side["final"]
            sample = classify(m, prev, after["board"], audit, count)
            if sample:
                sample["next"] = [
                    {k: t[k] for k in ("ply", "piece", "swap", "fr", "board", "cells", "spin",
                                      "lines", "dig", "risen", "raw", "sent", "ren", "btb")}
                    for t in moves[i + 1:i + 4]
                ]
                samples.append({**identity, **sample})
    if next(choices, None) is not None:
        raise ValueError("extra candidates")
    stats = {"players": dict(counts), "missing": missing}
    if delivery:
        stats["delivery"] = delivery
    return stats, samples


def page(data):
    template = (Path(__file__).resolve().parents[1] / "browser/s2-terrain.html").read_text()
    marker = "__S2_CASES__"
    if template.count(marker) != 1:
        raise ValueError("missing data slot")
    encoded = json.dumps(data, ensure_ascii=True, separators=(",", ":")).replace("<", "\\u003c")
    return template.replace(marker, encoded)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("rounds", type=Path)
    parser.add_argument("moves", type=Path)
    parser.add_argument("out", type=Path, help="new output directory")
    parser.add_argument("--paired", action="store_true",
                        help="use paired rounds with an audit of the original four players")
    args = parser.parse_args()
    stats, samples = collect(read(args.rounds), read(args.moves), args.paired)
    document = page({"cases": samples, **stats})
    args.out.mkdir(parents=True)
    (args.out / "summary.json").write_text(json.dumps(stats, indent=2, sort_keys=True) + "\n")
    (args.out / "index.html").write_text(document, encoding="utf-8")
    print(len(samples), "decisions,", len(stats["missing"]), "unmatched placements")


if __name__ == "__main__":
    main()
