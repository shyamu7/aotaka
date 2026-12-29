"""Summarize verified Jstris observations and rank matched one-move forks."""
import argparse
from collections import Counter, defaultdict
import json
from pathlib import Path
from statistics import mean

from bench import SWAP, paired_score


def perspective(row):
    # Earlier labels and all first-move forks refer to P1 under the
    # recorded rules. A restricted or reversed observation is a control.
    seat = row.get("observer", 1)
    restricted = row.get("quarter_only", False)
    half = row.get("enemy_180")
    if (type(seat) is not int or seat not in (1, 2) or type(restricted) is not bool
            or (half is not None and type(half) is not bool) or (restricted and half)
            or (row["mode"] == "alerts" and (seat != 1 or restricted))):
        raise ValueError("Invalid response perspective")
    return seat, restricted


def records(files):
    seen = set()
    for path in files:
        with path.open() as f:
            for line in f:
                row = json.loads(line)
                key = row["file"], row.get("mode"), "cases" in row
                if row.get("mode") == "responses":
                    key += perspective(row)
                if key in seen:
                    raise ValueError(f"Duplicate input {key}")
                seen.add(key)
                yield row


def rotations(rows):
    """Separate available outcomes, chosen paths and individually necessary keys."""
    seen, groups = set(), {}
    for row in rows:
        mask = row["half_turns"]
        clock = tuple(row["periods"]), row["phase_ms"], mask
        ident = clock, row["seed"]
        if row["mode"] != "rotations" or len(row["sides"]) != 2 or mask not in range(4):
            raise ValueError("Expected a two-seat rotation audit")
        if ident in seen:
            raise ValueError(f"Duplicate rotation game {ident}. Use separate inputs per strategy.")
        seen.add(ident)
        for i, side in enumerate(row["sides"]):
            key = (*clock, i + 1)
            group = groups.setdefault(key, dict(periods_ms=clock[0], phase_ms=clock[1],
                half_turns=mask, seat=i + 1, games=0, totals=Counter(), audited_locks=0,
                critical_locks=0, combinations=Counter(), examples=[]))
            group["games"] += 1
            totals = side["totals"]
            group["totals"].update(totals)
            if "critical" not in side:
                # Old replays have the F-only counts, but never tested deleting C/A.
                continue
            group["audited_locks"] += totals["locks"]
            turns, counts = set(), Counter()
            for e in side["critical"]:
                turn = e["turn"]
                dig, ren = e["dig_needs"], e["ren_needs"]
                if (turn in turns or not 1 <= turn <= totals["locks"] or not (dig or ren)
                        or (dig and not e["dug"]) or (ren and not e["streak"]) or not e["lines"]):
                    raise ValueError(f"Invalid critical lock {ident} P{i+1} #{turn}")
                turns.add(turn)
                for goal, needed in (("dig", dig), ("ren", ren)):
                    allowed = "ACF" if mask & (1 << i) else "AC"
                    if needed != "".join(k for k in allowed if k in e["action"] and k in needed):
                        raise ValueError(f"Impossible keys for {goal} {ident} P{i+1} #{turn}")
                    counts[goal] += "F" in needed
                    counts["cw_" + goal] += "C" in needed
                    counts["ccw_" + goal] += "A" in needed
                group["critical_locks"] += 1
                group["combinations"][f"dig={dig or '-'} ren={ren or '-'}"] += 1
                examples = group["examples"]
                examples.append(dict(file=row["file"], **e))
                examples.sort(key=lambda x: (-len(x["dig_needs"] + x["ren_needs"]),
                                             -x["dug"], -x["sent"], x["file"], x["turn"]))
                del examples[3:]
            for prefix in ("", "cw_", "ccw_"):
                for goal in ("dig", "ren"):
                    name = prefix + goal
                    if counts[name] != totals["used_only_" + name]:
                        raise ValueError(f"Critical keys disagree with {name} total {ident} P{i+1}")
    return [groups[key] for key in sorted(groups)]


def alert_seat(side):
    """No-rise forecasts. One PC can be visible from three overlapping starts."""
    counts = Counter(windows=side["windows"], pcs=side["pcs"], games=1,
                     scan_ns=side["scan_ns"], checked_ns=side["checked_ns"])
    earliest = {}
    for event in side["events"]:
        signal = event["signal"]
        actual, target = event["actual"], signal["target"]
        sends = signal["sends"]
        hit = sends is not None and actual == target
        counts["checks"] += signal["checked"]
        counts["predictions"] += sends is not None
        counts["false_alarms"] += sends is not None and not hit
        if actual is None:
            continue
        lock = event["after"] + actual
        earliest.setdefault(lock, 0)
        counts["positive_windows"] += 1
        counts["hits"] += hit
        if hit:
            if event["actual_lead_ms"] != event["lead_ms"]:
                raise ValueError("PC target time disagrees with the replay")
            earliest[lock] = max(earliest[lock], event["lead_ms"])
            counts["exact_final_send"] += sends[actual - 1] == event["sent"]
        else:
            reason = "rise" if event["prior_rise"] else "clipped" if signal["clipped"] else "no_rise"
            counts[reason + "_misses"] += 1
    counts.update(pc_targets=len(earliest), detected_targets=sum(t > 0 for t in earliest.values()),
                  first_lead_ms=sum(earliest.values()))
    return counts


def alerts(rows):
    totals = Counter()
    by_k = [Counter() for _ in range(3)]
    by_rules = defaultdict(Counter)
    misses = []
    for row in rows:
        totals["games"] += 1
        for seat, side in enumerate(row["sides"], 1):
            # Old reports have no observer mask. Keep their aggregate data
            # without guessing the rules from the moves the player chose.
            if "observed_half_turns" in row:
                bit = 1 << (seat - 1)
                allowed = bool(row["half_turns"] & bit)
                observed = bool(row["observed_half_turns"] & bit)
                if observed and not allowed:
                    raise ValueError("Observer granted an unavailable rotation")
                key = f"P{seat}-{180 if allowed else 90}-seen-{180 if observed else 90}"
                by_rules[key].update(alert_seat(side))
            totals.update({k: v for k, v in side.items() if k != "events"})
            totals["retained"] += len(side["events"])
            for item in side["events"]:
                a, real = item["signal"], item["actual"]
                target, witness = a["target"], a["sends"] is not None
                if target:
                    band = by_k[target - 1]
                    band["screen"] += 1
                    band["screen_right_lock"] += real == target
                    band["checked"] += a["checked"]
                    band["witness"] += witness
                    band["witness_right_lock"] += witness and target == real
                    band["witness_no_pc"] += witness and not real
                    band["witness_wrong_lock"] += witness and bool(real) and target != real
                    if "scan_ns" in item:
                        band["timed_scans"] += 1
                        band["scan_ns"] += item["scan_ns"]
                        band["lead_ms"] += item["lead_ms"]
                geometry = bool(target) or a["clipped"]
                totals["geometry"] += geometry
                totals["positive"] += bool(real)
                totals["witness"] += witness
                hit = witness and real == target
                totals["witness_hit"] += hit
                # A possible insertion based on public information is not
                # interchangeable with an executable no-rise forecast.
                conditional = item.get("conditional")
                has_route = conditional_hit = False
                if conditional:
                    totals["conditional_screen"] += 1
                    totals["conditional_nodes"] += conditional["nodes"]
                    if conditional["holes"]:
                        has_route = True
                        totals["conditional"] += 1
                        totals["conditional_all_holes"] += len(conditional["holes"]) == 10
                        if "same_prefix_holes" in conditional:
                            totals["conditional_same_prefix_all"] += len(conditional["same_prefix_holes"]) == 10
                            totals["conditional_lead_ms"] += conditional["lead_ms"]
                        conditional_hit = (conditional["target"] == real
                                           and conditional["rise"] == item["rise_lines"]
                                           and item["risen_hole"] in conditional["holes"])
                        totals["conditional_hit"] += conditional_hit
                        if conditional_hit and "lead_ms" in conditional:
                            if item["actual_lead_ms"] != conditional["lead_ms"]:
                                raise ValueError("Wrong lead for a conditional PC")
                            totals["conditional_hit_lead_ms"] += conditional["lead_ms"]
                # Two different target ordinals in a single window are two
                # predictions, even if one of them happens to be correct.
                totals["predictions"] += int(witness) + int(has_route)
                totals["prediction_hits"] += int(hit) + int(conditional_hit)
                totals["combined"] += witness or has_route
                totals["combined_hit"] += hit or conditional_hit
                totals["conditional_only_hit"] += conditional_hit and not hit
                if real:
                    by_k[real - 1]["actual"] += 1
                    totals["geometry_hit"] += geometry
                    totals["guard_hit"] += geometry or a["rise_possible"]
                    totals["uncovered"] += not hit and not conditional_hit
                    if not witness or real != target:
                        misses.append(dict(file=row["file"], seat=seat, **item))
    if not totals["games"]:
        raise ValueError("No observations")
    return dict(totals=dict(totals), by_lock=by_k, by_rules=dict(by_rules), misses=misses)


def singles(rows):
    groups = defaultdict(list)
    for row in rows:
        if row.get("mode") != "singles":
            raise ValueError("Expected singles replays")
        for seat, side in enumerate(row["sides"], 1):
            groups[tuple(row["periods"]), row.get("phase_ms", 0), seat].append((row, side))
    result = []
    for (clock, phase, seat), samples in groups.items():
        if len({r["seed"] for r, _ in samples}) != len(samples):
            raise ValueError("Duplicate replay seed within clock and seat")
        totals = Counter()
        kinds = Counter()
        examples = []
        known_suffix = True
        for row, side in samples:
            totals.update({k:v for k, v in side.items() if k != "events"})
            for e in side["events"]:
                kind = e["kind"]
                kinds[kind] += 1
                totals["singles"] += 1
                if not e["pc"] and not e["spin"]:
                    totals["ordinary"] += 1
                if not e["dry"]:
                    continue
                totals["dry"] += 1
                totals["dry_b2b_break"] += e["b2b"]
                totals["dry_dig"] += bool(e["dug"])
                totals["dry_block"] += bool(e["blocked"])
                totals["dry_combo_after"] += bool(e["combo_after"])
                totals["dry_second"] += e["streak"] == 1
                totals["dry_follow"] += bool(e["follow"])
                if kind in ("quiet", "other"):
                    totals["unpaid"] += 1
                    totals["unpaid_break"] += e["b2b"]
                    totals["unpaid_second"] += e["streak"] == 1
                    if "attack_after" not in e:
                        known_suffix = False
                    else:
                        totals["unpaid_then_pc"] += e["pc_after"]
                        totals["unpaid_then_attack"] += bool(e["attack_after"])
                        totals["isolated"] += not e["attack_after"]
                        totals["isolated_break"] += not e["attack_after"] and e["b2b"]
                    if kind == "quiet" and e["b2b"] and not e.get("attack_after") and len(examples) < 4:
                        examples.append(dict(file=row["file"], **e))
        def ratio(x, y):
            return round(totals[x] / totals[y], 6) if totals[y] else None
        result.append(dict(periods_ms=clock, phase_ms=phase, seat=seat, games=len(samples),
                           totals=dict(totals), reasons=dict(kinds), examples=examples,
                           single_per_clear=ratio("singles", "clears"),
                           ordinary_per_clear=ratio("ordinary", "clears"),
                           dry_per_piece=ratio("dry", "locks"), unpaid_per_piece=ratio("unpaid", "locks"),
                           isolated_per_piece=ratio("isolated", "locks") if known_suffix else None,
                           attack_per_line=ratio("attack", "lines"), attack_per_piece=ratio("attack", "locks"),
                           sent_per_piece=ratio("sent", "locks")))
    if not result:
        raise ValueError("No singles reports")
    return result


def impact(branch):
    return branch["p2"]["new_rise"] - branch["p1"]["new_rise"]


def responses(rows):
    """Join warnings to actual enemy lock ordinals, never just a PC somewhere in a fork."""
    labels, forks = {}, {}
    for row in rows:
        if row["mode"] not in ("responses", "alerts"):
            raise ValueError("Expected response labels and optional alert forks")
        key = row["file"], row["seed"], tuple(row["periods"]), row["phase_ms"], *perspective(row)
        target = labels if row["mode"] == "responses" else forks
        if key in target:
            raise ValueError("Duplicate response file")
        target[key] = row
    if not labels or forks and labels.keys() != forks.keys():
        raise ValueError("Unmatched response files")

    groups = defaultdict(lambda: (Counter(), defaultdict(Counter), defaultdict(Counter)))
    for key, r in labels.items():
        probe = forks.get(key)
        mode = ((tuple(probe["styles"]), probe["span"], probe["extra_samples"], probe["sampling"])
                if probe else ((), None, None, None))
        # A replay does not authenticate its players. In particular, labels
        # without forks must not silently pool different opponent directories.
        source = str(Path(r["file"]).parent)
        t, attacks, costs = groups[(source,) + key[2:] + (r.get("enemy_180"),) + mode]
        t["games"] += 1
        t["decisions"] += r["our_locks"]
        pcs = {p["enemy_turn"]: p for p in r["pcs"]}
        predicted = defaultdict(list)
        by_turn = {}
        for w in r["warnings"]:
            k = w["enemy_turn"]
            if w["turn"] in by_turn:
                raise ValueError("Duplicate warning")
            p = pcs.get(k)
            label = ("censored" if k > r["enemy_locks"] else "no_pc" if not p
                     else "heavy" if p["sent"] >= 4 else "light")
            if not predicted[k]:
                t["targets"] += 1
                t[f"targets_{label}"] += 1
            predicted[k].append(w)
            t["warnings"] += 1
            t[label] += 1
            by_turn[w["turn"]] = (w, label)
        for k, p in pcs.items():
            # A simultaneous lock has already happened before the receipt.
            new_locks = r["our_locks"] - p["ours_at_receipt"]
            category = "warned" if predicted[k] else "unwarned"
            a = attacks[category if p["sent"] >= 4 else "light"]
            a["pcs"] += 1
            a["sent"] += p["sent"]
            if predicted[k]:
                a["first_lead_ms"] += p["now"] - predicted[k][0]["now"]
                a["warned"] += 1
            for n in (5, 10):
                if not new_locks or new_locks < n and not r["dead"]:
                    a[f"censored{n}"] += 1
                else:
                    a[f"observed{n}"] += 1
                    a[f"deaths{n}"] += r["dead"] and new_locks <= n
        if not probe:
            continue
        if probe["checked"].get("pc", 0) != len(by_turn):
            raise ValueError("Warning count disagrees with forks")
        for case in probe["cases"]:
            w, label = by_turn[case["turn"]]
            for name in probe["strategies"]:
                if case["now"] != w["now"] or case["choices"][name]["alert"]["target"] != w["k"]:
                    raise ValueError("Inconsistent response timing")
                if (e := event(probe, case, name)) is None:
                    continue
                # Condition on what happened in the original leg only.
                # A resampled future could change the label itself.
                cost = costs[name, label]
                cost.update(changed=1, net=e["delta"]["sent"], new_balance=e["swing"],
                            decision=e["decision"])
                for n in (5, 10):
                    before, after = e[f"survive{n}"]
                    if before is None or after is None:
                        cost[f"censored{n}"] += 1
                    else:
                        cost[f"observed{n}"] += 1
                        cost[f"deaths_before{n}"] += not before
                        cost[f"deaths_after{n}"] += not after
    return [dict(source=source, periods_ms=clock, phase_ms=phase, observer=seat,
                 quarter_only=restricted, enemy_180=half, styles=styles, span=span, extra=extra,
                 sampling=sampling, totals=t, attacks=a,
                 effects=[dict(strategy=name, label=kind, **data)
                          for (name, kind), data in sorted(c.items())])
            for (source, clock, phase, seat, restricted, half, styles, span, extra, sampling),
            (t, a, c) in groups.items()]


def skims(rows):
    """Join original P1 labels to matched single forks after play, by replay and lock."""
    labels, probes = {}, {}
    for r in rows:
        if r["mode"] != "singles":
            raise ValueError("Expected singles labels and forks")
        key = (r["file"], r["seed"], tuple(r["periods"]), r["phase_ms"])
        target = probes if "cases" in r else labels
        if key in target:
            raise ValueError("Duplicate singles replay")
        target[key] = r
    if not probes or probes.keys() != labels.keys():
        raise ValueError("Unmatched singles labels and forks")

    def summary(entries):
        sent = [item["sent"] for item in entries]
        return dict(count=len(sent), better=sum(x > 0 for x in sent), worse=sum(x < 0 for x in sent),
                    equal=sent.count(0), delta={k: round(mean(e[k] for e in entries), 5)
                                               for k in entries[0]} if entries else {})

    groups = defaultdict(lambda: defaultdict(list))
    for key, r in probes.items():
        axes = key[2:] + (tuple(r["styles"]), r["sampling"], r["span"], r["extra_samples"])
        result = groups[axes]
        remaining = {e["turn"]: e for e in labels[key]["sides"][0]["events"]
                     if e["kind"] in ("quiet", "other")}
        cutoff = 0
        for case in sorted(r["cases"], key=lambda c: c["turn"]):
            if case["kind"] not in ("quiet", "other"):
                continue
            e = remaining.pop(case["turn"], None)
            if (not e or e["kind"] != case["kind"] or not e["dry"] or e["open"]
                    or len(case["runs"]) != r["extra_samples"] + 1):
                raise ValueError("Inconsistent single or incomplete future")
            delta = defaultdict(list)
            for run in case["runs"]:
                a, b = run["original"], run["skip"]
                for k in ("attack", "sent", "rise", "dry", "dead", "max_height"):
                    delta[k].append(b["p1"][k] - a["p1"][k])
                delta["new_balance"].append(impact(b) - impact(a))
                delta["balance"].append(b["p2"]["rise"] - a["p2"]["rise"] - delta["rise"][-1])
            values = {k: mean(v) for k, v in delta.items()}
            result["all"].append(values)
            if e["pc_after"]:
                result["pc"].append(values)
            if not e["attack_after"]:
                result["isolated"].append(values)
                result["break" if e["b2b"] else "no_break"].append(values)
                if case["turn"] >= cutoff:
                    result["disjoint"].append(values)
                    cutoff = case["turn"] + r["span"]
        if remaining:
            raise ValueError("Missing matched single cases")
    return [dict(periods_ms=c, phase_ms=ph, styles=styles, sampling=sampling, span=span,
                 extra=extra, subsets={k: summary(v) for k, v in entries.items()})
            for (c, ph, styles, sampling, span, extra), entries in groups.items()]


def exposure(me):
    return max(c.bit_length() for c in me["cols"]) + sum(me["due"]) + sum(n for n, _ in me["delayed"])


def outcome(branch):
    # Unfinished branches are censored. This is a swing in decisive outcomes
    # within the window, never a match score for the unseen remainder.
    return {"win": 1, "loss": -1}.get(branch["outcome"], 0)


def piece_ids(trace, held):
    """Identify P1 pieces by their queue slots at the fork, including the existing hold."""
    stash = -1 if held is not None else None
    cursor = 0
    locked = []
    for _, action, _ in trace:
        if action == "-":
            continue
        current, cursor = cursor, cursor + 1
        if action.startswith("S"):
            current, stash = stash, current
            if current is None:
                current, cursor = cursor, cursor + 1
        elif not action.startswith("P"):
            raise ValueError("Unknown P1 action in fork")
        locked.append(current)
    return locked


def t_results(row, case, name):
    # The first T *played* can be a later queue piece while the original
    # single's T stays in hold. Identify the target from the recorded leg
    # only. Alternate supplies share its whole visible prefix.
    proposed = case["choices"][name]["route"]
    if not proposed["first_t"] or proposed["first_t"] != proposed["doubles"][0]:
        raise ValueError("The proposed double does not use the first T")
    turn = 3 if row["mode"] == "t-setup" else 1
    control = case["runs"][0]["original"]
    hold = case["me"]["hold"]
    target = None
    if row["span"] >= turn:
        if control["p1"]["first_t"] != turn:
            raise ValueError("Original trace does not reproduce the T single")
        target = piece_ids(control["trace"], hold)[turn - 1]
    realized, detail = Counter(), Counter()
    for run in case["runs"]:
        alt = run[name]["p1"]
        first = alt["first_t"]
        if first is None:
            realized["unused"] += 1
        elif alt["doubles"] and alt["doubles"][0][0] == first:
            realized["converted"] += 1
            slot = piece_ids(run[name]["trace"], hold)[first - 1]
            origin = "unknown" if target is None else "same" if slot == target else "different"
            detail[origin] += 1
            if first == 1:
                detail["immediate"] += 1
        else:
            realized["other"] += 1
        base = run["original"]["p1"]
        if base["doubles"] and base["doubles"][0][0] == base["first_t"]:
            detail["control_converted"] += 1
        if row["span"] >= turn and base["first_t"] != turn:
            detail["control_retimed"] += 1
        if min(base["locks"], alt["locks"]) < row["span"]:
            detail["short"] += 1
    return realized, detail


def event(row, case, name):
    orig = case["choices"]["original"]
    alt = case["choices"][name]
    if orig["action"] == alt["action"] or alt.get("same_as_original"):
        return None
    runs = case["runs"]
    if len(runs) != row["extra_samples"] + 1:
        raise ValueError("Missing fork samples")
    values = [impact(r[name]) - impact(r["original"]) for r in runs]
    outcomes = [outcome(r[name]) - outcome(r["original"]) for r in runs]
    before, after = runs[0]["original"], runs[0][name]
    metrics = ("attack", "cancel", "sent", "rise", "new_rise", "one_second", "peak4",
               "dry", "lines", "singles", "dug", "max_height")
    changes = {key: after["p1"][key] - before["p1"][key] for key in metrics if key in before["p1"]}
    sampled = {key: mean(r[name]["p1"][key] - r["original"]["p1"][key] for r in runs)
               for key in changes}
    changes["opponent_new_rise"] = after["p2"]["new_rise"] - before["p2"]["new_rise"]
    if "rise" in before["p2"]:
        changes["opponent_rise"] = after["p2"]["rise"] - before["p2"]["rise"]
        sampled["opponent_rise"] = mean(r[name]["p2"]["rise"] - r["original"]["p2"]["rise"] for r in runs)
        sampled["balance"] = sampled["opponent_rise"] - sampled["rise"]
    a = alt.get("alert") or {}
    me, enemy = case["me"], case["opponent"]
    result = dict(file=row["file"], seed=row["seed"], turn=case["turn"], pair=min(row["seed"], row["seed"] ^ SWAP),
                before=orig["action"], after=alt["action"], hold=me["hold"], bag=me["bag"],
                exposure=exposure(me), opponent_exposure=exposure(enemy),
                due=sum(me["due"]), eta=a.get("eta_ms"), k=a.get("target"),
                actual_pc=before["p2"]["pc"], original_outcome=before["outcome"],
                changed_outcome=after["outcome"], delta=changes, sample_delta=sampled, swing=values[0],
                decision=outcomes[0], sample_swing=round(mean(values), 4),
                sample_decision=round(mean(outcomes), 4), samples=len(values),
                better=sum(v > 0 for v in values), worse=sum(v < 0 for v in values),
                instrumented_us_delta=(None if alt.get("forced") else
                                       alt["instrumented_us"] - orig["instrumented_us"]),
                **{f"survive{n}": [b["p1"][f"survive{n}"] for b in (before, after)] for n in (5, 10)})
    if row["mode"] in ("t-singles", "t-setup"):
        result["first_t_results"], result["first_t_detail"] = t_results(row, case, name)
    return result


def rank(rows):
    groups = defaultdict(list)
    checked, games, seeds = Counter(), Counter(), defaultdict(set)
    attempts = Counter()
    for row in rows:
        clock = tuple(row["periods"])
        mode = row["mode"]
        axes = (clock, row.get("phase_ms"), tuple(row.get("styles", ())),
                row.get("sampling", "legacy"), mode, row["span"], row["extra_samples"])
        if row["seed"] in seeds[axes]:
            raise ValueError(f"Duplicate seed in {axes}")
        seeds[axes].add(row["seed"])
        games[axes] += 1
        for kind, n in row["checked"].items():
            attempts[axes, row["seed"], kind] = n
            for strategy in row.get("strategies", ("rush", "guard") if mode == "alerts" else (mode,)):
                checked[axes, kind, strategy] += n
        for case in row["cases"]:
            for name in case["choices"]:
                if name != "original" and (e := event(row, case, name)) is not None:
                    groups[axes, case["kind"], name].append(e)

    result = []
    for key, n in checked.items():
        axes, kind, strategy = key
        clock, phase, styles, sampling, mode, span, extra = axes
        events = groups[key]
        if len(events) > n:
            raise ValueError("More changed moves than checked positions")
        affected = len({e["file"] for e in events})
        totals, sampled = Counter(), Counter()
        by_game = Counter()
        for e in events:
            by_game[e["seed"]] += e["sample_swing"]
            totals.update(e["delta"])
            sampled.update(e["sample_delta"])
        # First average over all checked positions in a leg, including
        # unchanged actions. A leg without an opportunity contributes zero.
        # Resamplings are not independent games. Never bootstrap half a pair.
        pairs = sorted(s for s in seeds[axes] if s < (s ^ SWAP) and (s ^ SWAP) in seeds[axes])
        estimates = [mean(by_game[s] / max(attempts[axes, s, kind], 1)
                          for s in (p, p ^ SWAP)) for p in pairs]
        priority = sorted(events, key=lambda e: (e["sample_decision"], e["sample_swing"], e["swing"]))
        survival = {}
        for nlocks in (5, 10):
            pairs_at_n = [e[f"survive{nlocks}"] for e in events]
            valid = [p for p in pairs_at_n if None not in p]
            survival[nlocks] = dict(paired=len(valid), censored=len(events) - len(valid),
                                    before=sum(p[0] for p in valid), after=sum(p[1] for p in valid))
        result.append(dict(periods_ms=clock, phase_ms=phase, styles=styles, sampling=sampling,
                           mode=mode, strategy=strategy, span=span, extra=extra,
                           kind=kind, checked=n, changed=len(events), affected=affected, games=games[axes],
                           delta=dict(totals), survival=survival, unpaired=games[axes]-2*len(pairs),
                           sample_delta={k: round(v, 4) for k, v in sampled.items()},
                           better=sum(e["sample_swing"] > 0 for e in events),
                           worse=sum(e["sample_swing"] < 0 for e in events),
                           conditional_swing=round(mean(e["sample_swing"] for e in events), 4) if events else None,
                           changed_outcomes=dict(Counter(f"{e['original_outcome']}->{e['changed_outcome']}"
                                                         for e in events)),
                           window_outcome_change=round(sum(e["sample_decision"] for e in events), 4),
                           paired_rise_swing=paired_score(estimates), examples=priority[-3:][::-1],
                           counterexamples=[e for e in priority if e["sample_swing"] < 0
                                            or e["sample_decision"] < 0][:3]))
        if mode in ("t-singles", "t-setup"):
            for field in ("first_t_results", "first_t_detail"):
                total = Counter()
                for e in events:
                    total.update(e[field])
                result[-1][field] = total
    # Positive opportunities (including alternatives to a losing baseline)
    # precede neutral groups. Do not mix this quantity with whole-game wins.
    return sorted(result, key=lambda g: (g["window_outcome_change"]/g["games"],
                                         (g["paired_rise_swing"] or {"mean": 0})["mean"], g["affected"]/g["games"]),
                  reverse=True)


def double_response(case):
    """Choose between two surviving roots using only the original observation."""
    from replay_clock import stamp
    me, choices = case["me"], case["choices"]
    if me["due"] or me["delayed"]:
        return "now"
    attack, bank = (choices[k]["route"] for k in ("now", "wait_two"))
    interval = int(me["period"] * 1_000_000 + .5)
    i = me["lock_index"]
    first, second = (stamp(interval, i + j - 1) for j in bank["doubles"])
    if (0 < first - stamp(interval, i) <= 500 and 0 < second - first <= 1000
            and bank["net"] >= attack["net"] and bank["risk"] <= attack["risk"]
            and bank["two_lock_burst"] > attack["two_lock_burst"]):
        return "wait_two"
    return "now"


def double_metrics(branch):
    side, opponent = branch["p1"], branch["p2"]
    td = side["doubles"]
    close = any(y[1] - x[1] <= 1000 for x, y in zip(td, td[1:]))
    result = {key: side[key] for key in ("attack", "cancel", "sent", "peak4", "one_second",
                                          "max_height", "new_rise", "dead")}
    result.update(doubles=len(td), at_least_two=int(len(td) >= 2), close_pair=int(close),
                  enemy_new_rise=opponent["new_rise"], enemy_dead=opponent["dead"],
                  balance=impact(branch), trips=1)
    for span in (5, 10):
        survived = side[f"survive{span}"]
        result[f"observed{span}"] = int(survived is not None)
        result[f"survive{span}"] = int(bool(survived))
    if side["first_send_ms"] is not None:
        result.update(sending=1, first_send_ms=side["first_send_ms"])
    return result


def double_totals(cases):
    original, samples, selected, initial = defaultdict(Counter), defaultdict(Counter), Counter(), Counter()
    for case in cases:
        switch = double_response(case)
        selected[switch] += 1
        choices = case["choices"]
        initial[next((k for k in ("now", "wait_two") if choices[k]["action"]
                      == choices["original"]["action"]), "other")] += 1
        for i, run in enumerate(case["runs"]):
            for strategy in ["original", "now", "wait_two", "switch"]:
                values = double_metrics(run[switch if strategy == "switch" else strategy])
                if not i:
                    original[strategy].update(values)
                samples[strategy].update(values)
    return dict(count=len(cases), switch=selected, original_moves=initial,
                original_supply=dict(original), all_futures=dict(samples))


def doubles(rows):
    result = []
    groups = defaultdict(list)
    for r in rows:
        if r["mode"] != "doubles":
            raise ValueError("Expected doubles probes")
        groups[tuple(r["periods"]), r["phase_ms"], tuple(r["styles"]), r["sampling"],
               r["span"], r["extra_samples"]].append(r)
    for (clock, phase, styles, sampling, span, extra), games in groups.items():
        all_cases, separated, available = [], [], Counter()
        if len({r["seed"] for r in games}) < len(games):
            raise ValueError("Duplicate game")
        for r in games:
            available.update(r["available"])
            cutoff = 0
            for case in sorted(r["cases"], key=lambda c: c["turn"]):
                if "now" not in case["choices"] or "wait_two" not in case["choices"]:
                    continue
                if len(case["runs"]) != extra + 1:
                    raise ValueError("Incomplete double probe")
                all_cases.append(case)
                if case["turn"] >= cutoff:
                    separated.append(case)
                    cutoff = case["turn"] + span
        if available["both_two"] != len(all_cases):
            raise ValueError("Missing matched double probes")
        result.append(dict(periods_ms=clock, phase_ms=phase, styles=styles, sampling=sampling, games=len(games),
                           span=span, extra=extra, available=available,
                           checked=sum(sum(g["checked"].values()) for g in games),
                           all=double_totals(all_cases), disjoint=double_totals(separated)))
    return result


if __name__ == "__main__":
    ap = argparse.ArgumentParser(description=__doc__)
    reports = {"alerts": alerts, "rank": rank, "singles": singles, "doubles": doubles,
               "skims": skims, "responses": responses, "rotations": rotations}
    ap.add_argument("report", choices=reports)
    ap.add_argument("jsonl", type=Path, nargs="+")
    args = ap.parse_args()
    report = reports[args.report]
    print(json.dumps(report(records(args.jsonl)), ensure_ascii=False, indent=2))
