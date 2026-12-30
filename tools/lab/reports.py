"""Small, read-only index of native benchmark outputs. Never open engine paths."""
import json
import math
from pathlib import Path
import re

STAMP = re.compile(r"\d{8}T\d{6}-\d{6}Z")


def read(path):
    if path.is_symlink() or not path.is_file():
        raise ValueError("missing report")
    return json.loads(path.read_bytes())


def row(game, path, title, engine, metrics):
    if not re.fullmatch("[0-9a-f]{64}", engine) or not all(
            type(v) in (int, float) and math.isfinite(v) for v in metrics.values()):
        raise ValueError("invalid report")
    return dict(game=game, id=path.stem, title=title, engine=engine[:12], metrics=metrics)


def summarize(game, path):
    if game == "assessment":
        data = read(path / "summary.json")
        if data["schema"] != 1 or data["status"] not in ("complete","alarm"):
            return
        for item in data["runs"]:
            key = {"jstris":"jstris", "s1":"tetrio-s1", "s2":"tetrio"}[item["game"]]
            algorithm = item["algorithm"]
            if algorithm not in ("beam", "graph", "multi", "puct", "dag", "auto"):
                raise ValueError("unknown algorithm")
            c = item["candidate"]
            metrics = {"配对":item["pairs"], "胜":c["wins"], "负":c["losses"], "时限":c["limit"],
                       "双败":c["double"], "净送出差":c["sent_delta"], "出招样本":c["latency_samples"],
                       "进程峰值 MiB":round(item["peak_rss_bytes"] / 2**20, 2)}
            if c["p95_us"] is not None:
                metrics["P95 微秒"] = c["p95_us"]
            title = "换席对照 · " + algorithm.upper() + (" · 超限" if item["alarms"] else "")
            yield row(key, path, title, data["engine_sha256"], metrics)
        return
    if game == "regression":
        for name, data in read(path)["games"].items():
            samples = data["timings"]
            game_id = "tetrio" if name == "s2" else name
            yield row(game_id, path, "固定轨迹回归", data["engine_sha256"],
                      {"历史样本": data["history"], "轨迹": len(samples),
                       "每条重复次数": len(samples[0]["samples_ms"])})
        return
    if game == "tetrio":
        manifest = read(path / "manifest.json")
        data = read(path / "result.json")
        opts = manifest["options"]
        yield row(game, path, f"{opts['left']} vs {opts['right']}", manifest["engine_sha256"],
                  {"配对": opts["pairs"], "胜": data["wins"], "负": data["losses"],
                   "时限": data["limit"], "同时出局": data["double_ko"]})
        return
    cfg, data = read(path / "run.json"), read(path / "summary.json")
    if game == "jstris":
        rival = cfg["lab_against"] or cfg["opponent"]
        if not re.fullmatch("[a-z0-9-]+", rival):
            rival = "TBP"
        yield row(game, path, f"{cfg['style']} vs {rival}", cfg["sha256"][cfg["engine"]],
                  {"有效配对": (data["paired_clean"] or {}).get("pairs", 0), "胜": data["W"], "负": data["L"],
                   "平": data["D"], "弃权": data["F"], "错误": data["E"]})
        return
    for style, results in data.items():
        title = f"{cfg['mode']} · {style.upper()}"
        if "bo3" in results:
            counts = results["bo3"]
            yield row(game, path, title, cfg["sha256"], {"配对": results["pairs"],
                      "BO3 胜": counts["W"], "负": counts["L"], "平": counts["D"]})
        for policy in ("target", "safe"):
            if policy in results and "games" in results[policy]:
                result = results[policy]
                yield row(game, path, title + " · " + policy, cfg["sha256"],
                          {"局数": result["games"], "平均等级": result["mean_level"],
                           "锁定": result["locks"], "P95 微秒": result["p95_us"]})


def reports(root: Path):
    rows = []
    for game in ("jstris", "tetrio", "tgm", "regression", "assessment"):
        directory = root / game
        if directory.is_symlink() or not directory.is_dir():
            continue
        for path in directory.iterdir():
            if path.is_symlink() or not STAMP.fullmatch(path.stem):
                continue
            if (game == "regression" and path.suffix != ".json") or (
                    game != "regression" and not path.is_dir()):
                continue
            try:
                rows.extend(list(summarize(game, path)))
            except (ValueError, TypeError, KeyError, OSError, IndexError, OverflowError, AttributeError):
                # Keep completed reports available during a new or interrupted experiment.
                continue
    return sorted(rows, key=lambda r: r["id"], reverse=True)
