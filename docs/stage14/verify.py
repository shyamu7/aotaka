"""Replay a fixed three-rule selection and compare a supplied baseline binary."""
import argparse
import json
from pathlib import Path
import subprocess
import tempfile

from tools.lab import frames, samples


CURRENT = Path("target/release/aotaka")
MATCHES = ("jstris-pc", "jstris-book", "jstris-four-wide", "jstris-cc",
           "s1-pc", "s2-pc", "s2-response")


def run(*args):
    raw = subprocess.check_output(args)
    return json.loads(raw) if raw[:1] in (b"{", b"[") else raw.strip()


def trace(exe, folder, name):
    j = name.startswith("jstris-")
    path = folder / (name + (".tmr" if j else ".json"))
    opts = ["--match-config", f"config/matches/{name}.toml"]
    digest = run(exe, "config", *opts)["digest"]
    opts += ["--seed", "42", "--pps", "0.5,0.4" if j else "3,4"]
    if not j:
        opts += ["--frames", "480"]
    summary = run(exe, "play", *opts, "--out", path)
    config = json.loads(Path(str(path) + ".config.json").read_bytes())
    if j:
        data = run(CURRENT, "frames", path)
        state = frames.decode("jstris", path, data)[0]
        rows = list(samples._jstris(data, config, state))
        record = [(i, p, t, obs, a["input"], a["piece"], sorted(a["cells"]), a["spin"], r)
                  for i, p, t, obs, a, _, r in rows]
    else:
        data = json.loads(path.read_bytes())
        assert run(CURRENT, name[:2] + "-replay", path) == summary
        rows = list(samples._tetrio(data, config["config"]))
        record = data["actions"], data["events"]
    assert rows
    return digest, summary, record, len(rows), sum(r[-1]["sent"] for r in rows)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("baseline", type=Path)
    args = parser.parse_args()
    if args.baseline.samefile(CURRENT):
        parser.error("choose the previous release, not the current executable")
    root = Path(tempfile.mkdtemp(dir="target", prefix="verify14-"))
    print(root, flush=True)
    old, new = root / "baseline", root / "current"
    old.mkdir()
    new.mkdir()
    for name in MATCHES:
        before = trace(args.baseline, old, name)
        after = trace(CURRENT, new, name)
        assert before == after, name
        print(name, "locks", after[-2], "sent", after[-1], flush=True)


if __name__ == "__main__":
    main()
