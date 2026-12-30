"""Paired weighted opponents, shared seed schedules and one-field sensitivity."""
import argparse
import json
import math
import os
from pathlib import Path
import re
import statistics
import subprocess
import tempfile

from . import ENGINE, digest, encode, matches
from .arena import Arena, RANGES, SEATS, _check, _initial, _key, _run


def schedule(rows):
    """Smooth weighted round robin. Each reduced cycle has exact proportions."""
    _check(type(rows) is list and 1 <= len(rows) <= 64, "对手数量应为 1..64")
    weights = {}
    for row in rows:
        _check(isinstance(row, dict) and {"id", "weight"} <= row.keys()
               <= {"id", "weight", "overrides", "external"}, "对手字段无效")
        name, weight = row["id"], row["weight"]
        _check(isinstance(name, str) and re.fullmatch(r"[A-Za-z0-9_-]{1,48}", name)
               and name not in weights, "对手 ID 无效或重复")
        _check(type(weight) is int and 1 <= weight <= 100, "权重须为 1..100 的整数")
        _check(type(row.get("external", False)) is bool and isinstance(row.get("overrides", {}), dict)
               and not (row.get("external") and "overrides" in row), "外部对手不能指定席位参数")
        weights[name] = weight
    total = sum(weights.values())
    credits = dict.fromkeys(weights, 0)
    cycle = []
    for _ in range(total // math.gcd(*weights.values())):
        for name, weight in weights.items():
            credits[name] += weight
        selected = max(credits, key=credits.get)
        credits[selected] -= total
        cycle.append(selected)
    return cycle


def programs(bindings, names):
    # Only a live CLI choice can grant permission to launch a local program.
    result = {}
    for binding in bindings:
        name, sep, path = binding.partition("=")
        _check(sep and name in names and name not in result and Path(path).is_absolute(),
               "--rival 要求池内唯一的外部 ID 和可信本地程序绝对路径")
        path = Path(path).resolve(strict=True)
        _check(path.is_file() and os.access(path, os.X_OK), "外部对手必须是可执行文件")
        result[name] = path
    _check(result.keys() == names, "必须逐个用 --rival ID=/absolute/program 绑定全部外部对手")
    return result


def _search_scope(config):
    """Compare effective values after inheritance, including omitted defaults."""
    right = matches.snapshot(config)["right"]
    strategy = right.get("strategy", {})
    campaign = right.get("campaign", {})
    return (
        right["search"], right.get("opponent"), right.get("exploration"),
        {key: strategy.get(key) for key in (
            "pc_chain", "pc_overlap", "pc_expectimax", "pc_four_line", "pc_samples",
            "pc_reuse", "book_depth", "slot_limit")},
        {key: campaign.get(key) for key in ("reserve", "spin_depth")},
    )


def _resolve_member(engine, path, config, overrides):
    _check(all(not k.startswith(("search.", "opponent.")) for k in overrides),
           "池内不能改变预算、搜索规模或观测权限")
    flags = matches.flags({"right." + k: v for k, v in overrides.items()})
    resolved = json.loads(_run(engine, "config", "--match-config", path, *flags)) if flags else config
    _check(all(config[k] == resolved[k] for k in ("game", "left", "limits", "assets", "build"))
           and "force" not in resolved["right"]["tactics"].values(), "池内改变了比赛条件或强制战术")
    _check(_search_scope(config) == _search_scope(resolved), "池内不能改变搜索规模或探索预算")
    return resolved


class Pool:
    def __init__(self, args, engine, config, folder):
        spec = json.loads(args.pool.read_bytes())
        _check(isinstance(spec, dict) and set(spec) == {"schema_version", "opponents"}
               and type(spec["schema_version"]) is int and spec["schema_version"] == 1, "对手池格式无效")
        rows = spec["opponents"]
        self.start = args.start
        self.cycle = schedule(rows)
        self.paths = programs(args.rival, {r["id"] for r in rows if r.get("external")})
        game = config["game"]
        budgets = [config[s]["search"]["budget_us"] for s in SEATS]
        if self.paths and game["rules"] != "jstris":
            _check(game["visibility"] in ("meter", "both")
                   and config["left"]["opponent"]["enabled"] == config["right"]["opponent"]["enabled"],
                   "两季外部协议要求可见来袭、双方观测一致")
            _check(budgets[0] == budgets[1] and 1000 <= budgets[0] < 5_000_000 and budgets[0] % 1000 == 0,
                   "两季外援要求双方使用相同的 1..4999 整毫秒预算")
        else:
            _check(not any(budgets), "仅两季外援对局允许墙钟预算")
            if self.paths:
                _check(game["visibility"] == "own" and not game.get("allow_180")
                       and config["limits"]["workers"] == 1,
                       "Jstris 对外仅支持 own、单线程且禁用 180")
        self.engine, self.folder = engine, folder
        self.pps, self.frames = args.pps, args.frames
        self.configs = {row["id"]: _resolve_member(engine, args.match_config, config, row.get("overrides", {}))
                        for row in rows}
        self.manifest = dict(spec, cycle=self.cycle, external_sha256=self.signatures(),
                             config_digests={k: v["digest"] for k, v in self.configs.items()})

    def signatures(self):
        return {name: digest(path.read_bytes()) for name, path in self.paths.items()}

    def verify(self):
        _check(self.signatures() == self.manifest["external_sha256"], "外部对手程序已改变")

    def arena(self, name):
        return Arena(self.engine, self.configs[name], self.folder, self.pps, self.frames)

    def keeps_tsd(self, candidate):
        return self.arena(self.cycle[0]).keeps_tsd(candidate)

    def pair(self, candidate, seed):
        name = self.cycle[(seed - self.start) % len(self.cycle)]
        arena = self.arena(name)
        if name in self.paths:
            self.verify()
        return [dict(arena._game(seed, (candidate, None), i, rival=self.paths.get(name), trace=True),
                     opponent=name, seat=seat) for i, seat in enumerate(SEATS)]


def summary(games):
    complete = [g for pair in games if all(not g["limit"] for g in pair) for g in pair]
    return dict(pairs=len(games), complete_pairs=len(complete)//2,
                score=statistics.mean(g["score"] for g in complete) if complete else None,
                mean_net=statistics.mean(g["net"] for pair in games for g in pair))


def _contrast(legs):
    changed = sum(any(a[k] != b[k] for k in ("action_sha256", "net", "score", "limit"))
                  for a, b in legs)
    comparable = [(a["scoring"], b["scoring"]) for a, b in legs
                  if a.get("scoring", {}).get("rows") and b.get("scoring", {}).get("rows")]
    return dict(changed_legs=changed, scoring_changed_legs=sum(a != b for a, b in comparable),
                scoring_unavailable_legs=len(legs) - len(comparable))


def experiment(pool, seeds, config, field, step):
    variants = {"base": {}}
    if field:
        _check(type(step) is int and step > 0, "步长须为正整数")
        key = _key(field)
        center = _initial(config, field)
        # Explicitly setting the current value must not change any action.
        variants["control"] = {key: center}
        lo, hi = RANGES[field]
        for label, value in (("minus", max(lo, center-step)), ("plus", min(hi, center+step))):
            if value != center:
                variants[label] = {key: value}
    rows = [dict(seed=n, series={k: pool.pair(v, n) for k, v in variants.items()}) for n in seeds]
    stats = {}
    for name in variants:
        pairs = [row["series"][name] for row in rows]
        stats[name] = summary(pairs)
        stats[name]["by_opponent"] = {
            opp: summary([p for p in pairs if p[0]["opponent"] == opp])
            for opp in sorted({p[0]["opponent"] for p in pairs})}
        if name != "base":
            legs = [(a, b) for row in rows for a, b in
                    zip(row["series"]["base"], row["series"][name], strict=True)]
            stats[name].update(_contrast(legs))
            stats[name]["delta_net"] = stats[name]["mean_net"] - stats["base"]["mean_net"]
    return dict(variants=variants, results=rows, summary=stats,
                control_ok=(stats["control"]["changed_legs"] == 0 and
                            stats["control"]["scoring_changed_legs"] == 0 and
                            stats["control"]["scoring_unavailable_legs"] == 0) if field else None)


def run(args):
    _check(not args.out.exists() and not args.out.is_symlink(), "请指定新报告文件")
    _check(0 <= args.start < args.start + args.pairs <= 2**32, "种子超出 u32 或对数无效")
    signature = digest(ENGINE.read_bytes())
    config = json.loads(_run(ENGINE, "config", "--match-config", args.match_config))
    with tempfile.TemporaryDirectory() as temp:
        pool = Pool(args, ENGINE, config, temp)
        report = experiment(pool, range(args.start, args.start + args.pairs), config, args.field, args.step)
        pool.verify()
    _check(digest(ENGINE.read_bytes()) == signature, "对局期间引擎发生变化")
    report.update(schema_version=1, engine_sha256=signature, config_digest=config["digest"],
                  rules=config["game"]["rules"], pps=args.pps, frames=args.frames, pool=pool.manifest)
    with args.out.open("xb") as f:
        f.write(encode(report))
    return dict(report=str(args.out), summary=report["summary"], control_ok=report["control_ok"])


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--match-config", required=True, type=Path)
    p.add_argument("--pool", required=True, type=Path)
    p.add_argument("--rival", action="append", default=[], metavar="ID=/absolute/program")
    p.add_argument("--start", type=int, default=1000)
    p.add_argument("--pairs", type=int, default=3)
    p.add_argument("--pps", type=float, default=2)
    p.add_argument("--frames", type=int)
    p.add_argument("--field", choices=tuple(RANGES))
    p.add_argument("--step", type=int, default=2)
    p.add_argument("--out", required=True, type=Path)
    try:
        result = run(p.parse_args())
        print(json.dumps(result, ensure_ascii=False))
        if result["control_ok"] is False:
            p.error("负向对照未通过，请检查评分记录是否齐全、外援随机性、时限或配置")
    except (ValueError, KeyError, OSError, subprocess.SubprocessError) as exc:
        p.error(str(exc))
