"""Run zxcl's pinned offline probe without installing any projection in Aotaka."""
import argparse
import json
from pathlib import Path
import re
import subprocess
import tempfile
import zlib

REV = "a4964a36a7cc5b1a54d83c080097b487c880fe48"


def parse(text, scanned):
    report = {"revision": REV, "branches": {}}
    if scanned:
        scan = re.search(r"member scan: (\d+) fields \| base FN = (\d+) \| ext-only FN = (\d+)", text)
        if not scan:
            raise ValueError("缺少成员扫描结果")
        report["membership"] = dict(zip(("fields", "base_misses", "extension_misses"),
                                         map(int, scan.groups()), strict=True))
    # Stop at the separate lost-input experiment. It uses intentionally
    # inconsistent reveals, so its DEAD lines aren't projection failures.
    text = text.split("[H1]", 1)[0]
    for name in ("base", "base+ext"):
        label = re.escape(f"[{name}]")
        root = re.search(label + r" root_value=([0-9.]+) missing_keys=(\d+)", text)
        totals = re.search(label + r" branches: 4L (\d+) \| 2L (\d+) \| dead (\d+)", text)
        if not root or not totals or sum(map(int, totals.groups())) != 210:
            raise ValueError("投影分支记录缺失或计数不一致")
        report["branches"][name] = dict(four=int(totals[1]), two=int(totals[2]),
                                        dead=int(totals[3]), missing_keys=int(root[2]),
                                        root_value=float(root[1]))
    return report


def probe(repo, members=None):
    if members:
        with members.open("rb") as f:
            magic = f.read(8)
            count = int.from_bytes(f.read(8), "little")
            if (magic != b"PCFLDSR1" or not 0 < count <= 20_000_000
                    or members.stat().st_size != 16 + 5 * count):
                raise ValueError("成员文件格式或大小无效")
    with tempfile.TemporaryDirectory() as temp:
        folder = Path(temp)
        def git(*args):
            return subprocess.check_output(["git", "--no-replace-objects", "-C", repo, *args])
        # Only the exact package, lockfile, sources and data blobs. No local
        # git hooks, user modifications or repository Cargo configuration.
        for name in git("ls-tree", "-r", "--name-only", REV, "--", "Cargo.toml", "Cargo.lock",
                        "src", "data").decode().splitlines():
            path = folder / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(git("cat-file", "blob", f"{REV}:{name}"))
        cmd = [folder / "target/release/probe"]
        for name, option in (("proj", "--proj"), ("proj_ext", "--projext"), ("values", "--values")):
            dest = folder / (name + ".bin")
            dest.write_bytes(zlib.decompress((folder / "data" / (name + ".zlib")).read_bytes()))
            cmd.extend([option, dest])
        if members:
            cmd.extend(["--source", members.resolve()])
        subprocess.run(["cargo", "build", "--locked", "--release", "--bin", "probe",
                        "--target-dir", folder / "target"], cwd=folder, check=True, timeout=300)
        text = subprocess.check_output(cmd, cwd=folder, timeout=300, text=True)
        return parse(text, members is not None), text


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--zxcl", required=True, type=Path, help="trusted local checkout containing " + REV)
    p.add_argument("--source", type=Path, help="optional trusted PCFLDSR1 member set")
    p.add_argument("--raw", type=Path, help="new output file for the upstream text")
    args = p.parse_args()
    try:
        result, raw = probe(args.zxcl.resolve(), args.source)
        if args.raw:
            with args.raw.open("x") as output:
                output.write(raw)
        print(json.dumps(result))
    except (OSError, ValueError, subprocess.SubprocessError, zlib.error) as error:
        p.error(str(error))
