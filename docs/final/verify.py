"""Check portable templates and optionally audit the results of ./dev assess."""
import argparse
import hashlib
import json
from pathlib import Path
import subprocess
import tempfile

ENGINE = Path("target/release/aotaka")


def require(ok, label):
    if not ok:
        raise ValueError(label)


def config(path, *args):
    return subprocess.check_output([ENGINE, "config", "--match-config", path, *args])


def templates():
    paths = sorted(Path("config/matches").glob("*.toml"))
    require(paths, "no templates")
    with tempfile.TemporaryDirectory() as directory:
        target = Path(directory) / "match.toml"
        for source in paths:
            prior = json.loads(config(source))
            check = ("--expect-config", prior["digest"])
            target.write_bytes(config(source, "--export", "match", *check))
            after = json.loads(config(target, *check))
            require(all(prior[k] == after[k] for k in
                        ("resources", "left", "right", "game", "limits", "assets", "bindings")), source)
    print("portable templates", len(paths))


def audit(folder):
    summary = json.loads((folder / "summary.json").read_bytes())
    require(summary["engine_sha256"] == hashlib.sha256(ENGINE.read_bytes()).hexdigest(), "engine")
    expected = {}
    for group in summary["runs"]:
        key = group["game"], group["algorithm"]
        require(key not in expected, key)
        expected[key] = group
    seen, locks = set(), 0
    with (folder / "games.jsonl").open("rb") as stream:
        for line in stream:
            game = json.loads(line)
            key = game["game"], game["algorithm"]
            group = expected[key]
            seed, seat = game["seed"], game["candidate"]
            leg = (*key, seed, seat)
            require(leg not in seen and seat in ("left", "right") and
                    group["start"] <= seed < group["start"] + group["pairs"], leg)
            seen.add(leg)
            path = folder / game["path"]
            require(path.resolve().is_relative_to(folder.resolve()), path)
            require(hashlib.sha256(path.read_bytes()).hexdigest() == game["sha256"], path)
            meta = json.loads(Path(str(path) + ".config.json").read_bytes())
            require(meta["record_sha256"] == game["sha256"] and meta["seed"] == seed and
                    meta["config"]["digest"] == game["config"], path)
            policy = meta["config"][seat]
            require(policy.get("exploration", {}).get("algorithm", "beam") == key[1], leg)
            require(policy["search"]["max_expansions"] == group["limits"]["max_expansions"], leg)
            locks += sum(side["locks"] for side in game["seats"].values())
    require(len(seen) == sum(2*g["pairs"] for g in expected.values()) > 0, "incomplete pairs")
    print(folder, "groups", len(expected), "games", len(seen), "locks", locks)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("folders", type=Path, nargs="*")
    templates()
    for folder in parser.parse_args().folders:
        audit(folder)
