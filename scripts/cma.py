"""Full covariance CMA-ES on swapped, paired self-play against a frozen reference."""

from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
import argparse
import json
import numpy as np

from bench import invoke, paired_score
from tune import save, tournament


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--engine", type=Path, default=Path("target/release/tetrisbot"))
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--start", type=int, default=151000)
    parser.add_argument("--seed", type=int, default=219)
    parser.add_argument("--jobs", type=int, default=4)
    parser.add_argument("--rounds", type=int, default=4)
    parser.add_argument("--pairs", type=int, default=6)
    parser.add_argument("--validation", type=int, default=32)
    args = parser.parse_args()
    if min(args.jobs, args.pairs, args.rounds, args.validation) < 1:
        parser.error("positive counts required")
    out, engine = args.out, args.engine.resolve(strict=True)
    out.mkdir(parents=True, exist_ok=False)
    base = json.loads(invoke([engine, "weights"], 10))
    ref = save(out / "base.json", base)
    save(out / "run.json", vars(args) | dict(engine=str(engine), out=str(out)))
    keys = sorted(base)
    n = len(keys)
    rng = np.random.default_rng(args.seed)
    pop = 4 + int(3 * np.log(n))
    mu = pop // 2
    weights = np.log(mu + 0.5) - np.log(np.arange(1, mu + 1))
    weights /= sum(weights)
    eff = 1 / (weights @ weights)
    cc = (4 + eff / n) / (n + 4 + 2 * eff / n)
    cs = (eff + 2) / (n + eff + 5)
    c1 = 2 / ((n + 1.3) ** 2 + eff)
    cmu = min(1 - c1, 2 * (eff - 2 + 1 / eff) / ((n + 2) ** 2 + eff))
    damps = 1 + 2 * max(0, np.sqrt((eff - 1) / (n + 1)) - 1) + cs
    chi = np.sqrt(n) * (1 - 1 / (4 * n) + 1 / (21 * n * n))
    sigma, cov = 0.2, np.eye(n)
    mean, pc, ps = np.zeros((3, n))
    start = args.start

    def profile(x):
        return {k: int(round(base[k] * 2**v)) for k, v in zip(keys, np.clip(x, -1, 1))}

    with ThreadPoolExecutor(args.jobs) as pool:
        for gen in range(args.rounds):
            values, basis = np.linalg.eigh(cov)
            scale = np.sqrt(np.maximum(values, 1e-12))
            y = (rng.standard_normal((pop, n)) * scale) @ basis.T
            paths = [
                save(out / f"g{gen}-{i}.json", profile(mean + sigma * v))
                for i, v in enumerate(y)
            ]
            result = tournament(pool, engine, paths, ref, start, args.pairs)
            save(out / f"g{gen}.json", result)
            start += args.pairs
            elite = y[np.argsort([-r["mean"] for r in result])[:mu]]
            step = weights @ elite
            mean += sigma * step
            ps = (1 - cs) * ps + np.sqrt(cs * (2 - cs) * eff) * (
                basis @ ((basis.T @ step) / scale)
            )
            norm = np.linalg.norm(ps)
            good = norm / np.sqrt(1 - (1 - cs) ** (2 * (gen + 1))) / chi < 1.4 + 2 / (
                n + 1
            )
            pc = (1 - cc) * pc + good * np.sqrt(cc * (2 - cc) * eff) * step
            cov = (
                (1 - c1 - cmu + c1 * (not good) * cc * (2 - cc)) * cov
                + c1 * np.outer(pc, pc)
                + cmu * (elite.T * weights) @ elite
            )
            sigma *= np.exp(cs / damps * (norm / chi - 1))
            print(gen, max(r["mean"] for r in result), sigma, flush=True)
        candidate = save(out / "candidate.json", profile(mean))
        (r,) = tournament(pool, engine, [candidate], ref, start, args.validation)
        scores = r["scores"]
        r["paired"] = paired_score(
            [(a + b) / 2 for a, b in zip(scores[::2], scores[1::2])]
        )
        save(out / "validation.json", r)
        print(r["paired"])


if __name__ == "__main__":
    main()
