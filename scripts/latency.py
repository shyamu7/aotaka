"""Measure end-to-end TBP latency on the same replay positions for each engine."""
import argparse
import hashlib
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


def telemetry(side, next_lock, period):
    # Replay packets are the post-lock FIFO, including same-tick receipts.
    # The next decision sees their timing and size, never their holes.
    fifo = side.split("packets=[", 1)[1].split("]", 1)[0]
    packets = [(int(n), int(t)) for n, t in re.findall(r"\((\d+), (\d+)\)", fifo)]
    if sum(n for n, _ in packets) != int(side.split("pending=", 1)[1].split()[0]):
        raise ValueError("Incomplete replay packet schedule")
    due = [n for n, t in packets if t <= next_lock]
    return dict(tm_period_ms=period, tm_packets=due, tm_due=sum(due),
                tm_delayed=[[n, t - next_lock] for n, t in packets if t > next_lock])


def positions(paths, seven_bag=False, meter=False, enemy=False):
    for path in paths:
        locks = 0
        lines = path.read_text().splitlines()
        if meter:
            match lines[0].split():
                case ["tm-local-v1", _, "0"]:
                    period = 500
                case ["tm-local-v2", _, "0", ms]:
                    period = int(ms)
                case _:
                    raise ValueError("Meter sampling requires synchronous local replays")
        for line in lines:
            if not line[:1].isdigit() or " | P1 " not in line:
                continue
            side = line.split(" | ")[1]
            if enemy and "dead=false" not in line.split(" | ")[2]:
                continue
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
            if meter:
                start.update(telemetry(side, int(line.split()[0]) + period, period))
            if seven_bag:
                left = remaining_bag(queue, locks, hold != "None")
                start["randomizer"] = dict(type="seven_bag", bag_state=left)
            if enemy:
                rival = line.split(" | ")[2]
                values = dict(re.findall(r"(\w+)=(\S+)", rival))
                rc = [int(values["cols"][i:i+10], 16) for i in range(0, 100, 10)]
                start["tm_enemy"] = dict(
                    queue=rival.split("queue=[")[1].split("]")[0].split(", "),
                    hold=None if values["held"] == "None" else values["held"][5],
                    combo=int(values["streak"]), back_to_back=values["b2b"] == "true",
                    board=[["G" if c >> y & 1 else None for c in rc] for y in range(40)],
                    **(telemetry(rival, int(line.split()[0]) + period, period) if meter else {}))
            yield json.dumps(start, separators=(",", ":")) + '\n{"type":"suggest"}\n'


def benchmark(engine, sample, seven_bag=False, threads=1):
    times, nodes = [], []
    digest = hashlib.sha256()
    options = ["--threads", str(threads)] if threads > 1 else []
    with subprocess.Popen([engine.resolve(), *options, "tbp"], text=True, stdin=subprocess.PIPE,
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
                    digest.update(reply.encode())
                    times.append(elapsed)
                    nodes.append(data["move_info"]["nodes"])
        finally:
            proc.terminate()
    return dict(engine=str(engine), threads=threads, version=version, positions=len(sample),
                suggestions_sha256=digest.hexdigest(),
                mean_ms=round(statistics.mean(times), 4),
                median_ms=round(statistics.median(times), 4),
                p95_ms=round(sorted(times)[(95 * len(times) - 1) // 100], 4),
                mean_nodes=round(statistics.mean(nodes), 1))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--engine", type=Path, action="append", required=True)
    parser.add_argument("--threads", type=int, choices=range(1, 9), action="append")
    parser.add_argument("--style", choices=("bag", "rescue", "pc", "tempo", "tactics", "coach", "app", "power", "chain"))
    parser.add_argument("--count", type=int, default=500)
    parser.add_argument("--sequential", action="store_true", help="preserve replay order for cache measurements")
    parser.add_argument("--enemy", action="store_true", help="restore opponent snapshot from synchronous replays")
    parser.add_argument("--meter", action="store_true", help="restore public packet timing for synchronous replays")
    parser.add_argument("--seven-bag", action="store_true", help="infer remaining bag from complete local replays")
    parser.add_argument("replays", type=Path, nargs="+")
    args = parser.parse_args()
    if args.enemy and not args.meter:
        parser.error("--enemy requires --meter")
    corpus = list(positions(args.replays, args.seven_bag, args.meter, args.enemy))
    if not corpus or args.count <= 0:
        parser.error("Need valid replay positions and a positive count")
    sample = corpus[:args.count] if args.sequential else random.Random(42).sample(corpus, min(len(corpus), args.count))
    if args.style:
        message = json.dumps(dict(type="suggest", tm_style=args.style))
        sample = [req.replace('{"type":"suggest"}', message) for req in sample]
    print(json.dumps([benchmark(engine, sample, args.seven_bag, t)
                      for engine in args.engine for t in (args.threads or [1])], indent=2))
