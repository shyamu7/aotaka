"""Run from the workspace root after a release build. No online play."""
import json
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

EXE = Path(sys.argv[1] if len(sys.argv) > 1 else "target/release/aotaka")


def run(*args):
    return subprocess.check_output([EXE, *args])


def play(root, template, mode):
    j = template.startswith("jstris")
    season = template[:2]
    config = Path("config/matches", template + ".toml")
    if mode == "serial":
        config = root / config
        src = config.read_text()
        assert src.count("workers = 2") == 1
        config.write_text(src.replace("workers = 2", "workers = 1"))
    path = root / (template + "-" + mode + (".tmr" if j else ".json"))
    args = ["--match-config", config, "--seed", "2" if j else "1",
            "--set", 'left.tactics.pc="force"', "--out", path, "--pps", "0.1,0.1" if j else "3,3"]
    if not j:
        args += ["--frames", "360"]
    if mode == "limited":
        args += ["--set", "left.search.max_expansions=1"]
    summary = run("play", *args)
    if j:
        run("replay", path)
        replay = json.loads(run("frames", path))
        assert replay["half_turns"] == (3 if template.endswith("-180") else 0)
        log = json.loads(Path(str(path) + ".config.json").read_bytes())["diagnostics"]
        notes = log["left"]
        actual = [n["confirmed"] for n in notes]
        resources = [n.get("resources", {}) for n in notes]
        locks = sum(map(len, (notes, log["right"])))
        output = replay["frames"]
    else:
        assert run(season + "-replay", path) == summary
        replay = json.loads(path.read_bytes())
        notes = [n for a, n in zip(replay["actions"], replay["decisions"], strict=True)
                 if a["side"] == 0]
        actual = [replay["events"][n["confirmation"]["event"]] for n in notes]
        assert all(not e["side"] for e in actual)
        resources = [n["policy"] for n in notes]
        locks = len(replay["events"])
        output = replay["actions"], replay["events"]
    assert all(n["confirmation"]["matched"] for n in notes)
    jobs = sum(r.get("pc_parallel", False) for r in resources)
    assert bool(jobs) == (mode == "parallel"), (template, mode, jobs)
    estimates = [r["pc_reset"] for r in resources if r.get("pc_reset")]
    pcs = [i for i, e in enumerate(actual, 1) if e.get("pc")]
    boundaries = sum("boundary" in e for e in estimates)
    snapshot = json.loads(run("config", "--match-config", config))
    has_table = "zxcl_sha256" in snapshot["resources"]
    assert not has_table or template.endswith("-180")
    assert bool(boundaries) == (has_table and mode != "limited")
    if len(sys.argv) > 1:
        normal = json.loads(subprocess.check_output(
            ["target/release/aotaka", "config", "--match-config", config]))
        assert snapshot["resources"]["book_sha256"] == normal["resources"]["book_sha256"]
        if not template.endswith("-180"):
            assert snapshot["digest"] == normal["digest"]
        if not j:
            assert subprocess.check_output(
                ["target/release/aotaka", season + "-replay", path]) == summary
    print(template, mode, "locks", locks, "jobs", jobs, "estimates", len(estimates),
          "boundaries", boundaries, "actual left PC", pcs, flush=True)
    if mode != "limited":
        assert estimates and pcs, (template, mode)
    return output, estimates, pcs


def main():
    root = Path(tempfile.mkdtemp(prefix="verify15plus-", dir="target"))
    print(root, flush=True)
    shutil.copytree("config", root / "config")
    for template in ["s1-campaign-deep", "s2-campaign-deep",
                     "jstris-campaign-deep", "jstris-campaign-180"]:
        a = play(root, template, "parallel")
        b = play(root, template, "serial")
        assert a == b, template
        play(root, template, "limited")


if __name__ == "__main__":
    main()
