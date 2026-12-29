"""Measure end-to-end TBP latency on the same replay positions for each engine."""
import argparse
import hashlib
from itertools import permutations
import json
from pathlib import Path
import random
import re
import statistics
import subprocess
import time

from replay_clock import replay_clock, rotation_mask, stamp


def remaining_bag(queue, locks, holding):
    # In a complete local replay every lock consumes one draw, plus one
    # extra draw once hold is populated. Never inspect later frames.
    used = (locks + int(holding) + len(queue)) % 7
    suffix = queue[len(queue) - used:]
    if len(queue) != 6 or len(set(suffix)) != used or not set(queue) <= set("IOTSZJL"):
        raise ValueError("Invalid local 7-bag preview")
    return sorted(set("IOTSZJL") - set(suffix))


def packet_list(side):
    fifo = side.split("packets=[", 1)[1].split("]", 1)[0]
    return [(int(n), int(t)) for n, t in re.findall(r"\((\d+), (\d+)\)", fifo)]


def advance_wait(side, other, previous, now):
    # A compact wait frame carries forward the complete previous queue.
    # Only the opponent's current send can add a packet on this frame.
    if "packets=carry " not in side:
        return packet_list(side)
    if " wait " not in side or "send=" not in other:
        raise ValueError("Invalid compact wait")
    sent = int(other.split("send=", 1)[1].split()[0])
    if sent:
        previous.append((sent, now + 500))
    return previous


def telemetry(side, next_lock, period, packets=None, limit=None):
    # Replay packets are the post-lock FIFO, including same-tick receipts.
    # The next decision sees their timing and size, never their holes.
    if packets is None:
        packets = packet_list(side)
    if sum(n for n, _ in packets) != int(side.split("pending=", 1)[1].split()[0]):
        raise ValueError("Incomplete replay packet schedule")
    if limit is not None:
        packets = packets[:limit]
    due = [n for n, t in packets if t <= next_lock]
    return dict(tm_period_ms=period, tm_packets=due, tm_due=sum(due),
                tm_delayed=[[n, t - next_lock] for n, t in packets if t > next_lock])


def openers():
    """Every six-piece preview of a fresh bag, with its forced remainder."""
    board = [[None] * 10 for _ in range(40)]
    for queue in permutations("IOTSZJL", 6):
        start = dict(type="start", queue=queue, hold=None, combo=0, back_to_back=False,
                     board=board, tm_period_ms=500,
                     randomizer=dict(type="seven_bag", bag_state=remaining_bag(queue, 0, False)))
        yield json.dumps(start, separators=(",", ":")) + '\n{"type":"suggest"}\n'


def positions(paths, seven_bag=False, meter=False, enemy=False, guest_clock=False):
    for path in paths:
        locks = rival_locks = 0
        packets, rival_packets = [], []
        lines = path.read_text().splitlines()
        (ns, rival_ns), phase = replay_clock(lines[0])
        rival_half_turn = bool(rotation_mask(lines[0]) & 2)
        period, rival_period = stamp(ns, 1), stamp(rival_ns, 1)
        # Sample the last public snapshot before each P1 decision. Between
        # P1 locks the opponent may send additional garbage or change Hold.
        for line in lines[1:]:
            if not line[:1].isdigit() or " | P1 " not in line:
                continue
            header, side, rival = line.split(" | ")
            now, first, second = header.split()
            next_lock = stamp(ns, locks + 1)
            rival_next = stamp(rival_ns, rival_locks + 1) + phase
            if (int(now) != min(next_lock, rival_next)
                    or (first != "-") != (int(now) == next_lock)
                    or (second != "-") != (int(now) == rival_next)):
                raise ValueError("Replay action disagrees with lock clock")
            if meter:
                packets = advance_wait(side, rival, packets, int(now))
                if enemy:
                    rival_packets = advance_wait(rival, side, rival_packets, int(now))
            locks += first != "-"
            rival_locks += second != "-"
            next_lock = stamp(ns, locks + 1)
            rival_next = stamp(rival_ns, rival_locks + 1) + phase
            if (next_lock > rival_next or "dead=true" in line
                    or next_lock > 180000):
                continue
            fields = dict(re.findall(r"(\w+)=(\S+)", side))
            cols = [int(fields["cols"][i:i+10], 16) for i in range(0, 100, 10)]
            hold = fields["held"]
            queue = side.split("queue=[")[1].split("]")[0].split(", ")
            start = dict(type="start", queue=queue, tm_period_ms=period,
                         tm_interval_ns=ns, tm_lock_index=locks + 1,
                         hold=None if hold == "None" else hold[5],
                         combo=int(fields["streak"]), back_to_back=fields["b2b"] == "true",
                         board=[["G" if c >> y & 1 else None for c in cols] for y in range(40)])
            if meter:
                start.update(telemetry(side, next_lock, period, packets))
            if seven_bag:
                left = remaining_bag(queue, locks, hold != "None")
                start["randomizer"] = dict(type="seven_bag", bag_state=left)
            if enemy:
                values = dict(re.findall(r"(\w+)=(\S+)", rival))
                rc = [int(values["cols"][i:i+10], 16) & ((1 << 20) - 1) for i in range(0, 100, 10)]
                start["tm_enemy"] = dict(
                    queue=rival.split("queue=[")[1].split("]")[0].split(", "),
                    hold=None if values["held"] == "None" else values["held"][5],
                    combo=int(values["streak"]), back_to_back=values["b2b"] == "true",
                    board=[["G" if c >> y & 1 else None for c in rc] for y in range(40)],
                    tm_next_ms=rival_next - next_lock, tm_phase_ms=phase if not rival_locks else 0,
                    tm_interval_ns=rival_ns, tm_lock_index=rival_locks + 1,
                    **(telemetry(rival, rival_next, rival_period, rival_packets, limit=128) if meter else {}))
                if rival_half_turn:
                    start["tm_enemy"]["tm_180"] = True
                if guest_clock:
                    # A nominal period alone cannot establish relative phase.
                    for k in ("tm_next_ms", "tm_phase_ms", "tm_interval_ns", "tm_lock_index"):
                        del start["tm_enemy"][k]
            yield json.dumps(start, separators=(",", ":")) + '\n{"type":"suggest"}\n'


def benchmark(engine, sample, seven_bag=False, threads=1, reference=None):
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
                    if reference is not None:
                        # Matching the TBP destination cannot verify how a piece
                        # reached it, or whether a half turn was indispensable.
                        info = data["move_info"]
                        # A scout can miss a threat yet still play the same move.
                        fields = ("inputs", "requires_180", "quarter_same_cells", "pc_alert", "fallback")
                        reference.append((data["moves"], {k: info[k] for k in fields if k in info}))
        finally:
            proc.terminate()
    return dict(engine=str(engine), threads=threads, version=version, positions=len(sample),
                suggestions_sha256=digest.hexdigest(),
                mean_ms=round(statistics.mean(times), 4),
                median_ms=round(statistics.median(times), 4),
                p95_ms=round(sorted(times)[(95 * len(times) - 1) // 100], 4),
                p99_ms=round(sorted(times)[(99 * len(times) - 1) // 100], 4),
                max_ms=round(max(times), 4),
                mean_nodes=round(statistics.mean(nodes), 1))


def worker_page(path, sample, reference, seven_bag):
    """Package native references and the locally built Worker. No server required."""
    root = Path(__file__).resolve().parents[1]
    source = (root / "target/browser/tetrisbot.js").read_text()
    page = (root / "browser/latency.html").read_text()
    cases = []
    for request, (expected, path_info) in zip(sample, reference, strict=True):
        start, suggest = map(json.loads, request.splitlines())
        cases.append([start, suggest, expected, path_info])
    data = dict(worker=source, cases=cases, bag=seven_bag)
    safe = json.dumps(data, separators=(",", ":")).replace("<", "\\u003c")
    with path.open("x") as f:
        f.write(page.replace("/*INPUT*/null", safe))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--engine", type=Path, action="append", required=True)
    parser.add_argument("--threads", type=int, choices=range(1, 9), action="append")
    parser.add_argument("--style", choices=("bag", "rescue", "pc", "tempo", "tactics", "coach", "app", "power", "chain", "spin", "spin-180", "spin-180-gate", "spin-180-dig", "spin-180-cover", "tdpc", "pc-watch", "pc-scout", "pc-rush", "pc-guard", "pc-forecast", "spin-fifo", "spin-clean", "spin-ren", "spin-flow", "pc-risk", "spin-check", "spin-tie"))
    parser.add_argument("--count", type=int, default=500)
    parser.add_argument("--sequential", action="store_true", help="preserve replay order for cache measurements")
    parser.add_argument("--enemy", action="store_true", help="restore opponent snapshot from local replays")
    parser.add_argument("--guest-clock", action="store_true", help="omit precise time and phase for the opponent")
    parser.add_argument("--worker-html", type=Path, help="write a local browser benchmark with native moves")
    parser.add_argument("--meter", action="store_true", help="restore public packet timing for local replays")
    parser.add_argument("--seven-bag", action="store_true", help="infer remaining bag from complete local replays")
    parser.add_argument("--openers", action="store_true",
                        help="fresh seven-bag first decisions instead of replay positions")
    parser.add_argument("replays", type=Path, nargs="*")
    args = parser.parse_args()
    if args.enemy and not args.meter:
        parser.error("--enemy requires --meter")
    if args.guest_clock and not args.enemy:
        parser.error("--guest-clock requires --enemy")
    if args.worker_html and (len(args.engine) != 1 or (args.threads or [1]) != [1]):
        parser.error("--worker-html requires one single-threaded reference")
    if args.worker_html and args.worker_html.exists():
        parser.error("Choose a new path for --worker-html")
    if args.openers:
        if args.replays or args.meter or args.enemy:
            parser.error("--openers uses an empty field without replay observations")
        args.seven_bag = True
        corpus = list(openers())
    else:
        corpus = list(positions(args.replays, args.seven_bag, args.meter, args.enemy, args.guest_clock))
    if not corpus or args.count <= 0:
        parser.error("Need valid replay positions and a positive count")
    sample = corpus[:args.count] if args.sequential else random.Random(42).sample(corpus, min(len(corpus), args.count))
    if args.style:
        message = json.dumps(dict(type="suggest", tm_style=args.style))
        sample = [req.replace('{"type":"suggest"}', message) for req in sample]
    reference = [] if args.worker_html else None
    results = [benchmark(engine, sample, args.seven_bag, t, reference)
               for engine in args.engine for t in (args.threads or [1])]
    if args.worker_html:
        worker_page(args.worker_html, sample, reference, args.seven_bag)
    print(json.dumps(results, indent=2))
