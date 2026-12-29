"""Synthetic S1 records. No downloaded games are required."""
from copy import deepcopy
import json
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest
from collections import Counter, defaultdict

from s1_league import CLEARS, OPTIONS, metrics, opening, placed_ts, roster, rounds, spikes, summarize
from s1_profile import COLUMNS, profile, rescore
from s1_terrain import apply_t, columns, drill, motifs, opening as shape_opening


def replay(name, locks, lines=0):
    options = dict(OPTIONS, username=name)
    stats = dict(piecesplaced=locks, lines=lines, topbtb=1, topcombo=0,
                 clears=dict(dict.fromkeys(CLEARS, 0), quads=lines//4),
                 garbage=dict(attack=lines, sent=lines//2, cleared=0))
    start = dict(type="full", frame=0, data=dict(options=options))
    export = dict(options=dict(options, garbagemultiplier=1.05), stats=stats)
    return dict(events=[start, dict(type="end", data=dict(export=export))])


def league():
    a = dict(id="a", username="alpha", success=True)
    b = dict(id="b", username="beta", success=False)
    return dict(_id="match", gametype="league", verified=True, ts="2024-06-01",
                endcontext=[dict(a, piecesplaced=12), dict(b, piecesplaced=13)],
                data=[dict(board=[a, b], replays=[replay("beta", 13), replay("alpha", 12, 4)])])


class LeagueTest(unittest.TestCase):
    def test_opening_needs_one_drop_per_lock_and_exact_packet_frames(self):
        events = [dict(type="keydown", data=dict(key="hardDrop"), frame=i * 10)
                  for i in range(1, 22)]
        packets = [(70, 4, 1), (100, 3, 2), (210, 8, 3)]
        sample = opening(events, packets, 21)
        self.assertEqual([sample[f"net_by_{n}"] for n in (6, 7, 10, 14, 20)], [0, 4, 7, 7, 7])
        self.assertEqual(opening(events, [], 21)["sent_by_20"], 0)
        self.assertEqual(opening(events[:19], [], 19), {})
        self.assertEqual(opening(events, [(71, 1, 2)], 21), {})
        self.assertEqual(opening(events[:-1], packets, 21), {})
        self.assertEqual(opening([events[0], *events], packets, 22), {})

    def test_t_estimate_matches_counted_locks_with_empty_and_occupied_hold(self):
        start = dict(stats=dict(piecesplaced=0), options=dict(infinite_hold=False),
                     game=dict(hold=dict(piece=None)))
        # Each interval exercises both sides of a bag boundary, including
        # first use of Hold on the last drawn piece and a T in reserve.
        for first_swap in range(1, 16):
            stream = iter("iltzjos" "tsizloj" "sljotiz" "ziljsto" "jilztso" "sozljti")
            queue = [next(stream) for _ in range(6)]
            held = None
            holds = actual = 0
            for n in range(32):
                current = queue.pop(0)
                swapped = n >= first_swap and (n-first_swap) % 3 == 0
                if swapped:
                    holds += 1
                    held, current = current, held or queue.pop(0)
                    if holds == 1:
                        queue.append(next(stream))
                state = dict(falling=dict(type=current), hold=dict(piece=held, locked=swapped),
                             bag=queue + ["not visible"])
                end = dict(game=state, stats=dict(holds=holds, piecesplaced=n))
                if n:
                    self.assertEqual(placed_ts(start, end), actual)
                    self.assertIsNone(placed_ts(start, dict(end, gameoverreason="topout")))
                    self.assertIsNone(placed_ts(start, dict(end, game=dict(state, bag=["t"]*5))))
                actual += current == "t"
                queue.append(next(stream))

    def test_net_frames_use_the_sender_and_ignore_confirmation(self):
        r = league()
        first = r["data"][0]["replays"][0]
        for kind in ("interaction", "interaction_confirm"):
            msg = dict(type=kind, frame=100,
                       data=dict(type="garbage", amt=2, iid=3, username="alpha"))
            first["events"].insert(1, dict(type="ige", data=dict(data=msg)))
        a = dict(rounds(r))["a"]
        self.assertEqual((a["net_peak"], a["packet_complete"]), (2, 1))
        self.assertEqual(spikes([(0, 7, 1)], 8), {})
        self.assertEqual(spikes([(0, 7, 1), (30, 3, 1)], 10), {})
        stats = spikes([(0, 9, 1), (60, 10, 2), (120, 11, 3), (181, 2, 4)], 32)
        self.assertEqual((stats["net_peak"], stats["net_one_second"]), (30, 21))
        self.assertEqual((stats["net_20"], stats["net_30"]), (1, 1))

    def test_linkage_uses_id_across_renames_and_seat_changes(self):
        names = roster(dict(entries=[dict(_id="a", username="new", placement=1, season="1")]))
        with TemporaryDirectory() as tmp:
            path = Path(tmp) / "game.ttrm"
            path.write_text(json.dumps(league()))
            result = summarize(names, [path, path])
        first = result["ranking"][0]
        self.assertEqual((first["name"], first["matches"]), ("new", 1))
        self.assertEqual(result["skipped"]["duplicate"], 1)
        self.assertEqual((first["stats"]["locks"], first["stats"]["sent"]), (12, 2))
        self.assertEqual(first["stats"]["overtime"], 1)
        sides = [row for _, row in rounds(league())]
        self.assertEqual(metrics(sides)["app"], 4/25)

    def test_rejects_other_rules_mixed_players_and_bad_totals(self):
        original = league()
        for key, value in (("passthrough", "full"), ("allow180", False), ("version", 19)):
            r = deepcopy(original)
            r["data"][0]["replays"][0]["events"][0]["data"]["options"][key] = value
            with self.assertRaisesRegex(ValueError, "settings"):
                rounds(r)
        r = league()
        r["endcontext"][0]["piecesplaced"] = 11
        with self.assertRaisesRegex(ValueError, "Lock totals"):
            rounds(r)
        r = league()
        r["data"][0]["replays"][0]["events"][-1]["data"]["export"]["stats"]["lines"] = 4
        with self.assertRaisesRegex(ValueError, "Line totals"):
            rounds(r)
        r = league()
        r["data"][0]["replays"][0] = replay("alpha", 13)
        with self.assertRaisesRegex(ValueError, "Ambiguous"):
            rounds(r)
        with self.assertRaises(ValueError):
            roster({"entries": [dict(_id="a", username="alpha", season="2", placement=1)]})

    def test_zero_lock_ends_do_not_remove_active_rounds(self):
        r = league()
        g = deepcopy(r["data"][0])
        for i, name in enumerate(("alpha", "beta")):
            only_end = replay(name, 0)["events"][-1]
            only_end["data"]["export"]["options"]["garbagemultiplier"] = 1
            g["replays"][i]["events"] = [only_end]
        r["data"].append(g)
        with TemporaryDirectory() as tmp:
            path = Path(tmp) / "round.ttrm"
            path.write_text(json.dumps(r))
            result = summarize({"a": "alpha", "b": "beta"}, [path])
        self.assertEqual(result["all"]["rounds"], 2)
        self.assertEqual(result["skipped"]["zero_lock_sides"], 2)


def lock(game, tick, field="", piece="O", lines=0, spin="N", attack=0):
    row = dict.fromkeys(COLUMNS, "0")
    row.update(game_id=game, subframe=str(tick), playfield=field, placed=piece,
               cleared=str(lines), t_spin=spin, attack=str(attack), glicko="4100")
    return list(row.values())


class TerrainTest(unittest.TestCase):
    def test_drill_uses_only_visible_previews_and_reverses_hold(self):
        pieces = "JILOSZTIJLS"
        game = [lock("a", 0, piece="I", lines=4)]
        game[0][8:10] = ["T", pieces[:5] + "hidden"]
        for n in range(7):
            row = lock("a", n + 1, "O" * (4 * n), pieces[n] if n else "T")
            row[8:10] = ["J", pieces[n+1:n+6] + "hidden"]
            game.append(row)
        sample = drill(game, 1, 1)
        self.assertEqual((sample["hold"], sample["queue"]), ("T", pieces))
        self.assertEqual((sample["b2b"], sample["streak"]), (True, 1))
        game[4][9] = game[4][9][:5] + "ZZZZZ"
        self.assertEqual(drill(game, 1, 1), sample)
        for i, field, value in [(2, 9, "ZZZZZ"), (3, 3, "G" * 9), (0, 8, "N"), (1, 7, "I")]:
            bad = deepcopy(game)
            bad[i][field] = value
            self.assertIsNone(drill(bad, 1, 1))
        self.assertIsNone(drill(game[:-1], 1, 1))

    @staticmethod
    def field(cols):
        return "".join("J" if c >> y & 1 else "N"
                       for y in range(10) for c in cols).rstrip("N")

    def test_replay_checks_the_actual_overhang_and_next_board(self):
        # The J covers column 7 in the Parapet drill.
        open_well = self.field([63, 63, 63, 63, 127, 95, 15, 0, 15, 63])
        closed = self.field([63, 63, 63, 63, 127, 95, 15, 16, 127, 63])
        after = apply_t(closed, 6, 5, "S", 2)
        self.assertEqual(columns(after), (15, 15, 15, 15, 31, 31, 15, 0, 31, 15))
        self.assertIsNone(apply_t(closed, 6, 5, "N", 2))
        t = lock("a", 1, closed, "T", 2, "F")
        t[4:7] = ["6", "5", "S"]
        game = [lock("a", 0, open_well, "J"), t, lock("a", 2, after, "I", 4)]
        counts = Counter()
        motifs(game, counts)
        self.assertEqual([counts[k] for k in ("opened", "cover_1", "cover_kind_J", "quad_1")],
                         [1, 1, 1, 1])
        # Pre-existing cover, a mismatch or a missing next board is insufficient.
        counts = Counter()
        motifs(game[1:], counts)
        motifs(game[:-1], counts)
        game[2][3] = after.replace("J", "S", 1)
        motifs(game, counts)
        self.assertEqual([counts[k] for k in ("opened", "donation", "last", "mismatch")],
                         [1, 0, 1, 1])

    def test_first_bag_shape_normalizes_mirrors_and_excludes_early_clears(self):
        shape = (3, 3, 15, 59, 3, 2, 1, 7, 15, 15)
        table = defaultdict(Counter)
        game = [lock("a", i) for i in range(14)]
        game[13] = lock("a", 13, "", "T", 3, "F")
        for cols in (shape, shape[::-1]):
            game[7][3] = self.field(cols)
            shape_opening(game, table)
        game[6][10] = "1"
        shape_opening(game, table)
        self.assertEqual(list(table), [shape])
        self.assertEqual(table[shape]["tst_by_14"], 2)
        self.assertEqual(table[shape]["reached_17"], 0)


class ProfileTest(unittest.TestCase):
    def test_full_mini_and_local_pc_table(self):
        self.assertEqual(rescore(2, "F", False, False, 0), (4, True, 1))
        self.assertEqual(rescore(1, "M", False, True, 1), (1, True, 2))
        self.assertEqual(rescore(0, "N", False, True, 2), (0, True, 0))
        self.assertEqual(rescore(4, "N", True, True, 9), (10, True, 10))
        self.assertEqual(rescore(1, "N", False, True, 100), (5, False, 101))

    def test_area_pc_and_diagnostic_attack(self):
        data = [lock("a", i, "O"*(4*i), attack=int(i == 1)) for i in range(4)]
        data.append(lock("a", 4, "O"*16, "T", 2, "F"))
        data.extend([lock("b", 0, "GGG"), lock("c", 0), lock("c", 1, "J"*8)])
        d = profile(iter([COLUMNS] + data))
        self.assertEqual(d["excluded"], {"area_mismatch": 1, "partial": 1, "locks": 3})
        self.assertEqual(d["all"]["multi"], 1)
        self.assertEqual(d["glicko_4000_plus"]["counts"]["pc"], 1)
        self.assertEqual(d["all"]["counts"]["nonclear_attack_rows"], 1)
        self.assertEqual(d["all"]["local_table_app"], 2)

    def test_pairs_require_the_next_clear_and_same_round(self):
        data = [lock("a", 0), lock("a", 1, "X"*40, "T", 2, "F"),
                lock("a", 2, "X"*24), lock("a", 3, "X"*37, "I", 4),
                lock("b", 0), lock("b", 1, "X"*22, "T", 2, "F")]
        r = profile(iter([COLUMNS] + data))["all"]
        self.assertEqual((r["tsd_quad_4"], r["quad_tsd_4"]), (0.5, 0.0))
        with self.assertRaisesRegex(ValueError, "interleaved"):
            profile(iter([COLUMNS, lock("a", 0), lock("b", 0), lock("a", 0)]))
