"""Separate verified locks, per-seat plans and optional root evaluations."""
import argparse
import csv
import json
from pathlib import Path
import subprocess
import tempfile

from . import FILES, Lab, digest, encode
from .samples import SEATS, _check, _rows
from .training import policy


def candidates(row, current_only):
    trace = row["training"]
    if trace is None:
        return
    policy(trace, row["action"]["input"], 1, 0)
    obs = row["observation"]
    current = obs["visible"][0]
    for c in trace["candidates"]:
        code = c["input"]
        _check(code[0] in "PS", "候选指令无效")
        swap = code.startswith("S")
        piece = (obs["hold"] or obs["visible"][1:2]) if swap else current
        _check(isinstance(piece, str) and len(piece) == 1 and piece in "IJLOSTZ", "无法确定块种")
        if current_only and piece != current:
            continue
        yield (row["seat"], row["lock"], c["index"], code, piece, swap,
               c["index"] == trace["selected"], trace["depth"], c["visits"],
               c["score"], c.get("immediate"), c.get("gain"), c.get("position"), trace.get("scale"))


def validate_plan(plan, action):
    if plan is None:
        return
    steps = plan["steps"]
    _check(isinstance(steps, list) and 1 <= len(steps) <= 6, "计划长度无效")
    first = steps[0]
    _check(first["piece"] == action["piece"] and sorted(first["cells"]) == sorted(action["cells"])
           and first["hold"] is action["input"].startswith("S")
           and first.get("input", action["input"]) == action["input"], "计划首手与实走不符")
    prefix = next((i for i, s in enumerate(steps) if not s["lines"]), len(steps))
    _check(prefix == plan["target"] and prefix <= plan["available"] <= 6, "计划连消长度无效")


def pending(record, counts):
    """A command still in flight has no referee result or score label."""
    seen = set()
    for action, d in zip(record["actions"], record["decisions"], strict=True):
        seat = SEATS[action["side"]]
        ply = action["ply"]
        if ply <= counts[seat]:
            continue
        _check(ply == counts[seat] + 1 and seat not in seen, "未落锁序号异常")
        seen.add(seat)
        d = d or {}
        if "confirmation" in d:
            _check(d["confirmation"]["state"] == "pending" and d["turn"]["command"] == action["input"],
                   "未落锁标记冲突")
        yield dict(seat=seat, ply=ply, state="pending", command=action.get("input"),
                   plan=(d.get("policy") or {}).get("plan"), interval=d.get("interval"))


def journal_link(raw, source):
    events = [json.loads(line) for line in raw.splitlines()]
    _check([e["event"] for e in events] == ["start", "match", "recorded", "stop"]
           and all(e["seq"] == i for i, e in enumerate(events))
           and events[0]["data"]["schema"] == 1 and events[-1]["data"]["ok"] is True,
           "双席日志不完整")
    match, saved = (e["data"] for e in events[1:3])
    _check(match["digest"] == saved["digest"] == source["config_digest"]
           and saved["record_sha256"] == source["recording_sha256"], "日志与本局不匹配")
    return dict(sha256=digest(raw), elapsed_us=events[-1]["elapsed_us"])


def export(lab, key, out, current_only=False, journal=None):
    out = Path(out)
    _check(not out.exists() and not out.is_symlink(), "输出目录必须为新路径")
    engine = digest(lab.engine.read_bytes())
    counts = dict.fromkeys(SEATS, 0)
    manifest = dict(schema_version=1, locks=counts, plans=0, pending=0, candidates=0,
                    current_only=current_only)
    with tempfile.TemporaryDirectory(dir=out.parent) as temp:
        work = Path(temp) / "debug"
        work.mkdir()
        with ((work / "actual.jsonl").open("wb") as actual,
              (work / "left.jsonl").open("wb") as left,
              (work / "right.jsonl").open("wb") as right,
              (work / "candidates.csv").open("w", newline="") as table):
            files = dict(left=left, right=right)
            writer = csv.writer(table, lineterminator="\n")
            writer.writerow("seat ply index input piece hold selected depth visits score immediate gain position scale".split())
            for row in _rows(lab, key, engine, training=True, debug=True):
                info = row.pop("proposal")
                validate_plan(info["plan"], row["action"])
                manifest["plans"] += int(info["plan"] is not None)
                seat = row["seat"]
                counts[seat] += 1
                info.update(seat=seat, ply=row["lock"], state="locked", command=row["action"]["input"],
                            preference=row.pop("preference"))
                files[seat].write(encode(info) + b"\n")
                for entry in candidates(row, current_only):
                    writer.writerow(entry)
                    manifest["candidates"] += 1
                del row["training"]
                manifest["source"] = row["source"]
                actual.write(encode(row) + b"\n")
            _check(sum(counts.values()), "无实走记录")
            game = lab.metadata(key)["run"]["game"]
            if game != "jstris":
                raw = lab.read(key, FILES[game])
                _check(digest(raw) == manifest["source"]["recording_sha256"], "回放发生变化")
                for info in pending(json.loads(raw), counts):
                    files[info["seat"]].write(encode(info) + b"\n")
                    manifest["pending"] += 1
        _check(digest(lab.engine.read_bytes()) == engine, "复验引擎发生变化")
        if journal:
            manifest["journal"] = journal_link(journal.read_bytes(), manifest["source"])
        (work / "manifest.json").write_bytes(encode(manifest) + b"\n")
        work.rename(out)
    return manifest


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("run_id")
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--journal", type=Path, help="bind a matching AOTAKA_DEBUG_LOG from play")
    parser.add_argument("--current-only", action="store_true", help="filter CSV to the current piece type")
    args = parser.parse_args()
    try:
        print(json.dumps(export(Lab(), args.run_id, args.out, args.current_only, args.journal)))
    except (KeyError, ValueError, TypeError, IndexError, RuntimeError, OSError, subprocess.SubprocessError) as e:
        parser.error(str(e))
