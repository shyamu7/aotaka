"""Compare a release build to frozen, pre-integration decisions and replays."""
import argparse
import hashlib
import json
import platform
import statistics
import subprocess
import sys
import tempfile
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
FIXTURES = HERE / "fixtures"
DEFAULT = ROOT / "target/release/aotaka"
SOURCES = {"jstris": "jstris-vs", "s2": "tetrio-s2-vs", "tgm": "tgm-steam"}
VERIFY = {"jstris": ["replay"], "s2": ["s2-replay"], "tgm": ["tgm", "verify"]}
# Match scripts/bench.py and scripts/s2_bench.py. SHIRANUI emits both legs itself.
SWAP = 0xD1B54A32D192ED03
MATCHES = {
    "jstris": [
        ["--threads", "1", "duel", "greedy", str(seed), "trace", "8", "2"]
        for seed in (42, 42 ^ SWAP)
    ],
    "s2": [
        ["--threads", "1", "--pps", "3.25", "s2-duel", *seats, "42", "240", "trace",
         "--width", "6", "--depth", "2"]
        for seats in (("tactical:allspin", "surge"), ("surge", "tactical:allspin"))
    ],
    "tgm": [
        ["tgm", "run", "shirase", "--seed", "42", "--controls", "--limit", "12",
         "--width", "6", "--depth", "2", "--trace", "trace"],
        ["tgm", "versus", "--seed", "42", "--round-frames", "120",
         "--width", "6", "--depth", "2", "--trace", "trace"],
    ],
}


def sha(data):
    return hashlib.sha256(data).hexdigest()


def fingerprint(data):
    return sha(json.dumps(data, sort_keys=True, separators=(",", ":")).encode())


def require(condition, message):
    if not condition:
        raise ValueError(message)


def run(exe, args, *, stdin="", reject=False):
    result = subprocess.run([exe, *args], input=stdin, capture_output=True,
                            encoding="utf-8", cwd=ROOT, timeout=60)
    if reject:
        require(result.returncode == 1 and result.stderr.strip(), f"not rejected: {args}")
    else:
        require(result.returncode == 0, f"{args}: {result.stderr[:500]}")
    return result.stdout


def history(game, exe, folder, manifest):
    count = 0
    for name, expected in manifest.items():
        if not name.startswith(game + "-"):
            continue
        data = (FIXTURES / name).read_bytes()
        require(sha(data) == expected, f"{name}: changed historical fixture")
        # Reuse the same path to ensure a bad path cannot count as corruption detection.
        path = folder / name.removesuffix(".txt")
        path.write_bytes(data)
        args = [*VERIFY[game], path]
        require(run(exe, args).strip(), f"{name}: missing replay report")
        if game == "jstris":
            broken = data.replace(b"atk=0", b"atk=9", 1)
        elif game == "s2":
            log = json.loads(data)
            log["events"][0]["lines"] += 1
            broken = json.dumps(log).encode()
        else:
            broken = data.replace(b'"lines":0', b'"lines":1', 1)
        require(broken != data, f"{name}: no mutation")
        path.write_bytes(broken)
        run(exe, args, reject=True)
        count += 1
    require(count > 0, f"{game}: no historical fixture")
    return count


def decisions(game, exe):
    if game == "jstris":
        start = {"type": "start", "queue": list("TIJLOS"), "board": [[None] * 10] * 40,
                 "combo": 0, "back_to_back": False, "hold": None}
        hold_i = {"location": {"type": "I", "orientation": "north", "x": 4, "y": 0},
                  "spin": "none"}
        messages = [
            {"type": "rules", "randomizer": "seven_bag"}, start, {"type": "suggest"},
            {"type": "play", "move": hold_i}, {"type": "new_piece", "piece": "Z"},
            {"type": "new_piece", "piece": "T"}, {"type": "suggest"}, {"type": "stop"},
            {"type": "suggest"},
            dict(start, tm_period_ms=308, tm_interval_ns=307692308, tm_lock_index=101,
                 tm_due=2, tm_packets=[1, 1], tm_delayed=[[3, 300]]),
            {"type": "suggest", "tm_style": "spin-180"}, {"type": "quit"},
        ]
        wire = "".join(json.dumps(m) + "\n" for m in messages)
        replies = [json.loads(line) for line in run(exe, ["tbp"], stdin=wire).splitlines()]
        # Keep the version flexible while freezing all other fields.
        version = replies[0].pop("version", None) if replies else None
        require(isinstance(version, str) and version, "missing TBP version")
        return replies
    if game == "s2":
        raw = run(exe, ["s2-probe", FIXTURES / "s2-v2.json", "18", "6",
                        "tactical:allspin", "--depth", "2"])
        decision = json.loads(raw)
        decision.pop("us")
        return decision
    requests = (HERE / "requests.jsonl").read_text(encoding="utf-8")
    raw = run(exe, ["tgm", "stream", "shirase", "--controls", "--width", "6", "--depth", "2"],
              stdin=requests)
    replies = [json.loads(line) for line in raw.splitlines()]
    for reply in replies:
        reply.pop("elapsed_us")
    return replies


def match(game, exe, args, path):
    start = time.perf_counter()
    output = run(exe, [path if word == "trace" else word for word in args])
    elapsed_ms = round((time.perf_counter() - start) * 1000, 3)
    replay = run(exe, [*VERIFY[game], path])
    if game == "jstris":
        log = path.read_text().splitlines()
        summary = log[-1].removeprefix("end ")
        require(output.splitlines()[-1] == summary and replay.strip().endswith(summary),
                f"{path.name}: summary mismatch")
    else:
        if game == "s2":
            log = json.loads(path.read_bytes())
            summary = log["summary"]
            for item in log["decisions"]:
                item.pop("us")
        else:
            log = [json.loads(line) for line in path.read_bytes().splitlines()]
            summary = log[-1]["end"]
        require(json.loads(output) == json.loads(replay) == summary,
                f"{path.name}: summary mismatch")
        if game == "tgm":
            # The trace verifier has already checked the timing-dependent checksum.
            log[-1].pop("checksum")
            if isinstance(summary, list):
                require([series["swapped"] for series in summary] == [False, True],
                        "SHIRANUI supply swap missing")
                for row in log[1:-1]:
                    if "seat" in row:
                        row.pop("latency_us")
                for series in summary:
                    for event in series["rounds"]:
                        for stats in event["players"]:
                            for key in ("total_us", "mean_us", "p95_us", "max_us"):
                                stats.pop(key)
            else:
                for row in log[1:-1]:
                    row["search"].pop("latency_us")
                for key in ("p50_us", "p95_us", "p99_us"):
                    summary.pop(key)
    return fingerprint(log), elapsed_ms


def check(args):
    reference = json.loads((HERE / "reference.json").read_bytes())
    require(sha((HERE / "requests.jsonl").read_bytes()) == reference["games"]["tgm"]["requests_sha256"],
            "changed TGM inputs")
    require(set(reference["fixtures"]) == {p.name for p in FIXTURES.glob("*") if p.is_file()},
            "historical fixture manifest mismatch")
    report = {"platform": platform.system(), "arch": platform.machine(),
              "reference_sha256": sha((HERE / "reference.json").read_bytes()),
              "games": {}, "wasm": False}
    for game, source in SOURCES.items():
        exe = args.baselines / source / "tetrisbot" if args.baselines else args.engine
        expected = reference["games"][game]
        if game == "jstris" and not args.baselines:
            # The original engines predate the rename and negotiated TBP extensions.
            # Keep the exact feature order, including the original two capabilities.
            hello, *moves = expected["decisions"]
            features = [*hello["features"], "aotaka_request_id", "tm_preview", "tm_route"]
            current = dict(hello, name="Aotaka", author="Aotaka contributors", features=features)
            expected = {**expected, "decisions": [current, *moves]}
        with tempfile.TemporaryDirectory() as tmp:
            folder = Path(tmp)
            count = history(game, exe, folder, reference["fixtures"])
            actual = decisions(game, exe)
            require(fingerprint(actual) == fingerprint(expected["decisions"]),
                    f"{game}: fixed-position protocol or decision changed: {actual}")
            require(len(expected["traces"]) == len(MATCHES[game]), f"{game}: missing test case")
            timings = []
            for index, command in enumerate(MATCHES[game]):
                sample = []
                for n in range(args.repeat):
                    digest, ms = match(game, exe, command, folder / f"trace-{index}-{n}")
                    require(digest == expected["traces"][index],
                            f"{game}: changed trace for {command}, got {digest}")
                    sample.append(ms)
                timings.append({"args": command, "sha256": digest, "samples_ms": sample,
                                "median_ms": statistics.median(sample)})
            report["games"][game] = {"engine_sha256": sha(exe.read_bytes()),
                                     "history": count, "timings": timings}
            print(f"{game}: {count} historical + {count} rejected, decisions OK, "
                  f"fixed-work median ms {[t['median_ms'] for t in timings]}", flush=True)
    if args.wasm:
        subprocess.run(["node", "browser/test-worker.cjs"], cwd=ROOT, timeout=120, check=True)
        report["wasm"] = True
    return report


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    engine = parser.add_mutually_exclusive_group()
    engine.add_argument("--engine", type=Path, default=DEFAULT)
    engine.add_argument("--baselines", type=Path, help="directory of trusted original engines")
    parser.add_argument("--repeat", type=int, default=1, help="samples per fixed-work command")
    parser.add_argument("--report", type=Path, help="new JSON report file")
    parser.add_argument("--wasm", action="store_true", help="also run the default Worker suite")
    args = parser.parse_args()
    args.engine = args.engine.resolve()
    if args.baselines:
        args.baselines = args.baselines.resolve()
    if args.wasm and (args.baselines or args.engine != DEFAULT):
        parser.error("browser/test-worker.cjs compares against target/release/aotaka only")
    if args.repeat < 1:
        parser.error("--repeat must be positive")
    if args.report and args.report.exists():
        parser.error("report already exists")
    report = check(args)
    if args.report:
        args.report.parent.mkdir(parents=True, exist_ok=True)
        with args.report.open("x", encoding="utf-8") as target:
            json.dump(report, target, indent=2)
            target.write("\n")


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError, KeyError, IndexError, TypeError, subprocess.SubprocessError) as error:
        sys.exit(f"regression failed: {error}")
