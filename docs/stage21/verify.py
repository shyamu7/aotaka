"""Check actual configured single decisions, not matches. Run from root with PYTHONPATH=."""
import argparse
import json
import os
from pathlib import Path
import subprocess
import tempfile

from tools.lab import ENGINE, digest
from tools.lab.condition import run as fit, validate
from tools.lab.matches import snapshot
from tools.lab.optimize import _check, _run


def load(game, out, all_draws):
    match = Path(f"config/matches/{game}-continuous.toml")
    args = ["config", "--match-config", match]
    if all_draws:
        args.extend(["--set", "left.strategy.pc_samples=5040"])
    config = json.loads(_run(ENGINE, *args))
    _check(not config["warnings"], config["warnings"])
    seat = snapshot(config)["left"]
    _check(seat["exploration"]["ponder"] and seat["strategy"]["pc_four_line"]
           and seat["decision"]["conditioning"] == 10, "missing configuration controls")
    frozen = out / f"{game}.toml"
    frozen.write_text(_run(ENGINE, *args, "--export", "match"))
    _run(ENGINE, "config", "--match-config", frozen, "--expect-config", config["digest"])
    for key in ("exploration.ponder_expansions=0", "exploration.persistent=false",
                "strategy.pc_samples=5041", "decision.condition_term2=101"):
        result = subprocess.run([ENGINE, "config", "--match-config", frozen, "--set", "left." + key],
                                capture_output=True)
        _check(result.returncode != 0 and result.stderr, key)
    limited = json.loads(_run(ENGINE, *args, "--set", "left.search.max_expansions=8"))
    _check(any("跨手" in w for w in limited["warnings"]), "missing fallback notice")
    return config


def check_observation(example, config):
    game = example["game"]
    trace = example["trace"]
    graph = trace["exploration"]
    pc = trace.get("resources", trace)["four_line"]
    condition = trace["decision"]["conditioning"]
    workers = config["limits"]["workers"]
    _check(graph["ponder"]["workers"] < workers and graph["ponder"]["limit"] == 256,
           "ponder reservation")
    _check(graph["expansions"] <= graph["limit"] and
           graph["resident_bytes"] <= graph["memory_kib"] * 1024, "graph limits")
    expected = min(840, config["left"]["strategy"]["pc_samples"])
    _check(0 < pc["hits"] <= pc["samples"] == expected and pc["outcomes"] == 840, "draw counts")
    _check(not trace.get("pc_hint"), "unproved PC became a hint")
    rows = condition["rows"]
    for row in rows:
        validate(row, condition["strength"], condition["weights"])
    _check(any(row["delta"] != 0 for row in rows), "empty conditioning")
    pair = next((i for i, r in enumerate(rows) if r["input"] != rows[0]["input"]
                 and r["basis"] != rows[0]["basis"]), None)
    _check(pair is not None, "no distinct choices")
    # Deliberately artificial preference for testing plumbing, not a training recommendation.
    label = dict(digest=config["digest"], seat="left", group=str(example["height"]),
                       split="train" if example["height"] == 4 else "holdout",
                       conditioning=condition, preferred=pair, alternative=0)
    print(game, example["height"], graph["ponder"]["status"], pc["hits"], pc["samples"],
          pc["selected"], len(rows), condition["signals"], flush=True)
    return label


def verify(all_draws=False):
    out = Path(tempfile.mkdtemp(dir="target", prefix="continuous-"))
    print(out, digest(ENGINE.read_bytes()), flush=True)
    games = ("jstris", "s1", "s2")
    configs = {g: load(g, out, all_draws) for g in games}
    bot = "config/styles/ponder-tbp.toml"
    _run(ENGINE, "config", "--bot-config", bot, "--host", "tbp")
    _check(subprocess.run([ENGINE, "config", "--bot-config", bot, "--host", "wasm"],
                          capture_output=True).returncode != 0, "native mailbox accepted on WASM")
    env = os.environ.copy()
    for game, cfg in configs.items():
        fixture = {k: cfg[k] for k in ("left", "limits", "assets")}
        env["AOTAKA_FIXTURE_" + game.upper()] = json.dumps(fixture, separators=(",", ":"))
    cmd = ["cargo", "test", "--offline", "--locked", "--release", "-p", "aotaka-jstris",
           "-p", "aotaka-tetrio", "--lib", "continuous_public_position", "--", "--nocapture"]
    test = subprocess.run(cmd, text=True, capture_output=True, env=env)
    (out / "fixtures.log").write_text(test.stdout + test.stderr)
    _check(test.returncode == 0, f"fixture failure in {out}/fixtures.log")
    fixtures = [json.loads(line[8:]) for line in test.stdout.splitlines() if line.startswith("fixture ")]
    _check(len(fixtures) == 6, "incomplete fixture output")
    for game in games:
        labels, gates = [], set()
        for example in (f for f in fixtures if f["game"] == game):
            label = check_observation(example, configs[game])
            labels.append(label)
            gates.add(tuple(label["conditioning"]["signals"]))
        _check(len(gates) == 2, "conditioning ignored the changed public board")
        path = out / f"{game}.jsonl"
        path.write_text("".join(json.dumps(row) + "\n" for row in labels))
        fit(ENGINE, out / f"{game}.toml", path, out / f"{game}-smoke")
    print("single-position integration verified")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--all-draws", action="store_true", help="cover all 840 public-bag completions")
    verify(parser.parse_args().all_draws)
