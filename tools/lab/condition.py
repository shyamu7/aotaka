"""Fit four integer opponent weights to labelled candidate pairs, without playing games."""
import argparse
from hashlib import sha256
import json
from pathlib import Path

from . import ENGINE
from .optimize import CONDITIONS, _check, _initial, _overrides, _run


def _integer(value, lo, hi):
    return type(value) is int and lo <= value <= hi


def score(row, strength, weights):
    # Rust signed division truncates toward zero, even for negative products.
    product = strength * sum(w * x for w, x in zip(weights, row["basis"], strict=True))
    delta = abs(product) // 10_000
    return row["base"] + (-delta if product < 0 else delta)


def validate(row, strength, weights):
    _check(isinstance(row, dict) and isinstance(row.get("input"), str) and row["input"]
           and isinstance(row.get("basis"), list) and len(row["basis"]) == 4
           and all(_integer(n, -(2**31), 2**31 - 1) for n in row["basis"])
           and all(_integer(row.get(k), -(2**63), 2**63 - 1) for k in ("base", "delta", "score")),
           "候选行或特征无效")
    _check(score(row, strength, weights) == row["score"] == row["base"] + row["delta"],
           "无法按原权重复算候选得分")


def _validated_pair(item, strength, weights):
    data = item["conditioning"]
    _check(isinstance(data, dict) and data.get("active") is True
           and _integer(data.get("strength"), 1, 100) and data["strength"] == strength
           and isinstance(data.get("weights"), list)
           and all(_integer(v, 0, 100) for v in data["weights"])
           and tuple(data["weights"]) == weights, "缺少有效公开观测或权重不符")
    rows = data["rows"]
    ids = item["preferred"], item["alternative"]
    _check(isinstance(rows, list) and all(_integer(k, 0, len(rows)-1) for k in ids)
           and ids[0] != ids[1], "候选下标无效")
    a, b = (rows[k] for k in ids)
    for row in (a, b):
        validate(row, strength, weights)
    _check(a["input"] != b["input"], "两行必须有不同的首手指令")
    return a, b


def read_pairs(lines, digest, strength, weights):
    pairs = {"train": [], "holdout": []}
    groups, seen = {}, {}
    for i, line in enumerate(lines, 1):
        try:
            item = json.loads(line)
            _check(isinstance(item, dict) and item.get("digest") == digest and item.get("seat") == "left",
                   "配置摘要或席位不符")
            group, split = item["group"], item["split"]
            _check(isinstance(group, str) and group.strip() and split in pairs, "缺少分组或数据划分")
            _check(groups.setdefault(group, split) == split, "同组样本不能跨训练集和留出集")
            a, b = _validated_pair(item, strength, weights)
            # Identical evidence cannot be relabelled under another split.
            key = tuple(sorted((r["input"], r["base"], tuple(r["basis"])) for r in (a, b)))
            _check(seen.setdefault(key, split) == split, "同一候选对出现在两个集合")
            pairs[split].append((a, b))
        except (ValueError, TypeError, KeyError) as exc:
            raise ValueError(f"第 {i} 行无效，{exc}") from exc
    _check(all(pairs.values()), "需要独立的训练集和留出集")
    return pairs


def metrics(pairs, strength, weights):
    gaps = [score(a, strength, weights) - score(b, strength, weights) for a, b in pairs]
    return dict(pairs=len(gaps), correct=sum(g > 0 for g in gaps), ties=gaps.count(0),
                loss=sum(max(0, 1 - g) for g in gaps))


def fit(train, strength, initial):
    """Bounded coordinate search. A tie retains the smaller move from the template."""
    def objective(ws):
        loss = metrics(train, strength, ws)["loss"]
        distance = sum(abs(x-y) for x, y in zip(initial, ws, strict=True))
        return loss, distance
    current = initial
    for _ in range(8):
        before = current
        for index in range(len(current)):
            proposals = (current[:index] + (i,) + current[index+1:] for i in range(101))
            current = min((current, *proposals), key=objective)
        if current == before:
            break
    return current


def run(engine, match, labels, out):
    options = ["config", "--match-config", match]
    cfg = json.loads(_run(engine, *options))
    strength = _initial(cfg, "decision.conditioning")
    initial = tuple(_initial(cfg, "decision." + name) for name in CONDITIONS)
    raw = labels.read_bytes()
    pairs = read_pairs(raw.splitlines(), cfg["digest"], strength, initial)
    result = fit(pairs["train"], strength, initial)
    overrides = dict(zip(("left.decision." + k for k in CONDITIONS), result, strict=True))
    flags = _overrides(overrides)
    candidate = json.loads(_run(engine, *options, *flags))
    expected = json.loads(json.dumps(cfg["left"]))
    defaults = cfg["capabilities"]["decision_defaults"]
    for key, value in zip(CONDITIONS, result, strict=True):
        if value == defaults[key]:
            expected["decision"].pop(key, None)
        else:
            expected["decision"][key] = value
    _check(candidate["left"] == expected and all(candidate[k] == cfg[k] for k in
            ("right", "game", "limits", "assets", "resources", "build")), "模板或非目标字段变化")
    frozen = _run(engine, *options, *flags, "--expect-config", candidate["digest"], "--export", "match")
    report = dict(source=cfg["digest"], candidate=candidate["digest"], overrides=overrides,
                  labels_sha256=sha256(raw).hexdigest(), strength=strength, initial=initial,
                  metrics={key: dict(before=metrics(rows, strength, initial),
                                     after=metrics(rows, strength, result)) for key, rows in pairs.items()})
    out.mkdir(parents=True, exist_ok=False)
    path = out / "candidate.toml"
    path.write_text(frozen)
    _run(engine, "config", "--match-config", path, "--expect-config", candidate["digest"])
    (out / "fit.json").write_text(json.dumps(report, indent=2) + "\n")
    return report


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--engine", type=Path, default=ENGINE)
    parser.add_argument("--match-config", type=Path, required=True)
    parser.add_argument("--labels", type=Path, required=True)
    parser.add_argument("--out", type=Path, required=True)
    args = parser.parse_args()
    try:
        print(json.dumps(run(args.engine, args.match_config, args.labels, args.out), indent=2))
    except (ValueError, OSError) as exc:
        parser.error(str(exc))


if __name__ == "__main__":
    main()
