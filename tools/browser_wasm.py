"""Serve a confined, one-shot local Wasm workbench and retain actual browser bytes.

This server never compiles source, loads executable JSON or grants guest OS IO.
The caller supplies checked, receipted Wasm files and virtual-volume requests.
Browser execution is performed separately through a real browser session.
"""
import argparse
import hashlib
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
import os
from pathlib import Path
import secrets
import stat
import threading
from urllib.parse import unquote, urlsplit

from verify import ROOT, manifest_digest, source_manifest, write_json

ASSETS = ("browser.html", "browser.css", "browser-main.mjs", "browser-worker.mjs",
          "browser-supervisor.mjs", "host.mjs", "binary.mjs")
CSP = ("default-src 'none'; script-src 'self' 'wasm-unsafe-eval'; "
       "worker-src 'self'; connect-src 'self'; style-src 'self'; img-src 'none'; "
       "object-src 'none'; base-uri 'none'; frame-ancestors 'none'; form-action 'none'")
MAX_RAW = 64 * 1_048_576
MAX_META = 32_768
CLOCK_MODES = {"monotonic", "above-safe-integer", "above-signed-integer", "wrong-number",
               "overflow", "backwards"}
ACTIONS = {"run", "throw-at-checkpoint", "terminate-at-checkpoint", "wait-at-checkpoint"}


def digest(data):
    return hashlib.sha256(data).hexdigest()


def confined_file(value):
    path = Path(value).resolve()
    if not path.is_relative_to(ROOT) or not path.is_file():
        raise ValueError("browser input must be a regular file within the workspace")
    return path


def read_regular(path, limit, expected_size=None):
    """Admit the opened object, then bound the actual read despite path races."""
    flags = os.O_RDONLY | getattr(os, "O_BINARY", 0) | getattr(os, "O_NONBLOCK", 0)
    with os.fdopen(os.open(path, flags), "rb") as stream:
        before = os.fstat(stream.fileno())
        if not stat.S_ISREG(before.st_mode) or before.st_size > limit or (expected_size is not None and before.st_size != expected_size):
            raise ValueError("regular file byte capacity/identity changed")
        data = stream.read(limit + 1)
        after = os.fstat(stream.fileno())
    signature = lambda value: (value.st_dev, value.st_ino, value.st_size, value.st_mtime_ns)
    if len(data) > limit or len(data) != before.st_size or signature(before) != signature(after):
        raise ValueError("regular file changed during bounded read")
    return data


class Session:
    def __init__(self, specification, output):
        self.output = Path(output).resolve()
        if not self.output.is_relative_to(ROOT / "artifacts") or self.output == ROOT / "artifacts":
            raise ValueError("browser evidence output must be below workspace artifacts")
        self.output.mkdir(parents=True, exist_ok=False)
        self.lock = threading.Lock()
        self.nonce = secrets.token_hex(24)
        self.routes = {}
        self.origin = None
        self.prefix = f"/s/{self.nonce}/"
        self.record = {"report_version": "origin.wasm-browser-observations/1", "status": "prepared",
                       "source_manifest_sha256": manifest_digest(source_manifest(ROOT)),
                       "host_assets": {}, "cases": [], "environment": None, "final": None,
                       "served_headers": {"content_security_policy": CSP, "cache_control": "no-store"},
                       "browser_binary": {"path": None, "sha256": None,
                                          "unavailable_reason": "browser control does not expose executable provenance"},
                       "launch_arguments": {"value": None,
                                            "unavailable_reason": "browser control does not expose launch arguments"}}
        self._prepare(specification)
        self.save()

    def retain(self, source, target, limit):
        source = confined_file(source)
        target.parent.mkdir(parents=True, exist_ok=True)
        data = read_regular(source, limit)
        target.write_bytes(data)
        if read_regular(target, len(data), len(data)) != data:
            raise ValueError("retained browser input changed")
        return {"path": str(target), "sha256": digest(data), "bytes": str(len(data))}

    def _prepare(self, specification):
        if specification.get("report_version") != "origin.wasm-browser-cases/1":
            raise ValueError("unsupported browser case manifest")
        cases = specification.get("cases")
        if not isinstance(cases, list) or not 1 <= len(cases) <= 256:
            raise ValueError("browser case count must be 1..256")
        assets = self.output / "assets"
        for name in ASSETS:
            target = assets / name
            retained = self.retain(ROOT / "tools/wasm" / name, target, 2 * 1_048_576)
            self.record["host_assets"][name] = retained
            self.routes["" if name == "browser.html" else "assets/" + name] = (
                target, "text/html; charset=utf-8" if name.endswith(".html") else
                "text/css; charset=utf-8" if name.endswith(".css") else "text/javascript; charset=utf-8",
                retained["sha256"], int(retained["bytes"]))
        public = []
        names = set()
        for index, case in enumerate(cases):
            name = case.get("name")
            if not isinstance(name, str) or not 1 <= len(name) <= 128 or name in names:
                raise ValueError("case names must be unique bounded strings")
            names.add(name)
            if case.get("profile") not in {"debug", "release"} or type(case.get("test_hooks")) is not bool:
                raise ValueError("case profile/test-hook class invalid")
            clock = case.get("clock_mode", "monotonic")
            action = case.get("action", "run")
            timeout = case.get("timeout_ms", 15000)
            if clock not in CLOCK_MODES or action not in ACTIONS or type(timeout) is not int or not 50 <= timeout <= 60000:
                raise ValueError("case clock/action/deadline invalid")
            if action != "run" and not case["test_hooks"]:
                raise ValueError("checkpoint actions require an instrumented artifact")
            folder = self.output / "inputs" / f"{index:03d}"
            wasm = self.retain(case["wasm"], folder / "program.wasm", 128 * 1_048_576)
            request = self.retain(case["request"], folder / "request.bin", 18 * 1_048_576)
            receipt = self.retain(case["receipt"], folder / "receipt.json", 8 * 1_048_576)
            source_receipt = json.loads(read_regular(Path(receipt["path"]), 8 * 1_048_576))
            if source_receipt.get("wasm", {}).get("sha256") != wasm["sha256"] or source_receipt.get("profile") != case["profile"] or source_receipt.get("classification") != ("instrumented" if case["test_hooks"] else "production"):
                raise ValueError("Wasm receipt does not bind supplied bytes")
            item = {"name": name, "profile": case["profile"], "test_hooks": case["test_hooks"],
                    "clock_mode": clock, "action": action, "timeout_ms": timeout,
                    "wasm_url": f"case/{index}/program.wasm", "wasm_sha256": wasm["sha256"],
                    "request_url": f"case/{index}/request.bin", "request_sha256": request["sha256"]}
            public.append(item)
            self.record["cases"].append({**item, "wasm": wasm, "request": request,
                                         "wasm_receipt": receipt, "response": None, "observation": None})
            self.routes[item["wasm_url"]] = (Path(wasm["path"]), "application/wasm", wasm["sha256"], int(wasm["bytes"]))
            self.routes[item["request_url"]] = (Path(request["path"]), "application/octet-stream", request["sha256"], int(request["bytes"]))
        manifest = self.output / "cases.json"
        write_json(manifest, {"report_version": "origin.wasm-browser-cases/1", "cases": public})
        data = read_regular(manifest, 2 * 1_048_576)
        self.routes["cases.json"] = (manifest, "application/json; charset=utf-8", digest(data), len(data))

    def save(self):
        write_json(self.output / "observations.json", self.record)

    def configure(self, port):
        self.origin = f"http://127.0.0.1:{port}"
        self.record["loopback_origin"] = self.origin
        self.save()
        return self.origin + self.prefix


def handler_for(session):
    class Handler(BaseHTTPRequestHandler):
        protocol_version = "HTTP/1.1"

        def log_message(self, _format, *args):
            pass

        def setup(self):
            super().setup()
            self.connection.settimeout(30)

        def reply(self, status, body=b"", content_type="text/plain; charset=utf-8"):
            self.send_response(status)
            self.send_header("Content-Length", str(len(body)))
            self.send_header("Content-Type", content_type)
            self.send_header("Content-Security-Policy", CSP)
            self.send_header("Cache-Control", "no-store")
            self.send_header("X-Content-Type-Options", "nosniff")
            self.send_header("Referrer-Policy", "no-referrer")
            self.send_header("Connection", "close")
            self.end_headers()
            if body:
                self.wfile.write(body)
            self.close_connection = True

        def route(self):
            if self.client_address[0] != "127.0.0.1" or self.headers.get_all("Host") != [urlsplit(session.origin).netloc]:
                return None
            target = urlsplit(self.path)
            if target.query or target.fragment or not target.path.startswith(session.prefix):
                return None
            return target.path[len(session.prefix):]

        def do_GET(self):
            route = self.route()
            item = session.routes.get(route)
            if item is None:
                return self.reply(404)
            path, mime, expected, size = item
            try:
                data = read_regular(path, size, size)
            except (OSError, ValueError):
                return self.reply(409, b"retained asset identity changed")
            if digest(data) != expected:
                return self.reply(409, b"retained asset identity changed")
            self.reply(200, data, mime)

        def do_POST(self):
            route = self.route()
            if route is None or self.headers.get_all("Origin") != [session.origin] or self.headers.get_all("X-Origin-Session") != [session.nonce]:
                return self.reply(403)
            lengths = self.headers.get_all("Content-Length", [])
            if self.headers.get("Transfer-Encoding") is not None or len(lengths) != 1 or not lengths[0].isascii() or not lengths[0].isdigit() or len(lengths[0]) > 10:
                return self.reply(400)
            size = int(lengths[0])
            binary = route.startswith("result/")
            if size > (MAX_RAW if binary else 262144):
                return self.reply(413)
            try:
                if binary:
                    suffix = route.removeprefix("result/")
                    if not suffix.isascii() or not suffix.isdigit() or len(suffix) > 3:
                        return self.reply(404)
                    index = int(suffix)
                    if str(index) != suffix or index >= len(session.record["cases"]):
                        return self.reply(404)
                    values = self.headers.get_all("X-Origin-Metadata", [])
                    if len(values) != 1 or len(values[0]) > MAX_META:
                        return self.reply(400)
                    metadata = json.loads(unquote(values[0], errors="strict"))
                    if not isinstance(metadata, dict):
                        return self.reply(400)
                elif route not in {"environment", "final"}:
                    return self.reply(404)
                data = self.rfile.read(size)
                if len(data) != size:
                    return self.reply(400)
                with session.lock:
                    if binary:
                        item = session.record["cases"][index]
                        if item["observation"] is not None:
                            return self.reply(409)
                        if metadata.get("name") != item["name"] or metadata.get("profile") != item["profile"]:
                            return self.reply(400)
                        if metadata.get("final_observation") not in {"available", "unavailable", "not_started"}:
                            return self.reply(400)
                        if metadata.get("raw_bytes") is not None:
                            if metadata.get("raw_sha256") != digest(data) or metadata.get("raw_bytes") != str(size):
                                return self.reply(400)
                            path = session.output / "responses" / f"{index:03d}.json"
                            path.parent.mkdir(exist_ok=True)
                            path.write_bytes(data)
                            item["response"] = {"path": str(path), "sha256": digest(data), "bytes": str(size)}
                        elif size or metadata.get("raw_sha256") is not None or metadata.get("final_observation") != "unavailable":
                            return self.reply(400)
                        item["observation"] = metadata
                    else:
                        if session.record[route] is not None:
                            return self.reply(409)
                        value = json.loads(data)
                        if not isinstance(value, dict):
                            return self.reply(400)
                        if route == "final":
                            if value.get("completed") != len(session.record["cases"]) or any(item["observation"] is None for item in session.record["cases"]):
                                return self.reply(409)
                            session.record["status"] = "captured"
                        session.record[route] = value
                    session.save()
                return self.reply(200, b"retained")
            except (ValueError, UnicodeError, OSError):
                return self.reply(400)
    return Handler


def serve(specification, output, port=0):
    session = Session(specification, output)
    server = ThreadingHTTPServer(("127.0.0.1", port), handler_for(session))
    server.daemon_threads = True
    print(json.dumps({"url": session.configure(server.server_port),
                      "evidence": str(session.output / "observations.json")}), flush=True)
    try:
        server.serve_forever(poll_interval=0.2)
    finally:
        server.server_close()


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("cases", type=Path)
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--port", type=int, default=0)
    args = parser.parse_args()
    if not 0 <= args.port <= 65535:
        parser.error("port must be 0..65535")
    serve(json.loads(read_regular(confined_file(args.cases), 2 * 1_048_576)), args.out, args.port)
