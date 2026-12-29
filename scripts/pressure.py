"""Break verified duel logs into pre-lock height bands."""
import argparse
import csv
from collections import Counter, deque
import json
from pathlib import Path

from compare import SCORE, read_runs
from spikes import Spikes


def matched_pairs(before, after):
    left, opponent = read_runs(before)
    right, other = read_runs(after)
    if opponent != other or left.keys() != right.keys():
        raise ValueError("Opponent settings, TBP randomizer or seed sets differ")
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
                collision = False
                raw_spikes, net_spikes = Spikes("raw"), Spikes("net")
                counts["all"]["games"] += 1
                last_clear = None
                # Four consecutive locks regardless of PPS. Never span match boundaries.
                recent = deque(maxlen=4)
                idle_ts = deque(maxlen=4)
                lock_index = 0
                for event in (path / row["file"]).read_text().splitlines()[1:-1]:
                    at = int(event.split(" ", 1)[0])
                    side = event.split(" | ")[seat]
                    parts = side.split()
                    if parts[1] == "wait":
                        continue
                    lock_index += 1
                    stats = dict(p.split("=", 1) for p in parts[2:] if "=" in p)
                    lines = int(stats["lines"])
                    # Count locked pieces, never previews or swaps. Mini, PC
                    # and survival skims must not inflate full spin conversion.
                    t = parts[1].startswith("T/")
                    full = parts[1] == "T/Full" and lines > 0
                    mini = parts[1] == "T/Mini" and lines > 0
                    raw_spikes.add(at, int(stats["atk"]), counts["all"])
                    net_spikes.add(at, int(stats["send"]), counts["all"])
                    # A T without a clear can still be part of a very short
                    # PC build. Attribute it to its original height band once.
                    pc = stats.get("pc") == "true"
                    if pc:
                        for band in idle_ts:
                            if band is not None:
                                counts[band]["t_no_clear_then_pc"] += 1
                                counts["all"]["t_no_clear_then_pc"] += 1
                        idle_ts.clear()
                    recent.append(int(stats["send"]))
                    record = dict(windows=int(len(recent) == 4),
                                  bursts=int(len(recent) == 4 and sum(recent) >= 8),
                                  ren_chances=int(streak >= 4), continued=int(streak >= 4 and lines > 0),
                                  pc=int(pc), cancelled=int(stats.get("cancel", 0)),
                                  deaths=int(stats.get("dead") == "true"),
                                  combo=int(stats["combo_bonus"]), locks=1, lines=lines, attack=int(stats["atk"]),
                                  sent=int(stats["send"]), t=int(t),
                                  tss=int(full and lines == 1), tsd=int(full and lines == 2),
                                  tst=int(full and lines == 3), t_full=int(full),
                                  t_mini_clear=int(mini), t_spin=int(full or mini),
                                  t_multi=int(full and lines >= 2),
                                  t_no_clear=int(t and not lines),
                                  tt=int(t and collision),
                                  tt_no_clear=int(t and collision and not lines),
                                  t_other_clear=int(t and lines > 0 and not full),
                                  t_pc=int(t and pc),
                                  singles=int(lines == 1),
                                  broken=int(chain and stats["b2b"] == "false"),
                                  bonus=int(stats["b2b_bonus"]), rise=int(stats["rise"]))
                    key = "low" if height <= 8 else "middle" if height <= 13 else "high"
                    if lines:
                        kind = "tsd" if full and lines == 2 else "quad" if lines == 4 else ""
                        record["quad"] = int(lines == 4)
                        record["ordinary"] = int(not kind and not full and not mini)
                        if last_clear and lock_index - last_clear[1] <= 4:
                            previous, _, origin = last_clear
                            if (previous, kind) in (("tsd", "quad"), ("quad", "tsd")):
                                for k in (origin, "all"):
                                    counts[k][f"{previous}_{kind}"] += 1
                        last_clear = kind, lock_index, key
                    idle_ts.append(key if t and not lines else None)
                    counts[key].update(record)
                    counts["all"].update(record)
                    chain = stats["b2b"] == "true"
                    streak = int(stats["streak"])
                    collision = stats.get("held") == "Some(T)" and stats.get("queue") == "[T,"
                    cols = stats["cols"]
                    height = max(int(cols[i:i+10], 16).bit_length() for i in range(0,100,10))
    all_locks = counts["all"]
    if all_locks["locks"]:
        for group in ("raw", "net"):
            for minimum in (20, 30):
                k = f"{group}_{minimum}"
                all_locks[k+"_per_game"] = round(all_locks[k]/all_locks["games"], 5)
                all_locks[k+"_per_1k"] = round(1000*all_locks[k]/all_locks["locks"], 5)
    for c in counts.values():
        for label, n, d in (("burst_rate","bursts","windows"),
                            ("sent_per_piece","sent","locks"),
                            ("continuation","continued","ren_chances"),
                            ("app","attack","locks"),("apl","attack","lines"),
                            ("tsd_share","tsd","t"),("single_rate","singles","locks"),
                            ("t_full_share","t_full","t"),("t_multi_share","t_multi","t"),
                            ("t_spin_share","t_spin","t"),
                            ("tsd_quad_4","tsd_quad","tsd"),
                            ("quad_tsd_4","quad_tsd","quad"),
                            ("t_no_clear_share","t_no_clear","t")):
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
