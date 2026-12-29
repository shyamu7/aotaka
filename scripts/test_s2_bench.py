import copy
import json
import shutil
from collections import Counter
from pathlib import Path
from types import SimpleNamespace
import tempfile
import unittest

import s2_bench as bench
import s2_review as review


class PairedExperiments(unittest.TestCase):
    def test_rival_identity_tracks_fallback_and_changed_files_without_paths(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            program = root / "local fixture"
            program.write_bytes(b"version one")
            opts = SimpleNamespace(rival=program, rival_root=root)
            a = bench.rival_identity(opts)
            self.assertIsNone(a["rival_config_sha256"]["profile.json"])
            (root / "profile.json").write_text("{}")
            b = bench.rival_identity(opts)
            self.assertNotEqual(a, b)
            (root / "weights.json").write_text("{}")
            self.assertNotEqual(b, bench.rival_identity(opts))
            args = ["run", "--rival", str(program), f"--rival-root={root}"]
            self.assertNotIn(tmp, json.dumps([a, b, bench.recorded_command(args)]))
            self.assertEqual(args[2], str(program))

    def test_watch_index_keeps_control_and_resampled_pairs_separate(self):
        pair = dict(future=None, base={"sent": 2}, alt={"sent": 4})
        case = dict(different=True, replays="run #2", kind="<F>", seed=42, side=1,
                    start=123, checks=[pair, dict(pair, future=0)])
        with tempfile.TemporaryDirectory() as tmp:
            out = Path(tmp)
            review.watch_index(out, [dict(different=False), case])
            page = (out / "index.html").read_text()
            self.assertIn("run%20%232/original.html", page)
            self.assertIn("run%20%232/f0.html", page)
            self.assertIn("P2", page)
            self.assertIn("&lt;F&gt;", page)
            self.assertNotIn("<F>", page)
            with self.assertRaises(FileExistsError):
                review.watch_index(out, [])

    def test_same_frame_lock_can_be_second_or_later_for_a_faster_opponent(self):
        s = Counter()
        a = dict(side=0, start=23, ply=2, opponent=dict(locks=1, frame=15, interval=15))
        d = dict(reply_frames=[30, 45], cadence_fitted=False)
        for future in [[29, 43], [29, 45], [28, 35, 45], []]:
            bench.clock_metrics(s, [[23, 45], [15, *future]], a, d)
        self.assertEqual((s["clock_seen1"], s["clock_tie_miss"]), (3, 0))
        self.assertEqual((s["clock_overlap_seen"], s["clock_overlap_actual"]), (4, 2))
        self.assertEqual(s["clock_overlap_miss"], 2)
        self.assertEqual(s["clock_overlap_beyond_two"], 1)

    def test_clock_forecasts_skip_known_locks_and_censored_frames(self):
        s = Counter()
        frames = [[17, 33], [17, 33, 49]]
        enemy = dict(locks=1, frame=17, interval=17)
        a = dict(side=0, start=17, ply=2, opponent=enemy)
        d = dict(reply_frames=[34, 51], cadence_fitted=False)
        bench.clock_metrics(s, frames, a, d)
        self.assertEqual((s["clock_miss1"], s["clock_error2"]), (1, 2))
        self.assertEqual((s["clock_tie_miss"], s["clock_changed1"]), (1, 0))
        d.update(reply_frames=[33, 49], cadence_fitted=True)
        bench.clock_metrics(s, frames, a, d)
        self.assertEqual((s["clock_miss1"], s["clock_seen1"]), (1, 2))
        self.assertEqual((s["clock_miss2"], s["clock_fitted"]), (1, 1))
        self.assertEqual((s["clock_tie_miss"], s["clock_changed1"]), (1, 1))
        # One more opponent lock, but our move never lands.
        enemy.update(locks=2, frame=33, interval=16)
        a.update(start=33, ply=3)
        d.update(reply_frames=[49, 65])
        bench.clock_metrics(s, frames, a, d)
        self.assertEqual((s["clock_seen1"], s["clock_seen2"]), (3, 2))
        self.assertEqual(s["clock_tie_seen"], 2)
        for count in (0, 3):
            enemy.update(locks=count)
            bench.clock_metrics(s, frames, a, d)
        self.assertEqual(s["clock_seen1"], 3)

    def test_disjoint_stratified_seeds(self):
        a = bench.seeds(9, 35)
        self.assertEqual(a, bench.seeds(9, 35))
        self.assertFalse(set(a).intersection(bench.seeds(10, 35)))
        bags = [bench.first_bag(seed) for seed in a]
        self.assertEqual(len(set(bags)), 35)
        for last in "IOTSZJL":
            self.assertEqual(sum(b[-1] == last for b in bags), 5)

    def test_average_pacing_keeps_finite_rate(self):
        self.assertEqual(
            bench.rate_pair("avg:1.125e1,raw"), ([11.25, None], [True, False])
        )
        self.assertEqual(bench.rate_pair("avg:3.7"), ([3.7, 3.7], [True, True]))
        self.assertEqual(bench.rate_pair("2"), bench.rate_pair("2.0,2"))
        for bad in (
            "avg:raw",
            "avg:",
            "1_2",
            "avg:2,3,4",
            "avg:-1",
            "avg:nan",
            "avg:1e309",
        ):
            with self.assertRaises(ValueError):
                bench.rate_pair(bad)

    def test_pairing_keeps_strategy_and_rate_together(self):
        opts = dict(
            left="free",
            right="tactical",
            pps="1.23,raw",
            frames=900,
            threads=1,
            width=8,
            depth=3,
            budget_us=0,
            blind=False,
        )
        pair = []
        for seat in (0, 1):
            cfg = bench.expected_settings(opts, 77, seat)
            self.assertEqual((cfg["styles"][seat], cfg["pps"][seat]), ("free", 1.23))
            self.assertIsNone(cfg["pps"][1 - seat])
            summary = dict(
                frames=900,
                seed=77,
                result="limit",
                sides=[
                    dict(style=s, target_pps=p)
                    for s, p in zip(cfg["styles"], cfg["pps"])
                ],
            )
            row = dict(
                seed=77, swap=seat, score=0.5, summary=summary, bag=bench.first_bag(77)
            )
            log = dict(
                format="s2-local-v1", settings=cfg, summary=summary,
                first_bag=row["bag"], branch=None,
            )
            bench.validate_game(opts, row, log)
            v2 = dict(log, format="s2-local-v2")
            bench.validate_game(opts, dict(row, format=v2["format"]), v2)
            with self.assertRaisesRegex(ValueError, "replay mismatch"):
                bench.validate_game(opts, row, v2)
            with self.assertRaises(ValueError):
                bench.validate_game(
                    opts, row, {**log, "settings": {**cfg, "width": 24}}
                )
            with self.assertRaises(ValueError):
                bench.validate_game(opts, {**row, "score": 1}, log)
            with self.assertRaisesRegex(ValueError, "replay mismatch"):
                bench.validate_game(
                    opts, dict(row, first_lock_frames=[10, 17]), dict(log, events=[])
                )
            pair.append(row)
        self.assertEqual(bench.pairs(pair), {77: 0.5})
        for bad in [[], pair[:1], pair + pair]:
            with self.assertRaises(ValueError):
                bench.pairs(bad)
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp)

            def replays(folder, options, rows=pair):
                for row in rows:
                    seat = row["swap"]
                    bench.save(
                        folder / f"77-{seat}.json",
                        dict(
                            format=row.get("format", "s2-local-v1"),
                            settings=bench.expected_settings(options, 77, seat),
                            summary=row["summary"],
                            first_bag=row["bag"],
                            branch=None,
                        ),
                    )

            for i, engine in enumerate(["a", "b", "a"]):
                folder = path / str(i)
                folder.mkdir()
                bench.save(
                    folder / "manifest.json",
                    dict(options=opts, seeds=[77], engine_sha256=engine),
                )
                bench.save(folder / "games.json", pair)
                replays(folder, opts)
            with self.assertRaises(ValueError):
                bench.compare(path / "0", path / "1")
            self.assertEqual(bench.compare(path / "0", path / "2")["mean"], 0)
            newer = path / "v2"
            newer.mkdir()
            rows = [dict(r, format="s2-local-v2") for r in pair]
            bench.save(newer / "manifest.json", dict(options=opts, seeds=[77], engine_sha256="a"))
            bench.save(newer / "games.json", rows)
            replays(newer, opts, rows)
            with self.assertRaisesRegex(ValueError, "mismatched replay clocks"):
                bench.compare(path / "0", newer)
            phased = dict(opts, phase_frames=7, pps="1.23,2.45")
            for seat in (0, 1):
                self.assertEqual(
                    bench.expected_settings(phased, 77, seat)["phase_frames"], 7
                )
                pair[seat]["summary"]["sides"][1 - seat]["target_pps"] = 2.45
            for i, options in enumerate(
                [
                    phased,
                    dict(phased, left="surge"),
                    dict(phased, phase_frames=0),
                    dict(phased, pps="avg:1.23,2.45"),
                    dict(phased, pps="avg:1.23,avg:2.45"),
                ],
                3,
            ):
                folder = path / str(i)
                folder.mkdir()
                bench.save(
                    folder / "manifest.json",
                    dict(options=options, seeds=[77], engine_sha256="a"),
                )
                bench.save(folder / "games.json", pair)
                replays(folder, options)
            with self.assertRaisesRegex(ValueError, "phase"):
                bench.compare(path / "5", path / "3")
            self.assertEqual(
                bench.expected_settings(dict(phased, pps="avg:1.23,2.45"), 77, 1)[
                    "average"
                ],
                [False, True],
            )
            with self.assertRaisesRegex(ValueError, "pacing"):
                bench.compare(path / "3", path / "6")
            with self.assertRaisesRegex(ValueError, "pacing"):
                bench.compare(path / "3", path / "7", vary_pacing=True)
            self.assertEqual(
                bench.compare(path / "3", path / "6", vary_pacing=True)["mean"], 0
            )
            with self.assertRaisesRegex(ValueError, "phase"):
                bench.compare(path / "5", path / "6", vary_pacing=True)
            self.assertEqual(bench.compare(path / "5", path / "3", True)["mean"], 0)
            with self.assertRaisesRegex(ValueError, "strategy"):
                bench.compare(path / "5", path / "4", True)
            across = bench.compare(
                path / "0", path / "2", also=[(path / "5", path / "5")]
            )
            self.assertEqual((across["mean"], across["n"]), (0, 1))
            # A changed opponent can still match on the two sides of
            # each individual comparison. Check the combined estimate too.
            for folder, other, weight in [
                ("first", "one", "a"),
                ("second", "two", "a"),
                ("third", "one", "b"),
            ]:
                d = path / folder
                shutil.copytree(path / ("0" if folder == "first" else "5"), d)
                manifest = d / "manifest.json"
                meta = json.loads(manifest.read_text())
                meta.update(rival_sha256=other, rival_config_sha256={"weights.json":weight})
                manifest.write_text(json.dumps(meta))
            ref = path / "first"
            for other in ("second", "third"):
                d = path / other
                with self.assertRaisesRegex(ValueError, "external opponent"):
                    bench.compare(ref, d)
                with self.assertRaisesRegex(ValueError, "across speeds"):
                    bench.compare(ref, ref, also=[(d, d)])
            bench.save(ref / "errors.json", [[None, "configuration changed"]])
            with self.assertRaisesRegex(ValueError, "failed batch"):
                bench.compare(ref, ref)
            with self.assertRaisesRegex(ValueError, "duplicate rate"):
                bench.compare(path / "0", path / "2", also=[(path / "2", path / "0")])
            with self.assertRaisesRegex(ValueError, "across speeds"):
                bench.compare(path / "0", path / "2", also=[(path / "3", path / "3")])
            record = path / "3/77-0.json"
            record.replace(path / "3/previous.json")
            with self.assertRaisesRegex(ValueError, "missing replay"):
                bench.compare(path / "3", path / "3")
            record.write_bytes((path / "5/77-0.json").read_bytes())
            with self.assertRaisesRegex(ValueError, "replay mismatch"):
                bench.compare(path / "3", path / "3")
            for row, frames in zip(pair, [[2, 2], [4, None]]):
                row.update(first_lock_frames=frames, stats=[{}, {}])
            pair[0]["stats"][0].update(max_lag=12, recoveries=3)
            pair[1]["stats"][0].update(max_lag=5, recoveries=7)
            report = bench.report(pair, [[], []])
            self.assertEqual(report["stats"][0]["max_lag"], 12)
            self.assertEqual(report["stats"][0]["recoveries"], 10)
            self.assertEqual(
                report["first_lock_gap_p2_minus_p1"], {"frames": {0: 1}, "censored": 1}
            )

    def test_losses_are_scored_only_for_legal_results(self):
        for s in (0, 1):
            self.assertEqual(bench.score("p1", s), 1 - s)
            self.assertEqual(bench.score("double_ko", s), 0.5)
            self.assertEqual(bench.score("limit", s), 0.5)
            with self.assertRaises(ValueError):
                bench.score("no_plan", s)


class PacketLedger(unittest.TestCase):
    @staticmethod
    def event(side, frame, **kwargs):
        base = dict(
            side=side,
            frame=frame,
            lines=0,
            dig=0,
            pc=False,
            spin="None",
            released=0,
            extra=0,
            cancelled=0,
            crossed=0,
            b2b=None,
            raw=[],
            sent=[],
            risen=[],
            board=[0] * 10,
        )
        return {**base, **kwargs}

    def test_single_categories_are_exclusive_but_ren_and_dig_can_overlap(self):
        events = [
            self.event(0, 1, lines=1, spin="Mini", dig=1, combo=1),
            self.event(0, 2, lines=1, released=2, raw=[2], sent=[2], dig=1),
            self.event(0, 3, lines=1, dig=1),
            self.event(0, 4, lines=1, raw=[1], cancelled=1),
            self.event(0, 5, lines=1, combo=0),
            self.event(0, 6, lines=1, combo=1),
            self.event(0, 7, lines=2, spin="Full", combo=2, dig=1),
            self.event(0, 8),
        ]
        other = dict.fromkeys(
            "locks raw sent extra cancelled crossed released risen early late forced".split(),
            0,
        )
        other["stop"] = "Limit"
        side = dict(other, locks=8, raw=3, sent=2, cancelled=1, released=2)
        stats = bench.accounting(dict(events=events, summary=dict(sides=[side, other])))
        s = stats[0]
        self.assertEqual((s["clears"], s["singles"]), (7, 6))
        self.assertEqual(
            [s["single_" + k] for k in ("spin", "release", "dig", "attack", "plain_zero")],
            [1, 1, 1, 1, 2],
        )
        self.assertEqual((s["spin_dig"], s["spin_ren"], s["spin_dig_ren"]), (2, 2, 2))
        self.assertEqual((s["single_plain_zero_ren"], s["single_ren"]), (1, 2))
        rows = [
            dict(seed=10, swap=k, score=0.5, stats=stats, first_lock_frames=[1, None],
                 summary=dict(result="limit", frames=8)) for k in (0, 1)
        ]
        summary = bench.report(rows, [[], []])["stats"]
        self.assertEqual(summary[0]["raw_per_piece"], 3 / 8)
        self.assertEqual(summary[0]["raw_per_line"], 3 / 8)
        self.assertEqual(summary[0]["sent_per_line"], 2 / 8)
        self.assertNotIn("raw_per_line", summary[1])
        self.assertNotIn("isolated_per_100_quiet", summary[0])
        self.assertEqual(summary[0]["single_share"], 6 / 7)
        self.assertEqual(summary[0]["plain_zero_per_100"], 25)
        self.assertEqual(summary[1]["single_share"], 0)

    def test_single_context_uses_own_next_lock_and_excludes_useful_clears(self):
        events = [
            self.event(0, 1, lines=1, combo=0),
            self.event(1, 2, lines=1, spin="Mini", dig=1, combo=1),
            self.event(0, 3),
            self.event(0, 4, lines=1, combo=0),
            self.event(0, 5, lines=1, combo=1),
            self.event(0, 6, lines=1, combo=0),
            self.event(0, 7, lines=1, combo=0),
            self.event(0, 8, lines=1, combo=0),
            self.event(0, 9, lines=1, combo=0),
        ]
        actions = [dict(side=0, ply=i, board=[0] * 10, incoming=[]) for i in range(1, 10)]
        actions[4]["board"][2] = 2
        actions[5]["incoming"] = [[20, 3]]
        actions[6]["board"][0] = 1 << 12
        actions[7]["board"][0] = (1 << 12) - 1
        actions.insert(1, dict(side=1, ply=1, board=[0] * 10, incoming=[]))
        stats = [Counter(), Counter()]
        bench.single_context(stats, actions, events)
        self.assertEqual(stats[1], {"quiet_locks": 1})
        self.assertEqual(stats[0]["quiet_locks"], 6)
        for group in ("continued", "ren", "isolated", "repair", "censored"):
            self.assertEqual(stats[0]["plain_zero_" + group], 1, group)
        self.assertEqual(stats[0]["plain_zero_pressure"], 2)
        with self.assertRaisesRegex(ValueError, "missing action"):
            bench.single_context([Counter(), Counter()], actions[:-2], events)
        with self.assertRaisesRegex(ValueError, "nonconsecutive"):
            bench.single_context([Counter(), Counter()], actions[1:], events)

    def test_split_rises_and_opener_credit_only_consume_release_prefix(self):
        events = [
            self.event(
                0,
                10,
                raw=[3, 3, 2, 1],
                released=8,
                cancelled=5,
                extra=2,
                crossed=1,
                sent=[2, 2, 1],
            ),
            self.event(1, 30, risen=[[10, 0, 1]], board=[1] * 4 + [0] + [1] * 5),
            self.event(
                1,
                45,
                risen=[[10, 0, 1], [10, 1, 2], [10, 2, 1]],
                board=[15, 15, 15, 15, 7, 9, 14, 15, 15, 15],
            ),
        ]
        side = dict(
            locks=1,
            raw=9,
            sent=5,
            extra=2,
            cancelled=5,
            crossed=1,
            released=8,
            risen=0,
            stop="Limit",
            early=0,
            late=0,
            forced=0,
        )
        other = dict.fromkeys(side, 0)
        other.update(locks=2, risen=5, stop="Limit")
        log = dict(events=events, summary=dict(sides=[side, other], result="limit"))
        first, second = bench.accounting(log)
        self.assertEqual(first["release_defense"], 3)
        self.assertEqual(first["release_crossed"], 1)
        self.assertEqual(first["release_sent"], 4)
        self.assertEqual(first["release_delivered"], 4)
        self.assertEqual(first["delivered"], 5)
        self.assertEqual(second["risen"], 5)
        self.assertEqual(review.packet_bias(log)[1], {4: 2, 5: 1, 6: 1})
        start = review.window(log, 0, 10)
        self.assertEqual((start["old_rise"], start["delivered"]), (5, 0))
        self.assertIsNone(start["alive5"])
        bad = copy.deepcopy(log)
        bad["events"][-1]["risen"][0][2] = 2
        with self.assertRaises(ValueError):
            bench.accounting(bad)
        bad = copy.deepcopy(log)
        bad["events"][0]["raw"] = [2]
        with self.assertRaises(ValueError):
            bench.accounting(bad)

    def test_rotation_choice_follows_surviving_descendants_and_filters_by_kick(self):
        base = dict(input="PAH", rotation="A", lines=1, spin="Mini", combo=1, dig=1, score=1)
        current = dict(base, input="PCH", rotation="C", score=4)
        early = dict(base, input="PFH", rotation="F", score=6)
        quiet = dict(base, input="PRCH", rotation="C", combo=0, dig=0, score=90)
        ordinary = dict(base, input="PRFH", rotation="F", spin="None", score=70)
        hidden = dict(base, input="PLAH", combo=0)
        routes = dict(
            root=[current, early, quiet, ordinary, hidden, base],
            kept_root=[current, early, base],
            layers=[{}, {"kept": {"by_first": {"PAH": {}, "PCH": {}}}},
                    {"kept": {"by_first": {"PAH": {}}}}],
        )
        for key, original, expected, depth in (
            ("any", "PH", "PAH", 3), ("any", "PAH", "PCH", 2),
            ("F", "PH", "PFH", 1), ("A", "PAH", "PLAH", 0),
        ):
            decision = review.rotation_choice(routes, original, key)
            self.assertEqual(decision["input"], expected)
            self.assertEqual(decision["kept_depth"], depth)
            self.assertEqual(decision["searched_depth"], 3)
        self.assertIsNone(review.rotation_choice(routes, "PCH", "C"))

    def test_rotation_review_checks_the_original_before_forking_a_single(self):
        a = dict(side=0, input="PH", start=0, board=[0] * 10, incoming=[], held=None,
                 visible="JTIZLO", opponent=None, b2b=None, garbage=1)
        d = dict(generated=[0, 0, 0, 2])
        events = [self.event(0, 1, lines=2), self.event(0, 2, lines=1, combo=1),
                  self.event(0, 3, lines=1, combo=2, spin="Mini", dig=1)]
        log = dict(actions=[dict(a, ply=i + 1, start=i) for i in range(4)], decisions=[d] * 4,
                   settings={"seed": 11}, events=events,
                   summary=dict(result="limit", sides=[{"stop": "Limit"}]))
        move = dict(input="PFH", rotation="F", spin="Mini", lines=1, combo=1, dig=0, score=2)
        result = dict(input="PH", routes=dict(root=[move], kept_root=[], layers=[{}],
                                             recorded_lock=events[1]))
        calls = []

        def probe(index):
            calls.append(index)
            return result

        cases, actual = review.missed_rotation(log, 0, "F", probe)
        self.assertEqual(calls, [1])
        self.assertIs(actual, result)
        self.assertTrue(cases[0]["plain_zero"])
        self.assertEqual(cases[0]["route"]["input"], "PFH")
        result["input"] = "PRH"
        with self.assertRaisesRegex(ValueError, "reproduce"):
            review.missed_rotation(log, 0, "F", probe)

    def test_discovery_and_pair_bootstrap_do_not_count_futures_as_games(self):
        case = dict(tag="surge", original="PH")
        narrow = dict(selected=0, alternatives=[dict(input="PH", released=0)])
        wider = dict(input="PH", alternatives=[dict(input="PSH", released=5)])
        self.assertEqual(review.alternative(case, narrow, wider), ("PSH", "release"))
        self.assertEqual(
            review.alternative(case, narrow, wider, "free:horizon"), (None, None)
        )
        row = dict(
            **case,
            different=True,
            wide_changed=True,
            probe_us=100,
            replays="a",
            seed=1,
            checks=[],
            delta=0.5,
        )
        result = review.rank([row, {**row, "delta": -0.25}], [1, 2])
        self.assertEqual(result[0]["impact_by_seed"]["n"], 2)
        self.assertEqual(result[0]["impact_by_seed"]["mean"], 0.0625)
        self.assertEqual(result[0]["delta_per_game"], 0.0625)

    def test_same_frame_crossing_precedes_any_opponent_reaction(self):
        play = dict(
            events=[
                self.event(0, 30, raw=[3]),
                self.event(1, 30, input="PH", raw=[5], crossed=3, sent=[2]),
            ],
            actions=[dict(side=1, start=30, input="PRH")],
            summary=dict(frames=60),
        )
        fork = copy.deepcopy(play)
        fork["events"][1].update(crossed=0, sent=[5])
        fork["actions"][0].update(input="PLH")
        reply = review.response(play, fork, 0, 10)
        self.assertEqual(
            reply, dict(fixed_frames=20, fixed_opponent_raw=5, first_opponent_change=20)
        )
        state = dict(alive5=1, alive10=None)
        check = dict(base=state, alt=state, response=reply)
        summary = review.reactions(
            [dict(checks=[dict(check, delta=v) for v in (-1, 1)])]
        )
        self.assertEqual(summary["sign_reversals"], 1)
        self.assertEqual(summary["opponent_changed"], 2)
        self.assertEqual(summary["alive10"]["censored"], 2)
        fork["actions"][0].update(start=29)
        with self.assertRaisesRegex(ValueError, "choice changed"):
            review.response(play, fork, 0, 10)
        fork["events"][1].update(raw=[4])
        with self.assertRaisesRegex(ValueError, "attack changed"):
            review.response(play, fork, 0, 10)

    def test_terminal_spawn_is_not_alive_at_the_boundary(self):
        events = [self.event(0, f) for f in range(1, 6)]
        log = dict(
            events=events,
            summary=dict(sides=[dict(stop="BlockOut"), dict(stop=None)], result="p2"),
        )
        result = review.window(log, 0, 0)
        self.assertEqual((result["alive5"], result["alive10"]), (0, 0))
        log["summary"]["sides"][0]["stop"] = "Limit"
        log["summary"]["result"] = "limit"
        result = review.window(log, 0, 0)
        self.assertEqual((result["alive5"], result["alive10"]), (1, None))

    def test_first_changed_move_requires_an_identical_observation_and_opponent(self):
        command = dict(
            ply=1,
            start=0,
            board=[0] * 10,
            incoming=[],
            visible="IOTJLS",
            held=None,
            b2b=None,
            opponent=None,
            input="PH",
        )
        log = dict(
            settings=dict(seed=17),
            actions=[dict(command, side=seat) for seat in (0, 1)],
            decisions=[dict(generated=[0] * 4) for _ in (0, 1)],
            events=[self.event(0, 1), self.event(1, 1)],
            summary=dict(sides=[dict(stop="Limit")] * 2, result="limit"),
        )
        self.assertEqual(review.first_change(log, log, 0), [])
        other = copy.deepcopy(log)
        other["actions"][0]["input"] = "PLH"
        (case,) = review.first_change(log, other, 0)
        self.assertEqual((case["index"], case["paired_input"]), (0, "PLH"))
        with self.assertRaisesRegex(ValueError, "opponent"):
            review.first_change(log, other, 1)
        other["actions"][1]["input"] = "PRH"
        with self.assertRaisesRegex(ValueError, "actions"):
            review.first_change(log, other, 0)
        other["actions"][0]["visible"] = "SIOTJL"
        with self.assertRaisesRegex(ValueError, "observation"):
            review.first_change(log, other, 0)

    def test_shortened_games_censor_only_the_unobserved_survival_window(self):
        def case(a, b):
            return dict(
                before=dict(alive5=a[0], alive10=a[1]),
                after=dict(alive5=b[0], alive10=b[1]),
            )

        result = review.matched_survival(
            [case((0, 0), (1, None)), case((1, 1), (0, 0)), case((1, None), (1, 1))]
        )
        self.assertEqual(result["changed_games"], 3)
        self.assertEqual(
            result["alive5"],
            dict(paired=3, censored=0, saved=1, lost=1, before=2, after=2),
        )
        self.assertEqual(
            result["alive10"],
            dict(paired=1, censored=2, saved=0, lost=1, before=1, after=0),
        )
