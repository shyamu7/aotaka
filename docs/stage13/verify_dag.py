"""Exercise DAG decisions, budgets, replay and parallel reproducibility."""
from collections import Counter
import json
from pathlib import Path
import shutil
import subprocess
import tempfile


def run(*args):
    return subprocess.check_output(["target/release/aotaka", *args])


def record(folder, game, sampler, workers):
    jstris = game == "jstris"
    name = f"{game}-{sampler}-{workers}"
    path = folder / (name + (".tmr" if jstris else ".json"))
    config = folder / "config" / "matches"
    template = Path("config/matches") / f"{game}-pc.toml"
    match_file = config / f"{name}.toml"
    match_file.write_text(template.read_text().replace("workers = 1", f"workers = {workers}"))
    args = ["play", "--match-config", match_file, "--out", path, "--seed", "42",
            "--pps", "0.5,0.4" if jstris else "3,4"]
    if not jstris:
        args.extend(["--frames", "240"])
    for option in ["exploration.algorithm=dag", f"exploration.sampling={sampler}",
                   "search.max_expansions=120", "exploration.memory_kib=2048"]:
        args.extend(["--set", "left." + option])
    summary = run(*args)
    replay = run("replay" if jstris else game + "-replay", path)
    if jstris:
        rows = json.loads(Path(str(path) + ".config.json").read_text())["diagnostics"]["left"]
        actions = None
    else:
        assert json.loads(summary) == json.loads(replay)
        data = json.loads(path.read_text())
        actions = data["actions"], data["events"]
        rows = data["decisions"]
    totals = Counter()
    traces = []
    for row in rows:
        trace = (row if jstris else row["policy"]).get("exploration")
        if not trace:
            continue  # TETR.IO also stores the untouched right seat.
        dag = trace["dag"]
        assert trace["algorithm"] == "dag" and trace["sampling"] == sampler
        assert 0 < trace["expansions"] <= trace["limit"] <= 32
        assert trace["resident_bytes"] <= trace["memory_kib"] * 1024
        assert trace["resident"] <= trace["capacity"]
        assert row["work"]["exploration_expansions"] == trace["expansions"]
        assert row["work"]["expansions"] <= 120
        assert dag["expanded"] == dag["exclusive"] + dag["shared"] + 1
        assert dag["retained_values"] <= dag["reused"] <= dag["expanded"]
        assert dag["owners"] == workers
        totals.update({"decisions": 1, "changed": trace["applied"], "rerooted": trace["rerooted"],
                       "reused": dag["reused"], "values": dag["retained_values"],
                       "shared": dag["shared"], "sampled": trace["sampled"],
                       "migrations": dag["migrations"]})
        traces.append((trace["command"], trace["ranking"], trace["applied"],
                       dag["expanded"], dag["shared"], dag["retained_values"]))
    assert totals["decisions"] and totals["rerooted"]
    print(name, dict(totals), flush=True)
    return (actions, traces), totals


if __name__ == "__main__":
    base = Path(tempfile.mkdtemp(dir="target", prefix="dag-"))
    print(base, flush=True)
    shutil.copytree("config", base / "config")
    total = Counter()
    for sampling in ("weighted", "ranked", "best"):
        for rules in ("s1", "s2", "jstris"):
            serial, counts = record(base, rules, sampling, 1)
            total.update(counts)
            if rules != "jstris":
                parallel, _ = record(base, rules, sampling, 2)
                assert serial == parallel, (rules, sampling)
    assert total["values"] and total["changed"]
    print("serial total", dict(total))
