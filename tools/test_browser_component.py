"""Real loopback boundary regressions with synthetic transport-only payloads."""
import http.client
from http.server import ThreadingHTTPServer
import json
from pathlib import Path
import tempfile
import threading
import unittest
from unittest.mock import patch
from urllib.parse import quote, urlsplit

import browser_component as browser
from verify import ROOT


class FixtureSession(browser.Session):
    def _prepare(self, _spec):
        # Deliberately not a compiler/guest receipt or execution fixture.
        self.record.pop("cases")
        self.record.update(report_version="origin.component-browser-observations/1", attempts=[], ui=[], benchmark=None)
        self.retained_bytes = self.ui_bytes = 0
        path = self.output / "public.txt"
        path.write_bytes(b"synthetic safe asset")
        self.routes[""] = (path, "text/plain; charset=utf-8", browser.digest(path.read_bytes()), path.stat().st_size)


class BrowserComponentTests(unittest.TestCase):
    def setUp(self):
        (ROOT / "artifacts").mkdir(exist_ok=True)
        self.temporary = tempfile.TemporaryDirectory(prefix="component-http-", dir=ROOT / "artifacts")
        self.root = Path(self.temporary.name).resolve()
        assert self.root.is_relative_to(ROOT / "artifacts")
        self.session = FixtureSession({}, self.root / "capture")
        self.server = ThreadingHTTPServer(("127.0.0.1", 0), browser.component_handler(self.session))
        self.server.daemon_threads = True
        self.session.configure(self.server.server_port)
        self.thread = threading.Thread(target=self.server.serve_forever, daemon=True)
        self.thread.start()

    def tearDown(self):
        self.server.shutdown()
        self.thread.join(timeout=5)
        self.server.server_close()
        assert self.root.resolve().is_relative_to(ROOT / "artifacts")
        self.temporary.cleanup()

    def request(self, method, route, data=b"", metadata=None, headers=None):
        options = {"Origin": self.session.origin, "X-Origin-Session": self.session.nonce}
        if metadata is not None:
            options["X-Origin-Metadata"] = quote(json.dumps(metadata), safe="")
        options.update(headers or {})
        connection = http.client.HTTPConnection("127.0.0.1", self.server.server_port, timeout=5)
        try:
            connection.request(method, self.session.prefix + route, data, options)
            response = connection.getresponse()
            return response.status, dict(response.getheaders()), response.read()
        finally:
            connection.close()

    def admit(self):
        data = b'{"synthetic":"request"}'
        metadata = {"name": "case", "role": "init", "generation": "1", "worker_identity": "attempt-worker-1",
                    "request_sha256": browser.digest(data), "request_bytes": str(len(data))}
        self.assertEqual(self.request("POST", "attempt/0/request", data, metadata)[0], 200)
        return metadata

    def result(self, request, raw=b"{}"):
        return {**{key: request[key] for key in ("name", "role", "generation", "worker_identity")},
                "terminal": "completed", "reason": None, "phase": "done", "guest_status": "0",
                "final_observation": "available", "memory": None, "clock": None,
                "raw_sha256": browser.digest(raw), "raw_bytes": str(len(raw))}

    def test_scoped_host_origin_nonce_csp_and_allowlisted_assets(self):
        status, headers, body = self.request("GET", "")
        self.assertEqual((status, body), (200, b"synthetic safe asset"))
        self.assertEqual(headers["Content-Security-Policy"], browser.CSP)
        self.assertEqual(headers["X-Content-Type-Options"], "nosniff")
        self.assertEqual(self.request("GET", ".git/config")[0], 404)
        self.assertEqual(self.request("GET", "", headers={"Host": "evil.example"})[0], 404)
        for headers in [{"Origin": "https://evil.example"}, {"X-Origin-Session": "wrong"}]:
            self.assertEqual(self.request("POST", "environment", b"{}", headers=headers)[0], 403)
        self.assertEqual(self.request("POST", "environment", b"{}")[0], 200)
        self.assertEqual(self.request("POST", "environment", b"{}")[0], 409)

    def test_foreign_results_replay_and_finalization_cannot_advance_capture(self):
        request = self.admit()
        result = self.result(request)
        self.assertEqual(self.request("POST", "attempt/0/result", b"{}", {**result, "generation": "2"})[0], 400)
        self.assertEqual(self.request("POST", "attempt/0/result", b"wrong", result)[0], 400)
        final = b'{"status":"captured","attempts":1,"ui_records":0}'
        self.assertEqual(self.request("POST", "final", final)[0], 409)
        self.assertIsNone(self.session.record["attempts"][0]["observation"])
        self.assertEqual(self.request("POST", "attempt/0/result", b"{}", result)[0], 200)
        self.assertEqual(self.request("POST", "attempt/0/result", b"{}", result)[0], 400)
        self.assertEqual(self.request("POST", "final", b'{"status":"captured","attempts":2,"ui_records":0}')[0], 409)
        self.assertEqual(self.request("POST", "final", final)[0], 409)
        self.assertEqual(self.request("POST", "environment", b"{}")[0], 200)
        self.assertEqual(self.request("POST", "final", final)[0], 200)
        self.assertEqual(self.request("POST", "ui", b"{}")[0], 409)
        self.assertEqual(self.session.record["status"], "captured")

    def test_constructor_failure_has_no_fabricated_raw_or_final_execution(self):
        request = self.admit()
        result = {**self.result(request), "terminal": "host_failure", "reason": "constructor failed", "phase": "construct",
                  "guest_status": None, "raw_sha256": None, "raw_bytes": None, "final_observation": "unavailable"}
        self.assertEqual(self.request("POST", "attempt/0/result", b"", {**result, "final_observation": "available"})[0], 400)
        self.assertEqual(self.request("POST", "attempt/0/result", b"", result)[0], 200)
        self.assertIsNone(self.session.record["attempts"][0]["response"])

    def test_complete_backend_and_admission_status_three_are_retained(self):
        # Transport retains the report; the independent guest auditor validates its DTO.
        request = self.admit()
        result = {**self.result(request), "guest_status": "3"}
        self.assertEqual(self.request("POST", "attempt/0/result", b"{}", result)[0], 200)
        self.assertEqual(self.session.record["attempts"][0]["observation"]["final_observation"], "available")
        second = {**request, "worker_identity": "attempt-worker-2"}
        data = b'{"synthetic":"request"}'
        self.assertEqual(self.request("POST", "attempt/1/request", data, second)[0], 200)
        result = {**self.result(second), "guest_status": "3", "final_observation": "not_started"}
        self.assertEqual(self.request("POST", "attempt/1/result", b"{}", result)[0], 200)
        self.assertEqual(self.session.record["attempts"][1]["observation"]["final_observation"], "not_started")

    def test_benchmark_requires_allowlisted_bundle_and_is_one_shot(self):
        self.assertEqual(self.request("POST", "benchmark", b"{}")[0], 404)
        self.session.record["bundle"] = {"benchmark": {"synthetic": True}}
        self.assertEqual(self.request("POST", "benchmark", b'{"synthetic":true}')[0], 200)
        self.assertEqual(self.request("POST", "benchmark", b"{}")[0], 409)
        self.assertEqual(self.session.record["benchmark"], {"synthetic": True})

    def test_retention_and_malformed_metadata_fail_without_admitting_guest(self):
        data = b"a"
        meta = {"name": "case", "role": "init", "generation": "1", "worker_identity": "w",
                "request_sha256": browser.digest(data), "request_bytes": "1"}
        self.assertEqual(self.request("POST", "attempt/00/request", data, meta)[0], 404)
        self.assertEqual(self.request("POST", "attempt/1/request", data, meta)[0], 400)
        self.assertEqual(self.request("POST", "attempt/0/request", data, {**meta, "role": []})[0], 400)
        with patch.object(browser, "RETAINED_BYTES", 0):
            self.assertEqual(self.request("POST", "attempt/0/request", data, meta)[0], 400)
        self.assertEqual(self.session.record["attempts"], [])
        self.assertEqual(self.request("POST", "attempt/0/request", b"", meta, {"Content-Length": str(browser.REQUEST_BYTES + 1)})[0], 413)

    def test_retained_asset_growth_is_rejected_from_opened_regular_file(self):
        path = self.session.routes[""][0]
        path.write_bytes(path.read_bytes() + b"changed")
        self.assertEqual(self.request("GET", "")[0], 409)


if __name__ == "__main__":
    unittest.main()
