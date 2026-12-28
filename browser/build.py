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
args = parser.parse_args()
attack = args.attack
root = Path(__file__).resolve().parent.parent
target = root / 'target'
out = target / ('browser-attack' if attack else 'browser')
env = os.environ.copy()
env.pop("TETRISBOT_WASM_WEIGHTS", None)
if args.weights:
    out = target / "browser-tuned"
    raw = args.weights.read_text()
    # Use the native parser to check all fields and limits before packaging.
    subprocess.run(["cargo", "run", "--locked", "--release", "--", "--weights",
                    str(args.weights.resolve()), "tbp"], input='{"type":"quit"}\n',
                   text=True, cwd=root, check=True, stdout=subprocess.DEVNULL)
    env["TETRISBOT_WASM_WEIGHTS"] = json.dumps(json.loads(raw), separators=(",", ":"))
out.mkdir(parents=True, exist_ok=True)
subprocess.run(['cargo','build','--locked','--release','--lib','--target','wasm32-unknown-unknown','--target-dir',str(target)] + (['--features', 'attack'] if attack else []), cwd=root, check=True, env=env)
raw = (target / 'wasm32-unknown-unknown/release/tetrisbot.wasm').read_bytes()
source = (root / 'browser/worker.js').read_text().replace('__TETRISBOT_WASM__',base64.b64encode(raw).decode())
(out / 'tetrisbot.js').write_text(source)
print('Worker:',out / 'tetrisbot.js',len(raw),'wasm bytes')
adapter = (root / 'browser/guest.js').read_text()
adapter = adapter.replace('__OBSERVE_SEATS__', (root / 'browser/observe.js').read_text())
(out / 'guest.js').write_text(adapter.replace('__WORKER_SOURCE__', json.dumps(source)))
