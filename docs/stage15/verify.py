"""Verify campaign plans against actual locks, a one-parent limit, and tactic switches."""
from collections import Counter
import json
from pathlib import Path
import subprocess
import tempfile

EXE = Path("target/release/aotaka")


def run(*args):
    return subprocess.check_output([EXE, *args])


def verify(root, game, variant):
    limited = variant == "-limited"
    disabled = variant == "-off"
    j = game == "jstris"
    path = root / (game + variant + (".tmr" if j else ".json"))
    args = ["--match-config", f"config/matches/{game}-campaign.toml",
            "--seed", "42", "--out", path, "--pps", "0.5,0.4" if j else "3,4"]
    if not j:
        args += ["--frames", "480"]
    if limited:
        args += ["--set", "left.search.max_expansions=1", "--set", "left.campaign.reserve=0"]
    if disabled:
        for name in ("pc", "opening", "four_wide", "combo", "dig", "tspin"):
            args += ["--set", f'left.tactics.{name}="off"']
    summary = run("play", *args)
    if j:
        run("replay", path)
        steps = json.loads(run("frames", path))["frames"]
        left = [pair[0]["move"] for pair in steps if pair[0].get("move")]
        trace = json.loads(Path(str(path) + ".config.json").read_bytes())["diagnostics"]
        assert all(not a.get("campaign") for a in trace["right"])
        rows = list(zip(trace["left"], left, strict=True))
        total = len(rows) + len(trace["right"])
    else:
        assert run(game + "-replay", path) == summary
        data = json.loads(path.read_bytes())
        rows = []
        total = len(data["events"])
        for act, note in zip(data["actions"], data["decisions"], strict=True):
            event = data["events"][note["confirmation"]["event"]]
            assert event["side"] == act["side"]
            if act["side"] == 0:
                rows.append((note, event))
            else:
                assert not note["policy"].get("campaign")
    states = Counter()
    alternatives = 0
    for note, event in rows:
        assert note["confirmation"]["matched"]
        if j and note["fallback"]:
            assert note["action"] == event["action"] and "campaign" not in note
            assert note["reason"] == "no_surviving_move" and note["depth"] == 0
            states["fallback"] += 1
            continue
        c = (note if j else note["policy"])["campaign"]
        p = c["first"]
        assert p == c["line"][0] and 1 <= p["age"] <= 8
        assert 1 <= len(c["line"]) <= (1 if limited else 6)
        if disabled:
            for step in c["line"] + c["alternatives"]:
                assert step["kind"] in {"chain", "stack", "burst", "surge", "survival"}
                assert step["pattern"] == "none" and step["channel"] is None
                assert not step["potential"]
        if game != "s2":
            assert not p["released"]
        alternatives += len(c["alternatives"])
        if j:
            assert note["action"] == event["action"]
            for k in ("raw", "cancelled", "sent", "rise"):
                assert p[k] == note["projection"][k]
            for k in ("sent", "dug", "rise"):
                assert p[k] == event[k]
            assert p["raw"] == event["attack"]
            states["confirmed" if c["resumed"] else c["reset"] or "fresh"] += 1
            if limited or disabled:
                assert not any(note["resources"][k] for k in ("book_mirror", "pc_chain"))
        else:
            assert len(c["line"]) == len(c["witness"])
            assert len(c["alternatives"]) == len(c["alternative_routes"])
            assert all(n <= (0 if limited else 3) for n in c["reservations"])
            # Later arrivals may change cancellation after the search is done.
            for k in ("frame", "input", "piece", "spin", "lines", "released"):
                assert c["witness"][0][k] == event[k]
            states[c["resume"]] += 1
    assert states["confirmed"] and len(states) > 1
    if not limited and not disabled:
        assert alternatives and any(len((a if j else a["policy"])["campaign"]["line"]) > 1
                                    for a, _ in rows)
    print(path.name, total, "locks,", len(rows), "left,", alternatives, "alternatives,", dict(states))


if __name__ == "__main__":
    if not __debug__:
        raise SystemExit("Run without -O to enable verification")
    folder = Path(tempfile.mkdtemp(prefix="verify15-", dir="target"))
    print(folder, flush=True)
    for mode in ("", "-limited", "-off"):
        for rules in ("jstris", "s1", "s2"):
            verify(folder, rules, mode)
