"""Run from the repository root after cargo build --release --locked."""
import http.client
import json
import re
import subprocess
import tempfile
import threading
import unittest
from pathlib import Path
from unittest.mock import patch

from tools.lab import FILES, PROFILES, Lab, digest, validate
from tools.lab.frames import EMPTY, action_text, update, visible, tetrio
from tools.lab.server import create_server


class RenderingTests(unittest.TestCase):
    def test_clear_and_rise_use_recorded_occupancy(self):
        rows = ["IIIIIIII..", "..Z......."]
        cells = [(8, 0), (9, 0), (8, 1), (9, 1)]
        board = update(rows, [1, 1, 3, 0, 1, 1, 1, 1, 3, 3], "O", cells, 1, 1)
        self.assertEqual(board, ["GGG.GGGGGG", "..Z.....OO"])
        self.assertEqual(visible(board), [EMPTY] * 18 + list(reversed(board)))
        # An unaccounted clear must not assign colors to unidentified cells.
        self.assertEqual(update(rows, [1] * 10, "O", cells, 0, 0), ["G" * 10])

    def test_spawn_order_cannot_leak_into_simultaneous_lock_snapshots(self):
        actions = [dict(side=i, ply=1) for i in [0, 1]]
        events = [dict(side=i, frame=10, risen=[], board=[1] + [0] * 9, piece="I",
                       cells=[[0, 0]], lines=0, raw=[], sent=[], cancelled=0, input="PH")
                  for i in [1, 0]]
        frames, _, _ = tetrio(dict(actions=actions, decisions=[{"depth": 3}, {"depth": 5}],
                                   events=events, summary=dict(frames=10, result="limit")))
        self.assertEqual(frames[0]["boards"], frames[1]["boards"])
        self.assertEqual([f["metrics"]["深度"] for f in frames], [5, 3])

    def test_controls_preserve_neutral_frames_and_rotation_direction(self):
        path = dict(entry=dict(x=0, irs=-1), inputs=[
            dict(x=0, turn=0, drop="None"), dict(x=-1, turn=-2, drop="None"),
            dict(x=0, turn=0, drop="Down")])
        self.assertEqual(action_text(dict(hold=True, path=path)), "Hold 入场(0,-1) · ←↶↶ Down")


class ExperimentTests(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.lab = Lab(runs=self.root / "runs")

    def test_s2_fixed_work_report_uses_the_same_catalog_id_as_the_arena(self):
        root = self.root / "benchmarks/regression"
        root.mkdir(parents=True)
        case = dict(engine_sha256="b" * 64, history=2, timings=[dict(samples_ms=[0.1, 0.2])])
        (root / "20261229T120000-000000Z.json").write_text(json.dumps(dict(games={"s2": case})))
        report, = self.lab.reports()
        self.assertEqual(report["game"], "tetrio")
        self.assertEqual(report["metrics"]["每条重复次数"], 2)

    def test_reports_separate_forfeits_and_omit_private_paths_and_unfinished_runs(self):
        root = self.root / "benchmarks/jstris"
        batch = root / "20261229T120000-000000Z"
        batch.mkdir(parents=True)
        (root / "20261229T120100-000000Z").mkdir()
        info = dict(engine="/local/tool", opponent="/local/other", style="fixed",
                    sha256={"/local/tool": "a" * 64}, lab_against=None)
        (batch / "run.json").write_text(json.dumps(info))
        self.assertEqual(self.lab.reports(), [])
        (batch / "summary.json").write_text(json.dumps(dict(W=0, L=0, D=0, F=2, E=0, paired_clean=None)))
        report, = self.lab.reports()
        self.assertEqual(report["metrics"]["有效配对"], 0)
        self.assertEqual(report["metrics"]["弃权"], 2)
        self.assertNotIn("/local", json.dumps(report))

    def test_valid_profiles_only(self):
        for seed in (0, 2147483647):
            validate("tetrio", "allspin", seed)
        for seed in (True, -1, 42.0, "42", 2147483648, [], None):
            with self.assertRaises(ValueError):
                validate("jstris", "beam", seed)
        with self.assertRaises(ValueError):
            self.lab.run("jstris", "../other", 42)
        with self.assertRaises(ValueError):
            self.lab.run("tgm", "beam", 42)

    def test_shiranui_swaps_exclude_unfinished_plans_and_reset_rounds(self):
        data = self.lab.run("tgm", "shiranui", 42)
        _, raw = self.lab.load(data["run"]["id"], download=True)
        games = json.loads(raw.splitlines()[-1])["end"]
        frames = data["frames"]
        self.assertEqual({f["metrics"]["场次"] for f in frames}, {1, 2})
        self.assertEqual([f["timeMs"] for f in frames], sorted(f["timeMs"] for f in frames))
        for i in range(2):
            seats = [game["players"][i] for match in games for game in match["rounds"]]
            self.assertEqual(sum(p["locks"] for p in seats), sum(f["player"] == i+1 for f in frames))
            for key, metric in [("sent", "送出"), ("raw", "攻击"), ("lines", "消行")]:
                self.assertEqual(sum(p[key] for p in seats), data["run"]["metrics"][f"P{i+1}{metric}"])

    def test_import_preserves_original_and_fails_closed_on_tampering(self):
        run = self.lab.run("jstris", "greedy", 100)["run"]
        original = self.lab.runs / run["id"] / FILES["jstris"]
        copy = self.lab.import_replay("jstris", original)["run"]
        self.assertEqual(copy["metrics"], run["metrics"])
        self.assertIsNone(copy["durationMs"])
        self.assertEqual(original.read_bytes(), self.lab.load(copy["id"], download=True)[1])
        broken = self.root / "broken"
        broken.write_bytes(original.read_bytes() + b"bad")
        with self.assertRaises(RuntimeError):
            self.lab.import_replay("jstris", broken)
        self.assertEqual(len(self.lab.list_runs()), 2)

    def test_failed_run_is_not_published(self):
        with patch.object(self.lab, "identity", return_value=("1", "x")), \
             patch.object(self.lab, "invoke", side_effect=RuntimeError("failed")):
            with self.assertRaises(RuntimeError):
                self.lab.run("jstris", "beam", 42)
        self.assertEqual(list(self.lab.runs.iterdir()), [])

    def test_each_referee_records_and_preserves_visible_cells(self):
        for game, profile in [("jstris", "beam"), ("tetrio", "allspin"), ("tgm", "shirase")]:
            with self.subTest(game=game, profile=profile):
                data = self.lab.run(game, profile, 7)
                run = data["run"]
                self.assertTrue(run["verified"])
                self.assertEqual(self.lab.load(run["id"]), data)
                name, raw = self.lab.load(run["id"], download=True)
                self.assertEqual(name, FILES[game])
                self.assertEqual(digest(raw), self.lab.metadata(run["id"])["replaySha256"])
                self.assertEqual(len(data["frames"]), run["steps"])
                self.assertGreater(run["steps"], 0)
                if game == "tetrio":
                    events = json.loads(raw)["events"]
                if game == "tgm":
                    events = [json.loads(line) for line in raw.splitlines()[1:-1]]
                    events = [e["position"] for e in events if e["event"] and e["event"]["lock"]]
                previous = 0
                for i, row in enumerate(data["frames"]):
                    self.assertEqual(row["step"], i + 1)
                    self.assertGreaterEqual(row["timeMs"], previous)
                    previous = row["timeMs"]
                    self.assertEqual(len(row["boards"]), 1 if game == "tgm" else 2)
                    board = row["boards"][row["player"] - 1]
                    self.assertEqual(len(board), 20)
                    self.assertTrue(all(re.fullmatch(r"[.IJLOSTZG]{10}", r) for r in board))
                    if game != "jstris":
                        columns = [sum((r[x] != ".") << y for y, r in enumerate(reversed(board)))
                                   for x in range(10)]
                        self.assertEqual(columns, [c & 0xFFFFF for c in events[i]["board"]])
                self.assertGreaterEqual(run["metrics"]["模拟毫秒"], previous)
        self.assertEqual(len(self.lab.list_runs()), len(PROFILES))


class ServiceTests(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        root = Path(tmp.name)
        (root / "web").mkdir()
        (root / "web/index.html").write_text("lab")
        (root / "secret").write_text("hidden")
        (root / "web/link").symlink_to(root / "secret")
        self.lab = Lab(runs=root / "runs")
        self.server = create_server(self.lab, 0, root / "web")
        self.addCleanup(self.server.server_close)
        self.thread = threading.Thread(target=self.server.serve_forever, args=(0.01,))
        self.thread.start()
        self.addCleanup(self.thread.join)
        self.addCleanup(self.server.shutdown)
        self.base = "http://127.0.0.1:" + str(self.server.server_port)
        self.body = '{"game":"jstris","profile":"greedy","seed":91}'

    def request(self, path, status, body=None, **headers):
        conn = http.client.HTTPConnection("127.0.0.1", self.server.server_port, timeout=10)
        try:
            method = "GET" if body is None else "POST"
            defaults = {"Origin": self.base, "Content-Type": "application/json"}
            conn.request(method, path, body, {**defaults, **headers})
            response = conn.getresponse()
            raw = response.read()
            self.assertEqual(response.status, status, raw[:150])
            if status >= 400:
                self.assertIn("error", json.loads(raw))
            return raw
        finally:
            conn.close()

    def test_http_round_trip_and_corruption(self):
        self.assertEqual(self.request("/", 200), b"lab")
        data = json.loads(self.request("/api/runs", 201, self.body))
        self.assertEqual(json.loads(self.request("/api/catalog", 200))["runs"], [data["run"]])
        key = data["run"]["id"]
        path = f"/api/runs/{key}"
        self.assertEqual(json.loads(self.request(path, 200)), data)
        file = self.lab.runs / key / "game.tmr"
        self.assertEqual(self.request(path + "/replay", 200), file.read_bytes())
        file.write_bytes(b"corrupt")
        self.request(path, 500)
        self.request(path + "/replay", 500)

    def test_static_boundaries_and_post_validation(self):
        for url in ("/../secret", "/%2e%2e/secret", "/link", "/api/runs/unknown"):
            self.request(url, 404)
        self.request("/api/catalog", 403, Host="other.test")
        self.request("/api/runs", 403, self.body, Origin="null")
        self.request("/api/runs", 415, self.body, **{"Content-Type": "text/plain"})
        self.request("/api/runs", 413, "x" * 1025)
        for body in ("{", "[]", self.body.replace("91", "true"), self.body.replace(
                "greedy", "unknown"), self.body[:-1] + ',"engine":"other"}'):
            self.request("/api/runs", 400, body)
        self.assertEqual(self.lab.list_runs(), [])

    def test_busy_and_timeout(self):
        with self.server.busy:
            self.request("/api/runs", 409, self.body)
        with patch.object(self.lab, "run", side_effect=subprocess.TimeoutExpired("test", 1)):
            self.request("/api/runs", 504, self.body)
        self.assertFalse(self.server.busy.locked())
