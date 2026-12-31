"""Produce a self-contained classic Worker for a TBP browser host."""
import argparse
import base64
import json
import os
import subprocess
from pathlib import Path

parser = argparse.ArgumentParser()
mode = parser.add_mutually_exclusive_group()
mode.add_argument("--attack", action="store_true")
mode.add_argument("--weights", type=Path)
mode.add_argument("--bot-config", type=Path, help="freeze a standard Jstris TOML profile")
parser.add_argument("--set", action="append", default=[], help="single-seat override for --bot-config")
args = parser.parse_args()
attack = args.attack
root = Path(__file__).resolve().parent.parent
target = root / 'target'
out = target / ('browser-attack' if attack else 'browser')
env = os.environ.copy()
env.pop("AOTAKA_WASM_WEIGHTS", None)
env.pop("AOTAKA_WASM_POLICY", None)
env.pop("AOTAKA_ADAPTIVE_POLICY", None)
snapshot = None
if args.set and not args.bot_config:
    parser.error("--set requires --bot-config")
if args.bot_config:
    out = target / "browser-configured"
    # The native resolver checks inherited paths, limits, names, and permissions.
    resolve = ["cargo", "run", "--locked", "--release", "--", "config",
               "--host", "wasm", "--bot-config", str(args.bot_config.absolute())]
    for option in args.set:
        resolve += ["--set", option]
    snapshot = json.loads(subprocess.check_output(resolve, cwd=root, text=True, env=env))
    env["AOTAKA_WASM_POLICY"] = json.dumps(snapshot["policy"], separators=(",", ":"))
    weights = snapshot["assets"]["policy"]["weights"]
    env["AOTAKA_WASM_WEIGHTS"] = json.dumps(weights, separators=(",", ":"))
if not snapshot and not attack:
    profile = root / "config/styles/adaptive-max.toml"
    resolve = ["cargo", "run", "--locked", "--release", "--", "config",
               "--host", "wasm", "--bot-config", str(profile)]
    policy = json.loads(subprocess.check_output(resolve, cwd=root, text=True, env=env))["policy"]
    env["AOTAKA_ADAPTIVE_POLICY"] = json.dumps(policy, separators=(",", ":"))
if args.weights:
    out = target / "browser-tuned"
    raw = args.weights.read_text()
    # Use the native parser to check all fields and limits before packaging.
    subprocess.run(["cargo", "run", "--locked", "--release", "--", "--weights",
                    str(args.weights.resolve()), "tbp"], input='{"type":"quit"}\n',
                   text=True, cwd=root, check=True, stdout=subprocess.DEVNULL)
    env["AOTAKA_WASM_WEIGHTS"] = json.dumps(json.loads(raw), separators=(",", ":"))
out.mkdir(parents=True, exist_ok=True)
# Keep feature-specific binaries independent even when two builds overlap.
build = target / ("offense" if attack else "tuned") if attack or args.weights else target
if snapshot:
    build = target / "configured"
command = ["cargo", "build", "--locked", "--release", "-p", "aotaka-jstris", "--lib",
           "--target", "wasm32-unknown-unknown", "--target-dir", str(build)]
if attack:
    command += ["--features", "attack"]
subprocess.run(command, cwd=root, check=True, env=env)
raw = (build / "wasm32-unknown-unknown/release/aotaka_jstris.wasm").read_bytes()
source = (root / 'browser/worker.js').read_text().replace('__AOTAKA_WASM__',base64.b64encode(raw).decode())
source = source.replace('__CONFIGURED__', json.dumps(snapshot is not None))
source = source.replace('__ADAPTIVE__', (root / 'browser/adaptive.js').read_text())
source = source.replace('__SPIN_POOL__', (root / 'browser/parallel.js').read_text())
(out / 'aotaka.js').write_text(source)
print('Worker:',out / 'aotaka.js',len(raw),'wasm bytes')
adapter = (root / 'browser/guest.js').read_text()
adapter = adapter.replace('__ATTACK__', json.dumps(attack))
adapter = adapter.replace('__CONFIG_DIGEST__', json.dumps(snapshot["digest"][:12] if snapshot else None))
if snapshot:
    (out / 'config.json').write_text(json.dumps(snapshot, ensure_ascii=False, indent=2) + "\n")
    print('Config:', snapshot["digest"])
adapter = adapter.replace('__OBSERVE_SEATS__', (root / 'browser/observe.js').read_text())
(out / 'guest.js').write_text(adapter.replace('__WORKER_SOURCE__', json.dumps(source)))
