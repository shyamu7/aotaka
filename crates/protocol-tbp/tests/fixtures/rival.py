#!/usr/bin/env python3
"""Local TBP subprocess fixture. The first suggestion targets an empty board."""
import json
import sys
import time


def reply(kind, **fields):
    print(json.dumps({"type": kind, **fields}), flush=True)


mode = sys.argv[1] if len(sys.argv) > 1 else "all"
features = ["aotaka_request_id"]
if mode == "restart":
    features.append("aotaka_restart_once")
if mode != "legacy":
    features.append("aotaka_tetrio_s1")
features.append("aotaka_candidates_strict" if mode == "strict" else "aotaka_candidates_all")
reply("info", features=features, name="fixture", version="1")
for line in sys.stdin:
    message = json.loads(line)
    kind = message["type"]
    if kind == "rules":
        reply("ready")
    elif kind == "start":
        piece = message["queue"][0]
    elif kind == "suggest":
        current = message["tm_request_id"]
        if mode == "exit" or (mode == "restart" and current != 2):
            break
        if mode == "timeout":
            time.sleep(1)
        if mode == "oversize":
            sys.stdout.buffer.write(b"x" * 1_048_577)
            sys.stdout.buffer.flush()
            continue
        if mode == "malformed":
            print("not-json", flush=True)
            continue
        if mode == "error":
            reply("error", reason="never-log-external-payload")
            continue
        if mode == "stale":
            reply("suggestion", tm_request_id=current - 1, moves=[])
        if mode == "missing":
            reply("suggestion", moves=[])
            continue
        if mode == "future":
            reply("suggestion", tm_request_id=current + 1, moves=[])
            continue
        good = dict(hold=False, spin="none", location=dict(type=piece, orientation="north", x=4, y=0))
        bad = dict(good, location=dict(good["location"], y=8))
        reply("suggestion", tm_request_id=current, moves=[bad, good, good],
              move_info={"nodes": 17, "label": "never-log-external-payload"})
    elif kind == "quit":
        break
