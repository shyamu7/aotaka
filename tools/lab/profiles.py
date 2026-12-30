"""Generate commands and catalog labels from the same local profile data."""
import json
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
PROFILES = json.loads((ROOT / "profiles/local.json").read_text(encoding="utf-8"))
NAMES = {"jstris": "Jstris", "tetrio-s1": "TETR.IO S1", "tetrio": "TETR.IO S2", "tgm": "TGM"}
FILES = {"jstris": "game.tmr", "tetrio-s1": "game.json", "tetrio": "game.json", "tgm": "game.jsonl"}
VERIFY = {"jstris": ["frames"], "tetrio-s1": ["s1-replay"], "tetrio": ["s2-replay"], "tgm": ["tgm", "verify"]}


def validate(game, profile, seed):
    if type(game) is not str or type(profile) is not str or profile not in PROFILES.get(game, {}):
        raise ValueError("未知游戏或配置")
    if type(seed) is not int or not 0 <= seed <= 2147483647:
        raise ValueError("种子应为 0 到 2147483647 的整数")


def describe(game, config):
    search = config.get("search")
    budget = f"{search['width']} × {search['depth']}" if search else "策略默认搜索量"
    if game == "tgm" and config["mode"] == "shiranui":
        return (f"{config['style'].upper()} 按键，{config['policy']} vs {config['opponent']}，"
                f"{budget}，每局 {config['roundFrames']} 帧，交换供给。")
    if game == "tgm":
        return (f"{config['style'].upper()} 旋转，按键约束，{config['policy']} "
                f"{budget}，最多 {config['locks']} 块。")
    policies = " vs ".join(config["players"])
    limit = f"{config['frames']} 帧" if game == "tetrio" else "独立七袋"
    return f"{policies}，单线程 {budget}，双方 {config['pps']} PPS，{limit}。"


def command(game, profile, seed):
    # HTTP accepts only profile keys and an integer seed. File names, command
    # verbs and flag names never come from the caller or a replay.
    validate(game, profile, seed)
    cfg = PROFILES[game][profile]
    filename = FILES[game]
    seed = str(seed)
    if game != "tgm":
        pace = ["--pps", str(cfg["pps"])]
        players = cfg["players"]
        if players == ["greedy", "greedy"]:
            # battle has no search worker pool, so it rejects --threads.
            return [*pace, "battle", seed, filename]
        prefix = ["--threads", "1", *pace]
        if game == "jstris" and "search" not in cfg:
            return [*prefix, "lab", *players, seed, filename]
    work = cfg["search"]
    width, depth = str(work["width"]), str(work["depth"])
    if game == "tgm":
        if cfg["mode"] == "shiranui":
            sub = ["versus", "--opponent", cfg["opponent"], "--round-frames", str(cfg["roundFrames"])]
        else:
            sub = ["run", cfg["mode"], "--limit", str(cfg["locks"])]
        return ["tgm", *sub, "--style", cfg["style"], "--policy", cfg["policy"],
                "--controls", "--seed", seed, "--width", width, "--depth", depth, "--trace", filename]
    if game == "tetrio":
        return [*prefix, "s2-duel", *players, seed, str(cfg["frames"]), filename,
                "--width", width, "--depth", depth]
    if players == ["beam", "greedy"]:
        return [*prefix, "duel", "greedy", seed, filename, width, depth]
    raise ValueError("不支持的固定宽深对战配置")
