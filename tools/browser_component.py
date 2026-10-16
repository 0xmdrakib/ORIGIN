"""Confined localhost component workbench; retain actual role requests/results.

This test server grants no guest filesystem/network authority. A compiler-built
production bundle is fixed before a browser session; manifests remain data.
"""
import argparse
from http.server import ThreadingHTTPServer
import json
from pathlib import Path
import re
from urllib.parse import unquote

from browser_wasm import (CSP, MAX_META, MAX_RAW, Session as BaseSession,
                          digest, handler_for, read_regular)
from verify import ROOT, source_manifest, manifest_digest, write_json

ASSETS = ("browser.html", "browser-main.mjs", "browser-worker.mjs",
          "browser-supervisor.mjs", "controller.mjs", "renderer.mjs",
          "inventory.css", "host.mjs", "codec.mjs", "binary.mjs",
          "baseline.mjs", "benchmark-main.mjs", "benchmark.html")
REQUEST_BYTES = 18 * 1_048_576
RETAINED_BYTES = 128 * 1_048_576
ATTEMPTS = 256
UI_BYTES = 16 * 1_048_576


def bounded_text(value, limit=128):
    return type(value) is str and 1 <= len(value) <= limit


def decimal(value):
    return type(value) is str and re.fullmatch(r"(?:0|[1-9][0-9]{0,19})", value) is not None


class Session(BaseSession):
    def _prepare(self, spec):
        if not isinstance(spec, dict) or spec.get("report_version") != "origin.component-browser-cases/1":
            raise ValueError("unsupported component browser specification")
        cases = spec.get("cases")
        timeout = spec.get("timeout_ms", 15000)
        if type(cases) is not list or not 1 <= len(cases) <= 256 or type(timeout) is not int or not 50 <= timeout <= 60000:
            raise ValueError("component case count/deadline invalid")
        self.record["report_version"] = "origin.component-browser-observations/1"
        self.record.pop("cases")
        self.record.update(attempts=[], ui=[], benchmark=None, retention={"attempts": str(ATTEMPTS),
            "request_bytes": str(REQUEST_BYTES), "response_bytes": str(MAX_RAW),
            "aggregate_bytes": str(RETAINED_BYTES), "ui_bytes": str(UI_BYTES)})
        self.retained_bytes = 0
        self.ui_bytes = 0
        for name in ASSETS:
            retained = self.retain(ROOT / "tools/component" / name, self.output / "assets/component" / name, 2 * 1_048_576)
            self.record["host_assets"]["component/" + name] = retained
            mime = "text/html; charset=utf-8" if name.endswith(".html") else "text/css; charset=utf-8" if name.endswith(".css") else "text/javascript; charset=utf-8"
            route = "" if name == "browser.html" else "benchmark.html" if name == "benchmark.html" else "assets/component/" + name
            self.routes[route] = (Path(retained["path"]), mime, retained["sha256"], int(retained["bytes"]))
        shared = self.retain(ROOT / "tools/wasm/binary.mjs", self.output / "assets/wasm/binary.mjs", 2 * 1_048_576)
        self.record["host_assets"]["wasm/binary.mjs"] = shared
        self.routes["assets/wasm/binary.mjs"] = (Path(shared["path"]), "text/javascript; charset=utf-8", shared["sha256"], int(shared["bytes"]))
        retained = {}
        for key, filename, limit, mime in [
            ("wasm", "program.wasm", 128 * 1_048_576, "application/wasm"),
            ("receipt", "receipt.json", 8 * 1_048_576, None),
            ("manifest", "manifest.json", 8 * 1_048_576, "application/json; charset=utf-8"),
            ("props", "props.json", REQUEST_BYTES, "application/json; charset=utf-8"),
        ]:
            retained[key] = self.retain(spec[key], self.output / "inputs" / filename, limit)
            if mime:
                self.routes[filename] = (Path(retained[key]["path"]), mime, retained[key]["sha256"], int(retained[key]["bytes"]))
        receipt = json.loads(read_regular(Path(retained["receipt"]["path"]), 8 * 1_048_576))
        if (receipt.get("receipt_version") != "origin.component-build/1"
                or receipt.get("target") != "wasm32-unknown-unknown"
                or receipt.get("classification") != "production"
                or receipt.get("product", {}).get("sha256") != retained["wasm"]["sha256"]
                or receipt.get("component_manifest", {}).get("sha256") != retained["manifest"]["sha256"]
                or receipt.get("source_manifest_sha256") != self.record["source_manifest_sha256"]):
            raise ValueError("component receipt does not bind the current production bundle")
        public = {"report_version": "origin.component-browser-bundle/1", "timeout_ms": timeout,
                  "profile": receipt["profile"], "cases": [],
                  "retention": self.record["retention"]}
        for key in ("wasm", "manifest", "props"):
            public[key + "_url"] = Path(retained[key]["path"]).name
            public[key + "_sha256"] = retained[key]["sha256"]
        if "benchmark" in spec:
            if not isinstance(spec["benchmark"], dict) or set(spec["benchmark"]) != {"receipt"}:
                raise ValueError("component comparison must supply one fixed receipt")
            benchmark_receipt = self.retain(spec["benchmark"]["receipt"], self.output / "inputs/benchmark-receipt.json", 8 * 1_048_576)
            comparison = json.loads(read_regular(Path(benchmark_receipt["path"]), 8 * 1_048_576))
            if (comparison.get("receipt_version") != "origin.component-benchmark-build/1"
                    or comparison.get("source_manifest_sha256") != self.record["source_manifest_sha256"]
                    or set(comparison.get("assets", {})) != {"svelte.mjs"}):
                raise ValueError("component comparison receipt/source/asset profile mismatch")
            expected = comparison["assets"]["svelte.mjs"]
            asset = self.retain(expected["path"], self.output / "inputs/benchmark/svelte.mjs", 8 * 1_048_576)
            if asset["sha256"] != expected["sha256"] or asset["bytes"] != expected["bytes"]:
                raise ValueError("component comparison asset changed")
            self.routes["benchmark/svelte.mjs"] = (Path(asset["path"]), "text/javascript; charset=utf-8", asset["sha256"], int(asset["bytes"]))
            retained["benchmark"] = {"receipt": benchmark_receipt, "asset": asset}
            public["benchmark"] = {"receipt_sha256": benchmark_receipt["sha256"], "svelte_url": "benchmark/svelte.mjs", "svelte_sha256": asset["sha256"]}
        names = set()
        for index, case in enumerate(cases):
            if not isinstance(case, dict) or not bounded_text(case.get("name")) or case["name"] in names:
                raise ValueError("component case name must be unique and bounded")
            if type(case.get("expected_status")) is not str or case["expected_status"] not in {"ok", "component_error", "invalid_request", "program_error", "backend_error"}:
                raise ValueError("unknown component expected status")
            if set(case) - {"name", "request", "expected_status", "expected_value", "expected_user_error"}:
                raise ValueError("unknown component browser case field")
            names.add(case["name"])
            request = self.retain(case["request"], self.output / "inputs/cases" / f"{index:03d}.json", REQUEST_BYTES)
            url = f"case/{index}/request.json"
            self.routes[url] = (Path(request["path"]), "application/json; charset=utf-8", request["sha256"], int(request["bytes"]))
            public["cases"].append({**{key: value for key, value in case.items() if key != "request"},
                                    "request_url": url, "request_sha256": request["sha256"]})
            retained.setdefault("cases", []).append({**case, "request": request})
        self.record["bundle"] = retained
        self.record["bundle_profile"] = receipt["profile"]
        path = self.output / "bundle.json"
        write_json(path, public)
        data = read_regular(path, 8 * 1_048_576)
        self.routes["bundle.json"] = (path, "application/json; charset=utf-8", digest(data), len(data))
        if manifest_digest(source_manifest(ROOT)) != self.record["source_manifest_sha256"]:
            raise ValueError("source changed while retaining component browser inputs")

    def record_request(self, index, metadata, data):
        if (index != len(self.record["attempts"]) or index >= ATTEMPTS
                or set(metadata) != {"name", "role", "generation", "worker_identity", "request_sha256", "request_bytes"}
                or not bounded_text(metadata["name"]) or type(metadata["role"]) is not str or metadata["role"] not in {"init", "update", "view"}
                or not decimal(metadata["generation"]) or not bounded_text(metadata["worker_identity"])
                or metadata["request_sha256"] != digest(data) or metadata["request_bytes"] != str(len(data))):
            raise ValueError("component attempt request identity/order invalid")
        if self.retained_bytes + len(data) > RETAINED_BYTES:
            raise ValueError("component session byte retention capacity exceeded")
        path = self.output / "attempts" / f"{index:03d}" / "request.bin"
        path.parent.mkdir(parents=True, exist_ok=False)
        path.write_bytes(data)
        self.retained_bytes += len(data)
        self.record["attempts"].append({"index": str(index), "request": {"path": str(path), "sha256": digest(data), "bytes": str(len(data))},
                                        "request_metadata": metadata, "response": None, "observation": None})

    def record_result(self, index, metadata, data):
        if index < 0 or index >= len(self.record["attempts"]):
            raise ValueError("component result has no admitted request")
        item = self.record["attempts"][index]
        required = {"name", "role", "generation", "worker_identity", "terminal", "reason", "phase", "guest_status",
                    "final_observation", "memory", "clock", "raw_sha256", "raw_bytes"}
        if set(metadata) != required or item["observation"] is not None:
            raise ValueError("component result shape/replay invalid")
        if any(metadata[key] != item["request_metadata"][key] for key in ("name", "role", "generation", "worker_identity")):
            raise ValueError("component result has foreign request/Worker identity")
        if (type(metadata["terminal"]) is not str
                or metadata["terminal"] not in {"completed", "unavailable", "cancelled", "terminated", "timeout", "rejected", "host_failure"}
                or metadata["guest_status"] is not None and (type(metadata["guest_status"]) is not str or metadata["guest_status"] not in {"0", "1", "2", "3"})):
            raise ValueError("component result terminal/status invalid")
        final = metadata["final_observation"]
        if type(final) is not str or final not in {"available", "unavailable", "not_started"}:
            raise ValueError("component final observation invalid")
        if final == "available" and (metadata["terminal"] != "completed" or metadata["guest_status"] not in {"0", "1", "3"}):
            raise ValueError("component result cannot claim a final execution")
        if final == "not_started" and (metadata["terminal"] != "completed" or metadata["guest_status"] not in {"2", "3"}):
            raise ValueError("component invalid request must retain actual guest rejection")
        if metadata["raw_bytes"] is None:
            if data or metadata["raw_sha256"] is not None or final != "unavailable":
                raise ValueError("component result invents a raw observation")
        else:
            if metadata["raw_bytes"] != str(len(data)) or metadata["raw_sha256"] != digest(data):
                raise ValueError("component raw response identity invalid")
            if self.retained_bytes + len(data) > RETAINED_BYTES:
                raise ValueError("component session byte retention capacity exceeded")
            path = self.output / "attempts" / f"{index:03d}" / "response.bin"
            path.write_bytes(data)
            self.retained_bytes += len(data)
            item["response"] = {"path": str(path), "sha256": digest(data), "bytes": str(len(data))}
        item["observation"] = metadata


def component_handler(session):
    class Handler(handler_for(session)):
        def do_POST(self):
            route = self.route()
            if (route is None or self.headers.get_all("Origin") != [session.origin]
                    or self.headers.get_all("X-Origin-Session") != [session.nonce]):
                return self.reply(403)
            lengths = self.headers.get_all("Content-Length", [])
            if (self.headers.get("Transfer-Encoding") is not None or len(lengths) != 1
                    or not lengths[0].isascii() or not lengths[0].isdigit() or len(lengths[0]) > 10):
                return self.reply(400)
            size = int(lengths[0])
            attempt = re.fullmatch(r"attempt/(0|[1-9][0-9]{0,2})/(request|result)", route)
            if attempt:
                limit = REQUEST_BYTES if attempt[2] == "request" else MAX_RAW
            elif route in {"environment", "ui", "benchmark", "final"}:
                limit = 262144
            else:
                return self.reply(404)
            if size > limit:
                return self.reply(413)
            try:
                metadata = None
                if attempt:
                    values = self.headers.get_all("X-Origin-Metadata", [])
                    if len(values) != 1 or len(values[0]) > MAX_META:
                        return self.reply(400)
                    metadata = json.loads(unquote(values[0], errors="strict"))
                    if not isinstance(metadata, dict):
                        return self.reply(400)
                data = self.rfile.read(size)
                if len(data) != size:
                    return self.reply(400)
                with session.lock:
                    if session.record["final"] is not None:
                        return self.reply(409)
                    if attempt:
                        action = session.record_request if attempt[2] == "request" else session.record_result
                        action(int(attempt[1]), metadata, data)
                    else:
                        value = json.loads(data)
                        if not isinstance(value, dict):
                            return self.reply(400)
                        if route == "benchmark":
                            if session.record["benchmark"] is not None:
                                return self.reply(409)
                            if "benchmark" not in session.record.get("bundle", {}):
                                return self.reply(404)
                            session.record["benchmark"] = value
                        elif route == "ui":
                            if len(session.record["ui"]) >= ATTEMPTS or session.ui_bytes + size > UI_BYTES:
                                return self.reply(413)
                            session.record["ui"].append(value)
                            session.ui_bytes += size
                        elif route == "final":
                            if (session.record["environment"] is None
                                    or any(item["observation"] is None for item in session.record["attempts"])
                                    or not session.record["attempts"] or value.get("status") != "captured"
                                    or type(value.get("attempts")) is not int or value["attempts"] != len(session.record["attempts"])
                                    or type(value.get("ui_records")) is not int or value["ui_records"] != len(session.record["ui"])):
                                return self.reply(409)
                            session.record["final"] = value
                            session.record["status"] = "captured"
                        else:
                            if session.record["environment"] is not None:
                                return self.reply(409)
                            session.record["environment"] = value
                    session.save()
                return self.reply(200, b"retained")
            except (ValueError, TypeError, KeyError, UnicodeError, OSError):
                return self.reply(400)
    return Handler


def serve(specification, output, port=0):
    session = Session(specification, output)
    server = ThreadingHTTPServer(("127.0.0.1", port), component_handler(session))
    server.daemon_threads = True
    print(json.dumps({"url": session.configure(server.server_port), "evidence": str(session.output / "observations.json")}), flush=True)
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
        parser.error("port must be0..65535")
    serve(json.loads(read_regular(args.cases, 8 * 1_048_576)), args.out, args.port)
