"""Small referee and paired-analysis examples. No engine subprocess is needed."""
import json
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest

from bench import SWAP, parse_replay
from compare import compare
from jstris_digs import gaps, observe
from jstris_matrix import stratified, paired_effects, settings, forfeits
from jstris_packets import game
from jstris_pairs import difference, paired_rates
from jstris_review import (alerts, rank, singles, double_response, doubles, skims, responses,
                           piece_ids, records, rotations)


def side(raw=0, cancel=0, rise=0, clear=False, dead=False):
    return (f"P1 T/None lines={int(clear or raw>0)} atk={raw} cancel={cancel} "
            f"send={raw-cancel} rise={rise} dead={str(dead).lower()}")


def fork(seed, changed, phase=0):
    common = dict(new_rise=0, sent=0, cancel=0, attack=0, pc=0, one_second=0, peak4=0,
                  survive5=True, survive10=None)
    view = dict(hold=None, cols=[0]*10, bag="IT", due=[], delayed=[])
    trace = dict(original=dict(action="PH", instrumented_us=1),
                 clean=dict(action="SRH", instrumented_us=1))
    before = dict(outcome="open", p1=common, p2=common)
    after = dict(before, p2=dict(common, new_rise=6))
    case = dict(kind="quiet", choices=trace, turn=8, me=view, opponent=view,
                runs=[dict(original=before, clean=after)])
    return dict(file=str(seed), seed=seed, periods=[500, 500], phase_ms=phase, mode="singles",
                span=10, extra_samples=0, checked={"quiet": 1}, strategies=["clean"],
                cases=[case] if changed else [])


class RotationTest(unittest.TestCase):
    @staticmethod
    def game():
        event = dict(turn=362, action="SADDDDDDDDDDAFCH", dig_needs="ACF", ren_needs="ACF",
                     lines=4, dug=4, sent=3, streak=3)
        totals = {"used_only_" + k + goal: 1 for k in ("", "cw_", "ccw_")
                  for goal in ("dig", "ren")}
        return dict(mode="rotations", periods=[200, 200], phase_ms=0, half_turns=1,
                    seed=73, file="one.tmr", sides=[
                        dict(totals=dict(totals, locks=900), critical=[event]),
                        dict(totals=dict(locks=900))])

    def test_separate_mask_and_seat_preserve_unknown_direction_coverage(self):
        row = self.game()
        other = dict(row, phase_ms=1, file="delay.tmr")
        left, right, delayed, _ = rotations([row, other])
        self.assertEqual(left["combinations"], {"dig=ACF ren=ACF": 1})
        self.assertEqual((left["critical_locks"], left["audited_locks"]), (1, 900))
        self.assertEqual(left["examples"][0]["turn"], 362)
        self.assertEqual((right["audited_locks"], right["totals"]["locks"]), (0, 900))
        self.assertEqual(delayed["phase_ms"], 1)

    def test_reject_duplicate_games_disabled_keys_and_inconsistent_counts(self):
        row = self.game()
        with self.assertRaisesRegex(ValueError, "Duplicate rotation"):
            rotations([row, dict(row, file="copy.tmr")])
        with self.assertRaisesRegex(ValueError, "Impossible keys"):
            rotations([dict(row, half_turns=2)])
        row["sides"][0]["totals"]["used_only_ren"] = 0
        with self.assertRaisesRegex(ValueError, "disagree"):
            rotations([row])


class DigTest(unittest.TestCase):
    def test_third_gap_can_be_garbage_or_a_player_built_well(self):
        from collections import Counter
        counts = Counter()
        for k in ("G","T"):
            rows = [".GGGGGGGGG","G.GGGGGGGG"]+["GG.GGGGGGG".replace("G",k)]*4
            self.assertEqual(gaps(rows), (2,6))
            observe(dict(board="".join(rows),streak=1),
                    dict(cells=[[2,y] for y in range(2,6)],lines=4,dug=4 if k=="G" else 0,
                         broke_b2b=False), counts)
        self.assertEqual(counts["long_stack"],2)
        self.assertEqual(counts["two_hit"],0)
        self.assertEqual(counts["full_hit"],1)
        self.assertEqual(counts["full_false"],1)
        self.assertEqual(counts["full_hit_rows"],4)
        self.assertEqual(counts["full_false_rows"],4)
        self.assertEqual(gaps(["GGGGGGGG..","G.GGGGGGGG"]), (0,0))


class PacketTest(unittest.TestCase):
    def test_sent_rows_retain_clear_source_across_fifo_splits_and_waits(self):
        single = side(1)
        quad = side(4).replace("lines=1", "lines=4").replace("T/None", "I/None")
        spin = side(4).replace("lines=1", "lines=2").replace("T/None", "T/Full")
        pc = side(10).replace("T/None", "T/Mini") + " pc=true"
        seq = [
            f"100 PH - | {single} | P2 wait",
            f"200 PH - | {quad} | P2 wait",
            f"300 PH PH | {spin} | {side(3, 3)}",
            f"700 - PH | P1 wait | {side(rise=2)}",
            f"800 PH PH | {pc} | {side(2, 2)}",
            f"900 - PH | P1 wait | {side(rise=2)}",
            "end winner=draw-limit time=900ms | P1 locks=4 attack=19 sent=19 | P2 locks=4 attack=5 sent=0",
        ]
        sources = []
        game(seq, sources)
        a, b = sources
        self.assertEqual(a["single"]["defended"], 1)
        for name in ("quad", "spin_multi"):
            self.assertEqual((a[name]["landed"], a[name]["defended"]), (2, 2))
        self.assertEqual(a["pc"]["unresolved"], 10)
        self.assertEqual(a["spin_single"]["clears"], 0)
        self.assertEqual(b["single"]["cancelled"], 5)
        self.assertEqual(sum(c["sent"] for c in a.values()), 19)

    def test_simultaneous_sends_cross_then_only_real_locks_count(self):
        seq = [
            f"100 PH PH | {side(5)} | {side(4)}",
            f"200 - PH | P1 wait | {side()}",
            f"599 PH PH | {side(3, 3)} | {side(2, 2)}",
            f"600 PH - | {side(rise=1)} | P2 wait",
            f"601 - PH | P1 wait | {side(rise=3)}",
            "end winner=draw-limit time=601ms | P1 locks=3 attack=8 sent=5 | P2 locks=4 attack=6 sent=4",
        ]
        (a, _), (b, _) = game(seq)
        self.assertEqual((a["received"], a["cancelled"], a["rise"]), (4, 3, 1))
        self.assertEqual((b["received"], b["cancelled"], b["rise"]), (5, 2, 3))
        self.assertEqual((a["landed"], b["landed"]), (b["rise"], a["rise"]))
        self.assertEqual((a["balance"], b["balance"]), (2, -2))
        self.assertEqual((a["locks"], b["locks"], b["cancel_after_zero"]), (3, 4, 2))
        self.assertEqual((b["observed5"], b["censored5"]), (0, 1))
        with self.assertRaisesRegex(ValueError, "Missing replay footer"):
            game(seq[:-1])
        with self.assertRaisesRegex(ValueError, "disagree"):
            game(seq[:-2] + [seq[-1]])

    def test_invalid_packet_never_disappears(self):
        first = f"10 PH PH | {side()} | {side(5)}"
        for last, why in [(f"509 PH PH | {side(rise=5)} | {side()}", "Premature"),
                          (f"510 PH PH | {side()} | {side()}", "Matured"),
                          (f"510 PH PH | {side(6, 6)} | {side()}", "absent")]:
            with self.assertRaisesRegex(ValueError, why):
                game([first, last])


class PairedReviewTest(unittest.TestCase):
    def test_explicit_forfeit_exclusion_requires_a_recorded_tbp_forfeit(self):
        row = dict(result="F", reason="P2-forfeit", file="6-1.tmr", replay_sha256="test")
        group = {"spin": (None, {(6, 1): row, (6, 0): dict(result="W")})}
        self.assertEqual(forfeits(group, True), [dict(pair=6, leg=1, style="spin")])
        with self.assertRaises(ValueError):
            forfeits(group, False)
        for change in (dict(result="E"), dict(reason="timeout"), dict(file="")):
            with self.assertRaises(ValueError):
                forfeits({"spin": (None, {(6, 1): dict(row, **change)})}, True)

    def test_clock_and_tbp_handshake_must_match_every_game(self):
        meta = dict(pps=3.25, engine="local", opponent="external", threads=1,
                    sha256={"local":"a", "external":"b"}, tbp_bag="seven_bag", budget_ms=25)
        clock = (307692308, 307692308, 0)
        rows = {1: {"tbp_bag": "seven_bag"}}
        self.assertEqual(settings(meta, clock, rows), ("a", 1, "timed", "b", 25))
        with self.assertRaisesRegex(ValueError, "PPS"):
            settings(meta, (308000000, 308000000, 0), rows)
        with self.assertRaisesRegex(ValueError, "seven_bag"):
            settings(meta, clock, {**rows, 2: {}})
        lab = dict(meta, opponent="local", lab_against="tactics", lab_ms=25, budget_ms=None)
        self.assertEqual(settings(lab, clock, {}), ("a", 1, "lab", "tactics", 25))

    def test_a_later_t_cannot_pay_for_the_first_one_in_a_rematch(self):
        row = dict(fork(17, True), mode="t-singles", extra_samples=2)
        case = row["cases"][0]
        plan = case["choices"]["clean"]["route"] = dict(first_t=2, doubles=[2, 0])
        before, after = case["runs"][0].values()
        before = dict(before, trace=[[1, "PH", "-"]], p1=dict(before["p1"], first_t=1, locks=1, doubles=[]))
        case["runs"] = [
            dict(original=before, clean=dict(after, trace=[[1, "SRH", "-"], [2, "SH", "-"]],
                                            p1=dict(after["p1"], first_t=t, doubles=d, locks=2)))
            for t, d in [(2, [[2, 500]]), (1, [[2, 500]]), (None, [])]
        ]
        summary = rank([row])[0]
        self.assertEqual(summary["first_t_results"], dict(converted=1, other=1, unused=1))
        self.assertEqual(summary["first_t_detail"], dict(same=1, short=3))
        plan["first_t"] = 1
        with self.assertRaisesRegex(ValueError, "first T"):
            rank([row])

    def test_first_played_t_can_leave_the_original_piece_in_hold(self):
        trace = [[i, a, "-"] for i, a in enumerate(["SH", "-", "PH", "PH", "SH"])]
        self.assertEqual(piece_ids(trace, None), [1, 2, 3, 0])
        self.assertEqual(piece_ids(trace, "T"), [-1, 1, 2, 0])
        row = dict(fork(17, True), mode="t-setup", span=3, extra_samples=1)
        case = row["cases"][0]
        case["me"]["hold"] = "T"
        case["choices"]["clean"]["route"] = dict(first_t=1, doubles=[1, 0])
        before, after = case["runs"][0].values()
        original = dict(before, trace=[[i, "PH", "-"] for i in range(3)],
                        p1=dict(before["p1"], first_t=3, locks=3, doubles=[]))
        alt = dict(after, trace=trace[:4], p1=dict(after["p1"], first_t=1, locks=3, doubles=[[1, 0]]))
        shifted = dict(original, p1=dict(original["p1"], first_t=2, doubles=[[2, 500]]))
        case["runs"] = [dict(original=control, clean=alt) for control in (original, shifted)]
        self.assertEqual(rank([row])[0]["first_t_detail"],
                         dict(different=2, immediate=2, control_converted=1, control_retimed=1))
        row["span"] = 2
        self.assertEqual(rank([row])[0]["first_t_detail"]["unknown"], 2)

    def test_stratified_effects_keep_mirrors_and_weight_each_speed_once(self):
        def strata(n, plus, minus):
            a = {(p, k): {"rate": 5} for p in range(n) for k in (0, 1)}
            b = {pk: {"rate": 5 + (plus, minus)[pk[1]]} for pk in a}
            return {"a": a, "b": b}
        one, two = strata(2, 3, -1), strata(4, 4, 2)
        # Pair means +1, +3. Although speed two has twice as many pairs,
        # every stratified resample gives (+1 + 3) / 2.
        self.assertEqual(paired_effects([one, two], "a", "b")["rate"],
                         dict(mean=2, bootstrap95=[2, 2]))
        del one["a"][1, 1], one["b"][1, 1]
        with self.assertRaisesRegex(ValueError, "legs"):
            paired_effects([one], "a", "b")
        self.assertEqual(stratified([[1], [2, 4]]), dict(mean=2))
        with self.assertRaisesRegex(ValueError, "Missing"):
            stratified([[1], []])

    def test_rate_change_weights_legs_equally_and_censors_zero_denominators(self):
        def stats(pieces, attack):
            return dict(locks=pieces, lines=0, clears=0, attack=attack, sent=0,
                        received=attack+2, cancelled=attack, rise=1, remaining=1, balance=-1,
                        landed=0, singles=0, ordinary=0, dry=0)
        a = {(0, 0): stats(10, 1), (0, 1): stats(100, 20)}
        b = {(0, 0): stats(1, 1), (0, 1): stats(100, 0)}
        rates = paired_rates([a, b], [0])
        self.assertAlmostEqual(rates["attack_per_piece"]["mean"], .35)
        self.assertAlmostEqual(rates["cancelled_per_piece"]["mean"], .35)
        self.assertAlmostEqual(rates["received_per_piece"]["mean"], 1.25)
        self.assertAlmostEqual(rates["rise_per_piece"]["mean"], .45)
        self.assertAlmostEqual(rates["balance_per_piece"]["mean"], -.45)
        self.assertAlmostEqual(rates["remaining_per_piece"]["mean"], .45)
        self.assertIsNone(rates["attack_per_line"])
        self.assertIsNone(rates["ordinary_per_clear"])

    def test_perfect_clear_suffix_and_overlapping_singles_are_not_losses(self):
        row = dict(fork(11, True), sampling="supply-v2", styles=["Spin", "Spin"], extra_samples=1)
        case = row["cases"][0]
        a = dict(attack=2, sent=2, rise=1, dry=2, dead=False, max_height=7, new_rise=1)
        b = dict(a, attack=3, sent=3, new_rise=0, rise=0)
        run = dict(original=dict(p1=a, p2=a), skip=dict(p1=b, p2=a))
        case["runs"] = [run, dict(run, skip=run["original"])]
        row["cases"] = [dict(case, turn=t) for t in (4, 6, 12, 14)]
        samples = [dict(turn=t, kind="quiet", dry=True, b2b=True, open=False,
                        attack_after=10 if t == 6 else 0, pc_after=t == 6) for t in (4, 6, 12, 14)]
        labels = dict(file="11", seed=11, mode="singles", periods=[500, 500],
                      phase_ms=0, sides=[dict(events=samples)])
        result = skims([row, labels])[0]["subsets"]
        self.assertEqual([result[k]["count"] for k in ("all", "pc", "isolated", "disjoint")],
                         [4, 1, 3, 2])
        self.assertEqual(result["isolated"]["delta"]["sent"], .5)
        with self.assertRaisesRegex(ValueError, "Unmatched"):
            skims([row, dict(labels, phase_ms=1)])
        row["cases"].pop()
        with self.assertRaisesRegex(ValueError, "Missing matched"):
            skims([row, labels])

    def test_double_response_uses_lock_intervals_and_complete_futures(self):
        me = dict(period=500, lock_index=7, due=[], delayed=[])
        route = dict(net=9, risk=2, two_lock_burst=4, doubles=[1, 0])
        wait = dict(route, two_lock_burst=5, doubles=[2, 4])
        choices = dict(original=dict(action="PH"), now=dict(action="PH", route=route),
                       wait_two=dict(action="SH", route=wait))
        case = dict(me=me, turn=7, choices=choices)
        self.assertEqual(double_response(case), "wait_two")
        for change in [dict(period=501), dict(due=[1]), dict(delayed=[[4, 1]])]:
            self.assertEqual(double_response(dict(case, me=dict(me, **change))), "now")
        wait["doubles"] = [2, 5]
        self.assertEqual(double_response(case), "now")
        for change in [dict(net=8), dict(risk=3), dict(two_lock_burst=4)]:
            wait.update(route, doubles=[2, 4], two_lock_burst=5)
            wait.update(change)
            self.assertEqual(double_response(case), "now")
        branch = dict(p1=dict(attack=5, sent=5, cancel=0, peak4=5, one_second=5,
                              max_height=8, new_rise=0, dead=False, doubles=[[1, 0]],
                              survive5=True, survive10=None, first_send_ms=0),
                      p2=dict(new_rise=2, dead=False))
        case["runs"] = [dict.fromkeys(choices, branch)]
        row = dict(fork(5, False), mode="doubles", styles=["Spin", "Spin"], sampling="supply-v2",
                   available={"both_two": 3}, cases=[dict(case, turn=t) for t in (7, 10, 17)])
        stats = doubles([row])[0]
        self.assertEqual([stats[k]["count"] for k in ("all", "disjoint")], [3, 2])
        self.assertEqual(stats["all"]["all_futures"]["now"]["observed10"], 0)
        with self.assertRaisesRegex(ValueError, "Incomplete"):
            doubles([dict(row, extra_samples=1)])

    def test_replay_seed_count_and_digest(self):
        with TemporaryDirectory() as directory:
            path = Path(directory) / "a.tmr"
            recording = ("tm-local-v1 12 0\n500 PH PH | P1 T/None | P2 T/None\n"
                         "end winner=draw-double time=500ms | P1 locks=1 attack=0 sent=0 "
                         "| P2 locks=1 attack=0 sent=0\n")
            path.write_text(recording)
            stats = parse_replay(path, 12)
            with self.assertRaisesRegex(ValueError, "seed mismatch"):
                parse_replay(path, 4)
            path.write_text(recording.replace("PH PH", "SH PH"))
            self.assertNotEqual(stats["replay_sha256"], parse_replay(path, 12)["replay_sha256"])
            path.write_text(recording.replace("locks=1", "locks=3"))
            with self.assertRaisesRegex(ValueError, "lock count"):
                parse_replay(path, 12)

    def test_equal_legs_include_zero_change_and_reject_duplicate_seed(self):
        rows = [fork(0, True), fork(SWAP, False), fork(1, False), fork(1 ^ SWAP, False)]
        stats = rank(rows)[0]
        self.assertEqual(stats["paired_rise_swing"]["mean"], 1.5)
        self.assertEqual(stats["conditional_swing"], 6)
        self.assertEqual(stats["survival"][10]["censored"], 1)
        with self.assertRaisesRegex(ValueError, "Duplicate"):
            rank(rows + [rows[0]])

    def test_different_phase_or_opponent_not_a_pair(self):
        a, b = fork(3, True), fork(3 ^ SWAP, False)
        for other in [dict(b, phase_ms=50), dict(b, styles=["spin", "pc"])]:
            result = rank([a, other])
            self.assertEqual(len(result), 2)
            self.assertTrue(all(r["paired_rise_swing"] is None and r["unpaired"] == 1 for r in result))

    def test_header_disagreement_overrides_matching_requested_pps(self):
        with TemporaryDirectory() as directory:
            paths = [Path(directory) / v for v in ("old", "new")]
            meta = dict(engine="me", opponent="you", sha256={"me": "a", "you": "b"},
                        start=0, pairs=1, width=None, depth=None, pps=3.25)
            for i, p in enumerate(paths):
                p.mkdir()
                (p / "run.json").write_text(json.dumps(meta))
                csv = ["pair,leg,seed,result,file,p1_locks,p1_attack,p1_sent,p1_tsd,p2_locks,p2_attack,p2_sent,p2_tsd"]
                for n, seed in enumerate((0, SWAP)):
                    hdr = f"tm-local-v3 {seed} 307.692308 307.692308" if i else f"tm-local-v2 {seed} 0 308"
                    (p / f"{n}.tmr").write_text(
                        hdr + "\n308 PH PH | P1 I/None | P2 I/None\n"
                        "end winner=draw-limit time=308ms | P1 locks=1 attack=0 sent=0 | P2 locks=1 attack=0 sent=0\n")
                    csv.append(f"0,{n},{seed},D,{n}.tmr,1,0,0,0,1,0,0,0")
                (p / "games.csv").write_text("\n".join(csv))
            with self.assertRaisesRegex(ValueError, "Opponent settings"):
                compare(paths[:1], paths[1:])

    def test_wait_is_not_a_decision_and_same_moves_must_reproduce(self):
        with TemporaryDirectory() as directory:
            a, b = (Path(directory) / f for f in ("a", "b"))
            prefix = "tm-local-v3 1 400 200\n200 - PH | P1 wait | ...\n400 PH PH | ...\n"
            a.write_text(prefix + "800 SH PH | 1")
            b.write_text(prefix + "800 PH PH | 2")
            self.assertEqual(difference(a, b)["turn"], 2)
            b.write_text(prefix + "800 SH PH | 3")
            with self.assertRaisesRegex(ValueError, "snapshots"):
                difference(a, b)

    def test_v4_allows_a_p1_rotation_ablation_and_skips_path_only_changes(self):
        with TemporaryDirectory() as directory:
            a, b = (Path(directory) / f for f in ("a", "b"))
            a.write_text("tm-local-v1 7 0\n500 PCCH PH | same\n1000 PH SH | before")
            body = "500 PFH PH | same\n1000 PAFH SH | after"
            b.write_text("tm-local-v4 7 500 500 0 1\n" + body)
            self.assertEqual(difference(a, b)["turn"], 2)
            for header in ("7 500 500 0 0", "7 500 500 0 2", "7 500 500 0 4",
                           "7 500 500 5 1", "8 500 500 0 1", "7 500 500"):
                b.write_text(f"tm-local-v4 {header}\n{body}")
                with self.assertRaises(ValueError):
                    difference(a, b)

    def test_shorter_p1_path_when_only_p2_changes_its_move_and_sends(self):
        with TemporaryDirectory() as directory:
            a, b = (Path(directory) / f for f in ("a", "b"))
            a.write_text("tm-local-v1 7 0\n500 PCCH PH | P1 J/None pending=0 packets=[] cols=xy | P2 left")
            b.write_text("tm-local-v4 7 500 500 0 1\n500 PFH PLH | P1 J/None pending=2 packets=[2] cols=xy | P2 right")
            diff = difference(a,b)
            self.assertFalse(diff["changed_p1"])
            self.assertTrue(diff["changed_p2"])
            b.write_text(b.read_text().replace("PFH","SFH"))
            self.assertTrue(difference(a, b)["changed_p1"])

    def test_single_denominators_and_zero_damage(self):
        dry = dict(kind="quiet", dry=True, spin=None, pc=False, b2b=True, streak=0,
                   blocked=0, dug=0, follow=0, combo_after=0)
        data = dict(locks=20, lines=6, clears=4, attack=5, sent=3,
                    events=[dry, dict(dry, spin="Full", dry=False, kind="Full")])
        r = singles([dict(mode="singles", seed=0, file="0", periods=[500, 500], sides=[data])])[0]
        self.assertEqual((r["single_per_clear"], r["dry_per_piece"], r["sent_per_piece"]), (.5, .05, .15))
        self.assertEqual(r["totals"]["unpaid_break"], 1)
        self.assertIsNone(r["isolated_per_piece"])
        dry.update(pc_after=False, attack_after=0)
        current = singles([dict(mode="singles", seed=0, file="0", periods=[500, 500], sides=[data])])[0]
        self.assertEqual(current["isolated_per_piece"], .05)

    def test_rise_miss_and_wrong_lock_are_in_denominator(self):
        a = dict(signal=dict(clipped=False, target=2, sends=[0, 10, 0], checked=True), actual=3)
        b = dict(signal=dict(clipped=False, target=None, sends=None, rise_possible=True), actual=2)
        report = alerts([dict(file="0", sides=[dict(events=[a,b])])])
        self.assertEqual(report["totals"]["guard_hit"], 2)
        self.assertEqual(report["by_lock"][1]["witness_wrong_lock"], 1)
        self.assertEqual(len(report["misses"]), 2)

    def test_pc_lead_is_counted_once_per_observed_target_and_seat(self):
        def obs(after, target, attack):
            sends = None if attack is None else [0] * (target - 1) + [attack]
            sig = dict(target=target, sends=sends, clipped=False, checked=True, rise_possible=False)
            return dict(after=after, signal=sig, actual=target, sent=8, prior_rise=False,
                        lead_ms=500 * target, actual_lead_ms=500 * target)
        rows = [obs(12, 3, None), obs(13, 2, 10), obs(14, 1, 8), dict(obs(18, 2, 7), actual=None)]
        side = dict(windows=16, pcs=1, scan_ns=2000, checked_ns=1400, events=rows)
        game = dict(file="1", sides=[side, side], half_turns=1, observed_half_turns=0)
        stats = alerts([game])["by_rules"]
        a = stats["P1-180-seen-90"]
        self.assertEqual(a, stats["P2-90-seen-90"])
        self.assertEqual((a["positive_windows"], a["hits"], a["exact_final_send"]), (3, 2, 1))
        self.assertEqual((a["pc_targets"], a["detected_targets"], a["first_lead_ms"]), (1, 1, 1000))
        self.assertEqual((a["no_rise_misses"], a["false_alarms"]), (1, 1))
        with self.assertRaisesRegex(ValueError, "unavailable rotation"):
            alerts([dict(game, observed_half_turns=2)])

    def test_conditional_routes_need_the_right_timing_rows_and_actual_hole(self):
        sig = dict(clipped=False, target=None, sends=None, rise_possible=True)
        c = dict(target=3, holes=[5, 9], rise=1, nodes=10)
        match = dict(signal=sig, actual=3, conditional=c, risen_hole=5, rise_lines=1)
        rows = [match, dict(match, risen_hole=6), dict(match, rise_lines=2),
                dict(match, actual=2), dict(match, actual=None)]
        t = alerts([dict(file="0", sides=[dict(events=rows)])])["totals"]
        self.assertEqual((t["combined"], t["combined_hit"], t["uncovered"]), (5, 1, 3))
        self.assertEqual((t["conditional_only_hit"], t["witness_hit"]), (1, 0))
        match.update(signal=dict(sig, target=2, sends=[0, 6, 0], checked=True),
                     conditional=dict(c, lead_ms=600, same_prefix_holes=[5]),
                     lead_ms=400, actual_lead_ms=600)
        t = alerts([dict(file="1", sides=[dict(events=[match])])])["totals"]
        self.assertEqual((t["combined"], t["predictions"], t["prediction_hits"]), (1, 2, 1))
        self.assertEqual(t["conditional_hit_lead_ms"], 600)

    def test_repeated_warnings_are_not_multiple_attacks(self):
        p = fork(22, True)
        p.update(styles=["Spin", "Tdpc"], mode="alerts", checked={"pc": 3},
                 sampling="supply-v2")
        case = p["cases"][0]
        case.update(now=4000)
        case["choices"]["clean"]["alert"] = dict(target=2)
        labels = dict(mode="responses", seed=22, file="22", periods=[500, 500], phase_ms=0,
                      our_locks=11, dead=True, enemy_locks=11, warnings=[
                          dict(turn=7, enemy_turn=9, k=3, now=3500),
                          dict(turn=8, enemy_turn=9, k=2, now=4000),
                          dict(turn=11, enemy_turn=12, k=2, now=5500)],
                      pcs=[dict(enemy_turn=9, sent=8, now=4500, ours_at_receipt=9),
                           dict(enemy_turn=11, sent=10, now=5500, ours_at_receipt=11)])
        report, = responses([p, labels])
        self.assertEqual((report["totals"]["heavy"], report["totals"]["censored"]), (2, 1))
        self.assertEqual(report["totals"]["targets_heavy"], 1)
        self.assertEqual(len(responses([labels, dict(labels, file="other/22")])), 2)
        p2 = dict(labels, observer=2, enemy_180=True)
        control = dict(p2, quarter_only=True, enemy_180=False)
        with TemporaryDirectory() as tmp:
            path = Path(tmp) / "views.jsonl"
            path.write_text("\n".join(map(json.dumps, [labels, p2, control])))
            views = responses(records([path]))
            with self.assertRaisesRegex(ValueError, "Duplicate input"):
                responses(records([path, path]))
        self.assertEqual([(r["observer"], r["quarter_only"], r["enemy_180"]) for r in views],
                         [(1, False, None), (2, False, True), (2, True, False)])
        for wrong in [dict(labels, observer=True), dict(p2, quarter_only=True),
                      dict(p2, enemy_180=1), dict(p2, quarter_only="true")]:
            with self.assertRaisesRegex(ValueError, "perspective"):
                responses([wrong])
        for mismatched in [p2, dict(labels, quarter_only=True)]:
            with self.assertRaisesRegex(ValueError, "Unmatched"):
                responses([p, mismatched])
        a = report["attacks"]["warned"]
        self.assertEqual((a["pcs"], a["deaths5"], a["first_lead_ms"]), (1, 1, 1000))
        self.assertEqual(report["attacks"]["unwarned"]["censored5"], 1)
        self.assertEqual(report["effects"][0]["new_balance"], 6)
        case["now"] += 1
        with self.assertRaisesRegex(ValueError, "timing"):
            responses([p, labels])
