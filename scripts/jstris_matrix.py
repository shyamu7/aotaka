"""Compare lab styles or timed TBP styles across independently seeded speeds."""
import argparse
from collections import Counter, defaultdict
import json
from pathlib import Path
import random

from bench import SCORE
from compare import read_runs
from jstris_packets import RATES, summarize
from jstris_pairs import label_singles


def stratified(groups):
    """Pairs within a speed share a distribution. Give every speed equal weight."""
    def average(samples):
        return sum(sum(values) / len(values) for values in samples) / len(groups)
    if not groups or not all(groups):
        raise ValueError("Missing observations in a speed group")
    result = dict(mean=round(average(groups), 6))
    if all(len(g) > 1 for g in groups):
        rng = random.Random(42)
        boot = sorted(average(rng.choices(g, k=len(g)) for g in groups) for _ in range(10_000))
        result["bootstrap95"] = [round(boot[i], 6) for i in (250, 9749)]
    return result


def paired_effects(strata, control, candidate):
    changes = defaultdict(list)
    for group in strata:
        a, b = group[control], group[candidate]
        if a.keys() != b.keys() or not a or any((p, 1-leg) not in a for p, leg in a):
            raise ValueError("Unmatched legs")
        for metric in next(iter(a.values())):
            pairs = []
            for p, leg in sorted(a):
                if leg == 0:
                    pairs.append(sum(b[p, k][metric] - a[p, k][metric] for k in (0, 1)) / 2)
            changes[metric].append(pairs)
    return {field: stratified(values) for field, values in changes.items()}


def collect(path, rows, solver):
    ledger, sources = {}, {}
    files = {key: path / item["file"] for key, item in rows.items()}
    packet = summarize(files.values(), ledger, sources)
    report = label_singles(files.values(), ledger, solver)[0]
    rates = {}
    for key, file in files.items():
        us, them = ledger[file, 0], ledger[file, 1]
        if not us["locks"] or not us["clears"] or not us["lines"]:
            raise ValueError(f"Undefined attack or clear rate in {file}")
        rates[key] = {name: us[n] / us[d] for name, (n, d) in RATES.items()}
        rates[key].update(score=SCORE[rows[key]["result"]], balance=them["rise"] - us["rise"],
                          isolated_per_piece=us["isolated"] / us["locks"])
        # Same P1 lock denominator even in asymmetric games. These signed
        # contributions sum to the gross sent and actually landed changes.
        for name, group in sources[file, 0].items():
            for metric in ("sent", "landed"):
                rates[key][f"{name}_{metric}_per_piece"] = group[metric] / us["locks"]
    totals = dict(results=Counter(g["result"] for g in rows.values()), sides=packet["sides"],
                  by_clear=packet["by_clear"], singles=report["totals"])
    return rates, totals


def settings(meta, clock, rows):
    if meta.get("weights") or meta.get("width") or meta.get("depth"):
        raise ValueError("Expected standard style settings")
    first = meta["pps"]
    second = meta.get("p2_pps") or first
    # The replay, not the manifest label, establishes the simulated clock.
    def nanos(rate):
        return int((1000.0 / rate) * 1_000_000 + .5)
    if clock != (nanos(first), nanos(second), 0):
        raise ValueError("Replay clock differs from the requested PPS")
    hashes = meta["sha256"]
    if enemy := meta.get("lab_against"):
        protocol, budget = "lab", meta.get("lab_ms")
        if meta.get("budget_ms") or hashes[meta["opponent"]] != hashes[meta["engine"]]:
            raise ValueError("Inconsistent lab opponent")
    else:
        protocol, budget = "timed", meta.get("budget_ms")
        enemy = hashes[meta["opponent"]]
        if (not budget or meta.get("lab_ms") or first != second
                or meta.get("tbp_bag") != "seven_bag"
                or any(row.get("tbp_bag") != "seven_bag" for row in rows.values())):
            raise ValueError("Expected timed TBP games with confirmed seven_bag")
    return hashes[meta["engine"]], meta["threads"], protocol, enemy, budget


def forfeits(group, allow):
    """Never turn a crashed engine, a timeout or an illegal record into a win."""
    excluded = []
    for style, (_, roster) in group.items():
        for (pair, leg), row in roster.items():
            if row["result"] in SCORE:
                continue
            if (not allow or row["result"] != "F" or row.get("reason") != "P2-forfeit"
                    or not row.get("file") or not row.get("replay_sha256")):
                raise ValueError(f"Invalid game for {style} at {pair}-{leg}")
            excluded.append(dict(pair=pair, leg=leg, style=style))
    return excluded


def matrix(paths, controls, solver, exclude_forfeits=False):
    # A single opponent, binary and budget. Speeds may vary but every
    # included style must see the same two legs of every pair at each speed.
    groups = defaultdict(dict)
    opponents = set()
    for path in paths:
        meta = json.loads((path / "run.json").read_text())
        rows, opponent = read_runs([path])
        if not rows:
            raise ValueError(f"Missing games in {path}")
        opponents.add(settings(meta, opponent[-1], rows))
        style = meta["style"]
        if style in groups[opponent]:
            raise ValueError(f"Duplicate {style} group in {path}")
        groups[opponent][style] = (path, rows)
    if len(opponents) != 1:
        raise ValueError("Use the same build, protocol, opponent, threads and time budget")
    engine, threads, protocol, enemy, budget = opponents.pop()
    styles = sorted(next(iter(groups.values())))
    if len(styles) < 2 or not set(controls).issubset(styles):
        raise ValueError("Missing baseline or comparison style")

    strata, tables, used = [], [], set()
    for group in groups.values():
        if sorted(group) != styles:
            raise ValueError("Unbalanced speeds or styles")
        rows = group[styles[0]][1]
        if any(roster.keys() != rows.keys() for _, roster in group.values()):
            raise ValueError("Unpaired rosters")
        seeds = {int(g["seed"]) for g in rows.values()}
        if used & seeds or len(seeds) != len(rows):
            raise ValueError("Reused supply seed")
        used.update(seeds)
        rejected = forfeits(group, exclude_forfeits and protocol == "timed")
        skipped = {e["pair"] for e in rejected}
        pairs = len(rows)//2 - len(skipped)
        if not pairs:
            raise ValueError("No complete matched pairs")
        scores, totals = {}, {}
        for style, (path, roster) in group.items():
            valid = {key: row for key, row in roster.items() if key[0] not in skipped}
            scores[style], totals[style] = collect(path, valid, solver)
            totals[style]["all_results"] = Counter(row["result"] for row in roster.values())
        meta = json.loads((group[styles[0]][0] / "run.json").read_text())
        tables.append(dict(pps=[meta["pps"], meta.get("p2_pps") or meta["pps"]],
                           start=meta["start"], pairs=pairs, forfeits=rejected, results=totals))
        strata.append(scores)
    effects = {base: {s: paired_effects(strata, base, s) for s in styles if s != base} for base in controls}
    matched = sum(group["pairs"] for group in tables)
    return dict(engine=engine, threads=threads, protocol=protocol, opponent=enemy, budget_ms=budget,
                pairs_per_style=matched, games=2*matched*len(styles),
                attempted_games=len(used)*len(styles), conditions=tables,
                candidate_minus_control=effects)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--solver", type=Path, required=True, help="Trusted local jstris example executable")
    parser.add_argument("--base", action="append", required=True, help="Control style, repeatable")
    parser.add_argument("--exclude-forfeits", action="store_true",
                        help="Timed TBP only. Exclude entire seed pairs with a P2 forfeit in any style")
    parser.add_argument("runs", nargs="+", type=Path, help="One bench.py folder per speed and style")
    args = parser.parse_args()
    print(json.dumps(matrix(args.runs, args.base, args.solver, args.exclude_forfeits), indent=2))
