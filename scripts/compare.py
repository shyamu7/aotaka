"""Compare frozen engines against the same opponent, matching complete seed pairs."""
import argparse
import csv
import json
from pathlib import Path

from bench import SCORE, SWAP, paired_score, parse_replay, summarize
from replay_clock import replay_clock, rotation_mask

HALF_TURN_STYLES = {"spin-180", "spin-180-gate", "spin-180-dig", "spin-180-cover"}


def read_runs(paths):
    rows = {}
    configs = set()
    for path in paths:
        meta = json.loads((path / "run.json").read_text())
        hashes = meta["sha256"]
        with (path / "games.csv").open(newline="") as file:
            games = list(csv.DictReader(file))
        if len(games) != meta["pairs"] * 2:
            raise ValueError(f"Incomplete run in {path}")
        # Matching requested PPS is insufficient: older builds rounded
        # every interval, whereas the current arena rounds event times.
        clocks = set()
        for game in games:
            if (game["result"] in SCORE or game["result"] == "F") and game.get("file"):
                replay = path / game["file"]
                observed = parse_replay(replay, int(game["seed"]))
                for key, value in observed.items():
                    if key.endswith("_app"):
                        continue
                    if game.get(key) not in (None, "", str(value)):
                        raise ValueError(f"{key} differs from replay in {replay}")
                with replay.open() as f:
                    header = next(f)
                    ns, phase = replay_clock(header)
                    mask = int(meta.get("style") in HALF_TURN_STYLES) | (int(meta.get("lab_against") in HALF_TURN_STYLES) << 1)
                    if rotation_mask(header) != mask:
                        raise ValueError(f"Rotation permissions differ from styles in {replay}")
                clocks.add((*ns, phase))
        if len(clocks) > 1:
            raise ValueError("Mixed replay clocks in one run")
        clock = next(iter(clocks), None)
        configs.add((hashes[meta["engine"]], hashes[meta["weights"]] if meta.get("weights") else None,
                     meta["width"], meta["depth"],
                     meta.get("style", "fixed"), meta.get("threads", 1),
                     (hashes.get(meta["opponent"], meta["opponent"]), meta.get("budget_ms"),
                      meta.get("pps", 2), meta.get("p2_pps") or meta.get("pps", 2),
                      meta.get("lab_ms"), meta.get("lab_against"), meta.get("tbp_bag"),
                      meta.get("threads", 1) if meta.get("lab_against") else None, clock)))
        for r in games:
            pair, leg = int(r["pair"]), int(r["leg"])
            if not meta["start"] <= pair < meta["start"] + meta["pairs"]:
                raise ValueError(f"Unexpected pair {pair}")
            if leg not in (0, 1) or int(r["seed"]) != pair ^ (leg * SWAP):
                raise ValueError(f"Invalid leg for {pair}")
            if (pair, leg) in rows:
                raise ValueError(f"Duplicate game {pair}/{leg}")
            if r["result"] in SCORE:
                for side in (1, 2):
                    for stat in ("locks", "attack", "sent", "tsd"):
                        key = f"p{side}_{stat}"
                        r[key] = int(r[key])
            rows[pair, leg] = r
    if len(configs) != 1:
        raise ValueError("Mixed engines, opponents or search parameters")
    return rows, configs.pop()[-1]


def compare(before, after):
    a, opponent = read_runs(before)
    b, other = read_runs(after)
    if opponent != other or a.keys() != b.keys():
        raise ValueError("Opponent settings, TBP randomizer or seed sets differ")
    pairs = sorted({p for p, _ in a})
    matched = [p for p in pairs if all(rows[p, leg]["result"] in SCORE
                                      for rows in (a, b) for leg in (0, 1))]
    if not matched:
        raise ValueError("No complete matched pairs")

    def score(rows, p):
        return sum(SCORE[rows[p, leg]["result"]] for leg in (0, 1)) / 2

    diff = [score(b, p) - score(a, p) for p in matched]
    return dict(total_pairs=len(pairs), excluded=len(pairs) - len(matched),
                paired_score_change=paired_score(diff),
                **{label: summarize([rows[p, leg] for p in matched for leg in (0, 1)])
                   for label, rows in (("before", a), ("after", b))})


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--before", nargs="+", type=Path, required=True)
    parser.add_argument("--after", nargs="+", type=Path, required=True)
    args = parser.parse_args()
    print(json.dumps(compare(args.before, args.after), indent=2))
