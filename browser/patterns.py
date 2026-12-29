"""Build an offline comparison from positions checked by the Rust judge."""
import json
from pathlib import Path
import subprocess

ROOT = Path(__file__).resolve().parents[1]


def render():
    run = subprocess.run(
        ["cargo", "test", "--offline", "--locked", "--release", "-p", "tetrisbot-jstris", "--lib",
         "export_atlas", "--", "--ignored", "--nocapture"],
        cwd=ROOT, check=True, text=True, stdout=subprocess.PIPE,
    )
    examples = {}
    for line in run.stdout.splitlines():
        if not line.startswith("ATLAS "):
            continue
        row = json.loads(line[6:])
        case = examples.setdefault(row["id"], {
            "seed": row["seed"], "packet": row["packet"], "runs": [{}, {}],
        })
        case["runs"][int(row["mirror"])][row["style"]] = row["frames"]
    if not examples:
        raise ValueError("No examples exported")
    for name, case in examples.items():
        for runs in case["runs"]:
            if len(runs) != 2 or "Power" not in runs:
                raise ValueError(f"Missing comparison for {name}")
            a, b = runs.values()
            if len(a) != len(b) or any(a[0][k] != b[0][k] for k in ("before", "queue", "hold")):
                raise ValueError(f"Unpaired comparison for {name}")
    data = json.dumps(examples, separators=(",", ":")).replace("<", "\\u003c")
    return (ROOT / "browser/patterns.html").read_text().replace("/*EXAMPLES*/null", data)


if __name__ == "__main__":
    out = ROOT / "target/watch/patterns.html"
    out.parent.mkdir(parents=True, exist_ok=True)
    out.write_text(render())
    print(out)
