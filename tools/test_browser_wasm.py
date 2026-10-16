"""Real HTTP failure-path tests for the confined evidence server, no guest execution."""
import hashlib
from http.client import HTTPConnection
from http.server import ThreadingHTTPServer
import json
from pathlib import Path
import tempfile
import threading
import unittest
from unittest.mock import patch
from urllib.parse import quote

from browser_wasm import ROOT, Session, handler_for, read_regular


class BrowserEvidenceTests(unittest.TestCase):
    def setUp(self):
        parent = ROOT / "artifacts/browser-server-tests"
        parent.mkdir(parents=True, exist_ok=True)
        self.temporary = tempfile.TemporaryDirectory(prefix="case-", dir=parent)
        self.folder = Path(self.temporary.name).resolve()
        self.addCleanup(self.cleanup)
        wasm = self.folder / "placeholder.wasm"
        wasm.write_bytes(b"not an executable; server transport fixture only")
        request = self.folder / "request.bin"
        request.write_bytes(b"{}")
        receipt = self.folder / "receipt.json"
        receipt.write_text(json.dumps({"wasm": {"sha256": hashlib.sha256(wasm.read_bytes()).hexdigest()},
                                       "profile": "debug", "classification": "production"}))
        specification = {"report_version": "origin.wasm-browser-cases/1", "cases": [{
            "name": "transport-fixture", "profile": "debug", "test_hooks": False,
            "wasm": str(wasm), "request": str(request), "receipt": str(receipt)}]}
        self.session = Session(specification, self.folder / "evidence")
        self.server = ThreadingHTTPServer(("127.0.0.1", 0), handler_for(self.session))
        self.server.daemon_threads = True
        self.url = self.session.configure(self.server.server_port)
        self.thread = threading.Thread(target=self.server.serve_forever, kwargs={"poll_interval": 0.01}, daemon=True)
        self.thread.start()
        self.addCleanup(self.close_server)

    def cleanup(self):
        parent = (ROOT / "artifacts/browser-server-tests").resolve()
        if not self.folder.is_relative_to(parent) or self.folder == parent:
            raise RuntimeError("test cleanup escaped owned directory")
        self.temporary.cleanup()

    def close_server(self):
        self.server.shutdown()
        self.server.server_close()
        self.thread.join(timeout=2)

    def call(self, method, route, body=None, extra=None, authorized=True):
        connection = HTTPConnection("127.0.0.1", self.server.server_port, timeout=3)
        headers = {}
        if authorized:
            headers.update({"Origin": self.session.origin, "X-Origin-Session": self.session.nonce})
        headers.update(extra or {})
        connection.request(method, self.session.prefix + route, body=body, headers=headers)
        response = connection.getresponse()
        result = response.status, response.read(), dict(response.getheaders())
        connection.close()
        return result

    def test_exact_assets_headers_and_route_confinement(self):
        status, data, headers = self.call("GET", "")
        self.assertEqual(status, 200)
        self.assertIn(b"Compiled Wasm observations", data)
        self.assertIn("'wasm-unsafe-eval'", headers["Content-Security-Policy"])
        self.assertNotIn("'unsafe-inline'", headers["Content-Security-Policy"])
        for route in ["../Cargo.toml", "%2e%2e/Cargo.toml", "assets/../../Cargo.toml", ".git/config", "cases.json?query=1"]:
            self.assertEqual(self.call("GET", route)[0], 404)
        self.assertEqual(self.call("GET", "", extra={"Host": "evil.invalid"})[0], 404)
        target = Path(self.session.routes["assets/browser-main.mjs"][0])
        target.write_bytes(target.read_bytes() + b"\n// modified\n")
        self.assertEqual(self.call("GET", "assets/browser-main.mjs")[0], 409)

    def test_posts_require_origin_nonce_and_single_use(self):
        self.assertEqual(self.call("POST", "environment", b"{}", authorized=False)[0], 403)
        self.assertEqual(self.call("POST", "environment", b"{}", extra={"Origin": "https://evil.invalid"})[0], 403)
        self.assertEqual(self.call("POST", "environment", b"{}", extra={"X-Origin-Session": "wrong"})[0], 403)
        self.assertEqual(self.call("POST", "environment", b"{}")[0], 200)
        self.assertEqual(self.call("POST", "environment", b"{}")[0], 409)
        self.assertEqual(self.call("POST", "final", b'{"completed":1}')[0], 409)
        self.assertIsNone(self.session.record["final"])

    def test_raw_hash_binding_terminal_retention_and_replay(self):
        data = b'{"transport":"forensic fixture"}'
        metadata = {"name": "transport-fixture", "profile": "debug", "final_observation": "unavailable",
                    "raw_bytes": str(len(data)), "raw_sha256": "0" * 64}
        header = lambda: {"X-Origin-Metadata": quote(json.dumps(metadata))}
        self.assertEqual(self.call("POST", "result/0", data, header())[0], 400)
        self.assertIsNone(self.session.record["cases"][0]["observation"])
        metadata["raw_sha256"] = hashlib.sha256(data).hexdigest()
        self.assertEqual(self.call("POST", "result/0", data, header())[0], 200)
        retained = self.session.record["cases"][0]["response"]
        self.assertEqual(Path(retained["path"]).read_bytes(), data)
        self.assertEqual(self.call("POST", "result/0", data, header())[0], 409)
        self.assertEqual(self.call("POST", "result/00", data, header())[0], 404)
        self.assertEqual(self.call("POST", "result/1", data, header())[0], 404)
        self.assertEqual(self.call("POST", "final", b'{"completed":1}')[0], 200)
        self.assertEqual(self.session.record["status"], "captured")

    def test_missing_final_observation_cannot_fabricate_raw_bytes(self):
        metadata = {"name": "transport-fixture", "profile": "debug", "final_observation": "unavailable",
                    "raw_bytes": None, "raw_sha256": None}
        headers = {"X-Origin-Metadata": quote(json.dumps(metadata))}
        self.assertEqual(self.call("POST", "result/0", b"phantom", headers)[0], 400)
        self.assertEqual(self.call("POST", "result/0", b"", headers)[0], 200)
        self.assertIsNone(self.session.record["cases"][0]["response"])

    def test_growth_after_opened_admission_is_bounded_and_rejected(self):
        path = self.folder / 'growing.bin'
        path.write_bytes(b'ab')
        stream = path.open('rb')
        original_read = stream.read
        requested = []

        class GrowingStream:
            def __enter__(self):
                return self

            def __exit__(self, *args):
                stream.close()

            def fileno(self):
                return stream.fileno()

            def read(self, count):
                requested.append(count)
                with path.open('ab') as append:
                    append.write(b'cdefgh')
                return original_read(count)

        # A real opened regular file grows after its fstat admission and before read.
        with patch('browser_wasm.os.fdopen', return_value=GrowingStream()), patch('browser_wasm.os.open', return_value=stream.fileno()):
            with self.assertRaisesRegex(ValueError, 'changed during bounded read'):
                read_regular(path, 4)
        self.assertEqual(requested, [5])


if __name__ == "__main__":
    unittest.main()
