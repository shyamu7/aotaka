"""Describe observed TETR.IO S1 placements, without simulating a different match.

Reads data.csv from the public n3koasakura release (also supports its ZIP).
No placement or preview data are fed to either planner. The local recomputation
keeps the recorded clears and spin labels and changes only the damage table.
"""
import argparse
from collections import Counter, defaultdict
import csv
import io
import json
from itertools import groupby
from pathlib import Path
import zipfile


COMBO = (0, 0, 1, 1, 1, 2, 2, 3, 3, 4, 4, 4, 5)
COLUMNS = ("game_id subframe won playfield x y r placed hold next cleared "
           "garbage_cleared attack t_spin btb combo immediate_garbage "
           "incoming_garbage rating glicko glicko_rd").split()


def rescore(lines, spin, pc, chain, streak):
    if not lines:
        return 0, chain, 0
    hard = lines == 4 or spin != 'N'
    base = 2 * lines if spin == 'F' else (0, 0, 1, 2, 4)[lines]
    damage = 10 if pc else base + int(hard and chain) + COMBO[min(streak, 12)]
    return damage, hard, streak + 1


def read_csv(path):
    if path.suffix == '.zip':
        with zipfile.ZipFile(path) as archive, archive.open("data.csv") as stream:
            yield from csv.reader(io.TextIOWrapper(stream, encoding="utf-8", newline=""))
    else:
        with path.open(encoding="utf-8", newline="") as stream:
            yield from csv.reader(stream)


def report(c):
    def div(a, b):
        return round(a/b, 6) if b else None
    n = c["locks"]
    return dict(counts=dict(c),
                local_table_app=div(c["local"], n),
                multi=div(c["tsd"]+c["tst"], c["t"]),
                full=div(c["tsd"]+c["tst"]+c["tss"], c["t"]),
                t_no_clear=div(c["t_no_clear"], c["t"]),
                quad_i=div(c["i_quad"], c["i"]),
                pc_per_100=div(100*c["pc"], n),
                rows_per_piece=div(c["lines"], n),
                b2b_per_100=div(100*c["repeat"], n),
                tsd_quad_4=div(c["tsd_quad"], c["tsd"]),
                quad_tsd_4=div(c["quad_tsd"], c["i_quad"]),
                low_quiet_with_due=div(c["low_accept"], c["low_due"]),
                high_quiet_with_due=div(c["high_accept"], c["high_due"]))


def complete_games(rows, rejected):
    """Reject a whole player-round when consecutive field areas cannot match.

    Once the prior lock has cleared its lines, each arriving single-hole row
    adds nine cells. Seven-bag history or unrevealed pieces are unnecessary.
    """
    seen = set()
    for game, entries in groupby(rows, key=lambda r: r[0]):
        if not game or game in seen:
            raise ValueError("Empty or interleaved game ID")
        seen.add(game)
        block = list(entries)
        if block[0][3]:
            rejected["partial"] += 1
        else:
            area = 0
            for row in block:
                occupied = len(row[3]) - row[3].count("N")
                surplus = occupied - area
                area = occupied + 4 - 10 * int(row[10])
                if surplus not in range(0, 73, 9) or area < 0:
                    rejected["area_mismatch"] += 1
                    break
            else:
                yield from block
                continue
        rejected["locks"] += len(block)


def profile(rows):
    if next(rows, []) != COLUMNS:
        raise ValueError("Unexpected data.csv columns")
    groups = defaultdict(Counter)
    rejected = Counter()
    game = None
    for row in complete_games(rows, rejected):
        (game_id, stamp, won, field, _, _, _, piece, _, _, cleared, dug,
         raw, spin, _, _, due, _, _, glicko, _) = row
        if game_id != game:
            game = game_id
            time = -1
            chain, streak = False, 0
            lock = 0
            last_clear = None
            cohorts = ["all", "won" if int(won) else "lost"]
            if float(glicko) >= 3500:
                cohorts.append("glicko_3500_plus")
            if float(glicko) >= 4000:
                cohorts.append("glicko_4000_plus")
        if int(stamp) < time:
            raise ValueError(f"Unordered placements in {game_id}")
        time = int(stamp)
        lock += 1
        n = int(cleared)
        if not 0 <= n <= 4 or spin not in ("N", "M", "F") or (
                spin != "N" and (piece != "T" or n > 3)) or (n == 4 and piece != "I"):
            raise ValueError(f"Unexpected clear in {game_id}")
        pc = n > 0 and len(field) - field.count("N") + 4 == n * 10
        last = chain
        local, chain, streak = rescore(n, spin, pc, chain, streak)
        # The source truncates only the empty suffix. A partial top row counts.
        height = (len(field) + 9) // 10
        ready = int(due) >= 4
        segment = "first20" if lock <= 20 else "after20"
        if n:
            kind = "tsd" if spin == "F" and n == 2 else "quad" if n == 4 else ""
            if last_clear and lock - last_clear[1] <= 4:
                if (last_clear[0], kind) in (("tsd", "quad"), ("quad", "tsd")):
                    for k in (*cohorts, last_clear[2]):
                        groups[k][f"{last_clear[0]}_{kind}"] += 1
            last_clear = kind, lock, segment
        for k in (*cohorts, segment):
            c = groups[k]
            c["locks"] += 1
            # Source attack can be nonzero on a non-clear, and PCs often
            # omit their bonus. Do not treat its sum as official S1 damage.
            if not n and int(raw):
                c["nonclear_attack_rows"] += 1
            if pc and int(raw) < 10:
                c["pc_under_ten"] += 1
            c["local"] += local
            if lock == 1 or k == "after20" and lock == 21:
                c["games"] += 1
            if lock in (10, 15, 20, 35):
                c[f"reached{lock}"] += 1
            if ready:
                if height <= 8:
                    c["low_due"] += 1
                    c["low_accept"] += n == 0
                elif height >= 14:
                    c["high_due"] += 1
                    c["high_accept"] += n == 0
            if piece == 'T':
                c["t"] += 1
                if n == 0:
                    c["t_no_clear"] += 1
                elif spin == "F":
                    c[("", "tss", "tsd", "tst")[n]] += 1
            elif piece == 'I':
                c["i"] += 1
                c["i_quad"] += n == 4
            if n:
                c["lines"] += n
                c["dug"] += int(dug)
                c["pc"] += pc
                c["repeat"] += chain and last
                c["long_combo"] += streak >= 4
                if pc and lock in (10, 15, 20, 35):
                    c[f"pc{lock}"] += 1
                if spin == "F" and n == 2 and lock <= 7:
                    c["early_double"] += 1
    return {"excluded": dict(rejected), **{key: report(c) for key, c in groups.items()}}


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("input", type=Path)
    print(json.dumps(profile(read_csv(parser.parse_args().input)), indent=2))
