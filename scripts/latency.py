"""Measure end-to-end TBP latency on the same replay positions for each engine."""
import argparse
import json
from pathlib import Path
import random
import re
import statistics
import subprocess
import time


def remaining_bag(queue, locks, holding):
    # In a complete local replay every lock consumes one draw, plus one
    # extra draw once hold is populated. Never inspect later frames.
    used = (locks + int(holding) + len(queue)) % 7
    suffix = queue[len(queue) - used:]
    if len(queue) != 6 or len(set(suffix)) != used or not set(queue) <= set("IOTSZJL"):
        raise ValueError("Invalid local 7-bag preview")
    return sorted(set("IOTSZJL") - set(suffix))


def positions(paths, seven_bag=False):
    for path in paths:
        locks = 0
        for line in path.read_text().splitlines():
            if not line[:1].isdigit() or " | P1 " not in line:
                continue
            side = line.split(" | ")[1]
            if "dead=false" not in side:
                continue
            locks += 1
            fields = dict(re.findall(r"(\w+)=(\S+)", side))
            cols = [int(fields["cols"][i:i+10], 16) for i in range(0, 100, 10)]
            hold = fields["held"]
            queue = side.split("queue=[")[1].split("]")[0].split(", ")
            start = dict(type="start", queue=queue, hold=None if hold == "None" else hold[5],
                         combo=int(fields["streak"]), back_to_back=fields["b2b"] == "true",
                         board=[["G" if c >> y & 1 else None for c in cols] for y in range(40)])
            if seven_bag:
                left = remaining_bag(queue, locks, hold != "None")
                start["randomizer"] = dict(type="seven_bag", bag_state=left)
            yield json.dumps(start, separators=(",", ":")) + '\n{"type":"suggest"}\n'


def benchmark(engine, sample, seven_bag=False):
    times, nodes = [], []
    with subprocess.Popen([engine.resolve(), "tbp"], text=True, stdin=subprocess.PIPE,
                          stdout=subprocess.PIPE) as proc:
        try:
            version = json.loads(proc.stdout.readline())["version"]
            rules = dict(type="rules")
            if seven_bag:
                rules["randomizer"] = "seven_bag"
            proc.stdin.write(json.dumps(rules) + "\n")
            proc.stdin.flush()
            if json.loads(proc.stdout.readline())["type"] != "ready":
                raise ValueError("TBP handshake failed")
            warmup = sample[:10]
            for i, request in enumerate(warmup + sample):
                before = time.perf_counter_ns()
                proc.stdin.write(request)
                proc.stdin.flush()
                reply = proc.stdout.readline()
                elapsed = (time.perf_counter_ns() - before) / 1e6
                data = json.loads(reply)
                if not data["moves"]:
                    raise ValueError("empty suggestion")
                proc.stdin.write('{"type":"stop"}\n')
                proc.stdin.flush()
                if i >= len(warmup):
                    times.append(elapsed)
                    nodes.append(data["move_info"]["nodes"])
        finally:
            proc.terminate()
    return dict(engine=str(engine), version=version, positions=len(sample),
                mean_ms=round(statistics.mean(times), 4),
                median_ms=round(statistics.median(times), 4),
                p95_ms=round(sorted(times)[(95 * len(times) - 1) // 100], 4),
                mean_nodes=round(statistics.mean(nodes), 1))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--engine", type=Path, action="append", required=True)
    parser.add_argument("--count", type=int, default=500)
    parser.add_argument("--sequential", action="store_true", help="preserve replay order for cache measurements")
    parser.add_argument("--seven-bag", action="store_true", help="infer remaining bag from complete local replays")
    parser.add_argument("replays", type=Path, nargs="+")
    args = parser.parse_args()
    corpus = list(positions(args.replays, args.seven_bag))
    if not corpus or args.count <= 0:
        parser.error("Need valid replay positions and a positive count")
    sample = corpus[:args.count] if args.sequential else random.Random(42).sample(corpus, min(len(corpus), args.count))
    print(json.dumps([benchmark(engine, sample, args.seven_bag) for engine in args.engine], indent=2))
