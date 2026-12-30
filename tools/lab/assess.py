"""Compare search policies at a common expansion cap with seat-swapped replays."""
import argparse
from collections import Counter
from datetime import datetime, timezone
import json
import math
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time

from . import ENGINE, digest, encode
from .frames import decode
from .optimize import Arena, _run
from .samples import SEATS, _check, _jstris, _result, _tetrio

RULES = {"jstris": "jstris", "s1": "tetrio-s1", "s2": "tetrio-s2"}
ALGORITHMS = ("beam", "graph", "multi", "puct", "dag", "auto")


def measured(command, timeout):
    """Reap exactly this engine, not the cumulative high water mark of other games."""
    begin = time.monotonic()
    with tempfile.TemporaryFile() as stdout, tempfile.TemporaryFile() as stderr:
        with subprocess.Popen(command, stdout=stdout, stderr=stderr) as proc:
            while True:
                pid, status, usage = os.wait4(proc.pid, os.WNOHANG)
                if pid:
                    proc.returncode = os.waitstatus_to_exitcode(status)
                    break
                if time.monotonic() - begin > timeout:
                    proc.kill()
                    raise TimeoutError("对局超过时限")
                time.sleep(.005)
            wall = time.monotonic() - begin
            if proc.returncode:
                stderr.seek(0)
                raise ValueError(stderr.read(1200).decode(errors="replace"))
        stdout.seek(0)
        return stdout.read(), dict(wall_ms=round(wall*1000, 3),
            cpu_ms=round((usage.ru_utime + usage.ru_stime)*1000, 3),
            rss_bytes=usage.ru_maxrss * (1 if sys.platform == "darwin" else 1024))


def replay(engine, path, game, seed, frozen, raw):
    meta = json.loads(Path(str(path) + ".config.json").read_bytes())
    _check(meta["config"]["digest"] == frozen and meta["seed"] == seed
           and meta["record_sha256"] == digest(path.read_bytes()), "归档摘要或种子不一致")
    if game == "jstris":
        verdict = json.loads(_run(engine, "frames", path))
        frames = decode(game, path, verdict)[0]
        rows = list(_jstris(verdict, meta, frames))
        final = verdict["frames"][-1]
    else:
        record = json.loads(path.read_bytes())
        verdict = json.loads(_run(engine, game + "-replay", path))
        _check(verdict == record["summary"] == json.loads(raw), "两季回放裁判摘要不符")
        rows = list(_tetrio(record, meta["config"]))
        details = {(a["side"], a["ply"]): d for a, d in
                   zip(record["actions"], record["decisions"], strict=True)}
        for i, ply, _, _, _, note, _ in rows:
            decision = details[i, ply]
            for key in ("us", "expired", "fallback", "work", "decision"):
                note[key] = decision.get(key)
        final = verdict["sides"]
    _check(int(verdict["seed"]) == seed, "回放种子不一致")
    winner = _result(game, verdict)
    sides = [analyze([r for r in rows if r[0] == i]) for i in range(2)]
    for seat, recorded in zip(sides, final, strict=True):
        _check(seat["locks"] == recorded["locks"] and seat["sent"] == recorded["sent"],
               "锁定或实发总数与裁判不符")
        seat["stop"] = recorded.get("stop")
    for i, seat in enumerate(sides):
        if winner == 1-i or winner == "double":
            seat["loss_window"] = loss_window(seat["last_locks"])
    return winner, sides, meta["record_sha256"]


def loss_window(turns):
    """Observable end conditions. No hidden queue or hypothetical best action."""
    meters = [t["pending"] for t in turns if t["pending"] is not None]
    return dict(locks=len(turns), peak_height=max((t["height"] for t in turns), default=None),
                peak_pending=max(meters, default=None), rises=sum(t["rise"] for t in turns),
                cancelled=sum(t["cancelled"] for t in turns), sent=sum(t["sent"] for t in turns),
                fallbacks=sum(t["fallback"] for t in turns))


def episodes(turns):
    """One observation per route, not one per repeated proposal."""
    pc = wide = None
    for t in turns:
        ply = t["ply"]
        if not pc and t["target"]:
            pc = (ply, ply + t["target"] - 1)
        if pc:
            start, due = pc
            cause = ("success" if t["pc"] else "rise" if t["rise"] else
                     t["reset"] if ply > start and isinstance(t["reset"], str) and t["reset"] else
                     "expired" if ply >= due else None)
            if cause:
                yield dict(kind="pc", start=start, end=ply, due=due, reason=cause)
                pc = None
        channel = t["channel"]
        if wide and wide[1] != channel:
            yield dict(kind="wide", start=wide[0], end=ply, channel=wide[1],
                       reason="switch" if channel is not None else "abandoned")
            wide = None
        if channel is not None and (wide or not t["lines"]):
            if not wide:
                wide = (ply, channel)
            cause = ("success" if t["lines"] else "rise" if t["rise"] else
                     "cut" if t["cut"] else None)
            if cause:
                yield dict(kind="wide", start=wide[0], end=ply, channel=channel, reason=cause)
                wide = None
    for kind, active in (("pc", pc), ("wide", wide)):
        if active:
            yield dict(kind=kind, start=active[0], end=turns[-1]["ply"], reason="censored")


def analyze(rows):
    turns, timings = [], []
    counters, chosen = Counter(), Counter()
    peak = combo = longest = 0
    for _, ply, tick, obs, action, note, actual in rows:
        interval = note.get("interval") or {}
        us = interval.get("elapsed_us", note.get("us", note.get("elapsed_us")))
        if us is not None:
            _check(type(us) is int and us >= 0, "非法延迟")
            timings.append(us)
        graph, work = note.get("exploration") or {}, note.get("work") or {}
        peak = max(peak, graph.get("resident_bytes", 0))
        chosen[graph.get("algorithm", "beam")] += 1
        counters["expansions"] += work.get("expansions", 0)
        if work.get("max_expansions"):
            _check(work["expansions"] <= work["max_expansions"], "单手展开数超过预算")
        counters["cache_hits"] += interval.get("cache_hits", 0)
        counters["exhausted"] += bool(work.get("exhausted"))
        counters["expired"] += bool(note.get("expired") or work.get("stop") == "deadline")
        counters["fallback"] += bool(note.get("fallback"))
        counters["applied"] += bool(graph.get("applied"))
        dag = graph.get("dag") or {}
        counters["carried"] += dag.get("carried", 0)
        counters["relinked"] += dag.get("relinked", 0)
        counters["parallel_locks"] += dag.get("peak_lanes", 0) > 1
        counters["pc_overlap"] += bool(note.get("pc_overlap"))
        reset = note.get("pc_reset") or (note.get("resources") or {}).get("pc_reset")
        counters["pc_expectation"] += isinstance(reset, dict) and bool(reset.get("expectation"))
        counters["spin_clears"] += int(action["spin"].lower() == "full" and actual["lines"] > 0)
        for key in ("lines", "raw", "sent", "cancelled", "rise", "pc", "dug", "released", "crossed"):
            counters[key] += actual.get(key, 0)
        combo = combo + 1 if actual["lines"] else 0
        longest = max(longest, combo)
        first = (note.get("campaign") or {}).get("first") or {}
        hint = note.get("pc_hint") or {}
        target = (note.get("plan") or {}).get("pc_at")
        if hint.get("selected"):
            target = hint["locks"]
        turns.append(dict(ply=ply, tick=tick, height=max(obs["board"]).bit_length(),
            pending=obs["pending"], input=action["input"], target=target, b2b=obs["b2b"],
            reset=reset,
            channel=first.get("channel") if first.get("kind") == "four_wide" else None,
            cut=bool(first.get("ren_cost") or first.get("can_continue") is False),
            fallback=bool(note.get("fallback")), **actual))
    return dict(locks=len(turns), sent=counters["sent"], totals=dict(counters), timings=timings,
                peak_graph_bytes=peak, algorithms=dict(chosen), max_chain=longest,
                episodes=list(episodes(turns)), last_locks=turns[-6:])


def percentile(seq, percent):
    return sorted(seq)[math.ceil(len(seq)*percent/100)-1] if seq else None


def summarize(games, seat):
    sides = [g["seats"][seat] for g in games]
    delays = [t for s in sides for t in s["timings"]]
    counts, modes = Counter(), Counter()
    outcomes = Counter(g["result"] for g in games)
    for s in sides:
        counts.update(s["totals"])
        modes.update(s["algorithms"])
    tactics = {}
    for kind in ("pc", "wide"):
        reasons = Counter(e["reason"] for s in sides for e in s["episodes"] if e["kind"] == kind)
        resolved = reasons.total() - reasons["censored"]
        tactics[kind] = dict(reasons=dict(reasons), resolved=resolved,
                             success_rate=reasons["success"]/resolved if resolved else None)
    rival = "baseline" if seat == "candidate" else "candidate"
    locks = sum(s["locks"] for s in sides)
    return dict(wins=outcomes[seat], losses=outcomes[rival], limit=outcomes["limit"],
                double=outcomes["double"], totals=dict(counts), locks=locks, tactics=tactics,
                sent_delta=counts["sent"] - sum(g["seats"][rival]["sent"] for g in games),
                raw_per_line=counts["raw"]/counts["lines"] if counts["lines"] else None,
                max_chain=max(s["max_chain"] for s in sides), algorithms=dict(modes),
                peak_graph_bytes=max(s["peak_graph_bytes"] for s in sides),
                latency_samples=len(delays), p50_us=percentile(delays, 50),
                p95_us=percentile(delays, 95), max_us=max(delays, default=None))


def budget(cfg):
    left, right = cfg["left"], cfg["right"]
    _check(left["search"] == right["search"] and not left["search"]["budget_us"]
           and left["search"].get("max_expansions", 0) > 0,
           "需要等宽、等深、相同正展开上限且关闭墙钟截断")
    _check(left["opponent"]["enabled"] == right["opponent"]["enabled"], "对手可见权限不对称")
    return dict(**left["search"], workers=cfg["limits"]["workers"], visibility=cfg["game"]["visibility"])


def assessment(args, engine, folder, game, algorithm, stream):
    match = args.match_config or Path(f"config/matches/{game}-adaptive.toml")
    flags = ["--set", f"left.exploration.algorithm={algorithm}"]
    if algorithm != "dag" and args.match_config:
        flags.extend(["--set", "left.exploration.persistent=false", "--set", "left.exploration.ponder=false",
                      "--set", "left.exploration.background=false"])
    for seat in SEATS:
        flags.extend(["--set", f"{seat}.search.max_expansions={args.max_expansions}"])
    cfg = json.loads(_run(engine, "config", "--match-config", match, *flags))
    _check(cfg["game"]["rules"] == RULES[game], "模板规则与 --games 不一致")
    limits = budget(cfg)
    directory = folder / game / algorithm
    j = game == "jstris"
    arena = Arena(engine, cfg, directory, args.j_pps if j else args.pps, None if j else args.frames)
    games = []
    fixtures = []
    for i in range(2):
        dest = directory / SEATS[i]
        dest.mkdir()
        frozen = arena._fixtures(dest, SEATS[::-1] if i else SEATS)
        expected = json.loads(_run(engine, "config", "--match-config", frozen))["digest"]
        fixtures.append((frozen, expected))
    for seed in range(args.seed, args.seed + args.pairs):
        for i, (frozen, expected) in enumerate(fixtures):
            path = frozen.parent / (str(seed) + (".tmr" if j else ".json"))
            raw, usage = measured([engine, "play", "--match-config", frozen, "--expect-config",
                                   expected, "--seed", str(seed), "--out", path, *arena.options], args.timeout)
            winner, sides, sha = replay(engine, path, game, seed, expected, raw)
            result = winner if isinstance(winner, str) else ("candidate" if winner == i else "baseline")
            entry = dict(game=game, algorithm=algorithm, seed=seed, candidate=SEATS[i],
                         path=str(path.relative_to(folder)), sha256=sha, config=expected, usage=usage,
                         seats=dict(candidate=sides[i], baseline=sides[1-i]), result=result)
            stream.write(encode(entry) + b"\n")
            stream.flush()
            games.append(entry)
    peak = max(g["usage"]["rss_bytes"] for g in games)
    c = summarize(games, "candidate")
    c["pair_points"] = [sum({"candidate":1,"baseline":0,"limit":.5,"double":.5}[g["result"]]
                            for g in games[k:k+2]) for k in range(0,len(games),2)]
    b = summarize(games, "baseline")
    alarms = []
    if args.max_rss_mib and peak > args.max_rss_mib * 2**20:
        alarms.append("rss")
    if args.max_p95_us and (c["p95_us"] is None or c["p95_us"] > args.max_p95_us):
        alarms.append("candidate_p95")
    return dict(game=game, algorithm=algorithm, pairs=args.pairs, start=args.seed, limits=limits,
                source_digest=cfg["digest"], options=arena.options, candidate=c, baseline=b,
                peak_rss_bytes=peak, alarms=alarms)


def run(args):
    engine = Path(args.engine).resolve(strict=True)
    _check(args.seed >= 0 and args.seed + args.pairs <= 2**32 and args.pairs > 0, "无效种子范围")
    _check(not args.match_config or len(args.games) == 1, "自定义模板只接受一种规则")
    for values in (args.games, args.algorithms):
        _check(len(values) == len(set(values)), "重复规则或算法")
    for value in (args.timeout, args.max_expansions, args.max_p95_us, args.max_rss_mib):
        _check(value is None or (math.isfinite(value) and value > 0), "上限必须为有限正数")
    folder = args.out or Path("artifacts/benchmarks/assessment") / datetime.now(
        timezone.utc).strftime("%Y%m%dT%H%M%S-%fZ")
    folder.mkdir(parents=True)
    engine_hash = digest(engine.read_bytes())
    runs = []
    meta = dict(schema=1, engine_sha256=engine_hash, runs=runs,
                thresholds=dict(max_p95_us=args.max_p95_us, max_rss_mib=args.max_rss_mib))
    print(folder, flush=True)
    try:
        with (folder / "games.jsonl").open("xb") as stream:
            for game in args.games:
                for algorithm in args.algorithms:
                    row = assessment(args, engine, folder, game, algorithm, stream)
                    runs.append(row)
                    c = row["candidate"]
                    print(game, algorithm, c["locks"], c["sent_delta"], c["p95_us"], row["alarms"], flush=True)
        _check(engine_hash == digest(engine.read_bytes()), "运行期间引擎已变化")
        failed = any(r["alarms"] for r in runs)
        meta["status"] = "alarm" if failed else "complete"
        pending = folder / ".pending"
        pending.write_bytes(encode(meta))
        pending.rename(folder / "summary.json")
        return int(failed)
    except (Exception, KeyboardInterrupt) as error:
        (folder / "failed.json").write_bytes(encode(dict(error=type(error).__name__, completed=len(runs))))
        raise


def parser():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--engine", default=ENGINE)
    p.add_argument("--out", type=Path, help="new directory (must not exist)")
    p.add_argument("--games", choices=RULES, nargs="+", default=list(RULES))
    p.add_argument("--match-config", type=Path)
    p.add_argument("--algorithms", choices=ALGORITHMS, nargs="+", default=list(ALGORITHMS))
    p.add_argument("--seed", type=int, default=17300)
    p.add_argument("--pairs", type=int, default=2)
    p.add_argument("--j-pps", type=float, default=.5)
    p.add_argument("--pps", type=float, default=3)
    p.add_argument("--frames", type=int, default=480)
    p.add_argument("--max-expansions", type=int, default=64)
    p.add_argument("--timeout", type=float, default=180)
    p.add_argument("--max-p95-us", type=int)
    p.add_argument("--max-rss-mib", type=float)
    return p


if __name__ == "__main__":
    os.environ.pop("AOTAKA_DEBUG_LOG", None)
    os.environ.pop("AOTAKA_TRAINING_TRACE", None)
    try:
        sys.exit(run(parser().parse_args()))
    except (OSError, ValueError, subprocess.SubprocessError) as error:
        sys.exit(str(error))
