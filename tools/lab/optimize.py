"""Offline paired tuning of integer scoring weights in a resolved match."""
import argparse
import itertools
import json
import math
import os
from pathlib import Path
import random
import statistics
import subprocess
import tempfile

from .optimizers.optimizer import (Candidate, Recommendation, OPTIMIZERS,
                                   create_optimizer, optimizer_defaults, restore_optimizer)

from .arena import (Arena, CONDITIONS, RANGES, SEATS, _check, _checksum, _initial,
                    _key, _overrides, _run, _sha, loss_tail, score_trace)


class Population:
    """Round robin, elite survival and independent mating per coordinate."""
    def __init__(self, settings, center, saved=None):
        self.settings = settings
        if saved is not None:
            _check(saved["name"] == "genetic" and saved["version"] == 1, "种群版本错误")
            status = saved["state"]
            self.members = status["members"]
            self.iteration = status["iteration"]
            self.leader = Recommendation(**status["leader"]) if status["leader"] else None
        else:
            rng = random.Random(settings["seed"])
            self.iteration, self.leader = 0, None
            self.members = [center] + [[rng.random() for _ in center]
                                       for _ in range(settings["particles"] - 1)]

    def ask(self):
        return [Candidate(str(i), member.copy()) for i, member in enumerate(self.members)]

    def tell(self, scores):
        _check(set(scores) == {c.id for c in self.ask()} and all(scores.values()), "互赛反馈不完整")
        fitness = [statistics.mean(scores[c.id]) for c in self.ask()]
        _check(all(math.isfinite(y) for y in fitness), "互赛得分无效")
        ranking = sorted(range(len(fitness)), key=fitness.__getitem__, reverse=True)
        valid = [i for i in ranking if fitness[i] >= 0]
        _check(valid, "本轮没有通过战术检查的成员")
        i = valid[0]
        self.leader = Recommendation(str(i), self.members[i].copy(), fitness[i], len(scores[str(i)]))
        self.iteration += 1
        rng = random.Random(f"{self.settings['seed']}/{self.iteration}")
        elite = min(5, len(valid), len(self.members) - 1)
        members = [self.members[j] for j in valid[:elite]]

        def parent(pool):
            weights = [sum(scores[str(j)]) ** 2 + 1 for j in pool]
            return self.members[rng.choices(pool, weights=weights)[0]]

        while len(members) < len(self.members):
            a = parent(valid)
            b = parent([j for j in valid if self.members[j] is not a] or valid)
            members.append([rng.random() if rng.random() < .1 else rng.choice((x, y))
                            for x, y in zip(a, b, strict=True)])
        self.members = members

    def best(self):
        return self.leader

    def state(self):
        return dict(name="genetic", version=1, state=dict(iteration=self.iteration,
                    members=self.members, leader=vars(self.leader) if self.leader else None))


def _optimizer(settings, center, saved=None):
    if settings["optimizer"] == "genetic":
        return Population(settings, center, saved)
    if saved is not None:
        return restore_optimizer(settings, {"optimizer": saved})
    return create_optimizer(settings, center)


def _project(unit, fields):
    _check(len(unit) == len(fields) and all(0 <= x <= 1 for x in unit), "优化器坐标越界")
    return {_key(k): round(lo + (hi - lo) * x) for k, x in zip(fields, unit, strict=True)
            for lo, hi in [RANGES[k]]}


def evaluate(arena, points, seeds, genetic, guard, objective="score"):
    """The same full seed batch is used for each candidate in a generation."""
    invalid = {k for k, point in points.items() if guard and not arena.keeps_tsd(point)}
    valid = [k for k in points if k not in invalid]
    _check(len(valid) >= (2 if genetic else 1), "本轮通过 TSD 检查的候选不足")
    scores = {k: [-1.] * (2 * len(seeds)) if k in invalid else [] for k in points}
    games = []
    for seed in seeds:
        pairs = itertools.combinations(valid, 2) if genetic else ((i, None) for i in valid)
        for i, j in pairs:
            result = (arena.pair(points[i], seed) if j is None
                      else arena.duel(points[i], points[j], seed))
            games.append(dict(seed=seed, candidate=i, opponent=j, results=result))
            for game in result:
                # Keep genetic fitness nonnegative and symmetric under seat exchange.
                value = game["score"]
                if objective == "net":
                    value = .5 + .5 * game["net"] / (1 + abs(game["net"]))
                scores[i].append(value)
                if j is not None:
                    scores[j].append(1 - value)
    return scores, dict(points=points, rejected=sorted(invalid), games=games)


def save(path, state):
    blob = json.dumps(dict(state, checksum=_checksum(state)), allow_nan=False, indent=2) + "\n"
    with tempfile.NamedTemporaryFile("w", dir=path.parent, delete=False) as f:
        f.write(blob)
        f.flush()
        os.fsync(f.fileno())
    os.replace(f.name, path)


def restore(path, identity):
    state = json.loads(path.read_text())
    _check(state.pop("checksum") == _checksum(state), "检查点内容损坏")
    _check(all(state[k] == v for k, v in identity.items()), "配置、引擎或调参选项与检查点不一致")
    n = state["completed"]
    _check(type(n) is int and 0 <= n <= state["settings"]["iterations"]
           and n == len(state["history"])
           and state["optimizer"]["state"]["iteration"] == n
           and state["optimizer"]["name"] == state["settings"]["optimizer"]
           and state["tuning_seeds"] == list(range(state["start"], state["start"] + n*state["seeds"])),
           "检查点轮次、优化器或种子不一致")
    return state


def optimize(args):
    from . import ENGINE
    engine = (args.engine or ENGINE).resolve(strict=True)
    fields = args.fields.split(",")
    _check(len(set(fields)) == len(fields) and all(k in RANGES for k in fields),
           "请选择不重复的评分或决策标量")
    _check(args.seed >= 0 and args.seeds > 0 and args.rounds > 0 and args.population >= 2
           and args.start >= 0 and args.start + args.seeds * args.rounds <= 2**32,
           "轮次和种子数须为正，种群至少两人，供给种子限 u32")
    _check(args.stop_after is None or 1 <= args.stop_after <= args.rounds, "暂停轮次越界")
    settings = dict(optimizer=args.optimizer, iterations=args.rounds,
                    particles=args.population, seed=args.seed)
    if args.optimizer != "genetic":
        settings = {**optimizer_defaults(args.optimizer), **settings}
        if args.optimizer == "spsa":
            settings["spsa_start_jitter"] = 0
    signature = _sha(engine.read_bytes())
    config = json.loads(_run(engine, "config", "--match-config", args.match_config))
    if not args.pool:
        _check(all(not config[s]["search"]["budget_us"] for s in SEATS), "调参请使用固定工作量，关闭墙钟上限")
    center = [(_initial(config, k) - lo) / (hi - lo) for k in fields for lo, hi in [RANGES[k]]]
    identity = dict(schema_version=1, config_digest=config["digest"], engine_sha256=signature,
                    rules=config["game"]["rules"], fields=fields, settings=settings,
                    start=args.start, seeds=args.seeds, guard_tsd=args.guard_tsd,
                    pps=args.pps, frames=args.frames)
    if args.objective != "score":
        identity["objective"] = args.objective
    _check(not args.rival or args.pool, "--rival 需要 --pool")
    pool = None
    if args.pool:
        from .pool import Pool
        pool = Pool(args, engine, config, args.out)
        identity["pool"] = pool.manifest
    path = args.out / "state.json"
    if args.resume:
        state = restore(path, identity)
        _check(state.get("objective", "score") == args.objective, "目标与检查点不一致")
        _check(bool(pool) == ("pool" in state), "对手池与检查点不一致")
        opt = _optimizer(settings, center, state["optimizer"])
    else:
        opt = _optimizer(settings, center)
        state = dict(identity, completed=0, tuning_seeds=[], best=None, history=[], optimizer=opt.state())
    if not args.resume:
        _check(not args.out.exists(), "请使用新目录，继续已有调参请加 --resume")
    with tempfile.TemporaryDirectory() as temp:
        probe = Arena(engine, config, temp, args.pps, args.frames)
        if args.guard_tsd:
            _check(probe.keeps_tsd({}), "基线无法完成指定 TSD，不能启用该检查")
    if not args.resume:
        args.out.mkdir(parents=True)
        save(path, state)
    arena = Arena(engine, config, args.out, args.pps, args.frames)
    for iteration in range(state["completed"], args.stop_after or args.rounds):
        start = args.start + iteration * args.seeds
        seeds = list(range(start, start + args.seeds))
        points = {c.id: _project(c.unit, fields) for c in opt.ask()}
        _check(args.optimizer != "spsa" or points["plus"] != points["minus"],
               "正负扰动取整后相同，无法计算更新")
        # With a pool, genetic candidates face the same schedule instead of each other.
        scores, audit = evaluate(pool or arena, points, seeds, args.optimizer == "genetic" and not pool,
                                 args.guard_tsd, args.objective)
        if pool:
            pool.verify()
        opt.tell(scores)
        advice = opt.best()
        point = _project(advice.unit, fields)
        _check(not args.guard_tsd or arena.keeps_tsd(point), "推荐参数未通过 TSD 检查")
        best = dict(overrides=point, mean=advice.mean, evaluations=advice.evaluations)
        state["tuning_seeds"].extend(seeds)
        state["history"].append(dict(audit, scores=scores, best=best))
        state.update(best=best, optimizer=opt.state(), completed=iteration+1)
        _check(_sha(engine.read_bytes()) == signature, "调参期间引擎发生变化")
        save(path, state)
    return dict(state=str(path), completed=state["completed"], best=state["best"],
                tuning_seeds=state["tuning_seeds"])


def parser():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--engine", type=Path)
    p.add_argument("--match-config", required=True, type=Path)
    p.add_argument("--out", required=True, type=Path)
    p.add_argument("--objective", choices=("score", "net"), default="score")
    p.add_argument("--pool", type=Path)
    p.add_argument("--rival", action="append", default=[], metavar="ID=/absolute/program")
    p.add_argument("--optimizer", choices=(*OPTIMIZERS, "genetic"), default="spsa")
    p.add_argument("--fields", default="covered_depth,counter_cancel,rush_sent",
                   help=",".join(RANGES))
    p.add_argument("--population", type=int, default=8)
    p.add_argument("--seed", type=int, default=7, help="optimizer RNG")
    p.add_argument("--start", type=int, default=1000, help="first game seed")
    p.add_argument("--seeds", type=int, default=1, help="game seeds per round")
    p.add_argument("--pps", type=float, default=2)
    p.add_argument("--frames", type=int)
    p.add_argument("--rounds", type=int, default=1)
    p.add_argument("--stop-after", type=int, help="pause after this many completed rounds")
    p.add_argument("--guard-tsd", action="store_true")
    p.add_argument("--resume", action="store_true")
    return p


if __name__ == "__main__":
    cli = parser()
    try:
        print(json.dumps(optimize(cli.parse_args()), allow_nan=False))
    except (ValueError, KeyError, OSError, subprocess.SubprocessError, ImportError) as exc:
        cli.error(str(exc))
