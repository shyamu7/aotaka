"""Paired offline S2 experiments. A seed and both seat assignments are one unit."""

import argparse
from bisect import bisect_left
import concurrent.futures
from collections import Counter, defaultdict, deque
import hashlib
import json
import math
from pathlib import Path
import platform
import random
import re
import shutil
import statistics
import subprocess
import sys
import time


def first_bag(seed):
    bag = list("IOTSZJL")
    for i in range(6, 0, -1):
        seed = (1664525 * seed + 1013904223) & 0xFFFFFFFF
        j = (seed * (i + 1)) >> 32
        bag[i], bag[j] = bag[j], bag[i]
    return "".join(bag)


def seeds(group, size):
    """Disjoint groups by low 12 bits, balanced last piece and unique first bags."""
    if not (0 <= group < 4096 and 1 <= size <= 504):
        raise ValueError("group 0..4095, pairs 1..504")
    rng = random.Random(group)
    used = set()
    result = []
    while len(result) < size:
        last = "IOTSZJL"[(len(result) + group) % 7]
        seed = (rng.getrandbits(20) << 12) | group
        bag = first_bag(seed)
        if bag[-1] == last and bag not in used:
            used.add(bag)
            result.append(seed)
    return result


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def rival_identity(opts):
    if not opts.rival:
        return {}
    identity = {"rival_sha256": digest(Path(opts.rival))}
    if opts.rival_root:
        root = Path(opts.rival_root)
        # The reference uses built-in defaults for missing files.
        identity["rival_config_sha256"] = {
            name: digest(root / name) if (root / name).is_file() else None
            for name in ("profile.json", "weights.json")
        }
    return identity


def recorded_command(argv):
    # Leave paths to local opponent programs and configuration out of the manifest.
    args = list(argv)
    for i, arg in enumerate(argv):
        key, sep, _ = arg.partition("=")
        if key in ("--rival", "--rival-root"):
            if sep:
                args[i] = key + "=<local>"
            elif i + 1 < len(args):
                args[i + 1] = "<local>"
    return args


def percentiles(samples):
    if not samples:
        return {}
    values = sorted(samples)
    return {f"p{q}": values[math.ceil(q * len(values) / 100) - 1] for q in (50, 95, 99)}


def estimate(deltas):
    """Bootstrap whole paired seeds. Never resample individual games or locks."""
    if not deltas:
        return {"n": 0}
    rng = random.Random(20261229)
    draws = sorted(
        sum(rng.choices(deltas, k=len(deltas))) / len(deltas) for _ in range(5000)
    )
    return {
        "n": len(deltas),
        "mean": statistics.mean(deltas),
        "ci95": [draws[124], draws[4874]],
        "positive": sum(d > 0 for d in deltas),
        "negative": sum(d < 0 for d in deltas),
    }


def score(result, side):
    if result in ("double_ko", "limit"):
        return 0.5
    if result not in ("p1", "p2"):
        raise ValueError(f"unscored game: {result}")
    return float(result == f"p{side+1}")


def accounting(log):
    """Attribute final packets, including split rises, to the original sender."""
    stats = [Counter(clears=0, singles=0, lines=0) for _ in range(2)]
    packets = {}
    stored = [0, 0]
    bursts = [(deque(), deque()), (deque(), deque())]
    previous_frame = None
    for event in log["events"]:
        i = event["side"]
        out = stats[i]
        if event["frame"] == previous_frame:
            stats[0]["simultaneous"] += 1
            stats[1]["simultaneous"] += 1
        previous_frame = event["frame"]
        raw = sum(event["raw"])
        sent = sum(event["sent"])
        paid = event["cancelled"] - event["extra"]
        if raw != paid + event["crossed"] + sent:
            raise ValueError("nonconserving attack")
        out["locks"] += 1
        second, four = bursts[i]
        second.append((event["frame"], sent))
        while second[0][0] <= event["frame"] - 60:
            second.popleft()
        four.append(sent)
        if len(four) > 4:
            four.popleft()
        out["peak_60f"] = max(out["peak_60f"], sum(lines for _, lines in second))
        out["peak_4"] = max(out["peak_4"], sum(four))
        out["cleared_garbage"] += event["dig"]
        out["raw"] += raw
        out["sent"] += sent
        for key in ("extra", "cancelled", "crossed", "released"):
            out[key] += event[key]
        out["pc"] += event["pc"]
        clear = event["lines"] > 0
        spin = clear and event["spin"] != "None"
        ren = (event.get("combo") or 0) > 0
        dig = event["dig"] > 0
        out["lines"] += event["lines"]
        out["clears"] += clear
        out["spins"] += spin
        out["spin_dig"] += spin and dig
        out["spin_ren"] += spin and ren
        out["spin_dig_ren"] += spin and dig and ren
        if event["lines"] == 1:
            out["singles"] += 1
            out["single_ren"] += ren
            # Mutually exclusive. An attack spent on defense still counts.
            # A zero-attack single can repair the stack or continue a combo.
            if spin:
                out["single_spin"] += 1
            elif event["released"]:
                out["single_release"] += 1
            elif dig:
                out["single_dig"] += 1
            elif raw:
                out["single_attack"] += 1
            else:
                out["single_plain_zero"] += 1
                out["single_plain_zero_ren"] += ren
        stored[i] = (event["b2b"] or 0) if (event["b2b"] or 0) >= 4 else 0
        if event["released"]:
            out["releases"] += 1
            out["release_at"] += out["locks"]
            out["release_defense"] += min(event["released"], paid)
            out["release_crossed"] += min(
                max(event["released"] - paid, 0), event["crossed"]
            )
        # Surge is the first three raw packets. Defense and same-frame
        # crossing remove prefixes in that order, retaining packet boundaries.
        release = max(0, event["released"] - paid - event["crossed"])
        out["release_sent"] += release
        for j, lines in enumerate(event["sent"]):
            if 0 < release < lines:
                raise ValueError("mixed surge/regular packet")
            packets[i, event["frame"], j] = [lines, release > 0]
            release = max(0, release - lines)
        if release:
            raise ValueError("missing release packets")
        for frame, j, lines in event["risen"]:
            p = packets[1 - i, frame, j]
            p[0] -= lines
            if p[0] < 0:
                raise ValueError("packet rose more than once")
            out["risen"] += lines
            stats[1 - i]["delivered"] += lines
            if p[1]:
                stats[1 - i]["release_delivered"] += lines
        if out["locks"] in (7, 14, 21):
            k = out["locks"]
            out[f"seen{k}"] += 1
            for key in ("raw", "sent", "cancelled", "crossed"):
                out[f"{key}{k}"] = out[key]
    for i, side in enumerate(log["summary"]["sides"]):
        for key in (
            "locks",
            "raw",
            "sent",
            "extra",
            "cancelled",
            "crossed",
            "released",
            "risen",
        ):
            if stats[i][key] != side[key]:
                raise ValueError(f"summary mismatch: {key}")
        if side["stop"] in ("BlockOut", "Overflow"):
            stats[i]["unspent_on_death"] += stored[i]
        for key in ("early", "late", "forced"):
            stats[i][key] += side[key]
        if "recoveries" in side:
            stats[i]["recoveries"] += side["recoveries"]
            stats[i]["max_lag"] = max(stats[i]["max_lag"], side["max_lag"])
    return stats


def clock_metrics(s, frames, a, d):
    """Score forecasts after play. Ignore openers and censored observations."""
    forecast = d.get("reply_frames")
    enemy = a.get("opponent")
    if not forecast or not enemy or not enemy["locks"]:
        return
    ours, theirs = frames[a["side"]], frames[1 - a["side"]]
    # The public count already includes all locks at the decision frame.
    n = enemy["locks"]
    # A faster opponent can lock multiple times during one of our moves.
    # The scenario model covers two, but the judge can see a later collision.
    landing = ours[a["ply"] - 1] if a["ply"] <= len(ours) else None
    if landing is not None:
        j = bisect_left(theirs, landing, lo=n)
        actual = j < len(theirs) and theirs[j] == landing
        s["clock_overlap_seen"] += 1
        s["clock_overlap_actual"] += actual
        s["clock_overlap_miss"] += (landing in forecast) != actual
        s["clock_overlap_beyond_two"] += actual and j >= n + 2
    if n >= len(theirs):
        return
    s["clock_fitted"] += d["cadence_fitted"]
    gap = max(enemy["interval"], 1)
    next_frame = max(enemy["frame"] + gap, a["start"] + 1)
    for j, (predicted, actual) in enumerate(zip(forecast, theirs[n : n + 2]), 1):
        s[f"clock_seen{j}"] += 1
        s[f"clock_miss{j}"] += predicted != actual
        s[f"clock_error{j}"] += abs(predicted - actual)
        s[f"clock_changed{j}"] += predicted != next_frame + (j - 1) * gap
    if landing is not None:
        # Keep next-vs-next as a separate diagnostic.
        s["clock_tie_seen"] += 1
        s["clock_tie_miss"] += (forecast[0] == landing) != (theirs[n] == landing)


def single_context(stats, actions, events):
    """Separate zero-attack singles by observation, then by the next real lock.

    The continuation is only a retrospective label. An isolated clear can still
    set up a later attack. Do not count an unfinished input as a broken chain.
    """
    def holes(board):
        return sum(c.bit_length() - c.bit_count() for c in board)

    locks = [[], []]
    for e in events:
        locks[e["side"]].append(e)
    seen = [0, 0]
    for s in stats:
        s["quiet_locks"] = 0
    for a in actions:
        i = a["side"]
        ply = a["ply"]
        if ply != seen[i] + 1:
            raise ValueError("nonconsecutive replay actions")
        seen[i] = ply
        if ply > len(locks[i]):
            continue
        e = locks[i][ply - 1]
        s = stats[i]
        quiet = not a["incoming"] and max(a["board"]).bit_length() <= 12
        s["quiet_locks"] += quiet
        if (e["lines"] != 1 or e["spin"] != "None" or e["released"]
                or e["dig"] or e["pc"] or sum(e["raw"])):
            continue
        if not quiet:
            group = "pressure"
        elif (e["combo"] or 0) > 0:
            group = "ren"
        elif holes(e["board"]) < holes(a["board"]):
            group = "repair"
        elif ply == len(locks[i]):
            group = "censored"
        elif locks[i][ply]["lines"]:
            group = "continued"
        else:
            group = "isolated"
        s["plain_zero_" + group] += 1
    if any(n < len(side) for n, side in zip(seen, locks)):
        raise ValueError("missing action for lock")


def metrics(log):
    stats = accounting(log)
    single_context(stats, log["actions"], log["events"])
    frames = [[], []]
    for event in log["events"]:
        frames[event["side"]].append(event["frame"])
    speed = [[], []]
    budget = log["settings"]["budget_us"]
    for a, d in zip(log["actions"], log["decisions"], strict=True):
        if d is None:
            continue
        i = a["side"]
        speed[i].append(d["us"])
        s = stats[i]
        clock_metrics(s, frames, a, d)
        s["decisions"] += 1
        s["over_budget"] += bool(budget and d["us"] > budget)
        s["expanded"] += d["expanded"]
        s["depth_sum"] += d["depth"]
        if d.get("external"):
            if log["settings"]["styles"][i] != "tbp" or not 0 <= d["suggest_us"] <= d["us"]:
                raise ValueError("unexpected external timing record")
            s["external_decisions"] += 1
            s["external_suggest_us"] += d["suggest_us"]
            s["zero_spin_equivalent"] += d["zero_spin_equivalent"]
            # The child does not expose the local beam's internal counters.
            continue
        s["expired"] += d["expired"]
        s["fallback"] += d["fallback"]
        s["extended"] += d.get("planned_depth", 0) > log["settings"]["depth"]
        if d["expired"]:
            s["expired_straight"] += d["depth"] == 0
            s["expired_partial"] += d["depth"] > 0
        s["reranked"] += d["selected"] != 0
        # Condition on the public state, never the result or the chosen move.
        if not a["incoming"] and max(a["board"][3:7]).bit_length() >= 19:
            s["high_quiet"] += 1
            s["high_changed"] += d["selected"] != 0
            summary = log["summary"]["sides"][i]
            locks = summary["locks"] - a["ply"] + 1
            dead = summary["stop"] in ("BlockOut", "Overflow")
            for n in (5, 10):
                if locks >= n or dead:
                    s[f"high_seen{n}"] += 1
                    s[f"high_alive{n}"] += not dead or locks > n
        if (a["b2b"] or 0) >= 4:
            s["charged"] += 1
            if "release_by_lines" in d:
                for n, (generated, retained) in enumerate(
                    zip(
                        d["release_by_lines"],
                        d["retained_release_by_lines"],
                        strict=True,
                    ),
                    1,
                ):
                    s[f"release{n}_possible"] += generated > 0
                    s[f"release{n}_retained"] += retained > 0
            for j, name in enumerate(("extend", "hold", "release", "dig")):
                if d["generated"][j]:
                    s[f"{name}_possible"] += 1
                    s[f"{name}_retained"] += bool(d["kept"] and d["kept"][-1][j])
    return stats, speed


def rate_pair(spec):
    rates = spec.split(",")
    if len(rates) == 1:
        rates *= 2
    if len(rates) != 2:
        raise ValueError("expected one or two PPS settings")
    values = []
    for rate in rates:
        if rate == "raw":
            values.append(None)
            continue
        number = rate.removeprefix("avg:")
        if (
            not re.fullmatch(
                r"\+?(?:[0-9]+\.?[0-9]*|\.[0-9]+)(?:[Ee][+-]?[0-9]+)?", number
            )
            or not math.isfinite(float(number))
            or float(number) <= 0
        ):
            raise ValueError("expected a positive rate, avg:N or raw")
        values.append(float(number))
    return values, [r.startswith("avg:") for r in rates]


def expected_settings(options, seed, swap):
    names = [options["left"], options["right"]]
    rates, average = rate_pair(options["pps"])
    if swap:
        names.reverse()
        rates.reverse()
        average.reverse()
    settings = {
        "seed": seed,
        "limit": options["frames"],
        "styles": names,
        "pps": rates,
        "workers": options["threads"],
        "width": options["width"],
        "depth": options["depth"],
        "budget_us": options["budget_us"],
        "blind": options["blind"],
        "future": None,
    }
    if options.get("phase_frames"):
        settings["phase_frames"] = options["phase_frames"]
    if any(average):
        settings["average"] = average
    return settings


def first_locks(log):
    # A target offset can be masked by input time or forced locks. Keep
    # physical seat order even after swapping the two strategies.
    return [
        next((e["frame"] for e in log["events"] if e["side"] == i), None)
        for i in (0, 1)
    ]


def validate_game(options, row, log):
    """An individually valid replay can still belong to a different batch."""
    seed, swap = row["seed"], row["swap"]
    if (
        type(seed) is not int
        or not 0 <= seed < 2**32
        or type(swap) is not int
        or swap not in (0, 1)
    ):
        raise ValueError("invalid seed or seat")
    cfg = expected_settings(options, seed, swap)
    summary = row["summary"]
    if (
        summary["seed"] != seed
        or row["bag"] != first_bag(seed)
        or [s["style"] for s in summary["sides"]] != cfg["styles"]
        or [s["target_pps"] for s in summary["sides"]] != cfg["pps"]
        or row["score"] != score(summary["result"], swap)
        or summary["frames"] > cfg["limit"]
        or (summary["result"] == "limit" and summary["frames"] != cfg["limit"])
    ):
        raise ValueError(f"game mismatch for seed {seed} seat {swap}")
    if (
        log.get("format") not in ("s2-local-v1", "s2-local-v2")
        or log["format"] != row.get("format", "s2-local-v1")
        or log["first_bag"] != row["bag"]
        or log["settings"] != cfg
        or log["summary"] != summary
        or log["branch"] is not None
        or ("first_lock_frames" in row and row["first_lock_frames"] != first_locks(log))
    ):
        raise ValueError(f"replay mismatch for seed {seed} seat {swap}")


def run_one(out, opts, game):
    seed, swap = game
    path = out / f"{seed}-{swap}.json"
    names = [opts.left, opts.right]
    rates = opts.pps.split(",")
    if swap:
        names.reverse()
        rates.reverse()
    engine = str((out / "tetrisbot").resolve())
    cmd = [
        engine,
        "--pps",
        ",".join(rates),
        "--threads",
        str(opts.threads),
        "s2-duel",
        *names,
        str(seed),
        str(opts.frames),
        str(path),
        "--width",
        str(opts.width),
        "--depth",
        str(opts.depth),
        "--budget-us",
        str(opts.budget_us),
    ]
    if opts.blind:
        cmd.append("--blind")
    if opts.phase_frames:
        cmd.extend(["--phase-frames", str(opts.phase_frames)])
    if opts.rival:
        program = str(Path(opts.rival).resolve())
        cmd.extend(["--rival", program])
        if opts.rival_root:
            cmd.extend(["--rival-root", str(Path(opts.rival_root).resolve())])
        proc = subprocess.run(cmd, capture_output=True, text=True)
        if proc.returncode:
            reason = proc.stderr.replace(program, "<rival>")
            if opts.rival_root:
                reason = reason.replace(cmd[-1], "<rival-root>")
            reason = reason[-512:]
            raise ValueError(f"external trial failed ({proc.returncode}): {reason}")
        direct = proc.stdout
    else:
        direct = subprocess.check_output(cmd, text=True)
    replayed = subprocess.check_output([engine, "s2-replay", str(path)], text=True)
    log = json.loads(path.read_text())
    if direct != replayed or log["first_bag"] != first_bag(seed):
        raise ValueError(f"roundtrip failed for {path}")
    if log["summary"]["result"] == "no_plan":
        raise ValueError(f"no plan in {path}")
    stats, speed = metrics(log)
    row = {
        "format": log["format"],
        "seed": seed,
        "swap": swap,
        "first_lock_frames": first_locks(log),
        "bag": log["first_bag"],
        "summary": log["summary"],
        "score": score(log["summary"]["result"], swap),
        "stats": [stats[swap], stats[1 - swap]],
    }
    validate_game(vars(opts), row, log)
    return row, [speed[swap], speed[1 - swap]]


def pairs(rows):
    by_seed = defaultdict(dict)
    for r in rows:
        seed, seat = r["seed"], r["swap"]
        if seat in by_seed[seed] or seat not in (0, 1):
            raise ValueError("duplicate/invalid seat")
        by_seed[seed][seat] = r["score"]
    if not by_seed or any(len(seats) != 2 for seats in by_seed.values()):
        raise ValueError("missing pair")
    return {s: (seats[0] + seats[1]) / 2 for s, seats in by_seed.items()}


def report(rows, times):
    combined = [Counter(), Counter()]
    for row in rows:
        for i, s in enumerate(row["stats"]):
            combined[i].update(s)
    seconds = sum(x["summary"]["frames"] for x in rows) / 60
    for i, s in enumerate(combined):
        if "max_lag" in s:
            s["max_lag"] = max(row["stats"][i]["max_lag"] for row in rows)
        s["pps"] = s["locks"] / seconds
        s["raw_per_piece"] = s["raw"] / max(1, s["locks"])
        # Historical summaries lack clear counters. Do not report a false zero.
        if all("clears" in row["stats"][i] for row in rows):
            s["single_share"] = s["singles"] / max(1, s["clears"])
            s["plain_zero_per_100"] = 100 * s["single_plain_zero"] / max(1, s["locks"])
        if all("lines" in row["stats"][i] for row in rows) and s["lines"]:
            s["raw_per_line"] = s["raw"] / s["lines"]
            s["sent_per_line"] = s["sent"] / s["lines"]
        if all("quiet_locks" in row["stats"][i] for row in rows) and s["quiet_locks"]:
            s["isolated_per_100_quiet"] = 100 * s["plain_zero_isolated"] / s["quiet_locks"]
        s["sent_per_piece"] = s["sent"] / max(1, s["locks"])
        s["delivered_per_piece"] = s["delivered"] / max(1, s["locks"])
        if s["external_decisions"]:
            s["mean_suggest_us"] = s["external_suggest_us"] / s["external_decisions"]
        else:
            s["expiry_rate"] = s["expired"] / max(1, s["decisions"])
        s["over_budget_rate"] = s["over_budget"] / max(1, s["decisions"])
        s["mean_depth"] = s["depth_sum"] / max(1, s["decisions"])
        s["mean_expanded"] = s["expanded"] / max(1, s["decisions"])
        for key in ("peak_60f", "peak_4"):
            s[f"mean_{key}"] = s[key] / len(rows)
    result = Counter(r["summary"]["result"] for r in rows)
    wins = sum(r["score"] == 1 for r in rows)
    losses = sum(r["score"] == 0 for r in rows)
    first = [r["first_lock_frames"] for r in rows]
    gaps = Counter(b - a for a, b in first if a is not None and b is not None)
    return {
        "first_lock_gap_p2_minus_p1": {
            "frames": dict(sorted(gaps.items())),
            "censored": len(first) - sum(gaps.values()),
        },
        "wins": wins,
        "losses": losses,
        "win_rate": wins / len(rows),
        "limit": result["limit"],
        "double_ko": result["double_ko"],
        "score": statistics.mean(pairs(rows).values()),
        "score_difference": estimate([2 * s - 1 for s in pairs(rows).values()]),
        "sim_seconds": seconds,
        "stats": combined,
        "latency_us": list(map(percentiles, times)),
    }


def save(path, value):
    with path.open("x") as f:
        json.dump(value, f, indent=2)
        f.write("\n")


def run(opts):
    rates, _ = rate_pair(opts.pps)
    if bool(opts.rival) != ("tbp" in (opts.left, opts.right)) or opts.left == opts.right == "tbp":
        raise ValueError("use --rival with exactly one tbp seat")
    if opts.rival and not Path(opts.rival).is_file():
        raise ValueError("--rival must be a trusted local executable")
    if opts.rival_root and (not opts.rival or not Path(opts.rival_root).is_dir()):
        raise ValueError("--rival-root requires --rival and a configuration directory")
    if not 0 <= opts.phase_frames <= 108000 or (opts.phase_frames and None in rates):
        raise ValueError("paired phase needs both numeric rates and 0..108000 frames")
    if opts.jobs < 1:
        raise ValueError("jobs must be positive")
    out = Path(opts.out)
    out.mkdir(parents=True, exist_ok=True)
    if any(out.iterdir()):
        raise ValueError("output directory must be new or empty")
    selected = seeds(opts.group, opts.pairs)
    shutil.copy2(opts.engine, out / "tetrisbot")
    root = Path(opts.engine).parent / "source"
    if not (root / "src").is_dir():
        root = Path(".")
    sources = [
        root / "Cargo.lock",
        root / "Cargo.toml",
        *sorted((root / "src").rglob("*.rs")),
        *sorted((root / "crates").rglob("Cargo.toml")),
        *sorted((root / "crates").rglob("*.rs")),
        *sorted((root / "profiles" / "lab").glob("*.*")),
        *sorted((root / "browser").glob("s2-watch.html")),
    ]
    info = {
        "options": {
            k: v for k, v in vars(opts).items() if k not in ("rival", "rival_root")
        },
        "command": recorded_command(sys.argv),
        "machine": platform.machine(),
        "system": platform.platform(),
        "python": platform.python_version(),
        "seeds": selected,
        "engine_sha256": digest(out / "tetrisbot"),
        "runner_sha256": digest(Path(__file__)),
        "sources": {str(p.relative_to(root)): digest(p) for p in sources},
    }
    identity = rival_identity(opts)
    info.update(identity)
    save(out / "manifest.json", info)
    start = time.monotonic()
    rows, times, errors = [], [[], []], []
    with concurrent.futures.ThreadPoolExecutor(max_workers=opts.jobs) as pool:
        futures = {
            pool.submit(run_one, out, opts, (s, seat)): (s, seat)
            for s in selected
            for seat in (0, 1)
        }
        for future in concurrent.futures.as_completed(futures):
            try:
                row, durations = future.result()
            except (
                ValueError,
                OSError,
                subprocess.CalledProcessError,
                KeyError,
            ) as exc:
                errors.append([futures[future], str(exc)])
                continue
            rows.append(row)
            for i in (0, 1):
                times[i].extend(durations[i])
            if len(rows) % 8 == 0:
                print(f"{out} verified {len(rows)}/{len(futures)}", flush=True)
    save(out / "games.json", sorted(rows, key=lambda r: (r["seed"], r["swap"])))
    try:
        if rival_identity(opts) != identity:
            errors.append([None, "rival or configuration changed during batch"])
    except OSError:
        errors.append([None, "cannot verify rival after batch"])
    if errors:
        save(out / "errors.json", errors)
        raise RuntimeError(f"{len(errors)} failed games, no score published: {out}")
    result = report(rows, times)
    result["elapsed_seconds"] = round(time.monotonic() - start, 3)
    save(out / "result.json", result)
    print(
        out, json.dumps({k: v for k, v in result.items() if k != "stats"}), flush=True
    )


def matched_deltas(before, after, vary_phase, vary_pacing=False):
    def read(folder, name):
        return json.loads((Path(folder) / name).read_text())

    def opponent(manifest):
        return manifest.get("rival_sha256"), manifest.get("rival_config_sha256")

    if any((Path(d) / "errors.json").exists() for d in (before, after)):
        raise ValueError("cannot compare a failed batch")
    a, b = (read(d, "manifest.json") for d in (before, after))
    if opponent(a) != opponent(b):
        raise ValueError("require the same external opponent")
    if a["engine_sha256"] != b["engine_sha256"] or a["seeds"] != b["seeds"]:
        raise ValueError("require the same engine and seeds")
    if vary_phase and vary_pacing:
        raise ValueError("vary only one clock setting")
    if (vary_phase or vary_pacing) and a["options"]["left"] != b["options"]["left"]:
        raise ValueError("clock comparison cannot also change strategy")
    if not vary_phase and a["options"].get("phase_frames", 0) != b["options"].get(
        "phase_frames", 0
    ):
        raise ValueError("mismatched phase")
    rates, modes = rate_pair(a["options"]["pps"])
    next_rates, next_modes = rate_pair(b["options"]["pps"])
    if rates != next_rates:
        raise ValueError("mismatched pps")
    if modes[1] != next_modes[1] or (modes[0] != next_modes[0] and not vary_pacing):
        raise ValueError("mismatched pacing")
    fixed = ["right", "frames", "threads", "width", "depth", "budget_us", "blind"]
    if a["options"]["budget_us"]:
        fixed.append("jobs")
    for key in fixed:
        if a["options"][key] != b["options"][key]:
            raise ValueError(f"mismatched {key}")

    def scores(folder, manifest):
        rows = read(folder, "games.json")
        versions = {row.get("format", "s2-local-v1") for row in rows}
        if len(versions) > 1:
            raise ValueError("mismatched replay clocks")
        for row in rows:
            # Summary alone cannot distinguish e.g. different phase, search,
            # clock or visibility settings. Recheck the corresponding record.
            name = f"{row['seed']:d}-{row['swap']:d}.json"
            try:
                log = read(folder, name)
            except FileNotFoundError as error:
                raise ValueError(f"missing replay in {folder}: {name}") from error
            validate_game(manifest["options"], row, log)
        return pairs(rows), versions

    ref, version = scores(before, a)
    new, other = scores(after, b)
    if version != other:
        raise ValueError("mismatched replay clocks")
    if set(ref) != set(new) or set(ref) != set(a["seeds"]):
        raise ValueError("incomplete paired results")
    condition = (
        a["engine_sha256"],
        opponent(a),
        frozenset(version),
        tuple(modes),
        tuple(next_modes),
        tuple(a["options"][k] for k in fixed),
        tuple(
            (d["options"]["left"], d["options"].get("phase_frames", 0)) for d in (a, b)
        ),
    )
    return condition, tuple(rates), {s: new[s] - ref[s] for s in sorted(ref)}


def compare(before, after, vary_phase=False, also=(), vary_pacing=False):
    """Average across requested speeds within a seed before resampling."""
    condition, rates, deltas = matched_deltas(before, after, vary_phase, vary_pacing)
    groups = {rates: deltas}
    for other_before, other_after in also:
        key, rate, group = matched_deltas(
            other_before, other_after, vary_phase, vary_pacing
        )
        if key != condition or group.keys() != deltas.keys():
            raise ValueError(
                "expected the same comparison and seed pairs across speeds"
            )
        if rate in groups:
            raise ValueError("duplicate rate condition")
        groups[rate] = group
    return estimate([statistics.mean(g[s] for g in groups.values()) for s in deltas])


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest="mode", required=True)
    bench = sub.add_parser("run")
    bench.add_argument("left")
    bench.add_argument("right")
    bench.add_argument("--out", required=True)
    bench.add_argument("--engine", default="target/release/tetrisbot")
    bench.add_argument("--rival", help="trusted local S2 TBP executable for one tbp seat")
    bench.add_argument(
        "--rival-root", help="pass --root to the reference and track profile.json and weights.json"
    )
    bench.add_argument("--group", type=int, required=True)
    bench.add_argument("--pairs", type=int, default=8)
    bench.add_argument(
        "--pps",
        required=True,
        help="positive rate, avg:N, raw, or two settings A,B following strategies",
    )
    bench.add_argument("--frames", type=int, default=7200)
    bench.add_argument(
        "--phase-frames",
        type=int,
        default=0,
        help="delay the first P2 target in frames, fixed to the seat across swaps",
    )
    bench.add_argument("--depth", type=int, default=3)
    bench.add_argument("--width", type=int, default=8)
    bench.add_argument("--threads", type=int, default=1)
    bench.add_argument("--jobs", type=int, default=1)
    bench.add_argument("--budget-us", type=int, default=0)
    bench.add_argument("--blind", action="store_true")
    comp = sub.add_parser("compare")
    comp.add_argument("before")
    comp.add_argument("after")
    clock = comp.add_mutually_exclusive_group()
    clock.add_argument("--vary-phase", action="store_true")
    clock.add_argument(
        "--vary-pacing", action="store_true", help="vary only left pacing mode"
    )
    comp.add_argument(
        "--also",
        nargs=2,
        action="append",
        metavar=("BEFORE", "AFTER"),
        default=[],
        help="include another speed with the same seeds and comparison",
    )
    opts = parser.parse_args()
    if opts.mode == "run":
        run(opts)
    else:
        print(
            json.dumps(
                compare(
                    opts.before,
                    opts.after,
                    opts.vary_phase,
                    opts.also,
                    opts.vary_pacing,
                )
            )
        )


if __name__ == "__main__":
    main()
