"""Offline paired tuning of integer scoring weights in a resolved match."""
import argparse
import hashlib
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

FIELDS = ("covered_depth", "above_floor", "floor", "jeopardy", "counter_cancel",
          "rush_sent", "tetris_wait")
ADAPTIVE = ("position", "offense", "relief", "tempo", "horizon", "reserve", "scouting", "prediction")
CONDITIONS = ("condition_term1", "condition_term2", "condition_attack", "condition_terrain")
# CLI names retain the short scoring spelling used by existing checkpoints.
RANGES = {**{k: (-100, 100) for k in FIELDS},
          **{"decision." + k: (0, 100) for k in (*ADAPTIVE, "conditioning", *CONDITIONS)}, "decision.danger": (4, 20)}
SEATS = ("left", "right")


def _check(ok, message):
    if not ok:
        raise ValueError(message)


def _run(engine, *args, stdin=None):
    result = subprocess.run([engine, *args], text=True, capture_output=True, input=stdin, timeout=300)
    _check(result.returncode == 0, result.stderr.strip() or "引擎未正常退出")
    return result.stdout


def _table(name, values):
    # Only engine-resolved scalar or array fields. TOML has no null value.
    lines = [f"[{name}]\n"]
    lines.extend(f"{k} = {json.dumps(v, ensure_ascii=False)}\n"
                 for k, v in values.items() if v is not None)
    return "".join(lines)


def _key(field):
    _check(field in RANGES, f"非法调参字段 {field}")
    return ("left.scoring." if field in FIELDS else "left.") + field


def _initial(config, field):
    _, section, name = _key(field).split(".")
    policy = config["left"]
    values = policy.get(section, {})
    if section == "decision":
        if name in CONDITIONS:
            _check(values.get("conditioning", 0) > 0, "分项调参需要开启 decision.conditioning")
        elif name != "conditioning":
            _check(values.get("adaptive"), "自适应决策权重需要开启 decision.adaptive")
        if name in ("scouting", "prediction", "conditioning", *CONDITIONS):
            _check(config["game"]["visibility"] == "both" and policy["opponent"]["enabled"],
                   f"{name} 需要双方可见且开启对手观测")
    return values.get(name, config["capabilities"][section + "_defaults"][name])


def _overrides(values, seat="left"):
    flags = []
    for key, value in values.items():
        field = key.removeprefix("left.scoring.").removeprefix("left.")
        _check(key == _key(field) and type(value) is int and RANGES[field][0] <= value <= RANGES[field][1],
               f"非法调参字段 {key}")
        flags += ["--set", f"{seat}.{key[5:]}={value}" if seat else f"{key[5:]}={value}"]
    return flags


def score_trace(notes):
    """An adaptive weight can change a score without changing the winning move."""
    fields = ("root", "input", "score", "position", "offense", "relief", "tempo",
              "horizon", "reserve", "scouting", "total")
    rows = []
    for note in notes:
        adaptive = (note.get("decision") or {}).get("adaptive") or {}
        rows.append([[r.get(k) for k in fields] for r in adaptive.get("rows", [])])
    return dict(rows=sum(map(len, rows)), sha256=_checksum(rows))


def loss_tail(record, side, jstris):
    """Last six adjudicated locks. These are post-lock facts, never training inputs."""
    if jstris:
        rows = [(t, seats[side]) for t, seats in zip(record["times"], record["frames"], strict=True)
                if seats[side].get("move")]
        return [dict(ms=t, ply=s["locks"], height=(len(s["board"]) + 9) // 10,
                     input=m["action"], rise=m["rise"], sent=m["sent"],
                     cancelled=m["attack"]-m["sent"])
                for t, s in rows[-6:] for m in (s["move"],)]
    events = [e for e in record["events"] if e["side"] == side]
    return [dict(frame=e["frame"], ply=n, height=max(e["board"]).bit_length(), input=e["input"],
                 rise=sum(p[2] for p in e["risen"]), sent=sum(e["sent"]), cancelled=e["cancelled"])
            for n, e in enumerate(events[-6:], max(1, len(events)-5))]


class Arena:
    """Freeze resolved seats, then exchange them at the same supply seed."""
    def __init__(self, engine, config, folder, pps=2, frames=None):
        self.engine = Path(engine).resolve(strict=True)
        self.config = config
        self.jstris = config["game"]["rules"] == "jstris"
        _check(math.isfinite(pps) and pps > 0, "PPS 必须为正数")
        _check(frames is None or (not self.jstris and frames > 0), "仅两季可使用正数帧上限")
        _check(all("force" not in config[s]["tactics"].values() for s in SEATS),
               "禁止使用强制战术调参")
        self.options = ["--pps", str(pps)]
        if frames is not None:
            self.options += ["--frames", str(frames)]
        self.folder = Path(folder)
        self.folder.mkdir(parents=True, exist_ok=True)

    def _fixtures(self, folder, seats):
        cfg = self.config
        spec = 'schema_version = 1\nkind = "match"\n'
        spec += _table("game", cfg["game"]) + _table("limits", cfg["limits"])
        for seat, src in zip(SEATS, seats, strict=True):
            policy = cfg[src]
            bot = 'schema_version = 1\nkind = "bot"\nbase = ' + json.dumps(policy["base"]) + '\n'
            if self.jstris:
                weights = cfg["assets"][src]["weights"]
                (folder / f"{seat}.json").write_text(json.dumps(weights))
                bot += _table("evaluation", {"weights": f"{seat}.json"})
            for group, fields in policy.items():
                if group == "forecast" and policy["rules"] != "tetrio-s2":
                    continue
                if group == "strategy" and "campaign" in fields:
                    fields = fields.copy()
                    bot += _table("campaign", fields.pop("campaign"))
                if isinstance(fields, dict):
                    bot += _table(group, fields)
            (folder / f"{seat}.toml").write_text(bot)
            spec += _table(seat, {"bot": f"{seat}.toml"})
        match = folder / "match.toml"
        match.write_text(spec)
        frozen = json.loads(_run(self.engine, "config", "--match-config", match))
        for seat, src in zip(SEATS, seats, strict=True):
            _check(frozen[seat] == cfg[src] and frozen["assets"][seat] == cfg["assets"][src],
                   "换席前后策略或权重不一致")
        _check(all(frozen[k] == cfg[k] for k in ("game", "resources", "limits", "build")),
               "引擎资源或游戏设置不一致")
        return match

    def _game(self, seed, opponents, swap, *, rival=None, trace=False):
        seats = ("left", "left")
        if opponents[1] is None:
            seats = SEATS[::-1] if swap else SEATS
        with tempfile.TemporaryDirectory(dir=self.folder) as temp:
            folder = Path(temp)
            match = self._fixtures(folder, seats)
            path = folder / ("game.tmr" if self.jstris else "game.json")
            flags = _overrides(opponents[0], SEATS[swap])
            if opponents[1] is not None:
                flags += _overrides(opponents[1], SEATS[1 - swap])
            if rival:
                flags += ["--rival", rival, "--rival-seat", SEATS[1 - swap]]
            # The native play command verifies the recorded actions before returning.
            raw = _run(self.engine, "play", "--match-config", match, "--seed", str(seed),
                       "--out", path, *self.options, *flags)
            if rival or (trace and self.jstris):
                manifest = json.loads(Path(str(path) + ".config.json").read_bytes())
            if rival:
                receipt = manifest["diagnostics"]["rival"]
                _check(receipt["seat"] == SEATS[1 - swap] and receipt["sha256"] == _sha(rival.read_bytes()),
                       "外援程序或席位与回执不一致")
            if self.jstris:
                verdict = json.loads(_run(self.engine, "frames", path))
                _check(not verdict["forfeit"], "弃权不能计分")
                score = {"P1": 1, "P2": 0, "draw-double": .5, "draw-limit": .5}[verdict["result"]]
                sides = verdict["frames"][-1]
            else:
                verdict = json.loads(raw)
                score = {"p1": 1, "p2": 0, "double_ko": .5, "limit": .5}[verdict["result"]]
                sides = verdict["sides"]
                if rival:
                    _check(sides[1-swap]["stop"] != "NoPlan", "外援未返回计划，弃权不能计分")
            _check(int(verdict["seed"]) == seed, "引擎种子不符")
            result = dict(score=1-score if swap else score,
                          net=sides[swap]["sent"] - sides[1-swap]["sent"],
                          limit=verdict["result"] in ("limit", "draw-limit"))
            if trace:
                # Compare actual actions, not diagnostic clocks or the policy header.
                data = path.read_bytes()
                record = verdict if self.jstris else json.loads(data)
                result["action_sha256"] = _sha(data) if self.jstris else _checksum(record["actions"])
                if self.jstris:
                    notes = manifest["diagnostics"][SEATS[swap]]
                else:
                    notes = [d for a, d in zip(record["actions"], record["decisions"], strict=True)
                             if a["side"] == swap and (d.get("confirmation") or {}).get("matched")]
                result["scoring"] = score_trace(notes)
                if result["score"] == 0:
                    result["loss_tail"] = loss_tail(record, swap, self.jstris)
            return result

    def duel(self, candidate, baseline, seed):
        """Score two variants of the left policy, from candidate's perspective."""
        return [self._game(seed, (candidate, baseline), i) for i in (0, 1)]

    def pair(self, candidate, seed):
        """Score a left-policy variant against the original right policy."""
        return [self._game(seed, (candidate, None), i) for i in (0, 1)]

    def keeps_tsd(self, overrides):
        # KasugAI 15b8bae tune.rs, MIT (third_party/kasugai/LICENSE).
        _check(self.jstris, "TSD 检查仅支持 Jstris TBP")
        rows = ["#.........", "####...###", "#####..###", "####...###", "#####.####",
                "#########.", "#######.##"] + ["####.#####"] * 5
        board = [["G" if cell == "#" else None for cell in row] for row in reversed(rows)]
        board += [[None] * 10] * (40 - len(board))
        msgs = [dict(type="rules", randomizer="seven_bag"),
                dict(type="start", queue=list("TSLIJZ"), board=board, combo=0,
                     back_to_back=False, hold="Z"), dict(type="suggest"), dict(type="quit")]
        with tempfile.TemporaryDirectory(dir=self.folder) as temp:
            folder = Path(temp)
            self._fixtures(folder, SEATS)
            raw = _run(self.engine, "tbp", "--bot-config", folder / "left.toml",
                       "--set", "opponent.enabled=false", "--set", "opponent.response=off",
                       *_overrides(overrides, ""), stdin="".join(json.dumps(m)+"\n" for m in msgs))
        suggestion = json.loads(raw.splitlines()[-1])
        _check(suggestion.get("type") == "suggestion" and not suggestion["move_info"].get("error"),
               "TSD 检查无法取得建议")
        move = suggestion["moves"][0] if suggestion["moves"] else None
        return bool(move and move["spin"] == "full" and move["location"]["type"] == "T"
                    and suggestion["move_info"]["projection"]["raw"] == 4)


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


def _sha(data):
    return hashlib.sha256(data).hexdigest()


def _checksum(state):
    return _sha(json.dumps(state, allow_nan=False, sort_keys=True).encode())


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
