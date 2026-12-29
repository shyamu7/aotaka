"""Build a portable replay and serve an optional loopback-only match generator."""
import argparse
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
import os
from pathlib import Path
import secrets
import signal
import subprocess
import threading

ROOT = Path(__file__).resolve().parents[1]
OUT = ROOT / "target/watch"
ENGINE = ROOT / "target/release/examples/watch"
OPPONENT = ROOT / "target/opponents/cc-tbp"
CC_STYLES = ("duel", "spin", "tdpc", "tactics", "power", "chain")
STYLES = ("spin", "spin-180", "spin-180-gate", "spin-180-dig", "spin-180-cover", "spin-ren", "spin-flow", "spin-check", "spin-tie", "spin-clean", "spin-fifo", "tdpc", "pc-guard", "pc-rush",
          "pc-risk", "pc-forecast", "pc-watch", "pc-scout", "tactics", "pc", "tempo", "chain",
          "power", "app", "coach", "bag", "rescue", "nova", "tree", "nnue", "neural",
          "pressure", "adaptive", "full", "book", "fixed")
busy = threading.Lock()
TIMEOUT = 60


def period_ms(pps):
    if not 1 / 180 <= pps <= 1000:
        raise ValueError("Invalid PPS")
    # Round only individual event timestamps, inside the shared arena clock.
    return 1000 / pps


def stop(process):
    if process is None or process.returncode is not None:
        return
    # The viewer has its own process group. Stop the TBP child too, without
    # touching running engines that were launched from another terminal.
    try:
        if os.name == "posix":
            os.killpg(process.pid, signal.SIGKILL)
        else:
            process.kill()
    except ProcessLookupError:
        pass


def watch(*args, server=None, timeout=TIMEOUT):
    with subprocess.Popen([ENGINE, *args], stdout=subprocess.PIPE, stderr=subprocess.PIPE,
                          start_new_session=True, cwd=ROOT) as process:
        if server:
            server.worker = process
        try:
            if server and server.closing:
                raise InterruptedError()
            output, error = process.communicate(timeout=timeout)
        except (subprocess.TimeoutExpired, KeyboardInterrupt, InterruptedError):
            stop(process)
            raise
        finally:
            if server:
                server.worker = None
        if process.returncode:
            raise ValueError(error.decode(errors="replace").strip() or "watch failed")
        return json.loads(output)


def match_args(seed, pps, styles=None, p2_pps=None, *, style="duel"):
    first = period_ms(pps)
    if styles is None:
        if p2_pps is not None:
            raise ValueError("--p2-pps requires --lab")
        if style not in CC_STYLES:
            raise ValueError("Invalid Cold Clear strategy")
        args = (str(seed), OPPONENT, str(first))
        return args if style == "duel" else (*args, style)
    if len(styles) != 2 or any(s not in STYLES for s in styles):
        raise ValueError("Invalid strategy")
    second = first if p2_pps is None else period_ms(p2_pps)
    return "--lab", str(seed), *styles, str(first), str(second)


def requested_match(headers):
    seed = secrets.randbits(53)
    pps = float(headers.get("X-PPS", "2"))
    mode = headers.get("X-Mode", "cc")
    if mode == "cc":
        return match_args(seed, pps, style=headers.get("X-Style", "duel"))
    if mode == "lab":
        styles = (headers.get("X-P1-Style"), headers.get("X-P2-Style"))
        return match_args(seed, pps, styles, float(headers.get("X-P2-PPS", "")))
    raise ValueError("Invalid mode")


def comparison(left, right):
    """Align two verified games at the first independent choice by one seat."""
    if left["forfeit"] or right["forfeit"] or any(
            left[k] != right[k] for k in ("seed", "periods", "phase_ms")):
        raise ValueError("对照需要相同种子、双方速度与相位，且不能有弃权")
    def outcome(p):
        move = p.get("move")
        if not move or "cells" not in move:
            return p
        # PFH replacing PCCH may preserve every cell, spin and queue slot.
        same = {k: v for k, v in move.items()
                if k not in ("action", "steps", "requires_180", "quarter_same_cells", "dig_needs", "ren_needs")}
        # Hold can swap two pieces of the same type. Ignore the path only.
        same["source"] = move.get("action", "")[:1]
        return dict(p, move=same)

    for j, (a, b) in enumerate(zip(left["frames"], right["frames"])):
        if left["times"][j] != right["times"][j]:
            raise ValueError("首处分歧前的事件时间不一致")
        if a == b:
            continue
        if all(outcome(p) == outcome(q) for p, q in zip(a, b)):
            continue
        changes = [i for i in (0, 1) if outcome(a[i]).get("move") != outcome(b[i]).get("move")]
        if not j or len(changes) != 1:
            raise ValueError("首次分歧必须只有一方换招")
        seat, = changes
        if not a[seat].get("move") or not b[seat].get("move") or a[seat]["locks"] != b[seat]["locks"]:
            raise ValueError("首处分歧不是同一次落块")
        return dict(games=[left, right], divergence=j, seat=seat)
    raise ValueError("没有找到可对照的不同落点")


def render(match, timeout=TIMEOUT, *, atlas=False):
    template = (ROOT / "browser/watch.html").read_text()
    if atlas and (OUT / "patterns.html").is_file():
        template = template.replace("<!--ATLAS-->",
                                    '<a href="patterns.html" target="_blank" rel="noopener">旋消图鉴 ↗</a>')
    data = json.dumps(match, separators=(",", ":")).replace("<", "\\u003c")
    return (template.replace("<!--TIMEOUT-->60", str(timeout))
            .replace("/*LAB_STYLES*/[]", json.dumps(STYLES))
            .replace("/*MATCH_DATA*/null", data).encode())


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
            return self.respond(render(self.server.demo, self.server.match_timeout, atlas=True), "text/html")
        if self.path == "/patterns.html" and (OUT / "patterns.html").is_file():
            return self.respond((OUT / "patterns.html").read_bytes(), "text/html")
        self.send_error(404)

    def do_POST(self):
        if (self.path != "/match" or self.headers.get_all("Origin") != [self.server.origin]
                or self.headers.get_all("Host") != [self.server.address]):
            return self.send_error(403)
        try:
            args = requested_match(self.headers)
        except ValueError:
            return self.send_error(400)
        if not busy.acquire(False):
            return self.send_error(409)
        try:
            game = watch(*args, server=self.server, timeout=self.server.match_timeout)
            self.respond(json.dumps(game, separators=(",", ":")).encode(), "application/json")
        except subprocess.TimeoutExpired:
            self.send_error(504)
        except (OSError, ValueError, subprocess.SubprocessError):
            self.send_error(502)
        finally:
            busy.release()


if __name__ == "__main__":
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--seed", type=int, default=42)
    ap.add_argument("--pps", type=float, default=2)
    ap.add_argument("--p2-pps", type=float, help="P2 speed in lab mode, defaults to --pps")
    ap.add_argument("--port", type=int, default=18765)
    ap.add_argument("--prebuilt", action="store_true", help="Use the local release build without running Cargo")
    ap.add_argument("--timeout", type=int, default=TIMEOUT,
                    help="Seconds to wait per match or replay, including new matches from the viewer")
    source = ap.add_mutually_exclusive_group()
    source.add_argument("--style", choices=CC_STYLES, default="duel",
                        help="P1 against Cold Clear, timed at up to 25 ms except for the default duel")
    source.add_argument("--demo", type=Path, help="Previously generated watch JSON")
    source.add_argument("--replay", type=Path, help="Verify and play a local .tmr recording")
    ap.add_argument("--compare", type=Path, help="Second .tmr with the same seed and clock as --replay")
    ap.add_argument("--export", type=Path, help="Write a new standalone HTML file and exit")
    source.add_argument("--lab", nargs=2, metavar=("P1", "P2"), choices=STYLES,
                        help="Local strategies, e.g. --lab spin-ren spin --pps 3.25 --p2-pps 4")
    args = ap.parse_args()
    if args.timeout <= 0:
        ap.error("--timeout must be positive")
    if args.p2_pps is not None and not args.lab:
        ap.error("--p2-pps requires --lab")
    if args.compare and not args.replay:
        ap.error("--compare requires --replay")
    if not args.prebuilt:
        subprocess.run(["cargo", "build", "--release", "--locked", "--offline", "--example", "watch"],
                       cwd=ROOT, check=True)
    elif not args.demo and not ENGINE.is_file():
        ap.error(f"Local matches need {ENGINE}")
    if not (args.demo or args.lab or args.replay) and not OPPONENT.is_file():
        ap.error(f"Cold Clear matches need {OPPONENT}")
    try:
        if args.replay:
            demo = watch("--replay", args.replay.resolve(), timeout=args.timeout)
            if args.compare:
                demo = comparison(demo, watch("--replay", args.compare.resolve(), timeout=args.timeout))
        elif args.demo:
            demo = json.loads(args.demo.read_text())
        else:
            demo = watch(*match_args(args.seed, args.pps, args.lab, args.p2_pps, style=args.style),
                         timeout=args.timeout)
        if args.export:
            with args.export.open("xb") as output:
                output.write(render(demo, args.timeout))
            print(args.export.resolve())
            raise SystemExit(0)
    except subprocess.TimeoutExpired:
        ap.error(f"本局生成超过 {args.timeout} 秒，可用 --timeout 延长等待或用 --replay 载入已有对局")
    except (OSError, ValueError, subprocess.SubprocessError) as error:
        ap.error(str(error))
    OUT.mkdir(exist_ok=True, parents=True)
    (OUT / "index.html").write_bytes(render(demo, args.timeout, atlas=True))
    with ThreadingHTTPServer(("127.0.0.1", args.port), Handler) as server:
        server.address = f"127.0.0.1:{server.server_port}"
        server.origin = f"http://{server.address}"
        server.demo = demo
        server.match_timeout = args.timeout
        server.worker = None
        server.closing = False
        print(server.origin, flush=True)
        try:
            server.serve_forever()
        except KeyboardInterrupt:
            pass
        finally:
            server.closing = True
            stop(server.worker)
