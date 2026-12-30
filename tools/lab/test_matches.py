"""Exercise the native-match service contract without reading any installed run."""
import http.client
import json
import tempfile
import threading
import unittest
from pathlib import Path

from tools.lab import Lab, digest, encode, matches
from tools.lab.server import create_server


class ModelLab(Lab):
    def __init__(self, root):
        super().__init__(root / "engine", root / "runs", match_dir=root / "config/matches")
        self.matches.mkdir(parents=True)
        self.engine.write_bytes(b"test-engine")
        self.commands = []
        for name in matches.GAMES:
            (self.matches / f"{name}.toml").write_text(name)

    def invoke(self, args, cwd, stdin=""):
        self.commands.append(args)
        if args[:2] == ["config", "--batch-matches"]:
            raise RuntimeError("legacy engine")
        if args[0] == "tbp":
            return '{"type":"info","version":"test"}'
        if args[0] == "frames":
            move = dict(lines=0, attack=0, sent=0, rise=0, dug=0, piece="I", action="PH")
            return json.dumps(dict(seed=42, times=[10], result="P1", frames=[
                [dict(board="IIII", pending=0, move=move), dict(board="", pending=0)]]))
        if args[0] in ("s1-replay","s2-replay"):
            return json.dumps(json.loads((cwd / args[1]).read_bytes())["summary"])
        rules = Path(args[2]).read_text()
        if rules == "bad":
            raise RuntimeError("配置错误 /private/test.invalid")
        config = dict(schema_version=1, game=dict(rules=rules, context="offline", visibility="both"))
        config["sources"] = {}
        config["capabilities"] = dict(openings=["cc-a", "cc-b"],
                                      exploration_defaults=dict(algorithm="beam", capacity=4096),
                                      decision_defaults=dict(adaptive=False, position=3, danger=15))
        config["resources"] = dict(book_sha256="a" * 64, book_records=23, cold_clear_records=15,
                                   kasugai_templates_sha256="b" * 64, private="/private/test")
        for seat in ("left", "right"):
            config["sources"][seat] = {"base": "/private/folder/preset.toml"}
            config[seat] = dict(base="native", tactics=dict.fromkeys(matches.TACTICS, "auto"),
                                search=dict(width=6, depth=2, budget_us=0))
        for index, flag in enumerate(args):
            if flag == "--set":
                key, value = args[index + 1].split("=")
                seat, group, name = key.split(".")
                if value == "999":
                    raise RuntimeError("配置错误 search.width 超出范围")
                config[seat].setdefault(group, {})[name] = int(value) if value.isdigit() else value
                config["sources"][seat][group + "." + name] = "--set"
        if getattr(self, "exports", False):
            config["capabilities"]["portable"] = True
        config["digest"] = digest(encode(config))
        if args[-2:] == ["--export", "preview"] and self.exports != "custom":
            config["portable"] = dict(match='kind = "match"', left='kind = "bot"', right='kind = "bot"')
        if args[0] == "config":
            return json.dumps(config)
        if args[0] != "play" or args[args.index("--expect-config") + 1] != config["digest"]:
            raise AssertionError(args)
        output = cwd / args[args.index("--out") + 1]
        note = dict(lock=1, time_ms=10, action="PH", selected=["pc"], fallback=False, nodes=10,
                    opening_proposal="cc-b", opening=None, pc_hint=dict(source="pcf", selected=True))
        note["exploration"] = dict(algorithm="graph", expansions=2, hits=1, rerooted=False,
                                   branches=1, simulations=0, command="PH", applied=True, stop="complete")
        work = dict(width=2, passes=2, stop="max_expansions", expansions=11, max_expansions=12,
                    exhausted=True)
        evaluation = dict(score=5, reward=9, position=-4, delta={"covered_depth": -4})
        if rules == "jstris":
            note["evaluation"] = evaluation
            note["work"] = work
            output.write_bytes(b"mock")
            response = "P1"
        else:
            result = dict(seed=42, result="limit", frames=10)
            event = dict(side=0, frame=10, risen=[], board=[1] + [0] * 9, piece="I",
                         cells=[[0, 0]], lines=0, raw=[], sent=[], cancelled=0, input="PH")
            output.write_bytes(encode(dict(settings=dict(rules=rules, book_sha256="a" * 64), summary=result,
                                           events=[event], actions=[dict(side=0, ply=1)],
                                           decisions=[dict(policy=note, work=work, evaluation=evaluation)])))
            response = json.dumps(result)
        sidecar = dict(schema_version=1, seed=42, config=config, diagnostics=dict(left=[note], right=[]),
                       record_sha256=digest(output.read_bytes()))
        Path(str(output) + ".config.json").write_bytes(encode(sidecar))
        return response


class MatchTests(unittest.TestCase):
    def test_exploration_requires_typed_settings(self):
        for field, value, arg in [("background", True, "true"), ("persistent", False, "false"), ("algorithm", "multi", "multi"), ("adaptive", False, "false"),
                                  ("algorithm", "dag", "dag"), ("sampling", "weighted", "weighted"),
                                  ("sampling", "ranked", "ranked"), ("sampling", "best", "best"),
                                  ("memory_kib", 0, "0"), ("memory_kib", 262144, "262144"),
                                  ("horizon", 12, "12"), ("expansions", 1, "1"), ("share", 80, "80"),
                                  ("capacity", 0, "0"), ("simulations", 8192, "8192"), ("branches", 4, "4")]:
            self.assertEqual(matches.setting("exploration." + field, value), arg)
        for field, value in [("background", 1), ("algorithm", "bogus"), ("adaptive", 1),
                             ("sampling", "unknown"), ("memory_kib", -1), ("memory_kib", 262145),
                             ("memory_kib", True), ("memory_kib", 1.1),
                             ("capacity", -1), ("capacity", 65537), ("width", True), ("share", 1.5)]:
            with self.assertRaises(matches.MatchError):
                matches.setting("exploration." + field, value)

    def test_final_selection_settings_are_typed(self):
        for field, value, arg in [("belief", 7, "7"), ("safety", "visits", "visits"),
                                  ("after_pc", "no_rival", "no_rival"), ("solvency", True, "true")]:
            self.assertEqual(matches.setting("decision." + field, value), arg)
        for field, value in [("gate", False), ("topout", 0), ("safety", "unknown"),
                             ("intent", -1), ("after_pc", "visits"), ("ren_gap", 101)]:
            with self.assertRaises(matches.MatchError):
                matches.setting("decision." + field, value)

    def test_adaptive_fields_restore_advertised_defaults_and_keep_sources(self):
        for field in ("position", "offense", "relief", "tempo", "horizon", "reserve", "scouting"):
            for n in [0, 100]:
                self.assertEqual(matches.setting("decision." + field, n), str(n))
            for n in [-1, 101, 2.5, True, "42"]:
                with self.assertRaises(matches.MatchError):
                    matches.setting("decision." + field, n)
        for field, value in (("adaptive", 1), ("danger", 3), ("danger", 21), ("danger", False),
                             ("ren_gap", 65), ("confirmations", 0), ("confirmations", 33)):
            with self.assertRaises(matches.MatchError):
                matches.setting("decision." + field, value)
        self.assertEqual(matches.flags({"left.decision.adaptive": True}), ["--set", "left.decision.adaptive=true"])
        params = self.params()
        params["overrides"].update({"left.decision.position": 8, "right.decision.danger": 20})
        preview = self.request("matches/preview", params)
        self.assertEqual(preview["left"]["decision"], dict(adaptive=False, position=8, danger=15))
        self.assertEqual(preview["right"]["decision"], dict(adaptive=False, position=3, danger=20))
        self.assertEqual(preview["sources"]["right"]["decision.danger"], "--set")
        self.assertNotIn("scouting", preview["left"]["decision"])

    def test_decision_views_require_seat_and_match_authorization(self):
        d = dict(model=dict(attack_posterior=123), adaptive=dict(mode="build", enemy=dict(style="fast")))
        seats = dict(left=dict(opponent=dict(enabled=True)), right=dict(opponent=dict(enabled=False)))
        for view in ("both", "own", "meter", None):
            match = dict(game=dict(visibility=view), **seats) if view else None
            frames = [dict(player=i, diagnostic=dict(decision=d), metrics={"攻击": 1}) for i in (1, 2)]
            matches.restrict_decision_views(frames, match)
            for f in frames:
                decision = f["diagnostic"]["decision"]
                allowed = f["player"] == 1 and view == "both"
                self.assertEqual("model" in decision, allowed)
                self.assertEqual(decision["adaptive"]["enemy"], dict(style="fast") if allowed else None)
                self.assertEqual(decision["adaptive"]["mode"], "build")
                self.assertEqual(f["metrics"], {"攻击": 1})
            self.assertEqual(d["adaptive"]["enemy"], dict(style="fast"))

    def test_campaign_zero_defaults_require_current_engine_capabilities(self):
        seat = dict(base="native", tactics=dict.fromkeys(matches.TACTICS, "auto"),
                    strategy=dict(campaign=dict(enabled=True, donation=7)))
        cfg = dict(schema_version=1, game=dict(rules="jstris"), digest="test", left=seat, right=seat)
        self.assertNotIn("finisher", matches.snapshot(cfg)["left"]["campaign"])
        cfg["capabilities"] = dict(campaign_defaults=dict(enabled=False, donation=0, finisher=0))
        view = matches.snapshot(cfg)
        self.assertEqual(view["left"]["campaign"], dict(enabled=True, donation=7, finisher=0))
        self.assertNotIn("campaign", view["left"]["strategy"])
        self.assertNotIn("finisher", seat["strategy"]["campaign"])

    def test_campaign_fields_are_numeric_only_in_their_own_ranges(self):
        self.assertEqual(matches.setting("campaign.stacking", "six_three"), "six_three")
        for key, bad in [("stacking", "6-3"), ("ren_weak", True), ("ren_cut", 101),
                         ("spike_min", 0), ("spin_depth", 4)]:
            with self.assertRaises(matches.MatchError):
                matches.setting("campaign." + key, bad)
        for key in ("strategy.pc_chain", "strategy.book_mirror", "campaign.enabled"):
            self.assertEqual(matches.setting(key, True), "true")
        for name, highest in [("reserve", 6), ("max_age", 32), ("danger", 22), ("defense", 100)]:
            self.assertEqual(matches.setting("campaign." + name, highest), str(highest))
            for invalid in (-1, highest + 1, False, 1.5, "4"):
                with self.assertRaises(matches.MatchError):
                    matches.setting("campaign." + name, invalid)

    def test_tactical_overrides_are_typed(self):
        self.assertEqual(matches.setting("strategy.pc_order", "attack"), "attack")
        self.assertEqual(matches.setting("strategy.ren", [-5, 0, 5, 10, 15]), "[-5,0,5,10,15]")
        self.assertEqual(matches.setting("strategy.exclude", ["ka-kuromitsu:1巡目"]), '["ka-kuromitsu:1巡目"]')
        for field, value in [("ren", [0, 1, 2, 3, True]), ("book_depth", True),
                             ("early_fire", 101), ("pc_order", "bad"), ("exclude", [4])]:
            with self.assertRaises(matches.MatchError):
                matches.setting("strategy." + field, value)

    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.lab = ModelLab(Path(tmp.name))
        server = create_server(self.lab, 0)
        self.addCleanup(server.server_close)
        thread = threading.Thread(target=server.serve_forever, args=(.01,))
        thread.start()
        self.addCleanup(thread.join)
        self.addCleanup(server.shutdown)
        self.port = server.server_port

    def request(self, path, data=None, status=200):
        conn = http.client.HTTPConnection("127.0.0.1", self.port, timeout=5)
        self.addCleanup(conn.close)
        body = encode(data) if data is not None else None
        conn.request("POST" if body else "GET", "/api/" + path, body, {
            "Origin": f"http://127.0.0.1:{self.port}", "Content-Type": "application/json"})
        response = conn.getresponse()
        raw = response.read()
        self.assertEqual(response.status, status, raw[:150])
        return json.loads(raw)

    def params(self, name="jstris"):
        game = matches.GAMES[name]
        entry = next(g for g in self.request("catalog")["games"] if g["id"] == game)
        p = next(p for p in entry["profiles"] if p["id"] == "match." + name)
        return dict(game=game, profile=p["id"], revision=p["revision"],
                    overrides={"left.tactics.pc": "prefer", "right.search.width": 3})

    def test_scoring_preserves_signed_weights_and_rejects_malformed_columns(self):
        row = [-1] + [0] * 8 + [4]
        self.assertEqual(matches.setting("scoring.columns", row), "[-1,0,0,0,0,0,0,0,0,4]")
        self.assertEqual(matches.setting("scoring.tetris_wait", -2), "-2")
        for key, value in (("well", row[1:]), ("columns", [True]*10),
                           ("jeopardy", False), ("above_floor", 101), ("floor", 2.5)):
            with self.assertRaises(matches.MatchError):
                matches.setting("scoring." + key, value)

    def test_portable_downloads_are_preview_only(self):
        self.lab.exports = True
        params = self.params()
        preview = self.request("matches/preview", params)
        self.assertEqual(self.lab.commands[-1][-2:], ["--export", "preview"])
        self.assertEqual(preview["left"]["tactics"]["pc"], "prefer")
        self.assertEqual(set(preview["portable"]), {"match", "left", "right"})
        run = self.request("matches/run", dict(params, digest=preview["digest"], seed=42), 201)
        self.assertNotIn("portable", run["match"])
        self.assertNotIn("--export", next(cmd for cmd in self.lab.commands if cmd[0] == "play"))
        self.lab.exports = "custom"
        preview = self.request("matches/preview", dict(params, overrides={}))
        self.assertNotIn("portable", preview)
        self.assertIn("自定义评价权重", preview["warnings"][-1])

    def test_template_batch_keeps_the_initial_revision(self):
        params = self.params("tetrio-s1")
        batch = self.lab.batch(params["game"], params["profile"], [42, 42])
        run = next(batch)
        self.assertEqual(run["game"], "tetrio-s1")
        matches.source(self.lab.matches, params["profile"]).write_text("tetrio-s2")
        with self.assertRaises(matches.StaleMatch):
            next(batch)
        self.assertEqual(len(self.lab.list_runs()), 1)

    def test_three_rules_resolve_play_and_archive(self):
        for rules in matches.GAMES:
            with self.subTest(rules=rules):
                params = self.params(rules)
                params["overrides"].update({"left.search.initial_width": 2, "left.search.max_expansions": 12})
                params["overrides"]["left.exploration.algorithm"] = "graph"
                preview = self.request("matches/preview", params)
                self.assertEqual(preview["left"]["exploration"]["algorithm"], "graph")
                self.assertEqual(preview["left"]["exploration"]["capacity"], 4096)
                self.assertNotIn("sampling", preview["left"]["exploration"])
                self.assertEqual(preview["right"]["exploration"]["algorithm"], "beam")
                self.assertEqual(preview["left"]["search"]["initial_width"], 2)
                self.assertEqual(preview["left"]["search"]["max_expansions"], 12)
                self.assertEqual(preview["left"]["tactics"]["pc"], "prefer")
                self.assertEqual(preview["right"]["tactics"]["pc"], "auto")
                self.assertEqual(preview["right"]["search"]["width"], 3)
                self.assertEqual(preview["openings"], ["cc-a", "cc-b"])
                self.assertEqual(preview["book"], dict(sha256="a" * 64, coldClear=15, kasugai=8))
                self.assertEqual(preview["sources"]["left"]["base"], "preset.toml")
                self.assertEqual(preview["sources"]["left"]["tactics.pc"], "--set")
                data = self.request("matches/run", dict(params, digest=preview["digest"], seed=42), 201)
                self.assertEqual(data["match"], preview)
                diagnostic = data["frames"][0]["diagnostic"]
                self.assertEqual(diagnostic["selected"], ["pc"])
                self.assertEqual(diagnostic["exploration"]["algorithm"], "graph")
                self.assertTrue(diagnostic["exploration"]["applied"])
                self.assertEqual(diagnostic["work"]["expansions"], 11)
                self.assertEqual(diagnostic["work"]["stop"], "max_expansions")
                self.assertEqual(diagnostic["evaluation"]["delta"]["covered_depth"], -4)
                self.assertEqual(diagnostic["opening_proposal"], "cc-b")
                self.assertIsNone(diagnostic["opening"])
                self.assertEqual(diagnostic["pc_hint"], dict(source="pcf", selected=True))
                self.assertNotIn("全消", data["frames"][0]["metrics"])
                run_id = data["run"]["id"]
                self.assertEqual(self.request("runs/" + run_id), data)
                next((self.lab.runs / run_id).glob("*.config.json")).write_bytes(b"{}")
                isolated = self.request("runs/" + run_id)
                self.assertTrue(isolated["snapshotUnavailable"])
                self.assertNotIn("match", isolated)
                self.assertNotIn("diagnostic", isolated["frames"][0])
                self.assertEqual(isolated["frames"][0]["boards"], data["frames"][0]["boards"])
                (self.lab.runs / run_id / "frames.json").write_bytes(b"[]")
                self.request("runs/" + run_id, status=500)

    def test_wrong_record_hash_fails_before_archiving(self):
        params = self.params()
        preview = self.lab.match(params)
        invoke = self.lab.invoke

        def mismatch(args, cwd, stdin=""):
            result = invoke(args, cwd, stdin)
            if args[0] == "play":
                (cwd / args[args.index("--out") + 1]).write_bytes(b"different recording, same seed")
            return result

        self.lab.invoke = mismatch
        with self.assertRaisesRegex(matches.StaleMatch, "回放"):
            self.lab.match(dict(params, digest=preview["digest"], seed=42), True)
        self.assertEqual(self.lab.list_runs(), [])

    def test_opening_name_survives_alignment_and_only_the_judge_reports_a_clear(self):
        from tools.lab.frames import jstris, tetrio

        move = dict(piece="I", action="PH", lines=4, pc=True, attack=10, sent=10, rise=0, dug=0)
        seats = [dict(board="", pending=0, move=move), dict(board="", pending=0)]
        frames, _, _ = jstris(dict(times=[500], frames=[seats], result="draw-limit"))
        note = dict(lock=1, action="PH", time_ms=500, selected=["opening"], opening="cc-mko",
                    pc_hint=None, projection=dict(pc=False))
        matches.attach_diagnostics(frames, dict(left=[note], right=[]))
        self.assertEqual(frames[0]["diagnostic"]["opening"], "cc-mko")
        self.assertEqual(frames[0]["metrics"]["全消"], 1)
        event = dict(side=0, frame=30, risen=[], board=[0]*10, piece="I", cells=[], lines=4,
                     raw=[10], sent=[10], cancelled=0, input="PH", pc=True)
        frames, _, _ = tetrio(dict(events=[event], actions=[], summary=dict(frames=30, result="limit")))
        self.assertEqual(frames[0]["metrics"]["全消"], 1)

    def test_misordered_diagnostics_do_not_attach_to_another_move(self):
        frames = [dict(player=1, timeMs=10, action="PH")]
        for lock, ms, action in [(2, 10, "PH"), (1, 20, "PH"), (1, 10, "SH")]:
            with self.assertRaises(ValueError):
                matches.attach_diagnostics(frames, dict(left=[dict(lock=lock, time_ms=ms, action=action)], right=[]))
        self.assertNotIn("diagnostic", frames[0])

    def test_only_registered_files_and_typed_parameters(self):
        p = self.params()
        unsafe = self.lab.matches / "unsafe.toml"
        unsafe.symlink_to(self.lab.engine)
        self.request("matches/preview", dict(p, profile="match.unsafe"), 409)
        self.request("matches/preview", dict(p, profile="../file"), 400)
        self.request("matches/preview", dict(p, game="tetrio"), 409)
        self.request("matches/preview", dict(p, args=["--seed"]), 400)
        for key, value in (("left.search.depth", True), ("right.tactics.pc", "manual"),
                           ("left.search.max_expansions", False), ("right.search.initial_width", -1),
                           ("left.evaluation.weights", "/tmp/unknown"), ("left.opening.allowed", ["../a"]),
                           ("right.opponent.enabled", 1), ("left.search.width", 999)):
            self.request("matches/preview", dict(p, overrides={key: value}), 400)
        self.assertFalse(any(a[0] == "play" for a in self.lab.commands))

    def test_stale_template_engine_or_override_cannot_launch(self):
        p = self.params()
        request = dict(p, seed=42, digest=self.request("matches/preview", p)["digest"])
        self.request("matches/run", dict(request, overrides={}), 409)
        self.lab.engine.write_bytes(b"new")
        self.request("matches/run", request, 409)
        self.lab.engine.write_bytes(b"test-engine")
        (self.lab.matches / "jstris.toml").write_text("tetrio-s1")
        self.request("matches/run", request, 409)
        self.assertEqual(self.lab.list_runs(), [])

    def test_invalid_template_does_not_break_legacy_catalog(self):
        (self.lab.matches / "bad.toml").write_text("bad")
        catalog = self.request("catalog")
        self.assertNotIn("/private", json.dumps(catalog))
        self.assertIn("bad.toml", catalog["matchErrors"][0])
        self.assertTrue(any(p["id"] == "beam" for g in catalog["games"] for p in g["profiles"]))
