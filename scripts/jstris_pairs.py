"""Audit complete paired matches, including actual rises and the first divergent lock."""
import argparse
from collections import Counter
import csv
import json
from pathlib import Path
import subprocess

from bench import SCORE, paired_score
from compare import compare
from jstris_packets import RATES, summarize
from jstris_review import singles
from replay_clock import replay_clock, rotation_mask


def decision_snapshot(detail):
    # A packet sent by the other seat modifies pending/packets *after*
    # the choice. The lock result, queue, held piece and board do not.
    prefix, marker, rest = detail.partition(" pending=")
    if marker and " cols=" in rest:
        return prefix, rest.rsplit(" cols=", 1)[1]
    return detail


def difference(before, after):
    """Comparing decisions is meaningful only until the first disagreement."""
    turns = 0
    with before.open() as left, after.open() as right:
        # A candidate may add half turns to P1. The opponent, clock and
        # supply seed must still agree before we can compare input paths.
        a, b = next(left, ""), next(right, "")
        if (replay_clock(a) != replay_clock(b) or a.split()[1] != b.split()[1]
                or (rotation_mask(a) ^ rotation_mask(b)) & 2):
            raise ValueError("Unmatched replay seeds, clocks or opponent inputs")
        for a, b in zip(left, right, strict=True):
            if " | " not in a or a.startswith("end "):
                if a != b:
                    raise ValueError("Control and candidate have different clocks or results without a move change")
                continue
            t, x, y = a.split(" | ")[0].split()
            other_t, u, v = b.split(" | ")[0].split()
            turns += x != "-"
            if t != other_t or (x == "-") != (u == "-") or (y == "-") != (v == "-"):
                raise ValueError("Unmatched decision clocks")
            if a != b:
                if (x, y) == (u, v):
                    raise ValueError("The same prefix generated different referee snapshots")
                first, second = (line.rstrip().split(" | ")[1:] for line in (a, b))
                if len(first) != len(second):
                    raise ValueError("Unmatched referee snapshots")
                # One seat can shorten its path as the other changes
                # placement. Compare each side's decision independently.
                changed = [
                    old != new and (old[:1] != new[:1] or
                                    decision_snapshot(first[i]) != decision_snapshot(second[i]))
                    for i, (old, new) in enumerate(((x, u), (y, v)))
                ] if len(first) == 2 else [
                    old != new and (old[:1] != new[:1] or first != second)
                    for old, new in ((x, u), (y, v))
                ]
                if not any(changed):
                    if first != second:
                        raise ValueError("Equivalent paths produced different snapshots")
                    continue
                return dict(turn=turns, at_ms=int(t), before=[x, y], after=[u, v],
                            changed_p1=changed[0], changed_p2=changed[1])
    return None


def read(path):
    with (path / "games.csv").open(newline="") as stream:
        return {(int(g["pair"]), int(g["leg"])): g for g in csv.DictReader(stream)}


def paired_rates(scores, valid):
    """Bootstrap pairs of the two leg-level rates, not pooled piece counts."""
    result = {}
    rates = RATES.copy()
    if valid and "isolated" in scores[0][valid[0], 0]:
        rates.update(isolated_per_piece=("isolated", "locks"),
                     isolated_break_per_piece=("isolated_break", "locks"))
    for name, (num, den) in rates.items():
        changes = []
        for p in valid:
            if not all(m[p, k][den] for m in scores for k in (0, 1)):
                continue
            a, b = scores
            changes.append(sum(b[p,k][num] / b[p,k][den] - a[p,k][num] / a[p,k][den]
                               for k in (0, 1)) / 2)
        result[name] = paired_score(changes)
    return result


def label_singles(files, ledger, solver):
    """Reconstruct colors and exact due queues before classifying dry singles."""
    samples = []
    paths = list(files)
    for i in range(0, len(paths), 32):
        batch = paths[i:i+32]
        data = subprocess.check_output([solver.resolve(), "singles", *batch], text=True)
        for path, line in zip(batch, data.splitlines(), strict=True):
            row = json.loads(line)
            if Path(row["file"]) != path:
                raise ValueError("Mismatched singles replay")
            stats = ledger[path, 0]
            report = singles([row])[0]
            totals = report["totals"]
            if any(totals.get(k, 0) != stats[k] for k in ("locks", "dry", "sent", "singles", "attack")):
                raise ValueError("Singles labels disagree with packet audit")
            if report["isolated_per_piece"] is None and stats["locks"]:
                raise ValueError("Missing continuation labels")
            for field in ("isolated", "isolated_break"):
                stats[field] = totals.get(field, 0)
            samples.append(row)
    return singles(samples)


def audit(before, after, singles_solver=None):
    result = compare([before], [after])
    a, b = read(before), read(after)
    pairs = sorted({p for p, _ in a})
    valid = [p for p in pairs if all(g[p, k]["result"] in SCORE for g in (a, b) for k in (0, 1))]
    kept = [(p, k) for p in valid for k in (0, 1)]
    entries = []
    changes = []
    ledger = {}
    scores = []
    for tag, directory, rows in [("before", before, a), ("after", after, b)]:
        files = {key: directory / rows[key]["file"] for key in kept}
        result[tag]["packets"] = summarize(files.values(), ledger)
        if singles_solver is not None:
            result[tag]["singles"] = label_singles(files.values(), ledger, singles_solver)
        scores.append({key: ledger[path, 0] for key, path in files.items()})
    result["paired_rate_change"] = paired_rates(scores, valid)

    def balance(path):
        return ledger[path, 1]["rise"] - ledger[path, 0]["rise"]

    for p in valid:
        delta = 0
        for k in (0, 1):
            first, second = a[p, k], b[p, k]
            left, right = before / first["file"], after / second["file"]
            fork = difference(left, right)
            if fork is None:
                continue
            swing = balance(right) - balance(left)
            delta += swing
            entries.append(dict(pair=p, leg=k, file=first["file"], control=first["result"],
                                candidate=second["result"], score=SCORE[second["result"]] - SCORE[first["result"]],
                                rise_balance_delta=swing, **fork))
        changes.append(delta/2)
    entries.sort(key=lambda c: (c["score"], c["rise_balance_delta"], c["at_ms"]))
    result.update(changed_games=len(entries), first_changes=entries,
                  paired_rise_balance_change=paired_score(changes),
                  result_transitions=dict(Counter(a[key]["result"] + b[key]["result"] for key in kept)))
    return result


def probe_divergences(before, after, report, solver, output, span, samples):
    """Reopen only deterministic, one-sided differences of the same lab build."""
    old, new = (json.loads((p / "run.json").read_text()) for p in (before, after))
    if not old.get("lab_against") or old.get("lab_ms") or old.get("weights") or new.get("weights"):
        raise ValueError("Forking requires fixed-search lab games with standard weights")
    if old["sha256"][old["engine"]] != new["sha256"][new["engine"]]:
        raise ValueError("Use one frozen build")
    if not (1 <= span <= 360 and 0 <= samples <= 32):
        raise ValueError("Invalid branch settings")
    a, b = read(before), read(after)
    roster = {k: g for k, g in a.items() if all(
        r[k[0], leg]["result"] in SCORE for r in (a, b) for leg in (0, 1))}
    styles = [old["style"], old["lab_against"]]
    with output.open("x") as out:
        for c in report["first_changes"]:
            if not c["changed_p1"] or c["changed_p2"]:
                raise ValueError("Opponent changed at the fork")
            line = subprocess.check_output([solver.resolve(), "fork", old["style"], old["lab_against"],
                                            new["style"], str(span), str(samples), str(c["turn"]),
                                            before / c["file"]], text=True)
            data = json.loads(line)
            if len(data["cases"]) != 1 or data["cases"][0]["choices"][new["style"]]["action"] != c["after"][0]:
                raise ValueError(f"Failed to reproduce candidate move in {c['file']}")
            roster.pop((c["pair"], c["leg"]))
            data["match"] = c
            data["styles"] = styles
            print(json.dumps(data, separators=(",", ":")), file=out, flush=True)
        # Keep unchanged legs (and entire unchanged pairs) in the estimator.
        for g in roster.values():
            path = before / g["file"]
            with path.open() as replay:
                periods, phase = replay_clock(next(replay))
            data = dict(file=str(path), seed=int(g["seed"]), periods=[p / 1e6 for p in periods],
                        phase_ms=phase, styles=styles, sampling="supply-v2", mode=new["style"],
                        span=span, extra_samples=samples, cases=[], checked={}, match=None)
            print(json.dumps(data, separators=(",", ":")), file=out, flush=True)


if __name__ == "__main__":
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--before", required=True, type=Path)
    ap.add_argument("--after", required=True, type=Path)
    ap.add_argument("--solver", type=Path, help="Trusted local jstris example binary for rematches")
    ap.add_argument("--singles", action="store_true", help="Compare isolated singles with the verified solver")
    ap.add_argument("--forks", type=Path, help="New JSONL path for rematches")
    ap.add_argument("--span", type=int, default=10)
    ap.add_argument("--samples", type=int, default=2, help="Additional matched future samples")
    args = ap.parse_args()
    if bool(args.solver) != bool(args.forks or args.singles):
        ap.error("Use --solver together with --forks or --singles")
    report = audit(args.before, args.after, args.solver if args.singles else None)
    if args.forks:
        probe_divergences(args.before, args.after, report, args.solver, args.forks, args.span, args.samples)
    print(json.dumps(report, indent=2))
