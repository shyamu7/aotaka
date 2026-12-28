"""Build a portable replay and serve an optional loopback-only match generator."""
import argparse
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
from pathlib import Path
import secrets
import subprocess
import threading

ROOT = Path(__file__).resolve().parents[1]
OUT = ROOT / "target/watch"
ENGINE = ROOT / "target/release/examples/watch"
OPPONENT = ROOT / "target/opponents/cc-tbp"
busy = threading.Lock()


def period_ms(pps):
    if not 1 / 180 <= pps <= 1000:
        raise ValueError("Invalid PPS")
    return int(1000 / pps + 0.5)


def generate(seed, period=500):
    result = subprocess.run([ENGINE, str(seed), OPPONENT, str(period)], capture_output=True,
                            timeout=60, check=True, cwd=ROOT)
    return json.loads(result.stdout)


def render(match):
    template = (ROOT / "browser/watch.html").read_text()
    data = json.dumps(match, separators=(",", ":")).replace("<", "\\u003c")
    return template.replace("/*MATCH_DATA*/null", data).encode()


class Handler(BaseHTTPRequestHandler):
    def respond(self, data, content_type):
        self.send_response(200)
        self.send_header("Content-Type", content_type + "; charset=utf-8")
        self.send_header("Content-Length", str(len(data)))
        self.send_header("Cache-Control", "no-store")
        self.send_header("X-Content-Type-Options", "nosniff")
        self.end_headers()
        self.wfile.write(data)

    def do_GET(self):
        if self.path == "/":
            return self.respond(render(self.server.demo), "text/html")
        self.send_error(404)

    def do_POST(self):
        if self.path != "/match" or self.headers.get("Origin") != self.server.origin:
            return self.send_error(403)
        try:
            period = period_ms(float(self.headers.get("X-PPS", "2")))
        except ValueError:
            return self.send_error(400)
        if not busy.acquire(False):
            return self.send_error(409)
        try:
            self.respond(json.dumps(generate(secrets.randbits(53), period)).encode(), "application/json")
        except (OSError, ValueError, subprocess.SubprocessError):
            self.send_error(502)
        finally:
            busy.release()


if __name__ == "__main__":
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--seed", type=int, default=42)
    ap.add_argument("--pps", type=float, default=2)
    ap.add_argument("--port", type=int, default=18765)
    ap.add_argument("--demo", type=Path, help="Previously generated watch JSON")
    args = ap.parse_args()
    subprocess.run(["cargo", "build", "--release", "--locked", "--offline", "--example", "watch"],
                   cwd=ROOT, check=True)
    demo = json.loads(args.demo.read_text()) if args.demo else generate(args.seed, period_ms(args.pps))
    OUT.mkdir(exist_ok=True, parents=True)
    (OUT / "index.html").write_bytes(render(demo))
    with ThreadingHTTPServer(("127.0.0.1", args.port), Handler) as server:
        server.origin = f"http://127.0.0.1:{server.server_port}"
        server.demo = demo
        print(server.origin, flush=True)
        server.serve_forever()
