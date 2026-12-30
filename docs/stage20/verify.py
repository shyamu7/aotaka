"""Run from the repository root with PYTHONPATH=. python3 -B docs/stage20/verify.py."""
import json
from pathlib import Path
import tempfile
from tools.lab import ENGINE, digest
from tools.lab.assess import RULES, measured, replay, parser, run
from tools.lab.optimize import _run
from tools.lab.samples import _check


def play(engine, game, match, seed, folder):
    j = game == "jstris"
    path = folder / (f"{seed}.tmr" if j else f"{seed}.json")
    cfg = json.loads(_run(engine, "config", "--match-config", match))
    opts = ["--pps", "0.1"] if j else ["--pps", "3", "--frames", "480"]
    raw, _ = measured([engine, "play", "--match-config", match, "--expect-config",
                       cfg["digest"], "--seed", str(seed), "--out", path, *opts], 180)
    winner, sides, _ = replay(engine, path, game, seed, cfg["digest"], raw)
    if j:
        diag = json.loads(Path(str(path) + ".config.json").read_bytes())["diagnostics"]
        inputs = [[r["action"] for r in diag[name]] for name in ("left", "right")]
        notes = diag["left"]
    else:
        record = json.loads(path.read_bytes())
        inputs = [[a["input"] for a in record["actions"] if a["side"] == i] for i in range(2)]
        notes = [d["policy"] for a, d in zip(record["actions"], record["decisions"], strict=True)
                 if a["side"] == 0]
    graphs = [note["exploration"] for note in notes]
    workers = cfg["limits"]["workers"]
    for g, note in zip(graphs, notes, strict=True):
        occupied = int(bool(note.get("pc_overlap"))) + int(g.get("background") == "root_overlap")
        _check(g["dag"]["owners"] + occupied <= workers, "worker budget")
        _check(g["resident_bytes"] <= g["memory_kib"] * 1024, "resident budget")
        _check(g["expansions"] <= g["limit"], "expansion budget")
    totals = sides[0]["totals"]
    peaks = {key: max(g["dag"][key] for g in graphs) for key in ("generation", "peak_lanes")}
    row = dict(game=game, seed=seed, workers=workers, winner=winner, locks=len(notes),
               peak_bytes=sides[0]["peak_graph_bytes"], **peaks)
    for key in ("carried", "relinked", "pc_overlap", "pc_expectation", "fallback"):
        row[key] = totals[key]
    print(json.dumps(row), flush=True)
    signature = (winner, inputs, [(s["sent"], s["locks"], s["stop"]) for s in sides])
    return signature, row


def main():
    engine = Path(ENGINE).resolve(strict=True)
    engine_hash = digest(engine.read_bytes())
    root = Path(tempfile.mkdtemp(prefix="resident-", dir="target"))
    print(root, engine_hash, flush=True)
    for game in RULES:
        match = Path(f"config/matches/{game}-resident.toml")
        frozen = _run(engine, "config", "--match-config", match, "--export", "match")
        workers = 2 if game == "jstris" else 4
        serial = frozen.replace(f"workers = {workers}", "workers = 1").replace(
            "background = true", "background = false")
        control = frozen.replace("persistent = true", "persistent = false").replace(
            "background = true", "background = false")
        folder = root / game
        for kind, body in (("serial", serial), ("resident", frozen), ("control", control)):
            dest = folder / kind
            dest.mkdir(parents=True)
            (dest / "match.toml").write_text(body)
        rows = []
        for seed in (2, 42):
            def case(kind):
                directory = folder / kind
                return play(engine, game, directory / "match.toml", seed, directory)
            a, single = case("serial")
            b, parallel = case("resident")
            _check(a == b, f"{game}/{seed} changed inputs or verdict")
            _check(single["workers"] == single["peak_lanes"] == 1 and not single["pc_overlap"],
                   "serial run dispatched work")
            rows.append(parallel)
        for field in ("relinked", "carried", "generation", "peak_lanes", "pc_overlap"):
            _check(max(r[field] for r in rows) > int(field in ("generation", "peak_lanes")), field)
        for kind in ("control", "resident"):
            args = parser().parse_args(["--engine", str(engine), "--games", game,
                "--match-config", str(folder / kind / "match.toml"), "--algorithms", "dag",
                "--seed", "20040", "--pairs", "1", "--max-expansions", "64",
                "--out", str(folder / kind / "capped")])
            _check(run(args) == 0, "assessment alarm")
    _check(engine_hash == digest(engine.read_bytes()), "engine changed")
    print("Verified 12 deterministic runs and 12 capped games.")


if __name__ == "__main__":
    main()
