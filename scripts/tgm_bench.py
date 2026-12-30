#!/usr/bin/env python3
"""Paired offline TGM experiments. Each worker runs one single-threaded engine at a time."""

import argparse
from collections import Counter
from concurrent.futures import ThreadPoolExecutor
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys

MODES = {"shirase": "Shirase", "ti-master": "TiMaster", "ae-master": "AeMaster", "shiranui": "Shiranui"}
DEFAULT_ENGINE = Path("target/release") / ("aotaka.exe" if sys.platform == "win32" else "aotaka")


def milestones(game):
    p, survived = game["position"], game["roll_survived"]
    if p["mode"] == "AeMaster":
        return dict(reached_2600=any(s["level"] == 2600 for s in game["sections"]),
                    entered_encore=game["roll_kind"] == "Encore",
                    rounds=p["phase"] == "Rounds",
                    full_rounds=p["phase"] == "Rounds" and game["start"] == "Fresh")
    if p["mode"] == "TiMaster":
        ti = p["ti"]
        invisible = game["roll_kind"] == "Invisible"
        # A completed GM trajectory is still distinct from an actual promotion.
        potential = (invisible and survived and ti["cools"] == 9
                     and ti["internal"] >= 31 and ti["roll_points"] >= 600)
        return dict(reached_999=p["level"] == 999, nine_cools=ti["cools"] == 9, invisible=invisible,
                    invisible_survived=invisible and survived, potential_gm=potential,
                    awarded_gm=game["grade"] == "GM")
    gates = {}
    for gate in (500, 1000):
        reached = any(section["level"] == gate for section in game["sections"])
        gates[f"reached_{gate}"] = reached
        gates[f"passed_{gate}"] = reached and not (p["phase"] == "Torikan" and p["level"] == gate)
    return dict(**gates, reached_1300=p["level"] == 1300, big_survived=survived,
                s13_survived=survived and game["grade"] == "S13")


def latency_stats(samples, budget):
    times = sorted(samples)
    n = len(times)
    metrics = {f"p{q}_us": times[(q*n+99)//100-1] if n else None for q in (50, 95, 99)}
    metrics["overrun_pct"] = round(100*sum(t > budget for t in times)/n, 3) if budget and n else None
    return metrics


def rounds_stats(games):
    """Count only full runs. The Rust judge owns the title thresholds."""
    fresh = [g for g in games if g["start"] == "Fresh"]
    cleared = [g for g in fresh if g["position"]["phase"] == "Rounds"]
    ranks = [g["rounds_estimate"] for g in cleared if "rounds_estimate" in g]
    base = Counter(r["base"] for r in ranks)
    estimated = Counter(r["estimated"] for r in ranks if r["estimated"] is not None)
    king = "King of Rounds"
    return dict(fresh_games=len(fresh), cleared=len(cleared),
                unknown=len(cleared)-sum(estimated.values()),
                zero_ice=sum(r["finish_ice"] == 0 for r in ranks),
                base=base, estimated=estimated, base_king=base[king],
                bonus_only_king=sum(r["base"] != king and r["estimated"] == king for r in ranks),
                estimated_king=estimated[king])


def solo_stats(games, budget):
    metrics = latency_stats((t for g in games for t in g["latencies_us"]), budget)
    finish = {"Shirase": 1300, "TiMaster": 999, "AeMaster": 2600}[games[0]["position"]["mode"]]
    frames = [s["frames"] for g in games for s in g["sections"] if s["level"] == finish]
    metrics["mean_finish_frames"] = round(sum(frames)/len(frames), 2) if frames else None
    metrics["depths"] = [sum(g["depths"][i] for g in games) for i in range(7)]
    metrics.update({k: sum(g[k] for g in games) for k in ("locks", "quads", "nodes", "decisions", "truncated")})
    n = metrics["decisions"]
    metrics["truncated_pct"] = round(100*metrics["truncated"]/n, 3) if n else None
    counts = Counter()
    for g in games:
        counts.update(milestones(g))
    # Preserve the summary format for archived batches without title estimates.
    if any("rounds_estimate" in g for g in games):
        metrics["rounds_estimates"] = rounds_stats(games)
    return dict(games=len(games), starts=Counter(g["start"] for g in games),
                mean_level=round(sum(g["position"]["level"] for g in games)/len(games), 2),
                phases=Counter(g["position"]["phase"] for g in games), grades=Counter(g["grade"] for g in games),
                successes=counts, success_pct={k: round(100*v/len(games), 3) for k, v in counts.items()},
                **metrics)


def check_pair(pair, seed, style):
    first, second = pair
    for swapped, match in enumerate(pair):
        rounds = match["rounds"]
        target, safe = match["configs"]
        if (match["seed"] != seed or match["swapped"] != bool(swapped)
                or match["styles"] != [style.capitalize()]*2
                or target["policy"] != "Target" or safe != dict(target, policy="Safe")
                or match["configs"] != first["configs"] or match["rules"] != first["rules"]):
            raise ValueError(f"mismatched SHIRANUI settings for seed {seed}")
        results = [r["winner"] for r in rounds]
        wins = [results.count(0), results.count(1)]
        winner = None if wins[0] == wins[1] else wins.index(max(wins))
        sweep = results[:2] in ([0, 0], [1, 1])
        if (wins != match["wins"] or winner != match["winner"] or len(rounds) != (2 if sweep else 3)
                or any(result not in (0, 1, None) for result in results)):
            raise ValueError(f"invalid BO3 for seed {seed}")
        for r in rounds:
            if len(r["seeds"]) != 2:
                raise ValueError(f"incomplete supplies for seed {seed}")
            a, b = r["players"]
            for p, other in ((a, b), (b, a)):
                counters = ("decisions", "locks", "raw", "sent", "cancelled", "raised", "pending",
                            "total_us", "max_us", "truncated", "overrun")
                if (any(type(p[k]) is not int or p[k] < 0 for k in counters)
                        or p["decisions"] < max(1, p["locks"])
                        or max(p["truncated"], p["overrun"]) > p["decisions"]
                        or p["max_us"] > p["total_us"] or type(p["survived"]) is not bool):
                    raise ValueError(f"invalid round counters for seed {seed}")
                if (p["raw"] != p["sent"] + p["cancelled"]
                        or other["sent"] != p["cancelled"] + p["raised"] + p["pending"]):
                    raise ValueError(f"attack imbalance for seed {seed}")
    # A 2-0 finish may leave the other match with an extra third round.
    for a, b in zip(first["rounds"], second["rounds"]):
        if a["seeds"] != b["seeds"][::-1]:
            raise ValueError(f"unmatched supplies for seed {seed}")


def versus_stats(pairs):
    matches = [m for pair in pairs for m in pair]
    rounds = [r for m in matches for r in m["rounds"]]

    def results(rows):
        return {k: sum(row["winner"] == i for row in rows) for k, i in zip("WLD", [0, 1, None])}

    summary = dict(pairs=len(pairs), bo3=results(matches), rounds=results(rounds))
    for i, policy in enumerate(("target", "safe")):
        keys = ("locks", "decisions", "raw", "sent", "cancelled", "raised", "pending", "survived",
                "total_us", "overrun", "truncated")
        stats = {k: sum(r["players"][i][k] for r in rounds) for k in keys}
        stats["mean_us"] = round(stats["total_us"]/stats["decisions"], 2)
        stats["max_us"] = max(r["players"][i]["max_us"] for r in rounds)
        stats["survival_pct"] = round(100*stats["survived"]/len(rounds), 3)
        summary[policy] = stats
    return summary


def invoke(a, *cmd):
    proc = subprocess.run([a.engine, "tgm", *map(str, cmd)], check=True, encoding="utf-8",
                          stdout=subprocess.PIPE, timeout=a.timeout, env=dict(os.environ, RAYON_NUM_THREADS="1"))
    return json.loads(proc.stdout)


def game(a, seed, style, policy):
    flags = ["--seed", seed, "--style", style, "--width", a.width, "--depth", a.depth,
             "--budget-us", a.budget_us, "--nodes", a.nodes, "--previews", a.previews]
    if a.controls:
        flags += ["--controls", "--arr", a.controls["arr"], "--lead", a.controls["lead"]]
        if a.controls["das"] is not None:
            flags += ["--das", a.controls["das"]]
        if a.controls["single"]:
            flags.append("--single-turn")
    for key in ("no_hold", "diagonals", "legacy", "adaptive"):
        if getattr(a, key):
            flags.append("--" + key.replace("_", "-"))
    if a.trace:
        path = a.out / f"{style}-{policy}-{seed}.jsonl"
        flags.extend(["--trace", path])
    if a.mode == "shiranui":
        data = invoke(a, "versus", *flags, "--policy", "target", "--opponent", "safe",
                      "--round-frames", a.round_frames, "--delay-frames", a.delay_frames)
        check_pair(data, seed, style)
        if any(m["rules"].get("controls") != a.controls for m in data):
            raise ValueError("versus controls mismatch")
        expected = data
    else:
        if a.state is not None:
            flags.extend(["--state", a.state])
        if a.level is not None:
            flags.extend(["--level", a.level])
        if a.medals:
            flags.extend(["--medals", a.medals])
        if a.practice:
            flags.append("--practice")
        data = invoke(a, "run", a.mode, *flags, "--samples", "--policy", policy,
                      "--limit", a.limit)
        p = data["position"]
        if p.get("controls") != a.controls:
            raise ValueError("specify the same controls in --state and benchmark flags")
        if (data["seed"] != seed or p["mode"] != MODES[a.mode] or p["style"] != style.capitalize()
                or len(data["latencies_us"]) != data["decisions"]
                or len(data["depths"]) != 7 or sum(data["depths"]) + int("no_action_us" in data) != data["decisions"]):
            raise ValueError(f"invalid run for {style} {policy} {seed}")
        expected = {k: v for k, v in data.items() if k != "latencies_us"}
    if a.trace and invoke(a, "verify", path) != expected:
        raise ValueError(f"verify mismatch for {path}")
    return dict(seed=seed, style=style, policy=policy, data=data)


def arguments(argv):
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("mode", choices=MODES)
    p.add_argument("--engine", type=Path, default=DEFAULT_ENGINE)
    p.add_argument("--out", type=Path, required=True)
    p.add_argument("--style", choices=("ars", "srs", "both"), default="both")
    p.add_argument("--policy", choices=("target", "safe", "both"), default="both")
    p.add_argument("--trace", action="store_true", help="Record and verify every solo run or paired match")
    p.add_argument("--state", type=Path, help="Initial solo position JSON, before explicit overrides")
    p.add_argument("--practice", action="store_true")
    for key in ("no-hold", "diagonals", "legacy", "adaptive"):
        p.add_argument("--" + key, action="store_true")
    p.add_argument("--medals", help="AE initial AC,quads,spins,Pikii")
    p.add_argument("--controls", action="store_true")
    p.add_argument("--single-turn", action="store_true")
    for key in ("das", "arr", "lead"):
        p.add_argument("--"+key, type=int, choices=range(1, 33), metavar="1..32")
    for key, default in dict(start=1000, count=10, jobs=1, width=None, depth=None, nodes=0, budget_us=0,
                             timeout=900, previews=None, level=None, limit=None,
                             delay_frames=None, round_frames=None).items():
        p.add_argument("--"+key.replace("_", "-"), type=int, default=default)
    a = p.parse_args(argv)
    if not a.controls and (a.single_turn or a.das or a.arr or a.lead):
        p.error("button timing flags require --controls")
    a.controls = (dict(das=a.das, arr=a.arr or 1, lead=a.lead or 1, single=a.single_turn)
                  if a.controls else None)
    del a.das, a.arr, a.lead, a.single_turn
    if a.width is None:
        a.width = 12 if a.adaptive else 8
    if a.depth is None:
        a.depth = 5 if a.adaptive else 3
    cap = 3 if a.mode in ("shirase", "ti-master") else 6
    if cap == 3 and (a.no_hold or a.diagonals or a.legacy):
        p.error("input toggles only apply to ae-master and shiranui")
    a.previews = cap if a.previews is None else a.previews
    if min(a.count, a.jobs, a.timeout) < 1 or not 0 <= a.start <= 2**64 - a.count:
        p.error("use positive counts and timeout, and unsigned 64-bit seeds")
    if not (1 <= a.width <= 128 and 1 <= a.depth <= 7 and 0 <= a.nodes < 2**64 and 0 <= a.budget_us < 2**64
            and 0 <= a.previews <= cap):
        p.error("invalid search parameters or preview count")
    if a.mode != "ae-master" and (a.practice or a.medals is not None):
        p.error("--practice and --medals require ae-master")
    if a.medals is not None:
        medals = a.medals.split(",")
        if len(medals) != 4 or any(not (v.isascii() and v.isdecimal() and int(v) <= 3000) for v in medals):
            p.error("--medals requires four comma-separated counts in 0..3000")
    if a.mode == "shiranui":
        if a.state is not None or a.level is not None or a.limit is not None or a.policy != "both":
            p.error("shiranui is target vs safe and does not support solo options")
        a.round_frames = 7200 if a.round_frames is None else a.round_frames
        a.delay_frames = a.delay_frames or 0
        if not 1 <= a.round_frames <= 7200 or not 0 <= a.delay_frames < 2**32:
            p.error("invalid round or delay frames")
    else:
        if a.round_frames is not None or a.delay_frames is not None:
            p.error("--round-frames and --delay-frames require shiranui")
        if a.state is not None:
            a.state = a.state.resolve(strict=True)
        elif a.level is None:
            a.level = 0
        a.limit = 3000 if a.limit is None else a.limit
        max_level = {"ti-master": 998, "ae-master": 2599, "shirase": 1300}[a.mode]
        if not 1 <= a.limit <= 1_000_000 or not 0 <= (a.level or 0) <= max_level:
            p.error("invalid initial level or lock limit")
    a.engine = a.engine.resolve(strict=True)
    a.out.mkdir(parents=True, exist_ok=True)
    if any(a.out.iterdir()):
        p.error("supply a new or empty --out directory")
    return a


def groups_for(a):
    if a.mode not in MODES or a.style not in ("both", "ars", "srs") or a.policy not in ("target", "safe", "both"):
        raise ValueError("invalid mode, style or policy")
    styles = ["ars", "srs"] if a.style == "both" else [a.style]
    policies = ["target", "safe"] if a.policy == "both" else [a.policy]
    if a.mode == "shiranui":
        policies = ["target-vs-safe"]
    return {style: {p: [] for p in policies} for style in styles}


def schedule(a, groups):
    for seed in range(a.start, a.start+a.count):
        for style, policies in groups.items():
            for policy in policies:
                yield seed, style, policy


def main(argv=None):
    a = arguments(argv)
    groups = groups_for(a)
    manifest = dict(vars(a), sha256=hashlib.sha256(a.engine.read_bytes()).hexdigest())
    if a.state is not None:
        manifest["state_sha256"] = hashlib.sha256(a.state.read_bytes()).hexdigest()
    with (a.out / "run.json").open("x") as dst:
        print(json.dumps(manifest, default=str, indent=2), file=dst)
    with (a.out / "games.jsonl").open("x") as dst, ThreadPoolExecutor(a.jobs) as pool:
        tasks = [pool.submit(game, a, *trial) for trial in schedule(a, groups)]
        for task in tasks:
            row = task.result()
            groups[row["style"]][row["policy"]].append(row["data"])
            print(json.dumps(row), file=dst, flush=True)
    if hashlib.sha256(a.engine.read_bytes()).hexdigest() != manifest["sha256"]:
        raise ValueError("engine changed during this batch; results may mix builds")
    if a.state is not None and hashlib.sha256(a.state.read_bytes()).hexdigest() != manifest["state_sha256"]:
        raise ValueError("initial state changed during this batch")
    report = json.dumps(summarize(a, groups), indent=2)
    with (a.out / "summary.json").open("x") as dst:
        print(report, file=dst)
    print(report)


def summarize(a, groups):
    result = {}
    for style, games in groups.items():
        if a.mode == "shiranui":
            result[style] = versus_stats(games["target-vs-safe"])
            continue
        result[style] = {p: solo_stats(values, a.budget_us) for p, values in games.items()}
        if len(games) == 2:
            pairs = [(milestones(t), milestones(s)) for t, s in zip(games["target"], games["safe"], strict=True)]
            result[style]["pairs"] = len(pairs)
            result[style]["paired"] = {
                k: dict(target_only=sum(t[k] and not s[k] for t, s in pairs),
                        safe_only=sum(s[k] and not t[k] for t, s in pairs)) for k in pairs[0][0]}
    return result


if __name__ == "__main__":
    try:
        main()
    except (ValueError, KeyError, OSError, subprocess.SubprocessError) as exc:
        sys.exit(str(exc))
