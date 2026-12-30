"""Trusted local profiles and immutable run directories for CLI and web."""
import hashlib
import json
import os
import re
import secrets
import subprocess
import tempfile
import time
from datetime import datetime, timezone
from pathlib import Path

from . import matches
from .frames import decode
from .reports import reports
from .profiles import FILES, NAMES, PROFILES, ROOT, VERIFY, command, describe, validate

ENGINE = ROOT / "target/release/aotaka"
RUNS = ROOT / "artifacts/runs"
ID = re.compile(r"[0-9a-f]{24}")


def digest(data):
    return hashlib.sha256(data).hexdigest()


def encode(data):
    return json.dumps(data, ensure_ascii=False, allow_nan=False, separators=(",", ":")).encode()


class Lab:
    def __init__(self, engine=ENGINE, runs=RUNS, timeout=30, match_dir=ROOT / "config/matches"):
        self.engine = Path(engine).resolve()
        self.runs = Path(runs).resolve()
        self.timeout = timeout
        self.matches = Path(match_dir).absolute()

    def invoke(self, args, cwd, stdin=""):
        # Limit the optional one-file journal to the match. Handshakes,
        # configuration and replay checks must never claim the same path.
        env = os.environ.copy()
        journal = env.pop("AOTAKA_DEBUG_LOG", None)
        if journal and args[0] == "play":
            env["AOTAKA_DEBUG_LOG"] = str(Path(journal).absolute())
        result = subprocess.run([self.engine, *args], cwd=cwd, timeout=self.timeout, env=env,
                                input=stdin, encoding="utf-8", capture_output=True)
        if result.returncode:
            raise RuntimeError(result.stderr[:300].strip() or "引擎命令失败")
        return result.stdout

    def identity(self):
        binary = digest(self.engine.read_bytes())
        info = json.loads(self.invoke(["tbp"], ROOT, '{"type":"quit"}\n'))
        if info["type"] != "info":
            raise RuntimeError("引擎握手失败")
        return info["version"], binary

    def run(self, game, profile, seed):
        args = command(game, profile, seed)
        return self._record(game, profile, seed, args, None)

    def match(self, data, run=False):
        binary, config, args = matches.prepare(self, data, run)
        if not run:
            return matches.preview(config)
        game = data["game"]
        command = ["play", *args, "--expect-config", config["digest"],
                   "--seed", str(data["seed"]), "--out", FILES[game]]
        return self._record(game, data["profile"], data["seed"], command, None,
                            prepared=(binary, config))

    def import_replay(self, game, path):
        """CLI only. Keep originals unchanged and never execute recorded commands."""
        if game not in FILES or not Path(path).is_file():
            raise ValueError("需要已知游戏的本地回放文件")
        return self._record(game, "imported", None, None, Path(path))

    def _record(self, game, profile, seed, args, source, *, prepared=None):
        version, binary = self.identity()
        created = datetime.now(timezone.utc).isoformat()
        run_id = secrets.token_hex(12)
        if prepared and prepared[0] != binary:
            raise matches.StaleMatch("引擎已变化，请刷新目录")
        config = prepared[1] if prepared else PROFILES.get(game, {}).get(profile)
        verify = [*VERIFY[game], FILES[game]]
        self.runs.mkdir(parents=True, exist_ok=True)
        with tempfile.TemporaryDirectory(dir=self.runs) as tmp:
            work = Path(tmp) / "data"
            work.mkdir()
            path = work / FILES[game]
            duration = output = None
            if source is None:
                start = time.perf_counter()
                try:
                    output = self.invoke(args, work)
                except RuntimeError as exc:
                    if prepared:
                        raise matches.MatchError(matches.public_error(exc)) from exc
                    raise
                duration = round((time.perf_counter() - start) * 1000, 3)
            else:
                path.write_bytes(source.read_bytes())
            if game == "tgm":
                with path.open("rb") as recording:
                    if json.loads(recording.readline())["version"] == "tgm-versus-v1":
                        verify = ["tgm", "versus-frames", FILES[game]]
            judged = json.loads(self.invoke(verify, work))
            actual = int(judged["seed"])
            if seed is not None and actual != seed:
                raise ValueError("回放种子与请求不一致")
            if output is not None and game != "jstris" and json.loads(output) != judged.get("summary", judged):
                raise ValueError("引擎输出与裁判摘要不一致")
            if digest(self.engine.read_bytes()) != binary:
                raise RuntimeError("引擎在实验期间发生变化")
            sidecar = None
            recording_digest = digest(path.read_bytes())
            if prepared:
                sidecar = (work / (path.name + ".config.json")).read_bytes()
                trace = json.loads(sidecar)
                if (trace.get("schema_version") != 1 or trace.get("seed") != actual
                        or trace.get("config") != config or trace.get("record_sha256") != recording_digest):
                    raise matches.StaleMatch("快照与预览、种子或回放不一致，未归档")
            frames, metrics, result = decode(game, path, judged)
            if prepared and game == "jstris":
                matches.attach_diagnostics(frames, trace["diagnostics"])
            # A swapped 64-bit seed must survive a round trip through JavaScript.
            seed = actual if actual <= 2147483647 else str(actual)
            run = dict(id=run_id, game=game, profile=profile, seed=seed, created=created,
                       durationMs=duration, steps=len(frames), result=result, metrics=metrics,
                       engine=binary[:12], verified=True)
            payload = encode(frames)
            meta = dict(run=run, version=version, engineSha256=binary, config=config,
                        configSha256=digest(encode(config)) if config else None,
                        args=args, verify=verify, replaySha256=recording_digest,
                        framesSha256=digest(payload))
            if prepared:
                run["digest"] = config["digest"]
                meta["sidecarSha256"] = digest(sidecar)
            (work / "frames.json").write_bytes(payload)
            (work / "run.json").write_bytes(encode(meta))
            work.rename(self.runs / run_id)
        return self.detail(meta, frames)

    @staticmethod
    def detail(meta, frames):
        data = dict(run=meta["run"], frames=frames)
        if "sidecarSha256" in meta:
            data["match"] = matches.snapshot(meta["config"])
        matches.restrict_decision_views(frames, data.get("match"))
        return data

    def batch(self, game, profile, seeds):
        if profile.startswith("match."):
            # Use one preview for the whole batch. A changed engine or template
            # must stop the batch, not quietly change opponents between seeds.
            _, binary = self.identity()
            source = matches.source(self.matches, profile)
            config = matches.resolve(self, ["--match-config", str(source)])
            request = dict(game=game, profile=profile, overrides={},
                           revision=matches.revision(binary, config), digest=config["digest"])
            for seed in seeds:
                yield self.match(dict(request, seed=seed), run=True)["run"]
            return
        for seed in seeds:
            yield self.run(game, profile, seed)["run"]

    def read(self, run_id, name):
        if not ID.fullmatch(run_id) or self.runs.is_symlink():
            raise FileNotFoundError("未找到实验")
        directory = self.runs / run_id
        path = directory / name
        if directory.is_symlink() or path.is_symlink() or not path.is_file():
            raise FileNotFoundError("未找到实验")
        return path.read_bytes()

    def metadata(self, run_id):
        meta = json.loads(self.read(run_id, "run.json"))
        run = meta["run"]
        if meta["config"] is not None and digest(encode(meta["config"])) != meta["configSha256"]:
            raise ValueError("实验配置已改变")
        if run["id"] != run_id or run["engine"] != meta["engineSha256"][:12]:
            raise ValueError("实验索引不一致")
        return meta

    def load(self, run_id, *, download=False):
        meta = self.metadata(run_id)
        run = meta["run"]
        name = FILES[run["game"]]
        raw = self.read(run_id, name)
        if digest(raw) != meta["replaySha256"]:
            raise ValueError("回放文件已改变")
        if download:
            return name, raw
        payload = self.read(run_id, "frames.json")
        if digest(payload) != meta["framesSha256"]:
            raise ValueError("帧文件已改变")
        frames = json.loads(payload)
        if "sidecarSha256" in meta:
            try:
                sidecar = self.read(run_id, name + ".config.json")
            except FileNotFoundError:
                sidecar = b""
            if digest(sidecar) != meta["sidecarSha256"] or run["digest"] != meta["config"]["digest"]:
                # The raw recording and rendered frames were checked independently.
                # Do not present a changed snapshot as the origin of these moves.
                for frame in frames:
                    frame.pop("diagnostic", None)
                    for key in ("深度", "展开", "节点"):
                        frame["metrics"].pop(key, None)
                run.pop("digest", None)
                return dict(run=run, frames=frames, snapshotUnavailable=True)
        return self.detail(meta, frames)

    def list_runs(self):
        runs = []
        if self.runs.is_dir():
            for directory in self.runs.iterdir():
                if ID.fullmatch(directory.name):
                    runs.append(self.metadata(directory.name)["run"])
        return sorted(runs, key=lambda r: r["created"], reverse=True)

    def reports(self):
        return reports(self.runs.parent / "benchmarks")

    def catalog(self):
        version, binary = self.identity()
        games = [dict(id=game, name=NAMES[game],
                      profiles=[dict(id=key, name=cfg["name"], description=describe(game, cfg))
                                for key, cfg in profiles.items()])
                 for game, profiles in PROFILES.items()]
        entries, errors = matches.profiles(self, binary)
        runs = self.list_runs()
        by_id = {game["id"]: game for game in games}
        if any(g == "tetrio-s1" for g, _ in entries) or any(r["game"] == "tetrio-s1" for r in runs):
            s1 = dict(id="tetrio-s1", name=NAMES["tetrio-s1"], profiles=[])
            games.insert(games.index(by_id["tetrio"]), s1)
            by_id["tetrio-s1"] = s1
        for game, profile in entries:
            by_id[game]["profiles"].append(profile)
        return dict(version=version, engine=binary[:12], games=games, runs=runs, matchErrors=errors,
                    reports=self.reports())
