"""Run from the repository root after building the release binary."""
import json
import subprocess
import tempfile
from collections import Counter
from pathlib import Path


def run(*args):
    return subprocess.check_output(["target/release/aotaka", *args])


def verify(directory, game, algorithm):
    jstris = game == "jstris"
    path = directory / f"{game}-{algorithm}{'.tmr' if jstris else '.json'}"
    args = ["play", "--match-config", f"config/matches/{game}-pc.toml",
            "--seed", "42", "--pps", "0.5,0.4" if jstris else "3,4", "--out", path]
    if not jstris:
        args.extend(["--frames", "240"])
    settings = {
        "exploration.algorithm": algorithm,
        "exploration.width": 3,
        "exploration.horizon": 7,
        "exploration.adaptive": str(algorithm == "auto").lower(),
        "search.max_expansions": 120,
    }
    for key, value in settings.items():
        args.extend(["--set", f"left.{key}={value}"])
    summary = run(*args)
    replay = run("replay" if jstris else game + "-replay", path)
    if jstris:
        rows = json.loads(Path(str(path) + ".config.json").read_text())["diagnostics"]["left"]
    else:
        assert json.loads(replay) == json.loads(summary)
        rows = json.loads(path.read_text())["decisions"]
    totals = Counter()
    for row in rows:
        report = (row if jstris else row["policy"]).get("exploration")
        if not report:  # TETR.IO also records the unmodified right seat.
            continue
        assert report["requested"] == algorithm
        assert report["expansions"] <= report["limit"] <= 36
        assert row["work"]["exploration_expansions"] == report["expansions"]
        assert row["work"]["expansions"] <= 120
        assert row["interval"]["unit"] == "search_parents"
        assert report["resident"] <= report["capacity"]
        totals.update({"decisions": 1, report["algorithm"]: 1, "changed": report["applied"],
                       "rerooted": report["rerooted"], "sampled": report["sampled"],
                       "hits": report["hits"], "simulations": report["simulations"]})
    assert totals["decisions"] and totals["changed"] and totals["rerooted"]
    if algorithm == "multi":
        assert totals["sampled"] > 0
    if algorithm == "puct":
        assert totals["simulations"] > 0
    return totals


if __name__ == "__main__":
    folder = Path(tempfile.mkdtemp(dir="target", prefix="exploration-"))
    print(folder)
    all_runs = Counter()
    for mode in ("graph", "puct", "multi", "auto"):
        for name in ("s1", "s2", "jstris"):
            counts = verify(folder, name, mode)
            print(name, mode, dict(counts))
            all_runs.update(counts)
    print("total", dict(all_runs))
