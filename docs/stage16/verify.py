"""Local replay and arbitration contracts. Run from the release workspace root."""
from collections import Counter
import json
from pathlib import Path
import shutil
import subprocess
import tempfile

EXE = Path("target/release/aotaka")
PARTS = "score bonus position offense relief tempo horizon reserve scouting".split()


def run(*args):
    return subprocess.check_output([EXE, *args])


def check(note, command, vision, stats, modes):
    assert note["confirmation"]["matched"]
    if not note.get("decision"):
        assert note["fallback"]
        stats["fallback"] += 1
        return None
    pick = note["decision"]
    adaptive = pick["adaptive"]
    modes[adaptive["mode"]] += 1
    enemy = adaptive["enemy"]
    if vision != "both":
        assert enemy is None
    elif enemy is not None:
        stats["observations"] += 1
        stats["timed"] += int(enemy["pps_milli"] is not None)
    rows = adaptive["rows"]
    assert 1 <= len(rows) <= 4 and rows[0]["rank"] == 0
    assert len({r["rank"] for r in rows}) == len(rows)
    chosen, = [r for r in rows if r["selected"]]
    assert chosen["rank"] == pick["rank"] and chosen["eligible"]
    assert chosen["input"] == command and chosen["root"] == pick["chosen"]["root"]
    assert rows[0]["root"] == pick["original"]["root"]
    assert pick["action_changed"] == (command != rows[0]["input"])
    assert pick["changed"] == (chosen["rank"] != 0)
    for r in rows:
        assert r["total"] == sum(r[k] for k in PARTS)
        assert r["eligible"] == (r["veto"] is None)
        if r["eligible"]:
            assert chosen["total"] >= r["total"]
        if vision != "both":
            assert r["scouting"] == 0
        if vision == "own":
            assert r["due"] == r["pending"] == r["cancelled"] == 0
        if r["depth"] == 1:
            assert r["future_sent"] == r["future_cancelled"] == r["horizon"] == 0
    stats["checks"] += 1
    stats["new_input"] += int(pick["action_changed"])
    stats["new_tail_only"] += int(pick["changed"] and not pick["action_changed"])
    return chosen


def verify(root, game, vision):
    j = game == "jstris"
    config = root / "config/matches" / (game + "-adaptive.toml")
    body = config.read_text().replace('visibility = "both"', f'visibility = "{vision}"')
    if vision != "both":
        body = body.replace("enabled = true", "enabled = false")
    path = config.with_name(game + "-" + vision + ".toml")
    path.write_text(body)
    replay = root / (path.stem + (".tmr" if j else ".json"))
    args = ["--match-config", path, "--seed", "42", "--out", replay,
            "--pps", "0.5,0.4" if j else "3,4"]
    if not j:
        args.extend(["--frames", "480"])
    if vision == "meter":
        args.extend(["--set", "left.search.max_expansions=1"])
    summary = run("play", *args)
    stats, modes = Counter(), Counter()
    if j:
        run("replay", replay)
        frames = json.loads(run("frames", replay))["frames"]
        moves = [f[0]["move"] for f in frames if f[0].get("move")]
        log = json.loads(Path(str(replay) + ".config.json").read_bytes())["diagnostics"]
        stats["locks"] = len(moves) + len(log["right"])
        for move, note in zip(moves, log["left"], strict=True):
            row = check(note, move["action"], vision, stats, modes)
            if row:
                assert row["raw"] == move["attack"] and row["dug"] == move["dug"]
                assert row["sent"] == note["projection"]["sent"]
                if vision != "own":
                    assert row["sent"] == move["sent"]
                if vision == "meter":
                    assert row["depth"] == 1
    else:
        assert run(game + "-replay", replay) == summary
        rec = json.loads(replay.read_bytes())
        stats["locks"] = len(rec["events"])
        for act, note in zip(rec["actions"], rec["decisions"], strict=True):
            if act["side"] != 0:
                continue
            e = rec["events"][note["confirmation"]["event"]]
            assert e["side"] == 0 and e["input"] == act["input"]
            row = check(note, e["input"], vision, stats, modes)
            if row:
                assert row["raw"] == sum(e["raw"]) and row["released"] == e["released"]
                assert row["dug"] == e["dig"]
                if vision == "meter":
                    assert row["depth"] == 1
                if vision != "own":
                    known = sum(p[2] for p in act["incoming"])
                    assert row["cancelled"] <= known
                    if row["cancelled"] != e["cancelled"] or row["sent"] != sum(e["sent"]):
                        # Another piece may lock during the chosen input sequence.
                        late = sum(sum(o["sent"]) for o in rec["events"] if o["side"] == 1
                                   and act["start"] < o["frame"] < e["frame"])
                        change = e["cancelled"] - row["cancelled"]
                        assert 0 < change <= late and row["sent"] - sum(e["sent"]) == change
                        stats["new_packets"] += 1
    assert stats["checks"] and (vision != "both" or stats["timed"])
    print(path.stem, dict(stats), dict(modes), flush=True)
    return stats


def main():
    root = Path(tempfile.mkdtemp(dir="target", prefix="verify16-"))
    print(root, flush=True)
    shutil.copytree("config", root / "config")
    total = Counter()
    for game in ("jstris", "s1", "s2"):
        for vision in ("both", "meter", "own"):
            total.update(verify(root, game, vision))
    assert total["new_input"] and total["new_tail_only"]
    print("total", dict(total))


if __name__ == "__main__":
    main()
