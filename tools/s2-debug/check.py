"""Check Aotaka S2 parity, optionally also the pinned upstream synthetic search."""
import argparse
import os
from pathlib import Path
import shutil
import subprocess
import tempfile

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
TARGET = ROOT / "target"
WASM = "wasm32-unknown-unknown"
PIN = "21cf3aa54e51ea4efedbecbdff2f31fa001b8d85"
UPSTREAM = "bot/s2-nn-search-wasm"


def run(*command, cwd=ROOT, **kwargs):
    env = os.environ.copy()
    # Upstream would silently replace its oracle instead of asserting equality.
    env.pop("SAVE_EXPECTED", None)
    subprocess.run(command, cwd=cwd, env=env, check=True, **kwargs)


def local(flags):
    args = ["cargo", "build", *flags, "--target-dir", TARGET,
            "-p", "aotaka-tetrio", "--example", "s2_debug"]
    run(*args)
    run(*args, "--target", WASM)
    binary = "s2_debug.exe" if os.name == "nt" else "s2_debug"
    run("node", HERE / "compare.mjs", TARGET / "release/examples" / binary,
        TARGET / WASM / "release/examples/s2_debug.wasm")


def upstream(repo, directory, flags):
    # Read only the pinned search and test files, never the working checkout.
    paths = [UPSTREAM, "bot/cold-clear-2-s2", "bot/instant-wasm-safe",
             "bot/puffin-noop", "bot/s2-nn-selfplay/src",
             "fixtures/tuning/cc2-s2-spawn-integrity-substrate-v2.json",
             "fixtures/tuning/cc2-s2-r3-core-allspin-v1-candidate.json",
             "fixtures/tuning/cc2-s2-s1a-mini-spin-single-06.json",
             "src-js/nn-network-rows.mjs", "src-js/nn-search-bridge.mjs",
             "tests-js/nn-search-bridge.test.mjs"]
    archive = subprocess.check_output(
        ["git", "--no-replace-objects", "-C", repo, "archive", "--format=tar", PIN, *paths])
    run("tar", "-xf", "-", input=archive, cwd=directory)
    crate = directory / UPSTREAM
    for name in ("positions.jsonl", "expected.jsonl"):
        fixture = (HERE / "fixtures" / name).read_bytes()
        if len(fixture.splitlines()) != 8 or fixture != (crate / "tests" / name).read_bytes():
            raise SystemExit(f"{name} differs from the eight pinned fixtures at {PIN}")
    out = TARGET / "upstream"
    args = [*flags, "--target-dir", out, "--manifest-path", crate / "Cargo.toml"]
    run("cargo", "test", *args, "--test", "same_search", cwd=directory)
    run("cargo", "build", *args, "--target", WASM, cwd=directory)
    # Upstream's JS suite skips both tests if this exact path doesn't exist.
    artifact = Path(WASM) / "release/s2_nn_search_wasm.wasm"
    dest = crate / "target" / artifact
    dest.parent.mkdir(parents=True, exist_ok=True)
    shutil.copyfile(out / artifact, dest)
    run("node", "--test", "tests-js/nn-search-bridge.test.mjs", cwd=directory)
    print(f"SOLD-24: native and WASM match 8 synthetic requests at {PIN}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--offline", action="store_true", help="use cached Cargo dependencies")
    parser.add_argument("--sold", type=Path, help="trusted local s2-bot-lab Git repository")
    args = parser.parse_args()
    flags = ["--locked", "--release"]
    if args.offline:
        flags.append("--offline")
    local(flags)
    if args.sold:
        with tempfile.TemporaryDirectory(dir=TARGET) as tmp:
            upstream(args.sold.resolve(), Path(tmp), flags)
    else:
        print("SOLD-24 upstream not run (supply --sold PATH)")


if __name__ == "__main__":
    main()
