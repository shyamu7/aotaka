"""Fit an 8-lock attack value model on complete, synchronous local matches."""

import argparse
from pathlib import Path
import csv
import json
import numpy as np

from replay_clock import synchronized


def features(side):
    d = dict(x.split("=", 1) for x in side.split() if "=" in x)
    cols = [int(d["cols"][i : i + 10], 16) for i in range(0, 100, 10)]
    heights = [c.bit_length() for c in cols]
    return heights + [
        sum(heights) - sum(c.bit_count() for c in cols),
        sum(abs(a - b) for a, b in zip(heights, heights[1:])),
        int(d["b2b"] == "true"),
        min(int(d["streak"]), 12),
        int(d["held"] == "Some(T)"),
        int(d["held"] == "Some(I)"),
    ]


def samples(paths):
    for path in paths:
        with (path / "games.csv").open() as stream:
            for row in csv.DictReader(stream):
                if row["result"] not in ("W", "L", "D"):
                    continue
                lines = (path / row["file"]).read_text().splitlines()
                if not synchronized(lines[0]):
                    raise ValueError("requires synchronous logs")
                for seat in (1, 2):
                    sides = [line.split(" | ")[seat] for line in lines[1:-1]]
                    attacks = [int(s.split("atk=")[1].split()[0]) for s in sides]
                    death = "dead=true" in sides[-1]
                    for i, side in enumerate(sides[:-1]):
                        if i + 9 > len(sides) and not death:
                            break
                        value = sum(attacks[i + 1 : i + 9]) - 10 * int(
                            death and i + 9 >= len(sides)
                        )
                        yield int(row["pair"]), features(side), value


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("paths", type=Path, nargs="+")
    ap.add_argument("--out", type=Path, required=True)
    args = ap.parse_args()
    pairs, x, y = zip(*samples(args.paths))
    x, y = np.array(x, float), np.array(y, float)
    train = np.array(pairs) % 5 != 0
    if train.all() or not train.any():
        ap.error("Need training and validation seed pairs")
    avg, sd = x[train].mean(0), np.maximum(x[train].std(0), 0.1)
    x = (x - avg) / sd
    rng = np.random.default_rng(340)
    # A small tanh MLP. Fold normalization into the input for Rust inference.
    center = y[train].mean()
    a, b, c = rng.normal(0, 0.2, (16, 12)), np.zeros(12), rng.normal(0, 0.2, 12)
    for epoch in range(32):
        ids = rng.permutation(np.where(train)[0])
        for i in range(0, len(ids), 128):
            ix = ids[i : i + 128]
            h = np.tanh(x[ix] @ a + b)
            err = (h @ c + center - y[ix]) / len(ix)
            grad = (err[:, None] * c) * (1 - h * h)
            lr = 0.025 / (1 + epoch * 0.05)
            a -= lr * (x[ix].T @ grad)
            b -= lr * grad.sum(0)
            c -= lr * (h.T @ err)
    test = y[~train]
    pred = np.tanh(x[~train] @ a + b) @ c + center
    print(
        json.dumps(
            dict(
                train=int(train.sum()),
                validation=len(test),
                constant_mae=float(abs(test - center).mean()),
                mae=float(abs(test - pred).mean()),
            )
        )
    )
    model = dict(
        a=(a / sd[:, None]).tolist(),
        b=(b - (avg / sd) @ a).tolist(),
        c=c.tolist(),
        center=center,
    )
    with args.out.open("x") as f:
        json.dump(model, f, allow_nan=False, indent=2)
        f.write("\n")


if __name__ == "__main__":
    main()
