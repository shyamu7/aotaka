"""Paired evolutionary search against the incumbent. No changes to engine defaults."""
import argparse
from concurrent.futures import ThreadPoolExecutor
import hashlib
import json
from pathlib import Path
import random

from bench import SWAP, invoke, paired_score


def save(path, data):
    path.write_text(json.dumps(data, indent=2, sort_keys=True) + "\n")
    return path


def mutate(parent, base, rng, scale):
    # Matched positive and negative perturbations in log space.
    delta = {k: rng.choice((-1, 1)) * rng.uniform(.5, 1) * scale for k in sorted(base)}
    for sign in (1, -1):
        yield {k: max(base[k] // 2, min(base[k] * 2, round(parent[k] * 2**(sign * d))))
               for k, d in delta.items()}


def match(engine, challenger, champion, seed):
    result = invoke([engine, "selfplay", str(seed), challenger, champion], 30)
    winner = result.split()[0].removeprefix("winner=")
    return {"P1": 1, "P2": 0, "draw-limit": .5, "draw-double": .5}[winner]


def tournament(pool, engine, challengers, champion, start, pairs):
    seeds = [n ^ swap for n in range(start, start + pairs) for swap in (0, SWAP)]
    tasks = [[pool.submit(match, engine, c, champion, s) for s in seeds] for c in challengers]
    results = []
    for candidate, games in zip(challengers, tasks):
        scores = [game.result() for game in games]
        results.append(dict(candidate=candidate.name, scores=scores,
                            mean=sum(scores)/len(scores)))
    return results


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--engine", type=Path, default=Path("target/release/tetrisbot"))
    ap.add_argument("--out", type=Path, required=True)
    ap.add_argument("--jobs", type=int, default=4)
    ap.add_argument("--seed", type=int, default=73)
    ap.add_argument("--start", type=int, default=32000)
    ap.add_argument("--rounds", type=int, default=3)
    ap.add_argument("--directions", type=int, default=3)
    ap.add_argument("--pairs", type=int, default=8)
    ap.add_argument("--validation", type=int, default=32)
    args = ap.parse_args()
    if min(args.jobs, args.rounds, args.directions, args.pairs, args.validation) < 1:
        ap.error("Counts must be positive")
    if not 0 <= args.start <= 2**63 - args.rounds * args.pairs - args.validation:
        ap.error("Seed range must fit in 63 bits")
    engine = args.engine.resolve(strict=True)
    out = args.out
    out.mkdir(parents=True, exist_ok=False)
    base = json.loads(invoke([engine, "weights"], 10))
    initial = champion = save(out / "base.json", base)
    save(out / "run.json", dict(vars(args), engine=str(engine), out=str(out),
                                sha256=hashlib.sha256(engine.read_bytes()).hexdigest()))
    rng = random.Random(args.seed)
    start = args.start
    with ThreadPoolExecutor(args.jobs) as pool:
        for i in range(args.rounds):
            parent = json.loads(champion.read_text())
            candidates = []
            for _ in range(args.directions):
                for profile in mutate(parent, base, rng, .45 * .8**i):
                    candidates.append(save(out / f"r{i}-{len(candidates)}.json", profile))
            results = tournament(pool, engine, candidates, champion, start, args.pairs)
            best = max(results, key=lambda r: r["mean"])
            previous = champion
            # The incumbent scores 50% against itself under swapped supplies.
            if best["mean"] > .5:
                champion = out / best["candidate"]
            save(out / f"round-{i}.json", dict(start=start, incumbent=previous.name,
                 candidates=results, selected=champion.name))
            print(i, champion.name, best["mean"], flush=True)
            start += args.pairs
        candidate = save(out / "candidate.json", json.loads(champion.read_text()))
        result, = tournament(pool, engine, [candidate], initial, start, args.validation)
        scores = result["scores"]
        result.update(start=start, selected=champion.name,
                      paired=paired_score([(x+y)/2 for x, y in zip(scores[::2], scores[1::2])]))
        save(out / "validation.json", result)
        print(result["paired"])


if __name__ == "__main__":
    main()
