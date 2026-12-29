"""Audit public observations against S2 settlements and replay one-move interventions."""

import argparse
from collections import Counter, defaultdict
import concurrent.futures
from html import escape
import json
from pathlib import Path
import random
import statistics
import subprocess
import sys
from urllib.parse import quote

from s2_bench import compare, digest, estimate, pairs, save, score, validate_game


def read(path):
    return json.loads(path.read_text())


def holes(board):
    return sum(col.bit_length() - col.bit_count() for col in board)


def top(board):
    return max(col.bit_length() for col in board)


def packet_bias(log):
    """Use actual holes only as retrospective labels. Count each partial rise."""
    guessed, actual = Counter(), Counter()
    matches = 0
    for event in log["events"]:
        row = 0
        for frame, index, n in reversed(event["risen"]):
            mask = ((1 << n) - 1) << row
            empty = [x for x, col in enumerate(event["board"]) if not col & mask]
            if len(empty) != 1:
                raise ValueError("expected a single shared hole within a packet")
            prediction = (frame + 3 * index) % 10
            guessed[prediction] += 1
            actual[empty[0]] += 1
            matches += empty[0] == prediction
            row += n
    return guessed, actual, matches


def sample(log, side, first=None):
    """One representative per category per game. No elapsed/score filter."""
    events = [e for e in log["events"] if e["side"] == side]
    rng = random.Random(log["settings"]["seed"] + side)
    groups = {}
    for index, (a, d) in enumerate(zip(log["actions"], log["decisions"], strict=True)):
        n = a["ply"] - 1
        if a["side"] != side or (first is not None and first != index):
            continue
        if first is None and (n >= len(events) or not d or not d["alternatives"]):
            continue
        # A decision may still be in flight at the match cutoff.
        e = (
            events[n]
            if n < len(events)
            else {
                "frame": a["start"] + len(a["input"]) - a["input"].startswith("P"),
                "risen": [],
            }
        )
        h = top(a["board"])
        pending = sum(p[2] for p in a["incoming"])
        mature = sum(lines for fr, _, lines in a["incoming"] if fr + 20 <= e["frame"])
        raised = sum(p[2] for p in e["risen"])
        charged = (a["b2b"] or 0) >= 4
        locks_left = len(events) - n
        death = log["summary"]["sides"][side]["stop"] in ("BlockOut", "Overflow")
        if first is not None:
            tag, priority = "first", 0
        elif d["selected"] and ":shelter" in log["settings"]["styles"][side]:
            tag = "shelter"
            priority = -n  # First intervention, before any policy divergence.
        elif charged and d["generated"][2]:
            tag = "surge"
            priority = pending + h
        elif raised:
            tag = "rise"
            priority = raised + min(h, 18) + 5 * int(death and locks_left <= 10)
        elif a["garbage"] and d["generated"][3] and not e["dig"]:
            tag = "skipped_dig"
            priority = h + pending + holes(a["board"])
        elif h >= 14 and not e["lines"] and not pending:
            tag = "high_quiet"
            priority = holes(a["board"]) + h
        elif pending > 0 and mature == 0:
            tag = "in_transit"
            priority = pending + h
        else:
            tag = "other"
            priority = rng.random()
        # For high stacks avoid oversampling the final unavoidable spawn failure.
        if tag not in ("first", "shelter") and death and locks_left < 3:
            continue
        item = {
            "tag": tag,
            "index": index,
            "ply": n + 1,
            "start": a["start"],
            "height": h,
            "holes": holes(a["board"]),
            "center": top(a["board"][3:7]),
            "pending": pending,
            "due": mature,
            "rise": raised,
            "generated": d["generated"],
            "opponent_b2b": (a["opponent"] or {}).get("b2b"),
            "visible": a["visible"],
            "held": a["held"],
            "b2b": a["b2b"],
            "original": a["input"],
            "gap": e["frame"] - a["start"],
            "outcome": log["summary"]["result"],
        }
        if tag not in groups or priority > groups[tag][0]:
            groups[tag] = (priority, item)
    return [item for _, item in groups.values()]


def window(log, side, start):
    """Measure only attacks newly sent since the decision. Old rises stay separate."""
    events = [e for e in log["events"] if e["frame"] > start]
    our = [e for e in events if e["side"] == side]
    fallen = log["summary"]["sides"][side]["stop"] in ("BlockOut", "Overflow")

    def alive(n):
        if len(our) >= n:
            return int(not fallen or len(our) > n)
        return 0 if fallen else None

    delivered = sum(
        n
        for e in events
        if e["side"] != side
        for frame, _, n in e["risen"]
        if frame > start
    )
    old = sum(
        n
        for e in events
        if e["side"] != side
        for frame, _, n in e["risen"]
        if frame <= start
    )
    return {
        "score": score(log["summary"]["result"], side),
        "locks": len(our),
        "alive5": alive(5),
        "alive10": alive(10),
        "sent": sum(sum(e["sent"]) for e in our),
        "delivered": delivered,
        "old_rise": old,
        "risen": sum(n for e in our for _, _, n in e["risen"]),
        "released": sum(e["released"] for e in our),
        "first_release": next((e["frame"] - start for e in our if e["released"]), None),
        "counter": next((e["frame"] - start for e in our if e["sent"]), None),
        "height": top(our[-1]["board"]) if our else None,
        "holes": holes(our[-1]["board"]) if our else None,
    }


def response(baseline, altered, side, start):
    """The opponent cannot observe an intervention before the first lock."""

    def first_lock(log):
        return next(
            (
                e["frame"]
                for e in log["events"]
                if e["side"] == side and e["frame"] > start
            ),
            log["summary"]["frames"],
        )

    boundary = min(first_lock(baseline), first_lock(altered))

    def fixed(log):
        # Crossing can change simultaneous net packets at the boundary.
        # The opposing input and raw attack must still be identical.
        return [
            (e["frame"], e["input"], e["raw"])
            for e in log["events"]
            if e["side"] != side and start < e["frame"] <= boundary
        ]

    attacks = fixed(baseline)
    if attacks != fixed(altered):
        raise ValueError("opponent attack changed before observing the intervention")

    def commands(log):
        return (
            (a["start"], a["input"])
            for a in log["actions"]
            if a["side"] != side and a["start"] > start
        )

    changed = next(
        (
            min(a[0], b[0])
            for a, b in zip(commands(baseline), commands(altered))
            if a != b
        ),
        None,
    )
    if changed is not None and changed < boundary:
        raise ValueError("opponent choice changed before observing the intervention")
    return {
        "fixed_frames": boundary - start,
        "fixed_opponent_raw": sum(sum(raw) for _, _, raw in attacks),
        "first_opponent_change": None if changed is None else changed - start,
    }


def fork(engine, path, out, index, move, frames, future):
    cmd = [engine, "s2-fork", str(path), str(index), move, str(out)]
    if frames:
        cmd += ["--window", str(frames)]
    if future is not None:
        cmd += ["--future", str(future)]
    subprocess.run(cmd, check=True, stdout=subprocess.DEVNULL)
    subprocess.run(
        [engine, "s2-replay", str(out)], check=True, stdout=subprocess.DEVNULL
    )
    return read(out)


def alternative(case, d, probe, strategy=None):
    if case.get("paired_input"):
        return case["paired_input"], "first"
    if strategy:
        if probe["input"] == case["original"]:
            return None, None
        return probe["input"], strategy
    choices = [a for a in d["alternatives"] if a["input"] != case["original"]]
    preferred = probe["input"]
    kind = "wide"
    if case["tag"] == "shelter":
        preferred = d["alternatives"][0]["input"]
        kind = "undo_shelter"
    if case["tag"] == "surge":
        # Force the contrasting legal class if it is present.
        released = d["alternatives"][d["selected"]]["released"] > 0
        contrasting = [
            a
            for a in choices + probe["alternatives"]
            if (a["released"] > 0) != released
        ]
        if contrasting:
            preferred = contrasting[0]["input"]
            kind = "bank" if released else "release"
    if not preferred or preferred == case["original"]:
        if not choices:
            return None, None
        preferred = choices[0]["input"]
        kind = "runner_up"
    return preferred, kind


def rotation_choice(routes, original, direction):
    """Find a generated spin dig or REN branch and where it left the beam."""
    moves = []
    kept = {m["input"] for m in routes["kept_root"]}
    for m in routes["root"]:
        key = m["rotation"]
        if (m["input"] == original or m["spin"] == "None" or not m["lines"]
                or (direction != "any" and direction != key)):
            continue
        dig = m["dig"] > 0
        ren = (m["combo"] or 0) > 0
        if not (dig or ren):
            continue
        depth = int(m["input"] in kept)
        for layer in routes["layers"][1:]:
            if m["input"] not in layer["kept"]["by_first"]:
                break
            depth += 1
        moves.append(((dig and ren, depth, m["score"]), m, depth))
    if moves:
        _, move, depth = max(moves, key=lambda item: item[0])
        return {**move, "kept_depth": depth, "searched_depth": len(routes["layers"])}


def missed_rotation(log, side, direction, probe_at):
    """At most one decision per game. Look at ordinary zero singles first."""
    events = [e for e in log["events"] if e["side"] == side]
    candidates = []
    for index, (a, d) in enumerate(zip(log["actions"], log["decisions"], strict=True)):
        n = a["ply"] - 1
        if a["side"] != side or n >= len(events) or not d:
            continue
        e = events[n]
        if not (d["generated"][3] or (n and events[n - 1]["lines"])):
            continue
        if e["spin"] != "None" and (e["dig"] or (e["combo"] or 0) > 0):
            continue
        plain = (e["lines"] == 1 and e["spin"] == "None" and not e["dig"]
                 and not e["released"] and not e["pc"] and not sum(e["raw"]))
        candidates.append((not plain, index))
    for other, index in sorted(candidates):
        probe = probe_at(index)
        a = log["actions"][index]
        if (probe["input"] != a["input"] or
                probe["routes"]["recorded_lock"] != events[a["ply"] - 1]):
            raise ValueError("rotation probe did not reproduce the decision")
        move = rotation_choice(probe["routes"], a["input"], direction)
        if move:
            case = sample(log, side, index)[0]
            case.update(tag="rotation", route=move, plain_zero=not other)
            return [case], probe
    return [], None


def audit_one(path, engine, log, side, case, args, probe=None):
    index = case["index"]
    if probe is None:
        command = [engine, "s2-probe", str(path), str(index), str(args.width)]
        if args.strategy:
            command.append(args.strategy)
        probe = json.loads(subprocess.check_output(command))
        d = log["decisions"][index]
        preferred, kind = alternative(case, d, probe, args.strategy)
    else:
        preferred, kind = case["route"]["input"], case["route"]["rotation"]
    if not preferred:
        return {"different": False, "probe_us": probe["us"]}
    sub = args.out / (path.parent.name + "-" + path.stem + f"-{index}")
    sub.mkdir()
    save(sub / "probe.json", probe)
    frames = args.window * case["gap"]
    checks = []
    for future in [None, *args.futures]:
        label = "original" if future is None else f"f{future}"
        baseline = fork(
            engine, path, sub / f"{label}-base.json", index, "same", frames, future
        )
        altered = fork(
            engine, path, sub / f"{label}-alt.json", index, preferred, frames, future
        )
        prefix = [a for a in baseline["actions"] if a["start"] <= case["start"]]
        actual = altered["actions"][: len(prefix)]
        if len(actual) != len(prefix) or actual[index]["input"] != preferred:
            raise ValueError("intervention missing")
        actual[index] = {**actual[index], "input": prefix[index]["input"]}
        if prefix != actual:
            raise ValueError("changed prefix")
        if future is None:
            original = [
                e for e in log["events"] if e["frame"] <= baseline["settings"]["limit"]
            ]
            if original != baseline["events"]:
                raise ValueError("control did not reproduce original locks")
        if args.watch:
            subprocess.run(
                [engine, "s2-watch", str(sub / f"{label}-base.json"),
                 str(sub / f"{label}-alt.json"), str(sub / f"{label}.html")],
                check=True, stdout=subprocess.DEVNULL,
            )
        base = window(baseline, side, case["start"])
        alt = window(altered, side, case["start"])
        checks.append(
            {
                "future": future,
                "base": base,
                "alt": alt,
                "response": response(baseline, altered, side, case["start"]),
                "delta": alt["score"] - base["score"],
            }
        )
    return {
        "different": True,
        "kind": kind,
        "input": preferred,
        "probe_us": probe["us"],
        "wide_changed": probe["input"] != case["original"],
        "replays": sub.name,
        "checks": checks,
        "delta": statistics.mean(r["delta"] for r in checks),
    }


def reactions(played):
    """Repeated futures are diagnostics, not independent matches."""
    checks = [t for c in played for t in c["checks"]]
    changes = [t["response"]["first_opponent_change"] for t in checks]
    observed = [t for t in changes if t is not None]
    survival = matched_survival(
        [dict(before=t["base"], after=t["alt"]) for t in checks]
    )
    return {
        "tested_futures": len(checks),
        "opponent_changed": len(observed),
        "median_change_frames": statistics.median(observed) if observed else None,
        "sign_reversals": sum(
            any(t["delta"] > 0 for t in c["checks"])
            and any(t["delta"] < 0 for t in c["checks"])
            for c in played
        ),
        "alive5": survival["alive5"],
        "alive10": survival["alive10"],
    }


def rank(cases, seeds):
    ngames = 2 * len(seeds)
    result = []
    for tag in sorted({c["tag"] for c in cases}):
        rows = [c for c in cases if c["tag"] == tag]
        played = [c for c in rows if c.get("different")]
        if not played:
            continue
        by_seed = defaultdict(list)
        for c in rows:
            by_seed[c["seed"]].append(c.get("delta", 0))
        ci = estimate([statistics.mean(values) for values in by_seed.values()])
        impact = sum(c["delta"] for c in played) / ngames
        # Missing opportunities count as zero. Keep both seats and all
        # resampled futures inside their original seed during the bootstrap.
        population = estimate([sum(by_seed[s]) / 2 for s in sorted(seeds)])
        result.append(
            {
                "tag": tag,
                "sampled": len(rows),
                "compared": len(played),
                "coverage": len(rows) / ngames,
                "delta_per_game": impact,
                "impact_by_seed": population,
                "conditional_seed_delta": ci,
                "wider_changed": sum(c["wide_changed"] for c in played),
                "probe_us": statistics.median(c["probe_us"] for c in rows),
                "gains": sum(c["delta"] > 0 for c in played),
                "losses": sum(c["delta"] < 0 for c in played),
                "reactions": reactions(played),
                "best": max(played, key=lambda x: x["delta"])["replays"],
                "worst": min(played, key=lambda x: x["delta"])["replays"],
            }
        )
    return sorted(
        result,
        key=lambda r: (
            -r["delta_per_game"],
            -r["impact_by_seed"]["ci95"][0],
            r["probe_us"],
        ),
    )


def first_change(log, other, side):
    """Require the same observation and a simultaneous, unchanged opponent action."""
    for i, (a, b) in enumerate(zip(log["actions"], other["actions"], strict=True)):
        if a == b:
            continue
        if a["side"] != side or {**a, "input": b["input"]} != b:
            raise ValueError(f"different opponent or observation at action {i}")
        frame = a["start"]
        for key, field in (("events", "frame"), ("actions", "start")):

            def through(doc):
                return [
                    t
                    for t in doc[key]
                    if t[field] <= frame and (key != "actions" or t["side"] != side)
                ]

            if through(log) != through(other):
                raise ValueError(f"different {key} at divergence")
        c = sample(log, side, i)[0]
        c.update(
            paired_input=b["input"],
            before=window(log, side, frame),
            after=window(other, side, frame),
        )
        return [c]
    if (
        log["events"] != other["events"]
        or log["summary"]["result"] != other["summary"]["result"]
    ):
        raise ValueError("different game with unchanged inputs")
    return []


def matched_survival(cases):
    """Neither a victory nor the time limit proves survival past an unplayed lock."""
    result = {"changed_games": len(cases)}
    for n in (5, 10):
        values = [(c["before"][f"alive{n}"], c["after"][f"alive{n}"]) for c in cases]
        seen = [(a, b) for a, b in values if a is not None and b is not None]
        result[f"alive{n}"] = {
            "paired": len(seen),
            "censored": len(values) - len(seen),
            "saved": sum(a < b for a, b in seen),
            "lost": sum(a > b for a, b in seen),
            "before": sum(a for a, b in seen),
            "after": sum(b for a, b in seen),
        }
    return result


def load_game(path, engine, options, row):
    subprocess.run(
        [engine, "s2-replay", str(path)], check=True, stdout=subprocess.DEVNULL
    )
    log = read(path)
    validate_game(options, row, log)
    return log


def review_game(row, args, options, selected, paired):
    side = row["swap"]
    path = args.directory / f"{row['seed']}-{side}.json"
    log = load_game(path, args.engine, options, row)
    counts = packet_bias(log)
    probe = None
    if args.rotation:
        def probe_at(index):
            return json.loads(subprocess.check_output([
                args.engine, "s2-probe", str(path), str(index), str(options["width"]),
                "--routes",
            ]))

        chosen, probe = missed_rotation(log, side, args.rotation, probe_at)
    elif paired:
        opts, records = paired
        other = load_game(
            args.paired_with / path.name, args.engine, opts, records[row["seed"], side]
        )
        chosen = first_change(log, other, side)
    else:
        chosen = sample(log, side)
    cases = []
    for c in chosen:
        if args.tags and c["tag"] not in args.tags:
            continue
        c.update(seed=row["seed"], side=side)
        key = (row["seed"], side, c["index"])
        if selected is not None and key not in selected:
            continue
        if not args.inspect_only:
            c.update(audit_one(path, args.engine, log, side, c, args, probe))
        if selected is not None:
            old = selected[key]
            if any(
                old.get(k) != c.get(k)
                for k in ("visible", "start", "original", "input")
            ):
                raise ValueError("follow-up did not reproduce the same intervention")
        cases.append(c)
    return path, counts, cases


def watch_index(out, cases):
    """Only link pairs whose individual replays and common prefix were verified."""
    lines = [
        '<!doctype html><html lang="zh-Hans"><meta charset="utf-8">',
        '<meta name="viewport" content="width=device-width,initial-scale=1">',
        '<title>S2 换招对照</title>',
        '<style>body{font:16px/1.65 system-ui;margin:2em auto;padding:0 1em;max-width:56em}'
        'li{margin-bottom:1em;overflow-wrap:anywhere}a{color:#00664f}</style>',
        '<h1>S2 换招对照</h1><p>每项只替换一次输入，之后双方重新选招。'
        '原供给和重采样分别列出，送出量按分歧后至窗口结束统计。</p>',
    ]
    rows = []
    for c in cases:
        if not c.get("different"):
            continue
        links = []
        for pair in c["checks"]:
            f = pair["future"]
            label = "original" if f is None else f"f{f}"
            title = "原供给" if f is None else f"重采样 {f}"
            href = quote(c["replays"], safe="") + "/" + label + ".html"
            links.append(
                f'<a href="{href}">{title} · 送出 {pair["base"]["sent"]} → '
                f'{pair["alt"]["sent"]}</a>'
            )
        rows.append(
            f'<li>种子 {c["seed"]} · P{c["side"] + 1} · 第 {c["start"]} 帧 · '
            f'{escape(c["kind"])}<br>' + "　".join(links) + "</li>"
        )
    lines.append("<ol>" + "".join(rows) + "</ol>" if rows else "<p>没有不同的合法输入。</p>")
    with (out / "index.html").open("x", encoding="utf-8") as page:
        page.write("\n".join(lines) + "\n</html>\n")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path)
    parser.add_argument("--out", required=True, type=Path)
    parser.add_argument("--width", type=int, help="probe width (default 24)")
    parser.add_argument(
        "--rotation", choices=["any", "A", "C", "F"],
        help="probe missed spin digs or REN at the recorded width, one per game",
    )
    parser.add_argument(
        "--jobs", type=int, default=1, help="concurrent local engine processes"
    )
    parser.add_argument(
        "--strategy",
        help="intervene only when this strategy chooses a different first input",
    )
    parser.add_argument(
        "--window",
        type=int,
        default=12,
        help="first-move intervals, 0 to play to match end",
    )
    parser.add_argument("--futures", type=int, nargs="*", default=[])
    parser.add_argument(
        "--tags",
        nargs="*",
        help="subset of surge rise skipped_dig high_quiet in_transit shelter other",
    )
    parser.add_argument("--inspect-only", action="store_true")
    parser.add_argument(
        "--watch", action="store_true", help="export checked pairs as standalone HTML with an index"
    )
    parser.add_argument(
        "--paired-with",
        type=Path,
        help="use the first actual input change in each matched game",
    )
    parser.add_argument(
        "--nonzero-from",
        type=Path,
        help="follow up only changed scores from a previous review's cases.json",
    )
    parser.add_argument("--engine", default="target/release/tetrisbot")
    args = parser.parse_args()
    if args.watch and args.inspect_only:
        parser.error("--watch needs the replacement replays, omit --inspect-only")
    if args.rotation and (args.width is not None or args.tags or args.strategy or args.paired_with):
        parser.error("--rotation requires the original width and fixes the case and input")
    if args.width is None:
        args.width = 24
    meta = read(args.directory / "manifest.json")
    if (
        meta["engine_sha256"] != digest(Path(args.engine))
        or meta["options"]["budget_us"]
    ):
        raise ValueError("review needs matching trusted engine and fixed-work games")
    rows = read(args.directory / "games.json")
    if set(pairs(rows)) != set(meta["seeds"]):
        raise ValueError("missing games")
    paired = None
    if args.paired_with:
        if args.tags or args.strategy:
            raise ValueError("paired intervention already fixes the decision and input")
        compare(args.directory, args.paired_with)
        paired = (
            read(args.paired_with / "manifest.json")["options"],
            {(r["seed"], r["swap"]): r for r in read(args.paired_with / "games.json")},
        )
    if args.jobs < 1 or args.window < 0 or len(set(args.futures)) != len(args.futures):
        raise ValueError("invalid concurrency, window or duplicate futures")
    selected = None
    if args.nonzero_from:
        selected = {
            (c["seed"], c["side"], c["index"]): c
            for c in read(args.nonzero_from)
            if c.get("delta")
        }
    args.out.mkdir(parents=True, exist_ok=False)
    save(
        args.out / "manifest.json",
        {
            "command": sys.argv,
            "engine_sha256": meta["engine_sha256"],
            "script_sha256": digest(Path(__file__)),
        },
    )
    expected, actual, matched = Counter(), Counter(), 0
    cases = []

    def one(row):
        return review_game(row, args, meta["options"], selected, paired)

    with concurrent.futures.ThreadPoolExecutor(max_workers=args.jobs) as pool:
        for path, (g, a, m), found in pool.map(one, rows):
            expected.update(g)
            actual.update(a)
            matched += m
            cases.extend(found)
            print(path.name, len(cases), flush=True)
    if selected is not None and len(cases) != len(selected):
        raise ValueError("missing interventions in follow-up")
    save(args.out / "cases.json", cases)
    if args.watch:
        watch_index(args.out, cases)
    # These are the historical formula's counterfactual guesses, even for an
    # engine with another projection. They are not observations fed to search.
    result = {
        "games": len(rows),
        "legacy_frame_guess": expected,
        "actual": actual,
        "legacy_matches": matched,
        "rank": rank(cases, meta["seeds"]),
    }
    if paired:
        result["policy"] = matched_survival(cases)
    save(args.out / "result.json", result)
    print(json.dumps(result))


if __name__ == "__main__":
    main()
