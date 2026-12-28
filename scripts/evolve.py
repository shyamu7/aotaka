"""Paired Jstris tactics trials. Keep a frozen executable and all verified replays."""
import argparse
from collections import Counter
from concurrent.futures import ThreadPoolExecutor
import csv
import hashlib
import json
from pathlib import Path
import random
import shutil

import bench
import pressure

STEP = dict(stress_start=1, attack_room=1, dig_credit=5, ren_start=1,
            burst_credit=4, pc_timing=12, ren_priority=100, dig_priority=180)


def load(path):
    return json.loads(path.read_text())


def save(path, value):
    if path.exists():
        if load(path) != value:
            raise ValueError(f"Configuration or result changed: {path}")
    else:
        with path.open("x") as f:
            json.dump(value, f, sort_keys=True, indent=2)
            f.write("\n")
    return path


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def perturb(base, space, index, bias):
    rng = random.Random(82091 + index)
    plus, minus = base.copy(), base.copy()
    for key, step in STEP.items():
        default, lo, hi = space[key]
        center = base.get(key, default)
        sign = bias.get(key, rng.choice([-1, 1]))
        for child, direction in [(plus, sign), (minus, -sign)]:
            child[key] = max(lo, min(hi, center + direction * step))
    return plus, minus


def batch(root, folder, first, second, start, pairs, jobs, styles=("tactics","tactics")):
    folder.mkdir(parents=True, exist_ok=True)
    engine = root / "engine"
    save(folder / "inputs.json", dict(engine=digest(engine), p1=digest(first),
                                      p2=digest(second), start=start, pairs=pairs,
                                      **({"styles":list(styles)} if styles != ("tactics","tactics") else {})))

    def game(pair_leg):
        pair, leg = pair_leg
        seed = pair ^ (bench.SWAP if leg else 0)
        path = folder / f"{pair}-{leg}.tmr"
        if not path.exists():
            bench.invoke([engine, "--weights", first, "lab", *styles,
                          str(seed), path, second], 120)
        bench.invoke([engine, "replay", path], 120)
        with path.open() as stream:
            if int(stream.readline().split()[1]) != seed:
                raise ValueError(f"Wrong seed in {path}")
        stats = bench.parse_replay(path)
        if stats["result"] not in bench.SCORE:
            raise ValueError(f"Invalid result in {path}")
        return dict(pair=pair, leg=leg, seed=seed, file=path.name, **stats)

    with ThreadPoolExecutor(jobs) as pool:
        rows = list(pool.map(game, [(i, leg) for i in range(start, start+pairs) for leg in (0, 1)]))
    with (folder / "games.csv").open("w") as stream:
        out = csv.DictWriter(stream, fieldnames=rows[0])
        out.writeheader()
        out.writerows(rows)
    totals = bench.summarize(rows)
    for seat in (1, 2):
        totals[f"side{seat}"] = dict(pressure.study([folder], seat)["all"])
    save(folder / "summary.json", totals)
    print(folder, {k: totals[k] for k in "WLD"}, flush=True)
    return totals


def train(root, index, incumbent, bias, start, pairs, jobs):
    folder = root / f"r{index:02}"
    folder.mkdir(exist_ok=True)
    space = load(root / "space.json")
    p, m = perturb(load(incumbent), space, index, bias)
    plus, minus = save(folder / "plus.json", p), save(folder / "minus.json", m)
    return batch(root, folder / "train", plus, minus, start, pairs, jobs)


def advantage(stats):
    return (stats["W"] - stats["L"], stats["side1"]["sent"] - stats["side2"]["sent"])


def promote(stats):
    wins, sent = advantage(stats)
    return wins >= 4 and sent > 0


def validate(root, index, incumbent, start, pairs, jobs):
    folder = root / f"r{index:02}"
    training = load(folder / "train/summary.json")
    choice = "plus" if advantage(training) > (0, 0) else "minus"
    candidate = save(folder / "candidate.json", load(folder / f"{choice}.json"))
    stats = batch(root, folder / "validation", candidate, incumbent, start, pairs, jobs)
    winner = candidate if promote(stats) else incumbent
    champion = save(folder / "champion.json", load(winner))
    save(folder / "decision.json", dict(choice=choice, promoted=promote(stats),
                                         wins_delta=advantage(stats)[0], net_delta=advantage(stats)[1]))
    return champion


def feedback(records):
    counts = [Counter(), Counter()]
    trials = {}
    for result in records:
        for c, sample in zip(counts, result["counts"], strict=True):
            c.update(sample)
        for test in result["tests"]:
            c = trials.setdefault(test["kind"], Counter())
            a, b = test["alternative"], test["control"]
            # Prefer surviving the entire window, then net lines and less exposure.
            def score(s):
                return s["alive"], len(s["actions"]), s["sent"], -s["exposure"]
            c.update(n=1, better=int(score(a) > score(b)), worse=int(score(a) < score(b)),
                     rescued=int(a["alive"] and not b["alive"]),
                     lost=int(b["alive"] and not a["alive"]), sent_delta=a["sent"]-b["sent"])
    bias = {}
    for kind, keys in [("dig", {"dig_credit": 1, "stress_start": -1}),
                       ("ren", {"ren_priority": 1, "ren_start": -1}),
                       ("burst", {"burst_credit": 1}), ("pc", {"pc_timing": 1})]:
        c = trials.get(kind, Counter())
        diff = c["better"] - c["worse"]
        if c["n"] >= 5 and abs(diff) >= 3:
            bias.update({key: sign * (1 if diff > 0 else -1) for key, sign in keys.items()})
    return dict(counts=counts, trials=trials, bias=bias)


def audit(root, index, jobs):
    folder = root / f"r{index:02}"
    paths = sorted((folder / "train").glob("*.tmr"))
    with (folder / "train/games.csv").open() as stream:
        expected = {r["file"]: int(r["seed"]) for r in csv.DictReader(stream)}
    if set(expected) != {p.name for p in paths}:
        raise ValueError("Unexpected audit sample")

    def inspect(path):
        record = json.loads(bench.invoke([root / "audit", folder / "plus.json",
                                         folder / "minus.json", path], 120))
        if record["seed"] != expected[path.name]:
            raise ValueError(f"Wrong audit seed in {path}")
        return record

    raw = folder / "probes.json"
    if not raw.exists():
        with ThreadPoolExecutor(jobs) as pool:
            save(raw, list(pool.map(inspect, paths)))
    result = feedback(load(raw))
    save(folder / "audit.json", result)
    return result["bias"]


def iterate(root, rounds, pairs, start, jobs):
    incumbent = root / "v0.json"
    bias = {}
    for index in range(1, rounds + 1):
        train(root, index, incumbent, bias, start, pairs, jobs)
        bias = audit(root, index, jobs)
        incumbent = validate(root, index, incumbent, start+pairs, pairs, jobs)
        print(load(incumbent.with_name("decision.json")), "next probe", bias, flush=True)
        start += 2*pairs
    if load(incumbent) != load(root / "v0.json"):
        batch(root, root / "holdout", incumbent, root / "v0.json", start, pairs, jobs)


def league(root, rounds, pairs, start, jobs, rivals):
    """Match both mutations against the same frozen pool and supplies."""
    base = champion = root / "v0.json"
    space = load(root / "space.json")
    for index in range(1, rounds + 1):
        folder = root / f"r{index:02}"
        folder.mkdir(exist_ok=True)
        variants = perturb(load(champion), space, index, {})
        scores = Counter()
        for i, rival in enumerate(rivals):
            for tag, child in zip(("plus", "minus"), variants):
                profile = save(folder / f"{tag}.json", child)
                totals = batch(root, folder / tag / rival, profile, base,
                               start + i*pairs, pairs, jobs, ("coach", rival))
                wins, net = advantage(totals)
                scores[tag] += wins
                scores[tag+"_net"] += net
        start += len(rivals)*pairs
        tag = max(("plus","minus"), key=lambda t: (scores[t],scores[t+"_net"]))
        candidate = folder / f"{tag}.json"
        result = batch(root, folder / "validation", candidate, champion,
                       start, pairs, jobs, ("coach","coach"))
        if promote(result):
            champion = candidate
        champion = save(folder / "champion.json", load(champion))
        save(folder / "decision.json", dict(choice=tag, training=scores, promoted=promote(result)))
        start += pairs
    if load(champion) != load(base):
        batch(root, root / "holdout", champion, base, start, pairs, jobs, ("coach","coach"))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description="Explicit offline coach tournament, never auto-started")
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--engine", type=Path, default=Path("target/release/tetrisbot"))
    parser.add_argument("--rounds", type=int, required=True)
    parser.add_argument("--pairs", type=int, required=True)
    parser.add_argument("--start", type=int, required=True)
    parser.add_argument("--jobs", type=int, default=1)
    parser.add_argument("--rivals", choices=("bag","pc","tempo","tactics","nova","coach"),
                        nargs="+", default=["pc","tactics","nova"])
    args = parser.parse_args()
    end = args.start + ((len(args.rivals)+1)*args.rounds+1)*args.pairs
    if (min(args.rounds,args.pairs,args.jobs) < 1 or not 0 <= args.start < end <= 2**63
            or len(set(args.rivals)) != len(args.rivals)):
        parser.error("Use positive counts, unique rivals and nonnegative 63-bit seed ranges")
    args.out.mkdir(parents=True, exist_ok=True)
    if any(args.out.iterdir()) and not (args.out / "league.json").exists():
        parser.error("Supply an empty output directory or a matching coach run")
    engine = args.out / "engine"
    save(args.out / "league.json", dict(engine=digest(args.engine), rounds=args.rounds,
         pairs=args.pairs, start=args.start, rivals=args.rivals, steps=STEP))
    if not engine.exists():
        shutil.copy2(args.engine, engine)
    if digest(engine) != digest(args.engine):
        parser.error("Frozen engine mismatch")
    save(args.out / "v0.json", json.loads(bench.invoke([engine,"weights"],10)))
    save(args.out / "space.json", json.loads(bench.invoke([engine,"weights","tactics"],10)))
    league(args.out,args.rounds,args.pairs,args.start,args.jobs,args.rivals)
