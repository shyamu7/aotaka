"""Export only adjudicated locks from local, versioned dual-seat archives."""
import json
import os
import tempfile
from pathlib import Path

from . import FILES, VERIFY, digest, encode, matches
from .frames import decode

SEATS = ("left", "right")


def _check(condition, message):
    if not condition:
        raise ValueError(message)


def _result(game, verdict):
    if game == "jstris":
        _check(verdict["forfeit"] is False, "不能导出弃权对局")
        result = {"P1": 0, "P2": 1, "draw-double": "double", "draw-limit": "limit"}
    else:
        result = {"p1": 0, "p2": 1, "double_ko": "double", "limit": "limit"}
    _check(verdict["result"] in result, "缺少正常对局结果")
    return result[verdict["result"]]


def _preference(config, note):
    selected = note.get("selected")
    if selected is not None:
        _check(isinstance(selected, list) and all(k in matches.TACTICS for k in selected),
               "无法识别的战术类别")
    _check(not note.get("force_met") and note.get("reason") != "force", "强制策略不能混入训练样本")
    # An absent trace (e.g. deadline before a full layer) is not evidence of no tactics.
    # A proposed book move can lose to a different first input. Only attribute
    # a confirmed selection. A solver's first move does not prove a future clear.
    opening = note.get("opening") if "opening" in (selected or []) else None
    hint = note.get("pc_hint") or {}
    return dict(base=config["base"], modes=config["tactics"], selected=selected,
                reason=note.get("reason"), fallback=note.get("fallback"), opening=opening,
                pc_first_move=hint.get("source") if hint.get("selected") is True else None)


def _check_turn(config, side, ply, index, detail, observed, action):
    # Older archives have neither bindings nor per-turn contracts. A new
    # contract must match the independently replayed lock before attribution.
    if "bindings" not in config and "turn" not in detail and "confirmation" not in detail:
        return
    binding = config["bindings"][SEATS[side]]
    turn = detail.get("turn")
    receipt = detail.get("confirmation")
    _check(isinstance(turn, dict) and isinstance(receipt, dict)
           and receipt.get("state") == "locked" and receipt.get("matched") is True
           and type(receipt.get("event")) is int and receipt["event"] == index
           and type(turn.get("ply")) is int and turn["ply"] == ply
           and turn.get("command") == action["input"] and turn.get("binding") == binding,
           "决策未与本席实走对应")
    position = dict(rules=config["game"]["rules"], columns=observed["board"],
                    visible=observed["visible"], held=observed["hold"])
    _check(turn.get("position") == position and "incoming" in turn
           and turn["incoming"] == observed["pending"], "决策与落锁前的观察不一致")


def _jstris(verdict, manifest, frames):
    trace = manifest["diagnostics"]
    matches.attach_diagnostics(frames, trace)
    # A watch frame is the state AFTER a simultaneous settlement. Both seats
    # must take their features from the previous frame, including the first.
    previous = verdict["frames"][0]
    for tick, seats in zip(verdict["times"][1:], verdict["frames"][1:], strict=True):
        for i, now in enumerate(seats):
            move = now.get("move")
            if not move:
                continue
            before = previous[i]
            ply = before["locks"] + 1
            _check(now["locks"] == ply, "落锁序号不一致")
            note = trace[SEATS[i]][ply - 1]
            board = [0] * 10
            for cell, symbol in enumerate(before["board"]):
                if symbol != ".":
                    board[cell % 10] |= 1 << (cell // 10)
            pending = before["pending"] if note.get("meter_known") is True else None
            observed = dict(board=board, hold=before["hold"], visible="".join(before["queue"]),
                            b2b=before["b2b"], combo=before["streak"], pending=pending)
            action = dict(input=move["action"], piece=move["piece"], cells=move["cells"], spin=move["spin"])
            _check_turn(manifest["config"], i, ply, ply - 1, note, observed, action)
            actual = dict(lines=move["lines"], dug=move["dug"], pc=move["pc"], raw=move["attack"],
                          sent=move["sent"], rise=move["rise"])
            _check(all(note["confirmed"][k] == v for k, v in actual.items()), "诊断与裁判结算不一致")
            actual["cancelled"] = actual["raw"] - actual["sent"]
            yield i, ply, tick, observed, action, note, actual
        previous = seats


def _tetrio(record, config):
    _check(record["settings"]["policies"] == [config[k] for k in SEATS], "回放与策略快照不一致")
    _check(record["settings"].get("book_sha256") == config["resources"]["book_sha256"],
           "回放与定式库快照不一致")
    # Decisions begin at spawn. Another player can lock first, and the final
    # input can still be in flight at the end. Only lock events produce rows.
    actions = {}
    for action, decision in zip(record["actions"], record["decisions"], strict=True):
        key = action["side"], action["ply"]
        _check(key not in actions, "同一手有重复动作")
        actions[key] = action, decision
    counts = [0, 0]
    for index, event in enumerate(record["events"]):
        i = event["side"]
        counts[i] += 1
        ply = counts[i]
        proposed, decision = actions[i, ply]
        _check(proposed["input"] == event["input"], "指令与落锁不一致")
        note = dict(decision["policy"], interval=decision.get("interval"))
        packets = proposed["incoming"]
        pending = sum(p[2] for p in packets) if note.get("meter_known") is True and packets is not None else None
        observed = dict(board=proposed["board"], hold=proposed["held"], visible=proposed["visible"],
                        b2b=proposed["b2b"], pending=pending, start_frame=proposed["start"])
        action = {key: event[key] for key in ("input", "piece", "cells", "spin")}
        _check_turn(config, i, ply, index, decision, observed, action)
        actual = {key: event[key] for key in ("lines", "dig", "pc", "cancelled", "crossed", "released")}
        actual.update(dug=actual.pop("dig"), raw=sum(event["raw"]), sent=sum(event["sent"]),
                      rise=sum(p[2] for p in event["risen"]))
        yield i, ply, event["frame"], observed, action, note, actual


def _rows(lab, run_id, engine, *, training=False, debug=False):
    meta = lab.metadata(run_id)
    run = meta["run"]
    _check(run["verified"] is True and "sidecarSha256" in meta, "需要经复验且附带快照的双席归档")
    config = meta["config"]
    view = matches.snapshot(config)
    rules = view["game"]["rules"]
    game = matches.GAMES[rules]
    _check(run["game"] == game and view["digest"] == run["digest"], "归档与规则不匹配")
    for seat in SEATS:
        _check("force" not in config[seat]["tactics"].values(), "任一席设为 force 的对局均拒绝导出")

    name = FILES[game]
    raw = lab.read(run_id, name)
    sidecar = lab.read(run_id, name + ".config.json")
    _check(digest(raw) == meta["replaySha256"] and digest(sidecar) == meta["sidecarSha256"],
           "回放或旁车已改变")
    manifest = json.loads(sidecar)
    _check(manifest["schema_version"] == 1 and manifest["record_sha256"] == digest(raw)
           and manifest["config"] == config and manifest["seed"] == run["seed"], "快照与回放不匹配")

    # Rejudge the very bytes just read. Never run commands or resolve assets
    # named in the recording. The stored UI frames are not a source of truth.
    with tempfile.TemporaryDirectory() as folder:
        path = Path(folder) / name
        path.write_bytes(raw)
        verdict = json.loads(lab.invoke([*VERIFY[game], name], path.parent))
        frames, _, _ = decode(game, path, verdict)
    _check(int(verdict["seed"]) == run["seed"] and len(frames) == run["steps"], "复验的种子或步数不一致")
    winner = _result(game, verdict)
    source = dict(run=run_id, config_digest=view["digest"], book_sha256=view["book"]["sha256"],
                  recording_sha256=meta["replaySha256"],
                  engine_sha256=meta["engineSha256"], verifier_sha256=engine)
    locks = (_jstris(verdict, manifest, frames) if game == "jstris"
             else _tetrio(json.loads(raw), config))
    for i, ply, time, observation, action, note, outcome in locks:
        visible = observation["visible"]
        _check(1 <= len(visible) <= 6 and all(p in "IJLOSTZ" for p in visible),
               "可见块序不符合对战接口")
        seat = SEATS[i]
        if config["game"]["visibility"] == "own":
            observation["pending"] = None
        result = None if winner == "limit" else ("draw" if winner == "double" else
                                                  "win" if winner == i else "loss")
        row = dict(schema_version=1, source=source, rules=rules, seat=seat, lock=ply,
                   **({"time_ms": time} if game == "jstris" else {"frame": time}),
                   observation=observation, action=action, preference=_preference(config[seat], note),
                   settlement=outcome, outcome=dict(result=result, termination=verdict["result"]))
        if debug:
            row["proposal"] = {k: note.get(k) for k in ("reason", "plan", "interval")}
        if training:
            row["training"] = note.get("training")
        yield row


def export(lab, run_ids, out, seat="both"):
    """Finish all verifications before publishing a new, no-clobber JSONL."""
    _check(seat in (*SEATS, "both"), "未知席位")
    _check(bool(run_ids) and len(set(run_ids)) == len(run_ids), "请提供不重复的对局编号")
    out = Path(out)
    _check(not out.exists() and not out.is_symlink(), "请提供新的输出文件")
    engine = digest(lab.engine.read_bytes())
    counts = {}
    with tempfile.NamedTemporaryFile(dir=out.parent) as tmp:
        for key in run_ids:
            counts[key] = 0
            for row in _rows(lab, key, engine):
                if seat in ("both", row["seat"]):
                    tmp.write(encode(row) + b"\n")
                    counts[key] += 1
            _check(counts[key], "没有可导出的已落锁动作")
        _check(digest(lab.engine.read_bytes()) == engine, "导出期间复验引擎发生变化")
        tmp.flush()
        os.link(tmp.name, out)
    return dict(rows=sum(counts.values()), runs=counts, seat=seat)
