"""Aggregate verified v18 TETRA LEAGUE Season 1 replays by historical rank.

Usage: python3 -B scripts/s1_league.py leaderboard.json path/to/x
Accepts the June data.users snapshot or the final data.entries leaderboard.
Join on participant IDs, since people rename and board order can change.
Do not export IDs, input events or any queue data.
"""
import argparse
from collections import Counter, defaultdict
import json
from pathlib import Path
import statistics

from spikes import Spikes

OPTIONS = dict(version=18, b2bchaining=True, combotable="multiplier",
               spinbonuses="T-spins", kickset="SRS+", allow180=True,
               nextcount=5, garbagecap=8, garbageblocking="combo blocking",
               passthrough="zero", bagtype="7-bag", allclears=True,
               garbagemultiplier=1, garbagemargin=10800, garbageincrease=0.008)
CLEARS = ("singles", "doubles", "triples", "quads", "tspinsingles", "tspindoubles",
          "tspintriples", "minitspinsingles", "minitspindoubles", "allclear")
LINES = (1, 2, 3, 4, 1, 2, 3, 1, 2, 0)


def roster(data):
    if "entries" in data:
        users = sorted(data["entries"], key=lambda u: u["placement"])[:50]
        if any(u["season"] != "1" or u["placement"] != i for i, u in enumerate(users, 1)):
            raise ValueError("Expected the first page of the S1 ranking")
    else:
        users = data["users"][:50]
    names = {u["_id"]: u["username"] for u in users}
    if len(names) != len(users) or not names:
        raise ValueError("Invalid leaderboard")
    return names


def net_packets(game):
    """Read original interaction frames from the receiving side, not ACKs."""
    sent = defaultdict(list)
    for replay in game["replays"]:
        for event in replay["events"]:
            if event["type"] != "ige":
                continue
            msg = event["data"]["data"]
            if msg["type"] == "interaction" and msg["data"]["type"] == "garbage":
                packet = msg["data"]
                sent[packet["username"]].append((msg["frame"], packet["amt"], packet["iid"]))
    return sent


def spikes(packets, total):
    # A replay can stop with packets in flight. Do not invent missing times.
    if sum(n for _, n, _ in packets) != total or len({iid for _, _, iid in packets}) != len(packets):
        return {}
    counts = Counter(packet_complete=1)
    tracker = Spikes("net", 60)
    for frame, amount, _ in packets:
        tracker.add(frame, amount, counts)
    return counts


def opening(events, packets, locks):
    """Estimate the timing of *net* attacks in a comparable 20-lock window."""
    if locks < 20:
        return {}
    drops = [e["frame"] for e in events if e["type"] == "keydown"
             and e["data"]["key"] == "hardDrop"]
    # Auto locks, duplicate taps and ambiguous frames make the mapping unsafe.
    if len(drops) != locks or any(a >= b for a, b in zip(drops, drops[1:])):
        return {}
    indices = {f: i for i, f in enumerate(drops, 1)}
    if any(f not in indices for f, _, _ in packets):
        return {}
    out = dict(opening_complete=1)
    for limit in (6, 7, 10, 14, 20):
        lines = sum(n for f, n, _ in packets if indices[f] <= limit)
        out[f"net_by_{limit}"] = lines
        out[f"sent_by_{limit}"] = int(lines > 0)
    return out


def placed_ts(initial, export):
    """Estimate the locked T count from the public end position of a fresh 7-bag game."""
    # A blocked spawn may still show the previous active piece. Keep these
    # games in the attack totals, but do not use their final previews.
    if (not initial or export.get("gameoverreason") not in (None, "garbagesmash")
            or initial.get("stats", {}).get("piecesplaced") != 0
            or initial["options"].get("infinite_hold") is not False
            or initial.get("game", {}).get("hold", {}).get("piece", "missing") is not None):
        return None
    game = export.get("game", {})
    active = game.get("falling", {}).get("type")
    reserve = game.get("hold", {})
    held, swapped = reserve.get("piece"), reserve.get("locked")
    stats = export["stats"]
    n, holds = stats["piecesplaced"], stats.get("holds")
    if (not n or not isinstance(holds, int) or holds < 0 or not isinstance(swapped, bool)
            or (held is None) != (holds == 0) or swapped and not holds):
        return None
    # On first use Hold draws a new active piece. On a later swap the
    # newest draw is in Hold and the old reserve is on the field.
    if swapped and holds > 1:
        held, active = active, held
    # Read only the five visible previews, even in a longer export.
    visible = [active, *game.get("bag", [])[:5]]
    pieces = set("ijlostz")
    if len(visible) != 6 or not pieces.issuperset(visible) or held is not None and held not in pieces:
        return None
    bags, used = divmod(n + int(held is not None), 7)
    tail, following = visible[:7-used], visible[7-used:]
    if len(set(tail)) != len(tail) or len(set(following)) != len(following):
        return None
    # The consumed portion of the incomplete bag is the complement
    # of its visible suffix. With used == 0 the current bag is fresh.
    counts = {p: bags + int(used > 0 and p not in tail) - int(held == p) for p in pieces}
    if min(counts.values()) < 0 or sum(counts.values()) != n:
        return None
    return counts["t"]


def rounds(record):
    if (record["gametype"] != "league" or not record["verified"]
            or record["ts"] >= "2024-08-02"):
        raise ValueError("Not a verified S1 league replay")
    totals = {e["id"]: e["piecesplaced"] for e in record["endcontext"]}
    if len(totals) != 2 or len(record["endcontext"]) != 2 or not record["data"]:
        raise ValueError("Expected two players and at least one round")
    observed = Counter()
    rows = []
    for i, game in enumerate(record["data"], 1):
        board = {p["username"]: p for p in game["board"]}
        if len(board) != 2 or len(game["board"]) != 2:
            raise ValueError("Ambiguous round participants")
        players = set()
        sent = net_packets(game)
        for replay in game["replays"]:
            events = replay["events"]
            # The ending options include the *current* garbage multiplier.
            # Check the frame-zero settings so overtime games remain in sample.
            initial = next((e["data"] for e in events if e["type"] == "full" and e["frame"] == 0), None)
            opts = initial["options"] if initial else None
            export = events[-1]["data"]["export"]
            stats = export["stats"]
            if not opts and not stats["piecesplaced"] and len(events) == 1:
                # An abandoned round may contain just an end event.
                opts = export["options"]
            if not opts or opts["username"] != export["options"]["username"]:
                raise ValueError("Missing or mismatched initial state")
            participant = board[opts["username"]]
            pid = participant["id"]
            if pid not in totals or pid in players:
                raise ValueError("Ambiguous player")
            players.add(pid)
            if any(opts.get(k) != v for k, v in OPTIONS.items()):
                raise ValueError("Incompatible settings")
            n = stats["piecesplaced"]
            observed[pid] += n
            garbage = stats["garbage"]
            clears = {k: stats["clears"][k] for k in CLEARS}
            if sum(clears[k]*lines for k, lines in zip(CLEARS, LINES)) != stats["lines"]:
                raise ValueError("Line totals disagree")
            ts = placed_ts(initial, export)
            usage = {}
            if ts is not None and sum(clears[k] for k in CLEARS[4:9]) <= ts:
                multi = clears["tspindoubles"] + clears["tspintriples"]
                usage = dict(t_complete=1, t=ts, t_multi=multi, t_full=multi+clears["tspinsingles"])
            packets = sent[opts["username"]]
            timing = spikes(packets, garbage["sent"])
            if timing:
                timing.update(opening(events, packets, n))
            rows.append((pid, dict(round=i, won=participant["success"], locks=n,
                                   overtime=export["options"]["garbagemultiplier"] > 1,
                                   raw=garbage["attack"], sent=garbage["sent"],
                                   dug=garbage["cleared"], lines=stats["lines"],
                                   topbtb=stats["topbtb"], topcombo=stats["topcombo"],
                                   **clears, **usage, **timing)))
        if players != set(totals):
            raise ValueError("Missing player")
    if observed != totals:
        raise ValueError("Lock totals disagree")
    return rows


def metrics(rows):
    sums = Counter()
    for r in rows:
        sums.update(r)
    n = sums["locks"]
    if not n:
        return None
    ordinary = sum(sums[k] for k in CLEARS[:3])
    complete = [r for r in rows if r.get("packet_complete")]
    sample = sums["opening_complete"]
    opening_stats = {
        limit: dict(sent=sums[f"sent_by_{limit}"], lines=sums[f"net_by_{limit}"])
        for limit in (6, 7, 10, 14, 20)
    }
    def peak(key):
        return max((r.get(key, 0) for r in complete), default=None)
    return dict(rounds=len(rows), locks=n, raw=sums["raw"], sent=sums["sent"],
                overtime=sums["overtime"],
                t_complete=sums["t_complete"], t=sums["t"],
                t_multi=sums["t_multi"], t_full=sums["t_full"],
                t_multi_share=round(sums["t_multi"]/sums["t"], 6) if sums["t"] else None,
                t_full_share=round(sums["t_full"]/sums["t"], 6) if sums["t"] else None,
                packet_complete=len(complete),
                opening_complete=sample, openings=opening_stats,
                packet_locks=sum(r["locks"] for r in complete),
                net_20=sums["net_20"], net_30=sums["net_30"],
                net_peak=peak("net_peak"), net_one_second=peak("net_one_second"),
                app=round(sums["raw"]/n, 6), net=round(sums["sent"]/n, 6),
                tss100=round(100*sums["tspinsingles"]/n, 4),
                tsd100=round(100*sums["tspindoubles"]/n, 4),
                tst100=round(100*sums["tspintriples"]/n, 4),
                quad100=round(100*sums["quads"]/n, 4),
                pc100=round(100*sums["allclear"]/n, 4),
                ordinary100=round(100*ordinary/n, 4),
                dug100=round(100*sums["dug"]/n, 4),
                lines100=round(100*sums["lines"]/n, 4),
                median_top_btb=statistics.median(r["topbtb"] for r in rows),
                median_top_combo=statistics.median(r["topcombo"] for r in rows))


def summarize(names, paths):
    by_player = defaultdict(list)
    series = Counter()
    skipped = Counter()
    seen = set()
    for path in paths:
        try:
            record = json.loads(path.read_bytes())
            rid = record["_id"]
            if not isinstance(rid, str) or not rid:
                raise ValueError("Invalid replay ID")
            if rid in seen:
                skipped["duplicate"] += 1
                continue
            players = {e["id"] for e in record["endcontext"]}.intersection(names)
            if not players:
                continue
            entries = rounds(record)
        except (KeyError, IndexError, TypeError, ValueError) as error:
            skipped[str(error)] += 1
            continue
        seen.add(rid)
        for pid, row in entries:
            if pid not in players:
                continue
            if row["locks"] > 0:
                by_player[pid].append(row)
            else:
                skipped["zero_lock_sides"] += 1
        series.update({pid for pid, row in entries if pid in players and row["locks"]})
    return dict(unique=len(seen), skipped=skipped,
                all=metrics([row for rows in by_player.values() for row in rows]),
                ranking=[dict(rank=i, name=name, matches=series[pid], stats=metrics(by_player[pid]))
                         for i, (pid, name) in enumerate(names.items(), 1)])


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("ranking", type=Path)
    parser.add_argument("directory", type=Path)
    args = parser.parse_args()
    names = roster(json.loads(args.ranking.read_text())["data"])
    print(json.dumps(summarize(names, sorted(args.directory.glob("*.ttrm"))), indent=2))
