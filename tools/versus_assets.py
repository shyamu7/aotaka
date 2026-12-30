"""Import pinned local KasugAI and ZXCL data, optionally build and exercise a separate engine."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import zlib

ROOT = Path(__file__).resolve().parents[1]
TARGET = ROOT / "target/assets"
ENGINE = TARGET / "release/aotaka"
KA = "68d9b054085706a71ca514b1e7e43e196d625dc12d1640d0d058e24310759ba0"
ZX = "b85157a00da71ecd6cde5dd3b409bbd46165aa1920eb93941c75419c10604670"
ZX_SIZE = 1_680_234
INPUTS = {"td_templates.json": (382263, KA), "values.bin": (ZX_SIZE, ZX)}
RULES = {"jstris": "jstris", "s1": "tetrio-s1", "s2": "tetrio-s2"}


def check(condition, message):
    if not condition:
        raise ValueError(message)


def sha(data):
    return hashlib.sha256(data).hexdigest()


def read(path, limit):
    check(path.is_file() and not path.is_symlink(), f"expected regular file: {path}")
    with path.open("rb") as f:
        data = f.read(limit + 1)
    check(len(data) <= limit, f"oversize input: {path}")
    return data


def unpack(data, size):
    decoder = zlib.decompressobj()
    body = decoder.decompress(data, size + 1)
    check(decoder.eof and not decoder.unused_data and len(body) == size,
          "expected one complete ZXCL zlib stream of the pinned size")
    return body


def verify(name, data):
    size, digest = INPUTS[name]
    check(len(data) == size and sha(data) == digest, f"{name}: wrong data version or checksum")


def prepare(source, target):
    directory = target / "inputs"
    check(not directory.is_symlink(), "refusing symlinked input cache")
    if source is not None:
        # Validate both data sets before publishing either. Never run an upstream exporter.
        td = read(source / "kasugai/crates/engine/data/td_templates.json", 1 << 20)
        packed = read(source / "zxcl/data/values.zlib", 2 << 20)
        supplied = {"td_templates.json": td, "values.bin": unpack(packed, ZX_SIZE)}
        for name, data in supplied.items():
            verify(name, data)
        if not directory.exists():
            target.mkdir(exist_ok=True, parents=True)
            with tempfile.TemporaryDirectory(dir=target) as tmp:
                stage = Path(tmp) / "inputs"
                stage.mkdir(mode=0o700)
                for name, data in supplied.items():
                    (stage / name).write_bytes(data)
                stage.rename(directory)
    for name, (size, _) in INPUTS.items():
        verify(name, read(directory / name, size))
    return directory


def native(env, *args):
    return subprocess.check_output([ENGINE, *args], cwd=ROOT, env=env, timeout=180)


def template(folder, game, env):
    # Copy only the required inheritance chain and freeze the resolved values.
    config = ROOT / "config"
    with tempfile.TemporaryDirectory(dir=folder) as temp:
        staging = Path(temp)
        (staging / "styles").mkdir()
        shutil.copyfile(config / "default.toml", staging / "default.toml")
        for style in ("td-chain", "campaign-deep", "campaign"):
            path = Path(f"styles/{style}.toml")
            shutil.copyfile(config / path, staging / path)
        source = staging / "source.toml"
        rotation = "allow_180 = true\n" if game == "jstris" else ""
        source.write_text(f'''schema_version = 1
kind = "match"
[game]
rules = "{RULES[game]}"
context = "offline"
visibility = "meter"
{rotation}
[limits]
workers = 2
[left]
bot = "styles/td-chain.toml"
[right]
bot = "default.toml"
''', encoding="utf8")
        options = ("config", "--match-config", source)
        config_id = json.loads(native(env, *options))["digest"]
        frozen = folder / f"{game}-td.toml"
        frozen.write_bytes(native(env, *options, "--expect-config", config_id, "--export", "match"))
    cfg = json.loads(native(env, "config", "--match-config", frozen, "--expect-config", config_id))
    res = cfg["resources"]
    families = [name for name in cfg["capabilities"]["openings"] if name.startswith("ka-")]
    check(res["kasugai_templates_sha256"] == KA and len(families) == 8 and
          res["book_records"] > res["cold_clear_records"], "missing TD records")
    check(res.get("zxcl_sha256") == (ZX if game == "jstris" else None), "ZXCL binding error")
    return frozen, dict(digest=config_id, resources=res, families=families)


def smoke(folder, game, path, report, env):
    j = game == "jstris"
    seed = 2 if j else 1
    options = ["--pps", "0.1"] if j else ["--pps", "3", "--frames", "360"]
    out = folder / (game + (".tmr" if j else ".json"))
    summary = native(env, "play", "--match-config", path, "--expect-config", report["digest"],
                     "--seed", str(seed), "--out", out, *options)
    meta = json.loads(Path(str(out) + ".config.json").read_bytes())
    data = out.read_bytes()
    check(meta["record_sha256"] == sha(data) and meta["config"]["digest"] == report["digest"]
          and meta["seed"] == seed, "record or configuration mismatch")
    if j:
        native(env, "replay", out)
        rows = meta["diagnostics"]["left"]
        notes = [(r, r) for r in rows]
        report["boundary_locks"] = [r["lock"] for r in rows
                                    if ((r.get("resources") or {}).get("pc_reset") or {}).get("boundary")
                                    and (r.get("pc_hint") or {}).get("selected")
                                    and r["confirmation"]["matched"]]
        check(report["boundary_locks"], "no confirmed ZXCL-valued PC hint")
        report["continuations"] = [
            dict(lock=r["lock"], **value) for r in rows if r["lock"] in report["boundary_locks"]
            and r.get("pc_overlap")
            and (value := r["resources"]["pc_reset"].get("expectation"))
            and value["hits"] and value["next_boundary_milli"] is not None]
        check(report["continuations"], "no confirmed conditional PC continuation")
    else:
        record = json.loads(data)
        check(json.loads(native(env, game + "-replay", out)) == record["summary"] == json.loads(summary),
              "replay mismatch")
        notes = [(d, d["policy"]) for a, d in zip(record["actions"], record["decisions"], strict=True)
                 if a["side"] == 0]
    chosen = [note["opening"] for d, note in notes if note.get("opening") in report["families"]
              and d["confirmation"]["matched"]]
    check(chosen, f"no confirmed TD opener for {game}")
    report.update(seed=seed, selected_td=chosen, record_sha256=sha(data))


def build(directory, test):
    env = dict(os.environ, AOTAKA_KASUGAI_TEMPLATES=str(directory / "td_templates.json"),
               AOTAKA_ZXCL_VALUES=str(directory / "values.bin"))
    for key in ("AOTAKA_DEBUG_LOG", "AOTAKA_TRAINING_TRACE"):
        env.pop(key, None)
    flags = ["--release", "--locked", "--offline", "--target-dir", TARGET]
    subprocess.run(["cargo", "build", *flags], cwd=ROOT, env=env, check=True)
    if test:
        subprocess.run(["cargo", "test", *flags, "-p", "aotaka-engine"], cwd=ROOT, env=env, check=True)
    folder = Path(tempfile.mkdtemp(prefix="verified-", dir=TARGET))
    binary = sha(ENGINE.read_bytes())
    games = {}
    for game in RULES:
        path, games[game] = template(folder, game, env)
        if test:
            smoke(folder, game, path, games[game], env)
    check(sha(ENGINE.read_bytes()) == binary, "engine changed during resource validation")
    report = dict(schema_version=1, engine_sha256=binary, tested=test, games=games)
    (folder / "manifest.json").write_text(json.dumps(report, indent=2) + "\n", encoding="utf8")
    print("engine", ENGINE)
    print("templates and receipt", folder)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    source = parser.add_mutually_exclusive_group(required=True)
    source.add_argument("--upstream", type=Path, help="local directory containing kasugai/ and zxcl/")
    source.add_argument("--cached", action="store_true", help="revalidate the previously imported inputs")
    parser.add_argument("--build", action="store_true", help="offline release build in target/assets")
    parser.add_argument("--test", action="store_true", help="also run engine and replay checks (implies --build)")
    args = parser.parse_args()
    try:
        check(not TARGET.is_symlink(), "refusing symlinked build directory")
        directory = prepare(args.upstream, TARGET)
        print("verified inputs", directory, flush=True)
        if args.build or args.test:
            build(directory, args.test)
    except (OSError, ValueError, KeyError, zlib.error, subprocess.SubprocessError) as exc:
        parser.error(str(exc))


if __name__ == "__main__":
    main()
