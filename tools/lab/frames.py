"""Render already adjudicated locks. Never consult the planner or hidden supply."""
import json
from itertools import groupby

EMPTY = "." * 10


def visible(rows):
    """The engine stores rows from the floor up. The viewer reads from the top."""
    return (rows[:20] + [EMPTY] * (20 - len(rows)))[::-1]


def update(rows, columns, piece, cells, lines, rise):
    """Retain piece colors through clears and rises. The recorded bits always win."""
    height = max(c.bit_length() for c in columns)
    image = [list(row) for row in rows]
    for x, y in cells:
        while y >= len(image):
            image.append(list(EMPTY))
        image[y][x] = piece
    kept = [row for row in image if "." in row]
    if len(image) - len(kept) != lines:
        kept = []
    colors = [EMPTY] * rise + kept
    return ["".join(
        (colors[y][x] if y < len(colors) and colors[y][x] != "." else "G")
        if col & (1 << y) else "." for x, col in enumerate(columns)
    ) for y in range(height)]


def frame(n, ms, player, piece, action, boards, metrics):
    return dict(step=n, timeMs=ms, player=player + 1, piece=piece, action=action,
                boards=[visible(rows) for rows in boards], metrics=metrics)


def versus(frames, end, result):
    totals = {"模拟毫秒": end}
    for seat in (1, 2):
        for label in ("消行", "送出", "攻击"):
            totals[f"P{seat}{label}"] = sum(f["metrics"][label] for f in frames
                                          if f["player"] == seat)
    return frames, totals, result


def jstris(data):
    frames = []
    for ms, seats in zip(data["times"], data["frames"]):
        # Both seats settle before either receives the new packet.
        boards = []
        for seat in seats:
            board = seat["board"]
            boards.append([board[i:i + 10].ljust(10, ".") for i in range(0, len(board), 10)])
        for i, seat in enumerate(seats):
            move = seat.get("move")
            if move:
                metrics = {"堆高": len(boards[i]), "消行": move["lines"],
                           "攻击": move["attack"], "送出": move["sent"],
                           "抵消": move["attack"] - move["sent"], "涨入": move["rise"],
                           "挖掘": move["dug"], "待涨": seat["pending"]}
                if move.get("pc") is True:
                    metrics["全消"] = 1
                frames.append(frame(len(frames) + 1, ms, i, move["piece"], move["action"],
                                    boards, metrics))
    result = {"P1": "P1 胜", "P2": "P2 胜", "draw-limit": "时间上限", "draw-double": "同时出局"}
    return versus(frames, data["times"][-1], result.get(data["result"], data["result"]))


def milliseconds(ticks):
    return (ticks * 1000 + 30) // 60


def tetrio(data):
    frames, boards = [], [[], []]
    # Actions are recorded at spawn, events at lock. Pair by seat and ply,
    # never zip events with decisions. A move can still be flying at cutoff.
    notes = {}
    for action, info in zip(data["actions"], data.get("decisions") or []):
        if isinstance(info, dict):
            notes[action["side"], action["ply"]] = info
    locks = [0, 0]
    for tick, group in groupby(data["events"], key=lambda e: e["frame"]):
        events = list(group)
        for event in events:
            i = event["side"]
            rise = sum(p[2] for p in event["risen"])
            boards[i] = update(boards[i], event["board"], event["piece"], event["cells"],
                               event["lines"], rise)
        for event in events:
            i = event["side"]
            locks[i] += 1
            metrics = {"堆高": len(boards[i]), "消行": event["lines"],
                       "攻击": sum(event["raw"]), "送出": sum(event["sent"]),
                       "抵消": event["cancelled"], "涨入": sum(p[2] for p in event["risen"])}
            if event.get("pc") is True:
                metrics["全消"] = 1
            note = notes.get((i, locks[i]), {})
            for key, label in (("depth", "深度"), ("expanded", "展开")):
                if type(note.get(key)) is int and 0 <= note[key] <= (1 << 53) - 1:
                    metrics[label] = note[key]
            frames.append(frame(len(frames) + 1, milliseconds(tick), i, event["piece"],
                                event["input"], boards, metrics))
            diagnostic = dict(note["policy"]) if isinstance(note.get("policy"), dict) else {}
            # Full root tables belong to the offline CSV, not every UI frame.
            diagnostic.pop("training", None)
            for key in ("work", "evaluation", "decision", "interval"):
                if isinstance(note.get(key), dict):
                    diagnostic[key] = note[key]
            if diagnostic:
                frames[-1]["diagnostic"] = diagnostic
    summary = data["summary"]
    result = {"p1": "P1 胜", "p2": "P2 胜", "limit": "帧数上限",
              "double_ko": "同时出局", "no_plan": "无可用路径"}
    return versus(frames, milliseconds(summary["frames"]), result[summary["result"]])


def action_text(action):
    path = action["path"]
    entry = path["entry"]
    # Preserve frame boundaries, neutral inputs, entry rotation, and drop kind.
    ops = ["Hold"] if action["hold"] else []
    if action.get("pre_hold_irs") is not None:
        ops.append(f"暂存前预旋({action['pre_hold_irs']})")
    if entry["x"] or entry["irs"]:
        ops.append(f"入场({entry['x']},{entry['irs']})")
    for step in path["inputs"]:
        code = {-1: "←", 0: "", 1: "→"}[step["x"]]
        code += ("↶" if step["turn"] < 0 else "↷") * abs(step["turn"])
        if step["drop"] != "None":
            code += step["drop"]
        ops.append(code or "·")
    return " ".join(ops)


def tgm(records):
    frames, rows = [], []
    for entry in records[1:-1]:
        event = entry["event"]
        if not event or not event["lock"] or event["expired"]:
            continue
        pos = entry["position"]
        piece = event["block"]["piece"]
        rows = update(rows, pos["board"], piece, event["lock"]["cells"], event["lines"],
                      int(event["raised"]))
        metrics = {"堆高": len(rows), "消行": event["lines"], "等级": pos["level"],
                   "节点": entry["search"]["nodes"]}
        frames.append(frame(len(frames) + 1, milliseconds(pos["frames"]), 0, piece,
                            action_text(entry["action"]), [rows], metrics))
    report = records[-1]["end"]
    final = report["position"]
    totals = {"模拟毫秒": milliseconds(final["frames"]), "P1消行": final["lines"],
              "等级": final["level"], "节点": report["nodes"]}
    result = "达到落块上限" if report["locks"] == records[0]["max_locks"] else final["phase"]
    return frames, totals, result


def shiranui(verified):
    """Concatenate BO3s in play order. Every round starts with a clean board."""
    ticks = iter(verified["ticks"])
    frames, scores, offset = [], [], 0
    for match in verified["summary"]:
        scores.append("–".join(map(str, match["wins"])))
        for number, game in enumerate(match["rounds"], start=1):
            boards = [[], []]
            totals = [[0] * 4 for _ in range(2)]
            for tick in ticks:
                moves = []
                for i, lock in enumerate(tick["locks"]):
                    if lock is None:
                        continue
                    action, event = lock
                    piece = event["block"]["piece"]
                    raw, cancelled, sent, rise = (n - prev for n, prev in
                                                  zip(tick["attacks"][i], totals[i]))
                    totals[i] = tick["attacks"][i]
                    boards[i] = update(boards[i], tick["boards"][i], piece,
                                       event["lock"]["cells"], event["lines"], rise)
                    metrics = {"场次": 1 + int(match["swapped"]), "局次": number,
                               "等级": tick["levels"][i], "消行": event["lines"],
                               "攻击": raw, "送出": sent, "抵消": cancelled, "涨入": rise}
                    moves.append((i, piece, action_text(action), metrics))
                for i, piece, action, metrics in moves:
                    frames.append(frame(len(frames) + 1, milliseconds(offset + tick["tick"]),
                                        i, piece, action, boards, metrics))
                if tick["tick"] == game["frames"]:
                    break
            else:
                raise ValueError("SHIRANUI 缺少局末盘面")
            offset += game["frames"]
    if next(ticks, None) is not None:
        raise ValueError("SHIRANUI 存在多余盘面")
    return versus(frames, milliseconds(offset), f"首场 {scores[0]} · 交换后 {scores[1]}")


def decode(game, path, verified):
    if game == "jstris":
        return jstris(verified)
    if game == "tgm" and "ticks" in verified:
        return shiranui(verified)
    if game in ("tetrio", "tetrio-s1"):
        data = json.loads(path.read_bytes())
        expected = "tetrio-s1" if game == "tetrio-s1" else "tetrio-s2"
        if data["settings"].get("rules", "tetrio-s2") != expected:
            raise ValueError("回放规则与所选游戏不一致")
        summary = data["summary"]
    else:
        data = [json.loads(line) for line in path.read_bytes().splitlines()]
        summary = data[-1]["end"]
    if verified != summary:
        raise ValueError("裁判摘要与记录不一致")
    return tetrio(data) if game in ("tetrio", "tetrio-s1") else tgm(data)
