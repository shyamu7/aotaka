#!/usr/bin/env python3
"""Rebuild recorded TGM batches from their actions, without running either policy."""

import argparse
import hashlib
import json
from pathlib import Path
import subprocess
import sys
from types import SimpleNamespace

import tgm_bench as bench


def first_press(action, entry, lead):
    """One-based update of the first non-neutral sample from the last lock."""
    path = action["path"]
    if action["hold"] or path["entry"]["x"] or path["entry"]["irs"]:
        return lead + path["entry"].get("late", 0) + 1
    for tick, key in enumerate(path["inputs"], entry+1):
        if key["x"] or key["turn"] or key["drop"] != "None":
            return tick
    return None


def press_stats(samples, lag):
    # At 60 updates/s the first sample after lock is due 1/60 s later.
    # Include capture/dispatch only as a separate caller-supplied scenario.
    def missed(extra):
        return sum((latency+extra)*60 > tick*1_000_000 for latency, tick, _ in samples)

    return dict(plans=len(samples), buffered=sum(warm for _, _, warm in samples),
                compute_late=missed(0), lag_us=lag, with_lag_late=missed(lag))


def versus_entries(steps, matches):
    # Each seat has its own lock clock. Pending actions count even when the
    # opponent ends the round before their execution. The next round resets both.
    plans = (step for step in steps if "seat" in step)
    for match in matches:
        for rnd in match["rounds"]:
            previous = [0, 0]
            for _ in range(sum(p["decisions"] for p in rnd["players"])):
                step = next(plans, None)
                if step is None:
                    raise ValueError("missing versus plan")
                seat, action = step["seat"], step["action"]
                active = len(action["path"]["inputs"]) if action else 0
                entry = step["at"] - previous[seat] - active
                if entry < 0:
                    raise ValueError("negative versus entry")
                previous[seat] = step["at"]
                yield step, entry
    if next(plans, None) is not None:
        raise ValueError("extra versus plan")


def check_settings(a, header, seed, style, policy):
    cfg = dict(width=a.width, depth=a.depth, adaptive=a.adaptive, nodes=a.nodes, budget_us=a.budget_us)
    flags = dict(legacy=a.legacy, diagonals=a.diagonals, no_hold=a.no_hold)
    if header["seed"] != seed:
        raise ValueError("seed mismatch")
    controls = getattr(a, "controls", None)
    if a.mode == "shiranui":
        rules = dict(flags, previews=a.previews, delay_frames=a.delay_frames, round_frames=a.round_frames)
        if controls is not None:
            rules["controls"] = controls
        if (header["styles"] != [style.capitalize()]*2 or header["rules"] != rules
                or header["configs"] != [dict(cfg, policy=p) for p in ("Target", "Safe")]):
            raise ValueError("versus settings mismatch")
        return
    s = header["initial"]
    if s.get("controls") != controls:
        raise ValueError("solo controls mismatch")
    if (s["mode"] != bench.MODES[a.mode] or s["style"] != style.capitalize()
            or header["previews"] != a.previews or header["max_locks"] != a.limit
            or header["config"] != dict(cfg, policy=policy.capitalize())
            or a.level is not None and s["level"] != a.level):
        raise ValueError("solo settings mismatch")
    # With --state, a false switch leaves the supplied setting unchanged.
    flags["practice"] = a.practice
    for key, value in flags.items():
        actual = s["ae"]["practice"] if key == "practice" else s[key]
        if (value or not getattr(a, "state", None)) and actual != value:
            raise ValueError(f"wrong setting {key}")
    if a.medals:
        medals = s["ae"]["medals"]
        if [medals[k] for k in ("ac", "quads", "spins", "pikii")] != list(map(int, a.medals.split(","))):
            raise ValueError("wrong initial medals")


def solo_timings(stream, pos, measure, style, policy):
    """Legacy no-action turns used an unmeasured placeholder."""
    times = []
    for turn in map(json.loads, stream):
        if turn.get("action") is None:
            if turn.get("search", {}).get("measured_no_action"):
                times.append(turn["search"]["latency_us"])
            continue
        us = turn["search"]["latency_us"]
        times.append(us)
        if measure and not turn["event"]["expired"]:
            measure(style, policy, turn["action"], pos["entry"], us)
        pos = turn["position"]
    return times


def audit(folder, options):
    # Treat the archive as data. In particular, never start the executable
    # named in run.json or follow its original --state/--out locations.
    a = SimpleNamespace(**json.loads((folder/"run.json").read_bytes()))
    if (a.trace is not True or type(a.count) is not int or type(a.start) is not int
            or a.count <= 0 or not 0 <= a.start <= 2**64-a.count):
        raise ValueError("expected a recorded batch with a valid seed range")
    groups = bench.groups_for(a)
    graded = bench.groups_for(a) if a.mode == "ae-master" else {}
    samples = {s: {p: [] for p in ("target", "safe")} for s in groups}
    presses = {s: {p: [] for p in ("target", "safe")} for s in groups}
    controls = getattr(a, "controls", None)

    def measure(style, player, action, entry, us):
        if controls and action:
            tick = first_press(action, entry, controls["lead"])
            if tick is not None:
                presses[style][player].append((us, tick, tick <= entry))

    initial = {}
    traces = 0
    with (folder/"games.jsonl").open() as rows:
        for seed, style, policy in bench.schedule(a, groups):
            item = json.loads(next(rows, "null"))
            if not item or (item["seed"], item["style"], item["policy"]) != (seed, style, policy):
                raise ValueError(f"missing or misplaced row {traces+1}")
            trace = folder / f"{style}-{policy}-{seed}.jsonl"
            data = item["data"]
            pair = a.mode == "shiranui"
            actual = bench.invoke(options, "verify", trace)
            expected = data if pair else {k: v for k, v in data.items() if k != "latencies_us"}
            if graded:
                # Old v1 batches lack the derived field. Compare every saved
                # value and report the new estimate from the verified replay.
                graded[style][policy].append(actual)
                if "rounds_estimate" not in expected and "rounds_estimate" in actual:
                    expected["rounds_estimate"] = actual["rounds_estimate"]
            if actual != expected:
                raise ValueError(f"{trace.name} result mismatch")
            if pair:
                bench.check_pair(data, seed, style)
            with trace.open() as stream:
                h = json.loads(stream.readline())
                check_settings(a, h, seed, style, policy)
                if pair:
                    for step, entry in versus_entries(map(json.loads, stream), data):
                        player = ("target", "safe")[step["seat"]]
                        samples[style][player].append(step["latency_us"])
                        measure(style, player, step["action"], entry, step["latency_us"])
                else:
                    if initial.setdefault(style, h["initial"]) != h["initial"]:
                        raise ValueError(f"{trace.name} initial state changed")
                    times = solo_timings(stream, h["initial"], measure if controls else None, style, policy)
                    if times != data["latencies_us"] or len(times) != data["decisions"]:
                        raise ValueError(f"{trace.name} per-decision timing mismatch")
                    samples[style][policy].extend(times)
            groups[style][policy].append(data)
            traces += 1
        if next(rows, None) is not None:
            raise ValueError("unexpected trailing game")
    summary = bench.summarize(a, groups)
    if summary != json.loads((folder/"summary.json").read_bytes()):
        raise ValueError("summary mismatch")
    latency = {}
    decisions = 0
    for style, players in samples.items():
        latency[style] = {}
        for name, times in players.items():
            if name not in summary[style]:
                continue
            if len(times) != summary[style][name]["decisions"]:
                raise ValueError("decision count mismatch")
            latency[style][name] = dict(bench.latency_stats(times, a.budget_us), decisions=len(times))
            if controls:
                latency[style][name]["first_press"] = press_stats(
                    presses[style][name], getattr(options, "input_lag_us", 0))
            decisions += len(times)
    result = dict(mode=a.mode, traces=traces, decisions=decisions, latency=latency)
    if graded:
        result["rounds_estimates"] = {
            style: {policy: bench.rounds_stats(games) for policy, games in players.items()}
            for style, players in graded.items()}
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("folders", type=Path, nargs="+", help="Batch directories generated with --trace")
    parser.add_argument("--engine", type=Path, default=bench.DEFAULT_ENGINE)
    parser.add_argument("--timeout", type=int, default=900, help="Seconds per replay")
    parser.add_argument("--input-lag-us", type=int, default=0,
                        help="Additional capture/dispatch delay for the 60 Hz first-press estimate")
    a = parser.parse_args()
    if a.input_lag_us < 0:
        parser.error("input lag must be nonnegative")
    if a.timeout < 1 or len(set(p.resolve() for p in a.folders)) != len(a.folders):
        parser.error("use distinct directories and a positive timeout")
    a.engine = a.engine.resolve(strict=True)
    digest = hashlib.sha256(a.engine.read_bytes()).hexdigest()
    groups = {}
    for folder in a.folders:
        try:
            groups[str(folder)] = audit(folder, a)
        except (AttributeError, KeyError, TypeError, ValueError, OSError, IndexError, subprocess.SubprocessError) as exc:
            sys.exit(f"{folder}: {exc}")
    if hashlib.sha256(a.engine.read_bytes()).hexdigest() != digest:
        sys.exit("verifier changed during audit")
    print(json.dumps(dict(verifier_sha256=digest, groups=groups,
                          traces=sum(g["traces"] for g in groups.values()),
                          decisions=sum(g["decisions"] for g in groups.values())), indent=2))


if __name__ == "__main__":
    try:
        main()
    except OSError as exc:
        sys.exit(str(exc))
