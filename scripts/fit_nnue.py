"""Fit a sparse, quantized board accumulator on verified synchronous games."""

import argparse
from pathlib import Path
import csv
import json
import numpy as np

from replay_clock import synchronized


def samples(paths, horizon=8):
    for path in paths:
        with (path / "games.csv").open() as stream:
            for row in csv.DictReader(stream):
                if row["result"] not in ("W", "L", "D"):
                    continue
                lines = (path / row["file"]).read_text().splitlines()
                if not synchronized(lines[0]):
                    raise ValueError("requires synchronous games")
                for side in (1, 2):
                    states = [
                        dict(
                            tok.split("=", 1)
                            for tok in l.split(" | ")[side].split()
                            if "=" in tok
                        )
                        for l in lines[1:-1]
                    ]
                    dead = states[-1]["dead"] == "true"
                    for i, s in enumerate(states[:-1]):
                        if i + 1 + horizon > len(states) and not dead:
                            break
                        target = sum(
                            int(v["send"]) + 0.5 * int(v["cancel"])
                            for v in states[i + 1 : i + 1 + horizon]
                        ) - 10 * int(dead and i + 1 + horizon >= len(states))
                        if horizon > 8:
                            # Long-range value includes defence, conversion and eventual result.
                            future = states[i + 1 : i + 1 + horizon]
                            target += 0.35 * sum(int(v["lines"]) for v in future if int(v["rise"]) == 0)
                            if row["result"] != "D":
                                target += 2 if (side == 1) == (row["result"] == "W") else -2
                        cells = b"".join(
                            int(s["cols"][j : j + 10], 16).to_bytes(5, "little")
                            for j in range(0, 100, 10)
                        )
                        extra = bytes(
                            [
                                s["b2b"] == "true",
                                s["held"] == "Some(I)",
                                s["held"] == "Some(T)",
                            ]
                            + [int(s["streak"]) > n for n in range(12)]
                        )
                        yield int(row["pair"]), cells, extra, target


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("paths", nargs="+", type=Path)
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--horizon", type=int, choices=range(8,31), default=8)
    args = parser.parse_args()
    pairs, cells, extra, y = zip(*samples(args.paths, args.horizon))
    board = np.unpackbits(
        np.frombuffer(b"".join(cells), np.uint8).reshape(-1, 50),
        axis=1,
        bitorder="little",
    )
    x = np.column_stack(
        (board, np.frombuffer(b"".join(extra), np.uint8).reshape(-1, 15))
    ).astype(np.float32)
    y = np.asarray(y, np.float32)
    train = np.asarray(pairs) % 5 != 0
    if train.all() or not train.any():
        parser.error("need both training and held-out pairs")
    rng = np.random.default_rng(717)
    center = y[train].mean()
    a = rng.normal(0, 0.04, (415, 16)).astype(np.float32)
    b = np.zeros(16, np.float32)
    c = rng.normal(0, 0.2, 16).astype(np.float32)
    for epoch in range(16):
        ids = rng.permutation(np.where(train)[0])
        for i in range(0, len(ids), 256):
            ix = ids[i : i + 256]
            xx = x[ix]
            h = np.tanh(xx @ a + b)
            delta = (h @ c + center - y[ix]) / len(ix)
            g = (delta[:, None] * c) * (1 - h * h)
            lr = 0.018 / (1 + epoch * 0.08)
            a -= lr * (xx.T @ g)
            b -= lr * g.sum(0)
            c -= lr * (h.T @ delta)
    a, b, c = [np.rint(v * 1024).astype(int) for v in (a, b, c)]
    pred = np.tanh((x[~train] @ a + b) / 1024) @ (c / 1024) + center
    print(
        dict(
            train=int(train.sum()),
            held=int((~train).sum()),
            baseline=float(abs(y[~train] - center).mean()),
            mae=float(abs(y[~train] - pred).mean()),
        )
    )
    with args.out.open("x") as out:
        json.dump(
            dict(a=a.tolist(), b=b.tolist(), c=c.tolist(), center=float(center)),
            out,
            separators=(",", ":"),
        )
        out.write("\n")


if __name__ == "__main__":
    main()
