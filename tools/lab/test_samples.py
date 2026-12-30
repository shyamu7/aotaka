"""Fresh isolated runs only. No installed experiment or training data is used."""
import json
import tempfile
import unittest
from pathlib import Path

from tools.lab import digest, encode
from tools.lab.samples import _check_turn, export
from tools.lab.test_matches import ModelLab


class RecordedLab(ModelLab):
    def invoke(self, args, cwd, stdin=""):
        out = super().invoke(args, cwd, stdin)
        if args[0] == "frames":
            data = json.loads(out)
            data["forfeit"] = False
            data["times"].insert(0, 0)
            seat = dict(locks=0, board="", hold=None, queue=list("ITJLZS"),
                        b2b=False, streak=0, pending=3)
            data["frames"].insert(0, [seat, dict(seat, queue=list("ZZZZZZ"))])
            data["frames"][1][0].update(locks=1, queue=list("OOOOOO"))
            data["frames"][1][0]["move"].update(cells=[[0, 0]], spin="None", pc=False)
            return json.dumps(data)
        if args[0] != "play":
            return out
        path = cwd / args[args.index("--out") + 1]
        sidecar = Path(str(path) + ".config.json")
        doc = json.loads(sidecar.read_bytes())
        note = doc["diagnostics"]["left"][0]
        note.update(meter_known=True, projection=dict(sent=88), opening="cc-not-selected",
                    pc_hint=dict(source="pcf", selected=True),
                    confirmed=dict(raw=0, sent=0, rise=0, pc=False, lines=0, dug=0))
        if path.suffix == ".json":
            data = json.loads(path.read_bytes())
            data["settings"]["policies"] = [doc["config"][s] for s in ("left", "right")]
            data["events"][0].update(pc=False, dig=0, spin="None", crossed=0, released=0)
            data["actions"][0].update(input="PH", board=[0]*10, held=None, visible="ITJLZS",
                                      b2b=None, incoming=[], start=0)
            data["decisions"][0].update(policy=note)
            # The other seat still has an input in flight. No lock, no training row.
            data["actions"].insert(0, dict(side=1, ply=1))
            data["decisions"].insert(0, None)
            path.write_bytes(encode(data))
        doc.update(schema_version=1, record_sha256=digest(path.read_bytes()))
        sidecar.write_bytes(encode(doc))
        return out


class SampleTests(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.out = self.root / "rows.jsonl"
        self.lab = RecordedLab(self.root)

    def play(self, game="jstris", overrides=None):
        group = next(g for g in self.lab.catalog()["games"] if g["id"] == game)
        p = next(p for p in group["profiles"] if "match" in p)
        params = dict(game=game, profile=p["id"], revision=p["revision"], overrides=overrides or {})
        preview = self.lab.match(params)
        data = self.lab.match(dict(params, digest=preview["digest"], seed=42), True)
        return data["run"]["id"]

    def test_observation_precedes_lock_and_outcomes_are_adjudicated(self):
        keys = [self.play(game) for game in ("jstris", "tetrio-s1", "tetrio")]
        self.assertEqual(export(self.lab, keys, self.out)["rows"], 3)
        rows = [json.loads(line) for line in self.out.read_bytes().splitlines()]
        self.assertEqual([r["rules"] for r in rows], ["jstris", "tetrio-s1", "tetrio-s2"])
        for row in rows:
            self.assertEqual(row["observation"]["visible"], "ITJLZS")
            self.assertEqual(row["observation"]["board"], [0]*10)
            self.assertEqual(row["action"]["input"], "PH")
            self.assertEqual(row["settlement"]["sent"], 0)
            self.assertEqual(row["source"]["book_sha256"], "a" * 64)
            self.assertIsNone(row["preference"]["opening"])
            self.assertEqual(row["preference"]["pc_first_move"], "pcf")
            self.assertFalse(row["settlement"]["pc"])
            self.assertNotIn("projection", row["preference"])
            self.assertNotIn("seed", json.dumps(row))
        self.assertEqual(rows[0]["outcome"]["result"], "win")
        self.assertIsNone(rows[1]["outcome"]["result"])

    def test_debug_keeps_missing_and_in_flight_plans_separate(self):
        from . import debug
        for game in ("jstris", "tetrio-s1", "tetrio"):
            folder = self.root / ("debug-" + game)
            key = self.play(game)
            report = debug.export(self.lab, key, folder)
            self.assertEqual(report["plans"], 0)
            self.assertEqual(report["locks"], {"left": 1, "right": 0})
            self.assertEqual(report["pending"], int(game != "jstris"))
            self.assertIsNone(json.loads((folder / "left.jsonl").read_bytes())["plan"])
            if game != "jstris":
                self.assertEqual(json.loads((folder / "right.jsonl").read_bytes())["state"], "pending")
            actual = json.loads((folder / "actual.jsonl").read_bytes())
            self.assertNotIn("preference", actual)
            self.assertNotIn("proposal", actual)
            self.assertEqual(actual["settlement"]["sent"], 0)
            with self.assertRaises(ValueError):
                debug.export(self.lab, key, folder)

    def test_turn_binding_and_confirmation_must_match_the_rejudged_lock(self):
        binding = dict(backend="tetrio_planner", rules="tetrio-s2")
        config = dict(game=dict(rules="tetrio-s2"), bindings=dict(right=binding))
        observed = dict(board=[0]*10, visible="IOTJSL", hold=None, pending=0)
        action = dict(input="PH")
        turn = dict(position=dict(rules="tetrio-s2", columns=[0]*10, visible="IOTJSL", held=None),
                    ply=2, binding=binding, command="PH", incoming=0)
        locked = dict(state="locked", matched=True, event=3)
        detail = dict(turn=turn, confirmation=locked)
        _check_turn(config, 1, 2, 3, detail, observed, action)
        for bad in ({}, dict(detail, confirmation=dict(locked, matched=False)),
                    dict(detail, confirmation=dict(locked, event=1)),
                    dict(detail, turn=dict(turn, incoming=None)),
                    dict(detail, turn=dict(turn, command="SH")),
                    dict(detail, turn=dict(turn, position=dict(turn["position"], visible="IOTJLS")))):
            with self.assertRaises(ValueError):
                _check_turn(config, 1, 2, 3, bad, observed, action)

    def test_reject_entire_forced_run_even_when_filtering_the_other_seat(self):
        keys = [self.play(), self.play(overrides={"right.tactics.pc": "force"})]
        with self.assertRaisesRegex(ValueError, "force"):
            export(self.lab, keys, self.out, "left")
        self.assertFalse(self.out.exists())

    def test_snapshot_corruption_or_missing_file_stops_export(self):
        for content in (None, b"{}"):
            key = self.play()
            sidecar = self.lab.runs / key / "game.tmr.config.json"
            if content is None:
                sidecar.unlink()
            else:
                sidecar.write_bytes(content)
            with self.assertRaises((ValueError, FileNotFoundError)):
                export(self.lab, [key], self.out)
            self.assertFalse(self.out.exists())

    def test_reverify_and_no_clobber(self):
        key = self.play()
        self.lab.commands.clear()
        export(self.lab, [key], self.out)
        self.assertEqual(self.lab.commands, [["frames", "game.tmr"]])
        original = self.out.read_bytes()
        with self.assertRaises(ValueError):
            export(self.lab, [key], self.out)
        self.assertEqual(self.out.read_bytes(), original)
