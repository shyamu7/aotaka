"""Reconstruct a fixed sample of public S2 test replays. No online access."""
import argparse
from hashlib import sha256
import io
import json
from pathlib import Path
import shutil
import struct
import subprocess
import tarfile
from tempfile import TemporaryDirectory


# halp1/triangle c52b684cc490ee4f1f0800a70d64e8a06b41b6d2
HASHES = {
    "src/engine/garbage/index.ts": "246d56dee4e85e27ed326d971c781658d7a0acee616a3363c834b8a1d87e362c",
    "src/engine/multiplayer/ige.ts": "16e8a73542e9fbfc6cff216b7423999a1595c4f89a24456e17ad95ac5ce1a0d8",
    "src/engine/index.ts": "9069e6e4279b14cb84a29a22bd5cb93607375997b99f8b7bc931e3937c6f0571",
    "src/engine/utils/damageCalc/index.ts": "0233e78860540a3de6a8de41ef6e5adad55260c8b00e531fa1abd7212ef23772",
    "src/engine/utils/increase/index.ts": "8f9706db2bf87ad11cb49711ca45afc15eed043cc67b96088d29a4bc7884faa8",
    "test/engine/replay.ts": "51bbe8e99d86a590c3e7214ad8471ba17e80812b77b9f86fb30b0ac9badca007",
}
PREFIX = "b129646aaf4d48b92f2a5eb9846628a89c73b56ad69b705dd4596414f1dfad9b"
SAMPLE = {239, 249, 495, 610, 620, 702, 718, 735, 747, 791, 948, 978, 1116, 1417}


def extract(path):
    """Only read records. Do not unpack tar entries onto the filesystem."""
    with path.open("rb") as src:
        data = src.read(160 * 1024**2)
    if sha256(data).hexdigest() != PREFIX:
        raise ValueError("unexpected replay archive prefix")
    selected = bytearray()
    index = 0
    with tarfile.open(fileobj=io.BytesIO(data), mode="r|gz") as archive:
        for entry in archive:
            if not entry.size:
                continue
            index += 1
            if index in SAMPLE:
                if not entry.isfile() or entry.size > 48 * 1024**2:
                    raise ValueError(f"invalid replay {index}")
                selected += struct.pack("<II", entry.size + 4, index)
                selected += archive.extractfile(entry).read()
            if index == max(SAMPLE):
                return selected
    raise ValueError("incomplete replay sample")


def prepare(src, modules, root):
    """Only instrument a temporary, private copy of the pinned test harness."""
    for name, expected in HASHES.items():
        if sha256((src / name).read_bytes()).hexdigest() != expected:
            raise ValueError(f"unrecognised Triangle file {name}")
    if not modules.is_dir():
        raise ValueError("supply Triangle dependencies via --modules")
    shutil.copytree(src / "src", root / "src")
    (root / "node_modules").symlink_to(modules.resolve(), target_is_directory=True)
    runner = root / "test/engine"
    runner.mkdir(parents=True)
    head, sep, _ = (src / "test/engine/replay.ts").read_text().partition("const runThrough =")
    if not sep:
        raise ValueError("missing Triangle test entry point")
    head = head.replace('import { pack } from "../../src/utils/theorypack";\n', '')
    (runner / "read.ts").write_text(head + 'export {Engine, findRounds, convert, splitFrames}\n')
    shutil.copyfile(Path(__file__).with_name("s2_observe.ts"), runner / "s2_observe.ts")
    engine = root / "src/engine/index.ts"
    code = engine.read_text()
    for key, hook in [
        ("    // Handle rotation flags based on direction",
         "onTurn?.(rotationDirection, kick, this.falling.absoluteBlocks)"),
        ("    this.falling.totalRotations++;", "turned?.(this.falling.absoluteBlocks)"),
        ("    this.holdLocked = !this.misc.infiniteHold;\n    if (this.held) {", "swapped?.()"),
        ("    const blocks = this.falling.blocks;\n    const placed:", "onPlace?.(hard)"),
    ]:
        if code.count(key) != 1:
            raise ValueError(f"unexpected hook location {key}")
        code = code.replace(key, f"    (this as any).{hook};\n{key}")
    engine.write_text(code)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("triangle", type=Path, help="trusted local checkout at the documented revision")
    parser.add_argument("output", type=Path, help="new .jsonl file")
    parser.add_argument("--modules", type=Path)
    parser.add_argument("--archive", type=Path)
    parser.add_argument("--paired", action="store_true",
                        help="include the other seat and the per-lock packet timeline")
    args = parser.parse_args()
    sample = extract(args.archive or args.triangle / "test/data/replays.tar.gz")
    with TemporaryDirectory(prefix="s2-replay-") as work:
        prepare(args.triangle, args.modules or args.triangle / "node_modules", Path(work))
        # A long round can exceed the pipe buffer of Bun's console writer.
        recorded = Path(work) / "observed.jsonl"
        with recorded.open("xb") as stream:
            cmd = ["bun", "--no-install", "test/engine/s2_observe.ts"]
            subprocess.run(cmd + (["--paired"] if args.paired else []),
                           cwd=work, input=sample, stdout=stream, check=True)
        with recorded.open("rb") as stream:
            counts = [len(json.loads(line)["locks"]) for line in stream]
            expected = (276, 40770) if args.paired else (181, 26454)
            if (len(counts), sum(counts)) != expected:
                raise ValueError("unexpected round or placement count")
            stream.seek(0)
            with args.output.open("xb") as out:
                shutil.copyfileobj(stream, out)


if __name__ == "__main__":
    main()
