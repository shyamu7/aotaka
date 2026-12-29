#!/usr/bin/env python3
"""Exercise the controller pipe on solo traces, delaying each buffered chord by one update."""

import argparse
from collections import Counter
import json
from pathlib import Path
import subprocess
import sys
import time

import tgm_bench as bench
from tgm_calibrate import BUTTONS


def check_turn(state, turn, request):
    action = turn["action"]
    data = dict(position=state, visible=turn["visible"], action=action)
    judged = request("judge", data)
    frames, schedule = judged["frames"], judged["schedule"]
    if judged["event"] != turn["event"]:
        raise ValueError("judge and recorded event differ")
    counts = Counter(decisions=1)
    if turn["event"]["expired"]:
        if schedule:
            raise ValueError("expired action scheduled")
        counts["expired"] = 1
        return counts
    entry, path = state["entry"], action["path"]
    clock = state["frames"] + (state["roll"] if state["mode"] in ("Shirase", "TiMaster") else 0)
    if (len(schedule) != entry + len(path["inputs"]) or len(frames) != len(path["inputs"]) + 1
            or frames[0]["frame"] != clock + entry):
        raise ValueError("wrong number of samples or wrong spawn time")
    previous = set()
    lead = state["controls"]["lead"]
    for i, sample in enumerate(schedule, 1):
        down = set(sample["down"])
        if (sample["frame"] != clock+i or not down <= BUTTONS or len(down) != len(sample["down"])
                or {"Left", "Right"} <= down or {"Up", "Down"} <= down
                or i <= min(lead, entry) and down):
            raise ValueError(f"invalid sample at frame {clock+i}")
        if i > entry and (down & previous & {"Cw1", "Cw2", "Ccw1", "Ccw2", "Up"}
                          or "Hold" in down or "Left" in previous and "Right" in down
                          or "Right" in previous and "Left" in down):
            raise ValueError(f"missing release at frame {clock+i}")
        previous = down
    counts["button_frames"] = len(schedule)
    history = schedule[:entry]
    observed = dict(data, observed_spawn=frames[0], observed_buttons=history)
    result = request("confirm", observed)
    if result["status"] != "Match" or result["next"] != schedule[entry]:
        raise ValueError("intact history did not confirm the next sample")
    chord = path["entry"]
    if not (action["hold"] or chord["x"] or chord["irs"]):
        return counts
    if chord.get("late", 0) or entry <= lead or not history[lead]["down"]:
        raise ValueError("expected a nominal buffered chord from the planner")
    counts["buffered"] = 1
    counts["horizontal"] = int(bool(chord["x"]))
    history[lead] = dict(frame=clock+lead+1, down=[])
    stopped = request("confirm", observed)
    if stopped["status"] != "Mismatch" or stopped["next"] is not None:
        raise ValueError("old plan accepted delayed buttons")
    delayed = dict(action, path=dict(path, entry=dict(chord, late=1)))
    late = request("judge", dict(data, action=delayed))
    if (any(late[k] != judged[k] for k in ("event", "position", "frames"))
            or late["schedule"] != history + schedule[entry:]):
        raise ValueError("one delayed entry update changed the trajectory, clock or result")
    return counts


def probe(options, trace):
    # Verify before feeding its positions back as observations. Never obtain an
    # executable path from a trace. A fresh pipe per file isolates the profile.
    bench.invoke(options, "verify", trace)
    with trace.open(encoding="utf-8") as rows:
        header = json.loads(next(rows))
        state = header.get("initial")
        if header["version"] != "tgm-trace-v1" or not state or not state.get("controls"):
            raise ValueError("expected a solo trace recorded with --controls")
        mode = next(k for k, name in bench.MODES.items() if name == state["mode"])
        c = state["controls"]
        cmd = [options.engine, "tgm", "stream", mode, "--controls", "--lead", str(c["lead"]),
               "--arr", str(c["arr"])]
        if c["das"] is not None:
            cmd.extend(["--das", str(c["das"])])
        if c["single"]:
            cmd.append("--single-turn")
        times = dict(judge=[], confirm=[])
        counts = Counter()
        with subprocess.Popen(cmd, stdin=subprocess.PIPE, stdout=subprocess.PIPE) as pipe:
            def request(op, data):
                tag = counts["calls"]
                line = json.dumps(dict(id=tag, op=op, data=data), separators=(",", ":")).encode()
                start = time.perf_counter_ns()
                pipe.stdin.write(line+b"\n")
                pipe.stdin.flush()
                reply = json.loads(pipe.stdout.readline())
                times[op].append((time.perf_counter_ns()-start)//1000)
                if reply["id"] != tag or "error" in reply:
                    raise ValueError(reply.get("error", "unexpected response id"))
                counts["calls"] += 1
                return reply["result"]

            for number, line in enumerate(rows, 2):
                turn = json.loads(line)
                if turn.get("action") is None:
                    continue
                try:
                    counts.update(check_turn(state, turn, request))
                except ValueError as exc:
                    raise ValueError(f"line {number}: {exc}") from exc
                state = turn["position"]
            pipe.stdin.close()
            if pipe.wait(timeout=options.timeout):
                raise ValueError("controller exited abnormally")
    latency = {op: dict(bench.latency_stats(t, 0), samples=len(t),
                        over_frame=sum(us*60 > 1_000_000 for us in t)) for op, t in times.items()}
    return dict(mode=mode, style=header["initial"]["style"], seed=header["seed"], counts=counts,
                round_trip=latency)


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("traces", type=Path, nargs="+")
    parser.add_argument("--engine", type=Path, default=bench.DEFAULT_ENGINE)
    parser.add_argument("--timeout", type=int, default=900, help="Seconds for verification and shutdown")
    args = parser.parse_args(argv)
    if args.timeout <= 0:
        parser.error("timeout must be positive")
    reports, total = [], Counter()
    for trace in args.traces:
        try:
            result = probe(args, trace)
        except (ValueError, OSError, subprocess.SubprocessError, RuntimeError, KeyError) as exc:
            sys.exit(f"{trace}: {exc}")
        reports.append(result)
        total.update(result["counts"])
    print(json.dumps(dict(traces=len(reports), total=total, reports=reports)))


if __name__ == "__main__":
    main()
