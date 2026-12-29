"""Serve the offline S2 match form and the engine's verified replay viewer."""

import argparse
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import math
from pathlib import Path
import re
import subprocess
import tempfile
import threading
from urllib.parse import parse_qsl

ROOT = Path(__file__).resolve().parents[1]
ENGINE = ROOT / "target/release/tetrisbot"
FORM = ROOT / "browser/s2-lab.html"
FIELDS = {"left", "right", "pps1", "pps2", "seed", "frames", "phase"}
STYLE = re.compile(
    r"(?:free|tactical|immediate|surge|triple)"
    r"(?::(?:base|lanes|bank|release|dig|timing|cadence|shelter|horizon|horizon16|roof|allspin|swift|steady))?"
    r"(?:@(?:frame|sample|median))?"
)


def arguments(body):
    pairs = parse_qsl(
        body.decode("ascii"),
        strict_parsing=True,
        keep_blank_values=True,
        max_num_fields=len(FIELDS),
    )
    data = dict(pairs)
    if data.keys() != FIELDS or len(pairs) != len(data):
        raise ValueError("参数缺失或重复")
    for key in ("left", "right"):
        if not STYLE.fullmatch(data[key]):
            raise ValueError("请检查两席策略名称")
    for key in ("pps1", "pps2"):
        v = data[key]
        if v == "raw":
            continue
        v = v.removeprefix("avg:")
        if (
            not re.fullmatch(r"\+?(?:[0-9]+\.?[0-9]*|\.[0-9]+)(?:[Ee][+-]?[0-9]+)?", v)
            or not math.isfinite(float(v))
            or float(v) <= 0
        ):
            raise ValueError("PPS 请填正数或 raw")
    for key, name, lo, hi in (
        ("seed", "种子", 0, 2**32 - 1),
        ("frames", "帧数", 1, 108000),
        ("phase", "偏移", 0, 108000),
    ):
        v = data[key]
        if not re.fullmatch("[0-9]+", v) or not lo <= int(v) <= hi:
            raise ValueError(f"{name}应为 {lo}–{hi} 的整数")
    if data["pps2"] == "raw" and int(data["phase"]):
        raise ValueError("P2 不限速时，首手目标偏移须为 0")
    return [
        "--threads",
        "1",
        "--pps",
        f"{data['pps1']},{data['pps2']}",
        "--phase-frames",
        data["phase"],
        "--width",
        "8",
        "--depth",
        "3",
        "s2-duel",
        data["left"],
        data["right"],
        data["seed"],
        data["frames"],
    ]


def generate(args):
    with tempfile.TemporaryDirectory(prefix="s2-lab-", dir=ROOT / "target") as tmp:
        for cmd in (args + ["game.json"], ["s2-watch", "game.json", "view.html"]):
            subprocess.run(
                [ENGINE, *cmd],
                cwd=tmp,
                check=True,
                timeout=120,
                stdin=subprocess.DEVNULL,
                stdout=subprocess.DEVNULL,
            )
        return (Path(tmp) / "view.html").read_bytes()


class Handler(BaseHTTPRequestHandler):
    timeout = 10

    def local(self):
        return self.headers.get_all("Host") == [
            self.server.host
        ] and self.headers.get_all("Origin") in (None, [self.server.origin])

    def reply(self, status, body):
        mime = "text/html" if status == 200 else "text/plain"
        self.send_response(status)
        self.send_header("Content-Type", mime + "; charset=utf-8")
        self.send_header("Content-Length", str(len(body)))
        self.send_header("Cache-Control", "no-store")
        self.send_header("X-Content-Type-Options", "nosniff")
        self.send_header(
            "Content-Security-Policy",
            "default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; "
            "connect-src 'self'; img-src data:; frame-src 'self'; frame-ancestors 'none'",
        )
        self.end_headers()
        self.wfile.write(body)

    def error(self, status, message):
        self.reply(status, message.encode())

    def do_GET(self):
        if not self.local():
            return self.error(403, "仅限本机访问")
        if self.path != "/":
            return self.error(404, "页面不存在")
        self.reply(200, self.server.form)

    def do_POST(self):
        if not self.local() or self.headers.get("Origin") != self.server.origin:
            return self.error(403, "请从本机参数页生成对局")
        if self.path != "/match":
            return self.error(404, "页面不存在")
        if self.headers.get_content_type() != "application/x-www-form-urlencoded":
            return self.error(415, "请提交表单参数")
        sizes = self.headers.get_all("Content-Length", [])
        if (
            "Transfer-Encoding" in self.headers
            or len(sizes) != 1
            or not re.fullmatch("[0-9]{1,4}", sizes[0])
            or int(sizes[0]) > 1024
        ):
            return self.error(400, "无效的表单长度")
        size = int(sizes[0])
        body = self.rfile.read(size)
        if len(body) != size:
            return self.error(400, "表单不完整")
        try:
            args = arguments(body)
        except (UnicodeError, ValueError) as error:
            return self.error(
                400, str(error) if not isinstance(error, UnicodeError) else "无效字符"
            )
        if not self.server.busy.acquire(False):
            return self.error(409, "已有对局在计算，请稍后重试")
        try:
            page = generate(args)
        except subprocess.TimeoutExpired:
            return self.error(504, "计算超时，请减少帧数再试")
        except (OSError, subprocess.CalledProcessError):
            return self.error(502, "无法生成回放，请检查本地引擎和终端输出")
        finally:
            self.server.busy.release()
        self.reply(200, page)


def server(port):
    form = FORM.read_bytes()
    httpd = ThreadingHTTPServer(("127.0.0.1", port), Handler)
    httpd.host = "127.0.0.1" + (
        f":{httpd.server_port}" if httpd.server_port != 80 else ""
    )
    httpd.origin = "http://" + httpd.host
    httpd.form = form
    httpd.busy = threading.Lock()
    return httpd


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--port", type=int, default=18766)
    options = parser.parse_args()
    if not 0 <= options.port <= 65535:
        parser.error("端口应为 0–65535")
    if not ENGINE.is_file():
        parser.error("请先在项目根目录运行 cargo build --release --locked")
    with server(options.port) as httpd:
        print(httpd.origin, flush=True)
        try:
            httpd.serve_forever()
        except KeyboardInterrupt:
            pass
