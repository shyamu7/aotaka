"""A narrow, local-only adapter to the engine's match configuration resolver."""
import hashlib
import json
import re
import subprocess

GAMES = {"jstris": "jstris", "tetrio-s1": "tetrio-s1", "tetrio-s2": "tetrio"}
PROFILE = re.compile(r"match\.([A-Za-z0-9][A-Za-z0-9_-]{0,95})")
TACTICS = ("pc", "opening", "four_wide", "combo", "tspin", "dig")
MODES = ("off", "auto", "prefer", "force")
OPTIONS = {
    **{f"tactics.{name}": MODES for name in TACTICS},
    "exploration.algorithm": ("beam", "graph", "multi", "puct", "dag", "auto"),
    "exploration.sampling": ("weighted", "ranked", "best"),
    "decision.safety": ("off", "center", "visits"),
    "decision.after_pc": ("normal", "seed", "no_rival", "plain"),
    "campaign.stacking": ("auto", "off", "edge", "six_three", "seven_two"),
    "strategy.pc_order": ("first", "fastest", "attack"),
    "opponent.response": ("off", "timing", "cadence"),
    "forecast.holes": ("frame", "sample", "median"),
}
SWITCHES = {
    "exploration.ponder", "exploration.persistent", "exploration.adaptive", "exploration.background",
    "decision.last_stand", "decision.adaptive", "decision.book_first", "decision.solvency", "decision.topout", "decision.wide_response",
    "pc.allow_opening", "pc.allow_midgame", "pc.allow_continuation",
    "four_wide.allow_center", "four_wide.allow_side", "four_wide.allow_midgame",
    "opponent.enabled", "forecast.revealed_first",
    "campaign.enabled", "strategy.pc_four_line", "strategy.pc_chain", "strategy.pc_overlap", "strategy.pc_expectimax", "strategy.book_mirror",
    "strategy.pc_reuse", "strategy.pc_exclusive", "strategy.bag_slots", "strategy.projected_surface",
}


class MatchError(ValueError):
    """Safe to display to the user."""


class StaleMatch(MatchError):
    pass


RESOURCE_LIMITS = {
    "exploration.ponder_expansions": (1, 65536),
    "strategy.pc_samples": (0, 5040),
    "exploration.memory_kib": (0, 262144),
    **{"exploration." + name: (0, 65536) for name in
       ("width", "horizon", "branches", "expansions", "simulations", "capacity", "share")},
}


def setting(field, value):
    # The web input language is intentionally smaller than the native CLI.
    # The native resolver alone checks ranges, resources and combinations.
    if field in RESOURCE_LIMITS and type(value) is int:
        low, high = RESOURCE_LIMITS[field]
        if low <= value <= high:
            return str(value)
    if field.startswith("decision.") and type(value) is int:
        bounds = {"confirmations": (1, 32), "ren_gap": (0, 64), "danger": (4, 20)}
        bounds.update(dict.fromkeys(("gate", "intent", "belief", "position", "offense",
                                     "relief", "tempo", "horizon", "reserve", "scouting", "prediction",
                                     "conditioning", "condition_term1", "condition_term2",
                                     "condition_attack", "condition_terrain"), (0, 100)))
        key = field.removeprefix("decision.")
        if key in bounds and bounds[key][0] <= value <= bounds[key][1]:
            return str(value)
    if field.startswith("campaign.") and type(value) is int:
        bounds = {"reserve": (0, 6), "max_age": (1, 32), "danger": (4, 22),
                  "spin_depth": (0, 3), "spike_min": (1, 40)}
        bounds.update(dict.fromkeys(("power", "defense", "shape", "continuity", "spins", "wide", "chain",
                                     "ren_cut", "ren_weak", "donation", "finisher"), (0, 100)))
        key = field.removeprefix("campaign.")
        if key in bounds and bounds[key][0] <= value <= bounds[key][1]:
            return str(value)
    if field == "strategy.ren":
        if (isinstance(value, list) and len(value) == 5
                and all(type(n) is int and -100 <= n <= 100 for n in value)):
            return json.dumps(value, separators=(",", ":"))
        raise MatchError("连击需要五档整数权重")
    if (field == "strategy.exclude" and isinstance(value, list) and len(value) <= 64
            and all(type(v) is str and v.isprintable() and 1 <= len(v) <= 120
                    and ":" in v for v in value)):
        return json.dumps(value, ensure_ascii=False, separators=(",", ":"))
    if (field in {"strategy.pc_odds", "strategy.slot_lines", "strategy.break_first",
                  "strategy.short_b2b", "strategy.bridge", "strategy.counter",
                  "strategy.wide_donation", "strategy.early_fire", "strategy.book_depth",
                  "strategy.slot_limit"} and type(value) is int and -100 <= value <= 100):
        return str(value)
    if field in {"scoring.columns", "scoring.well"}:
        if (isinstance(value, list) and len(value) == 10
                and all(type(n) is int and -100 <= n <= 100 for n in value)):
            return json.dumps(value, separators=(",", ":"))
        raise MatchError("列高和井位权重需要十个 -100 到 100 的整数")
    if (field in {"scoring.covered_depth", "scoring.cover_cap", "scoring.above_floor",
                  "scoring.floor", "scoring.jeopardy", "scoring.counter_cancel",
                  "scoring.rush_sent", "scoring.tetris_wait", "scoring.tetris_wait_height"}
            and type(value) is int and -100 <= value <= 100):
        return str(value)
    if field in OPTIONS and type(value) is str and value in OPTIONS[field]:
        return value
    if field in SWITCHES and type(value) is bool:
        return "true" if value else "false"
    if (field in {"search.width", "search.depth", "search.budget_us",
                  "search.initial_width", "search.max_expansions"}
            and type(value) is int and 0 <= value <= 0xffffffff):
        return str(value)
    if (field == "opening.allowed" and isinstance(value, list) and len(value) <= 64
            and all(type(v) is str and re.fullmatch(r"[A-Za-z0-9_-]{1,48}", v) for v in value)):
        return json.dumps(value, separators=(",", ":"))
    raise MatchError("未知或无效的席位参数")


def flags(overrides):
    if not isinstance(overrides, dict) or len(overrides) > 144:
        raise MatchError("席位参数格式无效")
    args = []
    for key, value in sorted(overrides.items()):
        seat, _, field = key.partition(".")
        if seat not in ("left", "right"):
            raise MatchError("参数必须指定左席或右席")
        args.extend(["--set", key + "=" + setting(field, value)])
    return args


def public_error(error):
    return re.sub(r"(?:[A-Za-z]:)?[/\\]\S+", "<本地文件>", str(error))[:260]


def source_label(text):
    if (text in ("--set", "override", "limits.max_expansions", "limits.budget_us")
            or re.fullmatch(r"base:[a-zA-Z0-9_-]+", text)):
        return text
    name = re.split(r"[/\\]", text)[-1]
    return name if re.fullmatch(r"[\w.-]+\.toml", name) else "本地配置"


def snapshot(config):
    """Expose effective choices, not paths, file contents or executable options."""
    if not isinstance(config, dict) or type(config.get("schema_version")) is not int or config["schema_version"] != 1:
        raise MatchError("配置版本不受支持，请检查本地引擎")
    game = config["game"]
    if game["rules"] not in GAMES or not isinstance(config["digest"], str) or not config["digest"]:
        raise MatchError("未知对战规则或配置摘要")
    view = dict(digest=config["digest"], game={k: game.get(k) for k in ("rules", "context", "visibility")},
                limits=config.get("limits", {}), warnings=[public_error(w) for w in config.get("warnings", [])])
    openings = config.get("capabilities", {}).get("openings")
    if isinstance(openings, list) and all(isinstance(k, str) for k in openings):
        view["openings"] = openings
    resources = config.get("resources", {})
    if game.get("allow_180") is True:
        view["game"]["allow_180"] = True
    if "book_sha256" in resources:
        sha = resources["book_sha256"]
        count, cc = resources["book_records"], resources["cold_clear_records"]
        if not (isinstance(sha, str) and re.fullmatch("[0-9a-f]{64}", sha)
                and type(count) is int and type(cc) is int and 0 <= cc <= count):
            raise MatchError("无法识别定式库信息")
        view["book"] = dict(sha256=sha, coldClear=cc, kasugai=count - cc)
    capabilities = config.get("capabilities", {})
    view["sources"] = {}
    for seat in ("left", "right"):
        origins = config.get("sources", {}).get(seat, {})
        view["sources"][seat] = {k: source_label(v) for k, v in origins.items() if isinstance(v, str)}
        bot = config[seat]
        if any(bot["tactics"][k] not in MODES for k in TACTICS):
            raise MatchError("未知战术开关")
        view[seat] = {k: bot[k] for k in ("base", "tactics", "search", "pc", "opening",
                                          "four_wide", "opponent", "forecast") if k in bot}
        for group in ("exploration", "decision", "strategy", "scoring", "campaign"):
            defaults = capabilities.get(group + "_defaults")
            if group == "campaign":
                settings = bot.get("strategy", {}).get("campaign", defaults)
            else:
                settings = bot.get(group, defaults)
            if isinstance(settings, dict):
                # Restore only fields advertised by this snapshot's own engine.
                if group in ("exploration", "strategy", "decision", "campaign") and isinstance(defaults, dict):
                    settings = {**defaults, **settings}
                if group == "strategy" and "campaign" in settings:
                    settings = {k: v for k, v in settings.items() if k != "campaign"}
                view[seat][group] = settings
    if any(str(d.get("field", "")).startswith("evaluation.") for d in config.get("differences", [])):
        view["warnings"].append("两席的评价资源不同，路径未公开。")
    return view


def preview(config):
    """Downloads only come from a fresh resolution, never a saved replay."""
    view = snapshot(config)
    if config.get("capabilities", {}).get("portable") is True:
        bundle = config.get("portable")
        if bundle is None:
            view["warnings"].append("含自定义评价权重，请用本地命令 config --export 导出。")
        elif (isinstance(bundle, dict) and set(bundle) == {"match", "left", "right"}
              and all(isinstance(doc, str) and 0 < len(doc.encode()) <= 256 * 1024 for doc in bundle.values())):
            view["portable"] = bundle
        else:
            raise MatchError("引擎导出的配置格式异常")
    return view


def source(directory, profile):
    match = PROFILE.fullmatch(profile) if isinstance(profile, str) else None
    if not match:
        raise MatchError("未知对局模板")
    path = directory / (match[1] + ".toml")
    if directory.is_symlink() or directory.parent.is_symlink() or path.is_symlink() or not path.is_file():
        raise StaleMatch("对局模板已移除或不可用，请刷新目录")
    return path


def resolve(lab, args):
    try:
        config = json.loads(lab.invoke(["config", *args], lab.matches))
        snapshot(config)
    except RuntimeError as exc:
        raise MatchError(public_error(exc)) from exc
    return config


def revision(binary, config):
    return hashlib.sha256((binary + "\n" + config["digest"]).encode()).hexdigest()


def _catalog_batch(lab, paths):
    """One native process per batch. Older engines only support single-template config."""
    try:
        output = lab.invoke(["config", "--batch-matches", *map(str, paths)], lab.matches)
    except (RuntimeError, subprocess.TimeoutExpired):
        output = ""
    lines = output.splitlines()
    if len(lines) == len(paths):
        yield from zip(paths, lines, strict=True)
        return
    for path in paths:
        try:
            yield path, lab.invoke(["config", "--match-config", str(path)], lab.matches)
        except (RuntimeError, subprocess.TimeoutExpired) as exc:
            yield path, json.dumps({"error": public_error(exc)})


def _catalog_entry(path, line, binary):
    config = json.loads(line)
    if isinstance(config, dict) and "error" in config:
        raise MatchError(public_error(config["error"]))
    view = snapshot(config)
    game = GAMES[view["game"]["rules"]]
    label = f'{view["left"]["base"]} 对 {view["right"]["base"]}'
    return game, dict(id="match." + path.stem, name="双席 · " + path.stem, description=label,
                      revision=revision(binary, config), match=view)


def profiles(lab, binary):
    entries, errors = [], []
    root = lab.matches
    if not root.is_dir() or root.is_symlink() or root.parent.is_symlink():
        return entries, errors
    paths = [p for p in sorted(root.glob("*.toml"))
             if PROFILE.fullmatch("match." + p.stem) and not p.is_symlink() and p.is_file()]
    for i in range(0, len(paths), 32):
        for path, line in _catalog_batch(lab, paths[i:i + 32]):
            try:
                entries.append(_catalog_entry(path, line, binary))
            except (MatchError, KeyError, TypeError, ValueError) as exc:
                message = str(exc) if isinstance(exc, MatchError) else "无法读取，请检查引擎版本和配置格式"
                errors.append(f"{path.name} · {message}")
    return entries, errors


def prepare(lab, data, run):
    required = {"game", "profile", "revision", "overrides"}
    if run:
        required.update(("seed", "digest"))
    if not isinstance(data, dict) or set(data) != required:
        raise MatchError("无效的对局请求")
    if run and (type(data["seed"]) is not int or not 0 <= data["seed"] <= 2147483647):
        raise MatchError("种子应为 0 到 2147483647 的整数")
    args = ["--match-config", str(source(lab.matches, data["profile"]))]
    extra = flags(data["overrides"])
    binary = hashlib.sha256(lab.engine.read_bytes()).hexdigest()
    base = resolve(lab, args)
    if data["game"] != GAMES[base["game"]["rules"]] or data["revision"] != revision(binary, base):
        raise StaleMatch("模板或引擎版本已变更，请刷新目录")
    options = extra
    if not run and base.get("capabilities", {}).get("portable") is True:
        options = [*extra, "--export", "preview"]
    config = resolve(lab, args + options) if options else base
    if config["game"] != base["game"] or run and data["digest"] != config["digest"]:
        raise StaleMatch("配置与预览不一致，请重新预览")
    return binary, config, args + extra


def attach_diagnostics(frames, diagnostics):
    """An engine trace explains a lock but can never replace referee data."""
    fields = ("selected", "reason", "ordinary", "fallback", "truncated", "proposed", "retained",
              "compared", "opening", "opening_proposal", "pc_phase", "pc_hint", "pc_route",
              "well", "well_floor", "well_builds", "well_clears", "work", "evaluation", "strategy", "decision",
              "interval", "plan", "exploration", "campaign", "resources", "pc_overlap")
    for seat, key in enumerate(("left", "right"), 1):
        rows = [f for f in frames if f["player"] == seat]
        for n, (frame, item) in enumerate(zip(rows, diagnostics[key], strict=True), 1):
            if (item["lock"], item["time_ms"], item["action"]) != (n, frame["timeMs"], frame["action"]):
                raise ValueError("诊断与实际落锁不一致")
            frame["diagnostic"] = {k: item[k] for k in fields if k in item}
            for attr, label in (("nodes", "节点"), ("depth", "深度")):
                value = item.get(attr)
                if type(value) is int and 0 <= value <= (1 << 53) - 1:
                    frame["metrics"][label] = value


def restrict_decision_views(frames, match):
    """Keep opponent estimates out of the API, including its raw JSON panel,
    unless this recording's verified configuration granted them to this seat.
    The referee data and original recording are never edited.
    """
    allowed = set()
    if match and match["game"]["visibility"] == "both":
        for player, side in enumerate(("left", "right"), 1):
            opponent = match[side].get("opponent")
            if isinstance(opponent, dict) and opponent.get("enabled") is True:
                allowed.add(player)
    for frame in frames:
        if frame.get("player") in allowed:
            continue
        note = frame.get("diagnostic")
        decision = note.get("decision") if isinstance(note, dict) else None
        if not isinstance(decision, dict):
            continue
        # Replace only the rendered copies. A frame can share an annotation.
        view = dict(decision)
        view.pop("model", None)
        view.pop("conditioning", None)
        if isinstance(view.get("adaptive"), dict):
            view["adaptive"] = dict(view["adaptive"], enemy=None)
        frame["diagnostic"] = dict(note, decision=view)
