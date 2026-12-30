"""Offline analysis of rejudged, dual-seat matches. No game engine consumes labels."""
import argparse
from collections import Counter
import csv
import json
import math
import os
from pathlib import Path
import subprocess
import sys
import tempfile

from . import Lab, digest, encode, matches
from .samples import SEATS, _check, _rows


def record(lab, profile, seeds):
    """Use the same resolved match and immutable archive as the research UI."""
    config = matches.resolve(lab, ["--match-config", str(matches.source(lab.matches, profile))])
    request = dict(game=matches.GAMES[config["game"]["rules"]], profile=profile,
                   revision=matches.revision(digest(lab.engine.read_bytes()), config),
                   digest=config["digest"], overrides={})
    _check(all("force" not in config[s]["tactics"].values() for s in SEATS), "不能采集强制战术")
    _check(len(set(seeds)) == len(seeds) and all(0 <= n <= 2147483647 for n in seeds), "请提供不同的有效种子")
    _check(len(seeds) == 1 or not os.environ.get("AOTAKA_DEBUG_LOG"), "一份调试日志只能记录一局")
    # CLI process only. The server never changes its environment.
    old = os.environ.get("AOTAKA_TRAINING_TRACE")
    try:
        os.environ["AOTAKA_TRAINING_TRACE"] = "1"
        for seed in seeds:
            run = lab.match(dict(request, seed=seed), run=True)["run"]
            print(json.dumps(run, ensure_ascii=False), flush=True)
    finally:
        if old is None:
            os.environ.pop("AOTAKA_TRAINING_TRACE", None)
        else:
            os.environ["AOTAKA_TRAINING_TRACE"] = old


def games(lab, ids):
    binary = digest(lab.engine.read_bytes())
    seen = set()
    rules = None
    for key in ids:
        rows = list(_rows(lab, key, binary, training=True))
        _check(rows and all(any(r["seat"] == s for r in rows) for s in SEATS), "需要双方均已落锁的对局")
        rules = rules or rows[0]["rules"]
        _check(rows[0]["rules"] == rules, "请按规则分别处理")
        meta = lab.metadata(key)
        identity = (meta["run"]["seed"], rows[0]["source"]["config_digest"])
        _check(identity not in seen, "同配置同种子的对局重复")
        seen.add(identity)
        yield rows
    _check(binary == digest(lab.engine.read_bytes()), "处理期间复验引擎改变")


def sides(rows):
    return [[r for r in rows if r["seat"] == seat] for seat in SEATS]


def metrics(rows):
    """clys battle.cpp counts completed chains, excluding the first clear."""
    buckets = {n: 0 for n in (6, 8, 10, 12)}
    ren = 0
    totals = Counter()
    for row in rows:
        lock = row["settlement"]
        totals.update({k: int(lock[k]) for k in ("raw", "sent", "cancelled", "rise", "pc")})
        if lock["lines"]:
            ren += 1
        else:
            combo = ren - 1
            if combo >= 6:
                buckets[min(12, combo // 2 * 2)] += 1
            ren = 0
    return dict(totals, locks=len(rows), result=rows[-1]["outcome"]["result"],
                ren=buckets, active_ren=max(0, ren - 1))


def summary(rows):
    a, b = map(metrics, sides(rows))
    # Both seats share a clock, so total raw attack has the same order as APM.
    def key(v):
        return (v["result"] == "win", v["raw"], v["pc"])
    leader = "left" if key(a) > key(b) else "right" if key(b) > key(a) else None
    return dict(source=rows[0]["source"], left=a, right=b, metric_leader=leader)


def policy(trace, command, temperature, soft):
    _check(math.isfinite(temperature) and temperature > 0 and 0 <= soft <= 1, "温度或混合比例无效")
    _check(trace["schema_version"] == 1 and type(trace["depth"]) is int and trace["depth"] > 0
           and type(trace["truncated"]) is bool, "搜索记录版本或完成层无效")
    _check(type(trace["unmapped"]) is int and trace["unmapped"] == 0
           and type(trace["merged"]) is int and trace["merged"] >= 0, "存在未归并的候选或计数无效")
    choices = trace["candidates"]
    i = trace["selected"]
    _check(isinstance(choices, list) and type(i) is int and 0 <= i < len(choices), "实选索引越界")
    seen = set()
    for index, c in enumerate(choices):
        _check(type(c["index"]) is int and index == c["index"] and isinstance(c["input"], str)
               and c["input"] and c["input"] not in seen, "根动作索引不连续或重复")
        seen.add(c["input"])
        if "score_unit" in trace or "gain" in c:
            _check(trace.get("score_unit") == "native_integer" and trace.get("scale") == 1
                   and type(c.get("immediate")) is int and c.get("hold") is c["input"].startswith("S"),
                   "候选计分单位、首手收益或 Hold 无效")
            gain, position = c["gain"], c["position"]
            _check((gain is None and position is None) if c["score"] is None else
                   (type(gain) is int and type(position) is int and gain + position == c["score"]),
                   "候选累计收益与局面分不符合总分")
        _check(type(c["visits"]) is int and c["visits"] >= 0
               and (type(c["score"]) is int or c["score"] is None), "访问量或候选分数无效")
    _check(choices[i]["input"] == command and choices[i]["score"] is not None, "实选与裁判不符或缺少完整层")
    best = max(c["score"] for c in choices if c["score"] is not None)
    weights = [math.exp((c["score"] - best) / temperature) if c["score"] is not None else 0
               for c in choices]
    total = sum(weights)
    visits = sum(c["visits"] for c in choices)
    _check(visits > 0, "缺少根访问统计")
    return dict(mask=[c["score"] is not None for c in choices],
                visits=[c["visits"] / visits for c in choices],
                target=[soft * w / total + (1 - soft if j == i else 0) for j, w in enumerate(weights)])


def value(rows, index):
    # KasugAI az_record.rs uses this seat's next 30 locks, starting here.
    window = rows[index:index + 30]
    result = rows[-1]["outcome"]["result"]
    partial = result is None and len(window) < 30
    delta = sum(r["settlement"]["raw"] - r["settlement"]["rise"] for r in window)
    return dict(win={"win": 1, "loss": 0, "draw": 0.5, None: None}[result],
                attack_minus_rise=None if partial else delta / 10,
                topout=None if partial else int(result in ("loss", "draw") and index + 30 >= len(rows)),
                locks=len(window))


def columns(features):
    flat = {}
    for name in ("covered_depth", "above_floor", "floor", "columns", "well", "jeopardy",
                 "counter_cancel", "rush_sent", "tetris_wait"):
        v = features[name]
        if name in ("columns", "well"):
            _check(isinstance(v, list) and len(v) == 10, "列特征长度无效")
            flat.update({f"{name}_{i}": x for i, x in enumerate(v)})
        else:
            flat[name] = v
    _check(all(type(n) in (int, float) and math.isfinite(n) for n in flat.values()), "特征必须是有限数值")
    return flat


def contract(row):
    # Diagnostic inputs omit some packet and opponent details. Require the
    # same verified archive and seat/lock as well as the visible position.
    source = row["source"]
    return dict(position=digest(encode([source["run"], row["seat"], row["lock"], row["observation"]])),
                rules=row["rules"], engine=source["engine_sha256"], evaluator=source["config_digest"],
                book=source["book_sha256"], depth=row["training"]["depth"],
                semantics="completed-layer-within-position-v1")


def compare(left, a, right, b):
    _check(contract(left) == contract(right), "局面、规则、评价器或分数语义不一致")
    def candidate(row, index):
        trace = row["training"]
        policy(trace, row["action"]["input"], 1, 0)
        _check(0 <= index < len(trace["candidates"]), "候选索引越界")
        choice = trace["candidates"][index]
        _check(choice["score"] is not None, "缺少同层分数")
        return choice
    x, y = candidate(left, a), candidate(right, b)
    return dict(contract=contract(left), baseline=x, challenger=y, gap=y["score"] - x["score"],
                truncated=left["training"]["truncated"] or right["training"]["truncated"])


def dataset(batches, out, temperature=3.0, soft=0.3):
    """Write one new directory only after every run has passed verification."""
    _check(not out.exists() and not out.is_symlink(), "请使用新目录")
    with tempfile.TemporaryDirectory(dir=out.parent) as tmp:
        folder = Path(tmp) / "build"
        folder.mkdir()
        count = missing = masked = candidates = merged = 0
        reports = []
        with (folder / "locks.jsonl").open("wb") as data, (folder / "features.csv").open(
                "w", newline="", encoding="utf-8") as table:
            writer = csv.writer(table)
            for rows in batches:
                reports.append(summary(rows))
                for group in sides(rows):
                    for i, row in enumerate(group):
                        trace = row["training"]
                        if trace is None:
                            missing += 1
                            continue
                        p = policy(trace, row["action"]["input"], temperature, soft)
                        flat = columns(trace["features"])
                        if not count:
                            writer.writerow(["run", "seat", "lock", *flat])
                        writer.writerow([row["source"]["run"], row["seat"], row["lock"], *flat.values()])
                        data.write(encode(dict(row, contract=contract(row), policy=p, value=value(group, i))) + b"\n")
                        count += 1
                        masked += p["mask"].count(False)
                        candidates += len(p["mask"])
                        merged += trace["merged"]
        _check(count, "没有候选记录，请先用 training record 采集")
        report = dict(schema_version=1, temperature=temperature, soft=soft, rows=count, missing=missing,
                      candidates=candidates, merged=merged, masked=masked, games=reports)
        (folder / "summary.json").write_bytes(encode(report))
        folder.rename(out)
    return {k: v for k, v in report.items() if k != "games"}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    capture = commands.add_parser("record", help="record a fixed-work match with candidate annotations")
    capture.add_argument("profile", help="match.<name> from config/matches")
    capture.add_argument("seeds", type=int, nargs="+")
    for command in ("summary", "dataset", "fit"):
        sub = commands.add_parser(command)
        sub.add_argument("runs", nargs="+", help="verified dual-seat run IDs")
        if command != "summary":
            sub.add_argument("--out", type=Path, required=True)
        if command == "dataset":
            sub.add_argument("--temperature", type=float, default=3)
            sub.add_argument("--soft", type=float, default=.3)
        if command == "fit":
            sub.add_argument("--seed", type=int, default=42)
            sub.add_argument("--iterations", type=int, default=15)
    check = commands.add_parser("compare", help="compare two indices on one verified decision")
    check.add_argument("run")
    check.add_argument("seat", choices=SEATS)
    check.add_argument("lock", type=int)
    check.add_argument("indices", type=int, nargs=2)
    draw = commands.add_parser("draw")
    draw.add_argument("model", type=Path)
    draw.add_argument("inputs", nargs="+", help="newly_received,current_meter per lock")
    draw.add_argument("--seed", type=int, default=42)
    draw.add_argument("--observed", action="append", default=[],
                      help="repeat for prior locks, each received,meter,raw_attack")
    args = parser.parse_args()
    lab = Lab()
    if args.command == "record":
        record(lab, args.profile, args.seeds)
        return
    if args.command == "dataset":
        result = dataset(games(lab, args.runs), args.out, args.temperature, args.soft)
    elif args.command == "summary":
        result = [summary(rows) for rows in games(lab, args.runs)]
    elif args.command == "compare":
        rows, = games(lab, [args.run])
        row = next((r for r in rows if r["seat"] == args.seat and r["lock"] == args.lock), None)
        _check(row and row["training"], "该手无训练记录")
        result = compare(row, args.indices[0], row, args.indices[1])
    elif args.command == "fit":
        from .opponent import fit
        model = fit(games(lab, args.runs), args.seed, args.iterations)
        payload = encode(model)
        with args.out.open("xb") as out:
            out.write(payload)
        result = {k: model[k] for k in ("rules", "steps", "deaths", "limits", "fitted_limits")}
    else:
        from .opponent import draw
        inputs = [tuple(map(int, value.split(","))) for value in args.inputs]
        prefix = [tuple(map(int, value.split(","))) for value in args.observed]
        result = draw(json.loads(args.model.read_bytes()), inputs, args.seed, prefix)
    print(encode(result).decode())


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError, RuntimeError, KeyError, TypeError, IndexError, OverflowError,
            ImportError, subprocess.SubprocessError) as exc:
        sys.exit(f"training: {exc}")
