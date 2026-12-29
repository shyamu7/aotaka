"""Trusted local profiles and immutable run directories for CLI and web."""
import hashlib
import json
import re
import secrets
import subprocess
import tempfile
import time
from datetime import datetime, timezone
from pathlib import Path

from .frames import decode
from .reports import reports
from .profiles import FILES, NAMES, PROFILES, ROOT, VERIFY, command, describe, validate

ENGINE = ROOT / "target/release/tetrisbot"
RUNS = ROOT / "artifacts/runs"
ID = re.compile(r"[0-9a-f]{24}")


def digest(data):
    return hashlib.sha256(data).hexdigest()


def encode(data):
    return json.dumps(data, ensure_ascii=False, allow_nan=False, separators=(",", ":")).encode()


class Lab:
    def __init__(self, engine=ENGINE, runs=RUNS, timeout=30):
        self.engine = Path(engine).resolve()
        self.runs = Path(runs).resolve()
        self.timeout = timeout

    def invoke(self, args, cwd, stdin=""):
        result = subprocess.run([self.engine, *args], cwd=cwd, timeout=self.timeout,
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

    def import_replay(self, game, path):
        """CLI only. Keep originals unchanged and never execute recorded commands."""
        if game not in FILES or not Path(path).is_file():
            raise ValueError("需要已知游戏的本地回放文件")
        return self._record(game, "imported", None, None, Path(path))

    def _record(self, game, profile, seed, args, source):
        version, binary = self.identity()
        created = datetime.now(timezone.utc).isoformat()
        run_id = secrets.token_hex(12)
        config = PROFILES[game].get(profile)
        verify = [*VERIFY[game], FILES[game]]
        self.runs.mkdir(parents=True, exist_ok=True)
        with tempfile.TemporaryDirectory(dir=self.runs) as tmp:
            work = Path(tmp) / "data"
            work.mkdir()
            path = work / FILES[game]
            duration = output = None
            if source is None:
                start = time.perf_counter()
                output = self.invoke(args, work)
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
            frames, metrics, result = decode(game, path, judged)
            # A swapped 64-bit seed must survive a round trip through JavaScript.
            seed = actual if actual <= 2147483647 else str(actual)
            run = dict(id=run_id, game=game, profile=profile, seed=seed, created=created,
                       durationMs=duration, steps=len(frames), result=result, metrics=metrics,
                       engine=binary[:12], verified=True)
            payload = encode(frames)
            meta = dict(run=run, version=version, engineSha256=binary, config=config,
                        configSha256=digest(encode(config)) if config else None,
                        args=args, verify=verify, replaySha256=digest(path.read_bytes()),
                        framesSha256=digest(payload))
            (work / "frames.json").write_bytes(payload)
            (work / "run.json").write_bytes(encode(meta))
            work.rename(self.runs / run_id)
        return dict(run=run, frames=frames)

    def batch(self, game, profile, seeds):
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
        return dict(run=run, frames=json.loads(payload))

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
        return dict(version=version, engine=binary[:12], games=games, runs=self.list_runs(),
                    reports=self.reports())
