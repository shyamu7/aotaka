"""Evaluate a completed tuning result against its unmodified left-seat policy."""
import argparse
import json
import math
from pathlib import Path
import subprocess
import tempfile

from third_party.nana.gate import score_sprt, sprt
from . import ENGINE, ROOT, Lab, digest, encode
from .optimize import Arena, _initial, _key, _overrides, restore
from .samples import _check


def split(tuning, start, count, holdout, size):
    _check(all(0 <= a < a + n <= 2**32 for a, n in ((start, count), (holdout, size))),
           "晋升与留出种子必须是非空的 u32 区间")
    trial = range(start, start + count)
    reserve = range(holdout, holdout + size)
    _check((trial.stop <= reserve.start or reserve.stop <= trial.start)
           and all(n not in trial and n not in reserve for n in tuning), "调参、晋升、留出种子必须互斥")
    return trial, reserve


def evaluate(arena, candidate, trial, reserve, mode, effect, alpha, beta):
    _check(0 < alpha < 1 and 0 < beta < 1 and alpha + beta < 1, "无效错误率")
    _check(math.isfinite(effect) and effect > 0 and (mode == "net" or effect < 1), "效应量无效")
    values = []
    games = []
    likelihood, verdict = 0., "continue"
    for seed in trial:
        pair = arena.duel(candidate, {}, seed)
        games.append(dict(seed=seed, pair=pair))
        # No invented wins at frame cutoffs. Score mode requires two
        # resolved legs. Net mode compares actual output at the set limit.
        if mode == "score" and any(g["limit"] for g in pair):
            continue
        values.append(sum(g[mode] for g in pair) / 2)
        if mode == "score":
            likelihood, verdict = score_sprt(values, (1 + effect) / 2, alpha, beta)
        elif len(set(values)) > 1:
            likelihood, verdict = sprt(values, effect, alpha, beta)
        if verdict != "continue":
            break
    # Freeze the gate before opening the independent fixed-size evaluation.
    holdout = [dict(seed=n, pair=arena.duel(candidate, {}, n)) for n in reserve]
    legs = [g for entry in holdout for g in entry["pair"]]
    scores = [g["score"] for entry in holdout if not any(x["limit"] for x in entry["pair"])
              for g in entry["pair"]]
    return dict(mode=mode, effect=effect, alpha=alpha, beta=beta,
                gate=dict(pairs=games, observations=len(values), llr=likelihood,
                          verdict="inconclusive" if verdict == "continue" else verdict),
                holdout=dict(pairs=holdout, score=sum(scores)/len(scores) if scores else None,
                             limits=sum(g["limit"] for g in legs), complete_pairs=len(scores)//2,
                             mean_net=sum(g["net"] for g in legs)/len(legs)))


def regression(pool, candidate, reserve):
    """Veto per-opponent regressions hidden by a positive overall score."""
    from .pool import summary
    _check(len(reserve) % len(pool.cycle) == 0, "留出池须覆盖完整权重周期")
    trials = [dict(seed=n, baseline=pool.pair({}, n), candidate=pool.pair(candidate, n))
              for n in reserve]
    pool.verify()
    opponents = {}
    for name in sorted(set(pool.cycle)):
        rows = [row for row in trials if row["baseline"][0]["opponent"] == name]
        base, trial = (summary([r[key] for r in rows]) for key in ("baseline", "candidate"))
        passed = (base["complete_pairs"] == trial["complete_pairs"] == len(rows)
                  and trial["score"] >= base["score"] and trial["mean_net"] >= base["mean_net"])
        opponents[name] = dict(baseline=base, candidate=trial, passed=passed)
    return dict(pool=pool.manifest, opponents=opponents, pairs=trials,
                passed=all(stats["passed"] for stats in opponents.values()))


def decide(result, candidate, baseline, guard_ok):
    """The independent holdout may veto a promotion, never override the SPRT."""
    reserve = result["holdout"]
    reasons = []
    if result["gate"]["verdict"] != "accept":
        reasons.append("gate_" + result["gate"]["verdict"])
    if "regression" in result and not result["regression"]["passed"]:
        reasons.append("pool_regression")
    if candidate == baseline:
        reasons.append("unchanged")
    if not guard_ok:
        reasons.append("tsd_regression")
    if reserve["limits"] or not reserve["complete_pairs"]:
        reasons.append("incomplete_holdout")
    else:
        score, net = reserve["score"], reserve["mean_net"]
        if score < .5 or (score == .5 and result["mode"] == "score"):
            reasons.append("holdout_score")
        if net < 0 or (net == 0 and result["mode"] == "net"):
            reasons.append("holdout_net")
    return dict(promoted=not reasons, reasons=reasons, overrides=None if reasons else candidate)


def run(args):
    lab = Lab(ENGINE)
    binary = digest(lab.engine.read_bytes())
    config = json.loads(lab.invoke(["config", "--match-config", args.match_config.resolve()], ROOT))
    identity = dict(schema_version=1, engine_sha256=binary, config_digest=config["digest"],
                    rules=config["game"]["rules"])
    state = restore(args.state, identity)
    _check(state["completed"] == state["settings"]["iterations"] and state["best"], "需要已完成的调参检查点")
    trial, reserve = split(state["tuning_seeds"], args.start, args.pairs, args.holdout, args.holdout_pairs)
    candidate = state["best"]["overrides"]
    baseline = {_key(k): _initial(config, k) for k in state["fields"]}
    _check(candidate.keys() == baseline.keys(), "候选字段与检查点不一致")
    _overrides(candidate)
    _check(not args.out.exists() and not args.out.is_symlink(), "请使用新报告文件")
    with tempfile.TemporaryDirectory() as folder:
        arena = Arena(lab.engine, config, folder, state["pps"], state["frames"])
        _check(not args.rival or args.pool, "--rival 需要 --pool")
        if args.pool:
            from .pool import Pool
            options = argparse.Namespace(**dict(vars(args), start=reserve.start,
                                                pps=state["pps"], frames=state["frames"]))
            pool = Pool(options, lab.engine, config, folder)
            _check(len(reserve) % len(pool.cycle) == 0, "留出池须覆盖完整权重周期")
        guard_ok = not state["guard_tsd"] or (arena.keeps_tsd({}) and arena.keeps_tsd(candidate))
        result = evaluate(arena, candidate, trial, reserve, args.mode, args.effect, args.alpha, args.beta)
        if args.pool:
            result["regression"] = regression(pool, candidate, reserve)
    _check(binary == digest(lab.engine.read_bytes()), "评估期间引擎发生变化")
    promotion = decide(result, candidate, baseline, guard_ok)
    report = dict(identity, candidate=candidate, baseline=baseline, promotion=promotion,
                  tuning_objective=state.get("objective", "score"),
                  tuning_pool=state.get("pool"), tuning_seeds=state["tuning_seeds"],
                  pps=state["pps"], frames=state["frames"], planned_pairs=args.pairs, **result)
    data = encode(report)
    with args.out.open("xb") as f:
        f.write(data)
    return dict(report=str(args.out), verdict=result["gate"]["verdict"], promotion=promotion,
                observations=result["gate"]["observations"], holdout_limits=result["holdout"]["limits"])


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--state", required=True, type=Path)
    p.add_argument("--match-config", required=True, type=Path)
    p.add_argument("--start", type=int, required=True)
    p.add_argument("--pairs", type=int, required=True)
    p.add_argument("--holdout", type=int, required=True)
    p.add_argument("--holdout-pairs", type=int, required=True)
    p.add_argument("--pool", type=Path, help="optional independent opponent regression on holdout seeds")
    p.add_argument("--rival", action="append", default=[], metavar="ID=/absolute/program")
    p.add_argument("--mode", choices=["net", "score"], default="score")
    p.add_argument("--effect", type=float, default=.1)
    p.add_argument("--alpha", type=float, default=.05)
    p.add_argument("--beta", type=float, default=.05)
    p.add_argument("--out", type=Path, required=True)
    try:
        print(json.dumps(run(p.parse_args())))
    except (ValueError, TypeError, KeyError, OSError, RuntimeError, subprocess.SubprocessError) as exc:
        p.error(str(exc))
