"""Shared seat bindings, paired execution and score receipts for offline experiments."""
import json
import math
from pathlib import Path
import subprocess
import tempfile

from . import digest as _sha

FIELDS = ("covered_depth", "above_floor", "floor", "jeopardy", "counter_cancel",
          "rush_sent", "tetris_wait")
ADAPTIVE = ("position", "offense", "relief", "tempo", "horizon", "reserve", "scouting", "prediction")
CONDITIONS = ("condition_term1", "condition_term2", "condition_attack", "condition_terrain")
# CLI names retain the short scoring spelling used by existing checkpoints.
RANGES = {**{k: (-100, 100) for k in FIELDS},
          **{"decision." + k: (0, 100) for k in (*ADAPTIVE, "conditioning", *CONDITIONS)}, "decision.danger": (4, 20)}
SEATS = ("left", "right")


def _check(ok, message):
    if not ok:
        raise ValueError(message)


def _run(engine, *args, stdin=None):
    result = subprocess.run([engine, *args], text=True, capture_output=True, input=stdin, timeout=300)
    _check(result.returncode == 0, result.stderr.strip() or "引擎未正常退出")
    return result.stdout


def _table(name, values):
    # Only engine-resolved scalar or array fields. TOML has no null value.
    lines = [f"[{name}]\n"]
    lines.extend(f"{k} = {json.dumps(v, ensure_ascii=False)}\n"
                 for k, v in values.items() if v is not None)
    return "".join(lines)


def _key(field):
    _check(field in RANGES, f"非法调参字段 {field}")
    return ("left.scoring." if field in FIELDS else "left.") + field


def _initial(config, field):
    _, section, name = _key(field).split(".")
    policy = config["left"]
    values = policy.get(section, {})
    if section == "decision":
        if name in CONDITIONS:
            _check(values.get("conditioning", 0) > 0, "分项调参需要开启 decision.conditioning")
        elif name != "conditioning":
            _check(values.get("adaptive"), "自适应决策权重需要开启 decision.adaptive")
        if name in ("scouting", "prediction", "conditioning", *CONDITIONS):
            _check(config["game"]["visibility"] == "both" and policy["opponent"]["enabled"],
                   f"{name} 需要双方可见且开启对手观测")
    return values.get(name, config["capabilities"][section + "_defaults"][name])


def _overrides(values, seat="left"):
    flags = []
    for key, value in values.items():
        field = key.removeprefix("left.scoring.").removeprefix("left.")
        _check(key == _key(field) and type(value) is int and RANGES[field][0] <= value <= RANGES[field][1],
               f"非法调参字段 {key}")
        flags += ["--set", f"{seat}.{key[5:]}={value}" if seat else f"{key[5:]}={value}"]
    return flags


def _score_rows(decision, group, fields):
    series = (decision.get(group) or {}).get("rows")
    if series is None:
        return None
    return [[row.get(k) for k in fields] for row in series]


def score_trace(notes):
    """Hash each scoring stage separately, retaining lock order but excluding clocks."""
    stages = {"evaluation": [], "adaptive": [], "conditioning": []}
    for note in notes:
        decision = note.get("decision") or {}
        selected = note.get("evaluation")
        fields = ("score", "position", "reward", "delta")
        stages["evaluation"].append([[selected.get(k) for k in fields]] if selected else None)
        stages["adaptive"].append(_score_rows(
            decision, "adaptive", ("root", "input", "score", *ADAPTIVE, "total")))
        stages["conditioning"].append(_score_rows(
            decision, "conditioning", ("root", "input", "base", "delta", "score", "basis")))
    summary = {}
    for key, turns in stages.items():
        count = sum(len(rows) for rows in turns if rows is not None)
        summary[key] = dict(rows=count, sha256=_checksum(turns)) if count else None
    return dict(rows=sum(item["rows"] for item in summary.values() if item),
                sha256=_checksum(stages), stages=summary)


def loss_tail(record, side, jstris):
    """Last six adjudicated locks. These are post-lock facts, never training inputs."""
    if jstris:
        rows = [(t, seats[side]) for t, seats in zip(record["times"], record["frames"], strict=True)
                if seats[side].get("move")]
        return [dict(ms=t, ply=s["locks"], height=(len(s["board"]) + 9) // 10,
                     input=m["action"], rise=m["rise"], sent=m["sent"],
                     cancelled=m["attack"]-m["sent"])
                for t, s in rows[-6:] for m in (s["move"],)]
    events = [e for e in record["events"] if e["side"] == side]
    return [dict(frame=e["frame"], ply=n, height=max(e["board"]).bit_length(), input=e["input"],
                 rise=sum(p[2] for p in e["risen"]), sent=sum(e["sent"]), cancelled=e["cancelled"])
            for n, e in enumerate(events[-6:], max(1, len(events)-5))]


class Arena:
    """Freeze resolved seats, then exchange them at the same supply seed."""
    def __init__(self, engine, config, folder, pps=2, frames=None):
        self.engine = Path(engine).resolve(strict=True)
        self.config = config
        self.jstris = config["game"]["rules"] == "jstris"
        _check(math.isfinite(pps) and pps > 0, "PPS 必须为正数")
        _check(frames is None or (not self.jstris and frames > 0), "仅两季可使用正数帧上限")
        _check(all("force" not in config[s]["tactics"].values() for s in SEATS),
               "禁止使用强制战术调参")
        self.options = ["--pps", str(pps)]
        if frames is not None:
            self.options += ["--frames", str(frames)]
        self.folder = Path(folder)
        self.folder.mkdir(parents=True, exist_ok=True)

    def _write_bot(self, folder, seat, src):
        policy = self.config[src]
        bot = 'schema_version = 1\nkind = "bot"\nbase = ' + json.dumps(policy["base"]) + '\n'
        if self.jstris:
            weights = self.config["assets"][src]["weights"]
            (folder / f"{seat}.json").write_text(json.dumps(weights))
            bot += _table("evaluation", {"weights": f"{seat}.json"})
        for group, fields in policy.items():
            if group == "forecast" and policy["rules"] != "tetrio-s2":
                continue
            if group == "strategy" and "campaign" in fields:
                fields = fields.copy()
                bot += _table("campaign", fields.pop("campaign"))
            if isinstance(fields, dict):
                bot += _table(group, fields)
        (folder / f"{seat}.toml").write_text(bot)

    def _fixtures(self, folder, seats):
        cfg = self.config
        spec = 'schema_version = 1\nkind = "match"\n'
        spec += _table("game", cfg["game"]) + _table("limits", cfg["limits"])
        for seat, src in zip(SEATS, seats, strict=True):
            self._write_bot(folder, seat, src)
            spec += _table(seat, {"bot": f"{seat}.toml"})
        match = folder / "match.toml"
        match.write_text(spec)
        frozen = json.loads(_run(self.engine, "config", "--match-config", match))
        for seat, src in zip(SEATS, seats, strict=True):
            _check(frozen[seat] == cfg[src] and frozen["assets"][seat] == cfg["assets"][src],
                   "换席前后策略或权重不一致")
        _check(all(frozen[k] == cfg[k] for k in ("game", "resources", "limits", "build")),
               "引擎资源或游戏设置不一致")
        return match

    def _verdict(self, raw, path, swap, rival):
        if self.jstris:
            verdict = json.loads(_run(self.engine, "frames", path))
            _check(not verdict["forfeit"], "弃权不能计分")
            score = {"P1": 1, "P2": 0, "draw-double": .5, "draw-limit": .5}[verdict["result"]]
            sides = verdict["frames"][-1]
        else:
            verdict = json.loads(raw)
            score = {"p1": 1, "p2": 0, "double_ko": .5, "limit": .5}[verdict["result"]]
            sides = verdict["sides"]
            if rival:
                _check(sides[1-swap]["stop"] != "NoPlan", "外援未返回计划，弃权不能计分")
        return verdict, score, sides

    def _trace(self, result, path, verdict, swap, manifest):
        # Compare actual actions, not diagnostic clocks or the policy header.
        data = path.read_bytes()
        record = verdict if self.jstris else json.loads(data)
        result["action_sha256"] = _sha(data) if self.jstris else _checksum(record["actions"])
        if self.jstris:
            notes = manifest["diagnostics"][SEATS[swap]]
        else:
            notes = [d for a, d in zip(record["actions"], record["decisions"], strict=True)
                     if a["side"] == swap and (d.get("confirmation") or {}).get("matched")]
        result["scoring"] = score_trace(notes)
        if result["score"] == 0:
            result["loss_tail"] = loss_tail(record, swap, self.jstris)

    def _manifest(self, path, swap, rival, trace):
        if not rival and not (trace and self.jstris):
            return None
        manifest = json.loads(Path(str(path) + ".config.json").read_bytes())
        if rival:
            receipt = manifest["diagnostics"]["rival"]
            _check(receipt["seat"] == SEATS[1 - swap] and receipt["sha256"] == _sha(rival.read_bytes()),
                   "外援程序或席位与回执不一致")
        return manifest

    def _game(self, seed, opponents, swap, *, rival=None, trace=False):
        seats = ("left", "left")
        if opponents[1] is None:
            seats = SEATS[::-1] if swap else SEATS
        with tempfile.TemporaryDirectory(dir=self.folder) as temp:
            folder = Path(temp)
            match = self._fixtures(folder, seats)
            path = folder / ("game.tmr" if self.jstris else "game.json")
            flags = _overrides(opponents[0], SEATS[swap])
            if opponents[1] is not None:
                flags += _overrides(opponents[1], SEATS[1 - swap])
            if rival:
                flags += ["--rival", rival, "--rival-seat", SEATS[1 - swap]]
            # The native play command verifies the recorded actions before returning.
            raw = _run(self.engine, "play", "--match-config", match, "--seed", str(seed),
                       "--out", path, *self.options, *flags)
            manifest = self._manifest(path, swap, rival, trace)
            verdict, score, sides = self._verdict(raw, path, swap, rival)
            _check(int(verdict["seed"]) == seed, "引擎种子不符")
            result = dict(score=1-score if swap else score,
                          net=sides[swap]["sent"] - sides[1-swap]["sent"],
                          limit=verdict["result"] in ("limit", "draw-limit"))
            if trace:
                self._trace(result, path, verdict, swap, manifest)
            return result

    def duel(self, candidate, baseline, seed):
        """Score two variants of the left policy, from candidate's perspective."""
        return [self._game(seed, (candidate, baseline), i) for i in (0, 1)]

    def pair(self, candidate, seed):
        """Score a left-policy variant against the original right policy."""
        return [self._game(seed, (candidate, None), i) for i in (0, 1)]

    def keeps_tsd(self, overrides):
        # KasugAI 15b8bae tune.rs, MIT (third_party/kasugai/LICENSE).
        _check(self.jstris, "TSD 检查仅支持 Jstris TBP")
        rows = ["#.........", "####...###", "#####..###", "####...###", "#####.####",
                "#########.", "#######.##"] + ["####.#####"] * 5
        board = [["G" if cell == "#" else None for cell in row] for row in reversed(rows)]
        board += [[None] * 10] * (40 - len(board))
        msgs = [dict(type="rules", randomizer="seven_bag"),
                dict(type="start", queue=list("TSLIJZ"), board=board, combo=0,
                     back_to_back=False, hold="Z"), dict(type="suggest"), dict(type="quit")]
        with tempfile.TemporaryDirectory(dir=self.folder) as temp:
            folder = Path(temp)
            self._fixtures(folder, SEATS)
            raw = _run(self.engine, "tbp", "--bot-config", folder / "left.toml",
                       "--set", "opponent.enabled=false", "--set", "opponent.response=off",
                       *_overrides(overrides, ""), stdin="".join(json.dumps(m)+"\n" for m in msgs))
        suggestion = json.loads(raw.splitlines()[-1])
        _check(suggestion.get("type") == "suggestion" and not suggestion["move_info"].get("error"),
               "TSD 检查无法取得建议")
        move = suggestion["moves"][0] if suggestion["moves"] else None
        return bool(move and move["spin"] == "full" and move["location"]["type"] == "T"
                    and suggestion["move_info"]["projection"]["raw"] == 4)


def _checksum(state):
    return _sha(json.dumps(state, allow_nan=False, sort_keys=True).encode())
