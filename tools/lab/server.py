"""Small same-origin server for the local Vite build and verified experiments."""
import json
import mimetypes
import re
import subprocess
import threading
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

from . import ROOT, encode, validate
from .matches import MatchError, StaleMatch

LOOPBACK = "127.0.0.1"
DIST = ROOT / "web/dist"


def unique_fields(pairs):
    obj = dict(pairs)
    if len(obj) != len(pairs):
        raise ValueError("重复字段")
    return obj


class HTTPError(Exception):
    def __init__(self, status, message):
        super().__init__(message)
        self.status = status


class Handler(BaseHTTPRequestHandler):
    timeout = 10

    def log_message(self, *args):
        pass

    def send_error(self, code, message=None, explain=None):
        self.json({"error": self.responses.get(code, ("HTTP error",))[0]}, code)

    def respond(self, body, content_type, status=200, download=None):
        self.send_response(status)
        self.send_header("Content-Type", content_type)
        self.send_header("Content-Length", str(len(body)))
        self.send_header("Cache-Control", "no-store")
        self.send_header("X-Content-Type-Options", "nosniff")
        self.send_header("Cross-Origin-Resource-Policy", "same-origin")
        self.send_header("Content-Security-Policy",
                         "default-src 'self'; style-src 'self' 'unsafe-inline'; frame-ancestors 'none'; "
                         "object-src 'none'; base-uri 'none'")
        if download:
            self.send_header("Content-Disposition", f'attachment; filename="{download}"')
        self.end_headers()
        if self.command != "HEAD":
            self.wfile.write(body)

    def json(self, value, status=200):
        self.respond(encode(value), "application/json; charset=utf-8", status)

    def post(self):
        match = self.path in ("/api/matches/preview", "/api/matches/run")
        if not match and self.path != "/api/runs":
            raise HTTPError(404, "接口不存在")
        if self.headers.get_content_type() != "application/json":
            raise HTTPError(415, "需要 application/json")
        lengths = self.headers.get_all("Content-Length", [])
        if len(lengths) != 1 or not re.fullmatch("[0-9]{1,10}", lengths[0]) or "Transfer-Encoding" in self.headers:
            raise HTTPError(400, "请求长度无效")
        size = int(lengths[0])
        if not 1 <= size <= (8192 if match else 1024):
            raise HTTPError(413, "请求长度超出限制")
        raw = self.rfile.read(size)
        if len(raw) != size:
            raise HTTPError(400, "请求不完整")
        try:
            data = json.loads(raw.decode("utf-8"), object_pairs_hook=unique_fields)
            if not match:
                if not isinstance(data, dict) or set(data) != {"game", "profile", "seed"}:
                    raise ValueError("仅允许 game、profile 和 seed")
                validate(**data)
        except (ValueError, RecursionError) as exc:
            raise HTTPError(400, "无效实验参数") from exc
        if not self.server.busy.acquire(blocking=False):
            raise HTTPError(409, "另一个实验正在运行")
        try:
            preview = self.path == "/api/matches/preview"
            result = self.server.lab.match(data, not preview) if match else self.server.lab.run(**data)
        except StaleMatch as exc:
            raise HTTPError(409, str(exc)) from exc
        except MatchError as exc:
            raise HTTPError(400, str(exc)) from exc
        finally:
            self.server.busy.release()
        self.json(result, 200 if preview else 201)

    def get(self):
        path = self.path.partition("?")[0]
        if path == "/api/catalog":
            return self.json(self.server.lab.catalog())
        match = re.fullmatch(r"/api/runs/([a-f0-9]{24})(/replay)?", path)
        if match:
            run_id = match[1]
            if match[2]:
                name, raw = self.server.lab.load(run_id, download=True)
                return self.respond(raw, "application/octet-stream", download=f"{run_id}-{name}")
            return self.json(self.server.lab.load(run_id))
        if path == "/":
            path = "/index.html"
        if path.startswith("/api/") or not re.fullmatch(r"/(?:[\w-]+/)*[\w-][\w.-]*", path):
            raise HTTPError(404, "资源不存在")
        root = self.server.dist
        file = (root / path[1:]).resolve()
        if not file.is_relative_to(root) or not file.is_file():
            raise HTTPError(404, "未找到静态文件，请先构建 web")
        self.respond(file.read_bytes(), mimetypes.guess_type(file)[0] or "application/octet-stream")

    def dispatch(self):
        try:
            host = f"{LOOPBACK}:{self.server.server_port}"
            origins = self.headers.get_all("Origin", [])
            if self.headers.get_all("Host") != [host] or (
                (self.command == "POST" or origins) and origins != ["http://" + host]
            ):
                raise HTTPError(403, "仅允许同源本地请求")
            if self.command == "POST":
                self.post()
            else:
                self.get()
        except HTTPError as exc:
            self.json({"error": str(exc)}, exc.status)
        except FileNotFoundError:
            self.json({"error": "未找到实验或引擎，请确认 release 已构建"}, 404)
        except subprocess.TimeoutExpired:
            self.json({"error": "引擎超时"}, 504)
        except (OSError, RuntimeError, ValueError, KeyError, IndexError, TypeError):
            self.json({"error": "执行或校验失败，请检查引擎与实验记录"}, 500)

    do_GET = do_POST = dispatch


def create_server(lab, port=8765, dist=DIST):
    server = ThreadingHTTPServer((LOOPBACK, port), Handler)
    server.lab = lab
    server.busy = threading.Lock()
    server.dist = Path(dist).resolve()
    return server
