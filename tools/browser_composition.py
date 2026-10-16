"""Confined current-Source inventory/details browser with retained fixed inputs.

Consume a passed current composition report and its matching independent audit;
never execute receipt commands or browser-selected code, paths or descriptors.
The existing component handler owns Host/Origin/nonce, bounded regular-file GETs,
raw request/result retention and final settlement. Browser provenance is supplied
separately by an actual external driver, not invented by this server.
"""
import argparse
import copy
from http.server import ThreadingHTTPServer
import json
from pathlib import Path
import re

from audit_composition import CASE_NAMES, parent_behavior
from browser_component import Session as ComponentSession, component_handler
from browser_wasm import digest, read_regular, MAX_RAW
from demo_support import ARTIFACT_ROOT, package_version
from verify import ROOT, write_json, source_manifest, manifest_digest

FIXTURE = ROOT / "experiments/component/composition"
LOCAL_FILES = ("app.origin", "details.origin", "table.origin", "ui.origin")
COMPONENT_ASSETS = (
    "composition-browser.html", "composition-browser-main.mjs", "composition-browser.css",
    "browser-worker.mjs", "browser-supervisor.mjs", "controller.mjs", "renderer.mjs",
    "inventory.css", "host.mjs", "codec.mjs", "binary.mjs", "atomic-renderer.mjs",
    "composed-renderer.mjs", "tree-renderer.mjs", "pending-event-policy.mjs",
)
PROTOCOL_SOURCES = (
    "tools/browser_composition.py", "tools/browser_component.py", "tools/browser_wasm.py",
    "tools/verify.py", "tools/audit_composition.py", "tools/audit_component.py", "tools/demo_support.py",
)
SCOPE = (
    "Current-Source useful sixteen-row inventory/details browser. One typed parent "
    "checkpoint, two bounded synchronous panes and explicit parent Events; fixed "
    "current production release Wasm and all79 independently audited requests. "
    "Raw bytes precede adoption. Page/server self-observations are separate from "
    "actual external browser/keyboard/executable evidence. No guest IO, benchmark, "
    "new compiler wire, permanent UI/backend decision or complete accessibility, "
    "frontend, language or performance/security ranking claim."
)


def require(condition, message):
    if not condition:
        raise ValueError(message)


def decode(raw):
    def pairs(items):
        result = {}
        for key, value in items:
            require(key not in result, "duplicate composition browser JSON field")
            result[key] = value
        return result
    return json.loads(raw, object_pairs_hook=pairs,
                      parse_constant=lambda value: (_ for _ in ()).throw(ValueError("nonfinite JSON")))


def exact(left, right):
    return json.dumps(left, ensure_ascii=False, sort_keys=True, separators=(",", ":")) == json.dumps(right, ensure_ascii=False, sort_keys=True, separators=(",", ":"))


def deterministic(value):
    result = copy.deepcopy(value)
    del result["metrics"]["elapsed_ns"]
    return result


def file_record(path, maximum):
    path = Path(path).resolve(strict=True)
    require(path.is_relative_to(ROOT), "composition browser input must remain in workspace")
    raw = read_regular(path, maximum)
    return {"path": str(path), "sha256": digest(raw), "bytes": str(len(raw))}, raw


class CompositionSession(ComponentSession):
    def _prepare(self, specification):
        require(type(specification) is dict and set(specification) == {"report_version", "report", "audit", "timeout_ms"}
                and specification["report_version"] == "origin.composition-browser-input/1", "closed composition browser specification required")
        timeout = specification["timeout_ms"]
        require(type(timeout) is int and 50 <= timeout <= 60000, "bounded role deadline required")
        current = source_manifest(ROOT)
        source_sha, version = manifest_digest(current), package_version()
        require(source_sha == self.record["source_manifest_sha256"], "Source changed before browser preparation")
        inputs = {}

        def capture(path, maximum=8 * 1_048_576):
            item, raw = file_record(path, maximum)
            require(inputs.setdefault(item["path"], item) == item, "composition input changed during preparation")
            return item, raw

        def recorded(item, maximum=8 * 1_048_576):
            require(type(item) is dict and set(item) in ({"path", "sha256"}, {"path", "sha256", "bytes"})
                    and type(item["path"]) is str and Path(item["path"]).is_absolute()
                    and type(item["sha256"]) is str and re.fullmatch(r"[0-9a-f]{64}", item["sha256"]), "closed absolute file identity required")
            actual, raw = capture(item["path"], maximum)
            require(actual["sha256"] == item["sha256"]
                    and ("bytes" not in item or type(item["bytes"]) is str and actual["bytes"] == item["bytes"]), "recorded bytes/hash changed")
            return raw

        report_record, raw = capture(specification["report"], 16 * 1_048_576)
        report = decode(raw)
        require(report["report_version"] == "origin.composition-conformance/1" and report["status"] == "passed"
                and report["package_version"] == version and report["source_manifest"] == current
                and report["source_manifest_sha256"] == source_sha
                and (report["cases_passed"], report["profile_observations"], report["process_observations"], report["source_engine_observations"], report["direct_product_semantic_joins"]) == (79, 158, 316, 237, 316)
                and [row["name"] for row in report["cases"]] == list(CASE_NAMES), "complete passed current-Source composition report required")
        proof_record, raw = capture(specification["audit"], 8 * 1_048_576)
        proof = decode(raw)
        require(proof["report_version"] == "origin.composition-audit/1" and proof["status"] == "passed"
                and proof["package_version"] == version and proof["source_manifest_sha256"] == source_sha
                and (proof["build_receipts"], proof["cases"], proof["profile_observations"], proof["process_observations"], proof["source_engine_observations"], proof["direct_product_semantic_joins"], proof["public_samples"]) == (4, 79, 158, 316, 237, 316, 639),
                "matching passed independent current-Source audit required")
        recorded(proof["report"], 16 * 1_048_576)
        require(Path(proof["report"]["path"]).resolve() == Path(report_record["path"])
                and proof["report"]["sha256"] == report_record["sha256"], "independent audit must bind these exact report bytes")
        sources = report["source_contract"]["files"]
        require(type(sources) is dict and set(sources) == set(LOCAL_FILES), "exact four ordinary composition sources required")
        for name in LOCAL_FILES:
            require(Path(sources[name]["path"]).resolve() == FIXTURE / name
                    and sources[name]["sha256"] == current[(FIXTURE / name).relative_to(ROOT).as_posix()], "current ordinary entry source identity")
            recorded(sources[name], 1_048_576)
        require(recorded(report["source_contract"]["shared_table"], 1_048_576) == recorded(sources["table.origin"], 1_048_576), "unchanged shared inventory table")

        builds = {}
        require(type(report["builds"]) is list and len(report["builds"]) == 4, "four production receipts required")
        for identity in report["builds"]:
            receipt = decode(recorded(identity))
            key = receipt["profile"], receipt["target"]
            require(key in {(profile, target) for profile in ("debug", "release") for target in ("native", "wasm32-unknown-unknown")}
                    and key not in builds and receipt["receipt_version"] == "origin.component-build/1"
                    and receipt["classification"] == "production" and receipt["source_manifest"] == current
                    and receipt["source_manifest_sha256"] == source_sha
                    and receipt["compiler"]["version"] == "ORIGIN " + version + " (experimental)"
                    and Path(receipt["entry"]).resolve() == FIXTURE / "app.origin", "current-source production role bundle required")
            recorded(receipt["product"], 128 * 1_048_576)
            recorded(receipt["component_manifest"])
            entries = {Path(item["path"]).resolve(): item for item in receipt["entry_sources"]}
            require(len(receipt["entry_sources"]) == len(entries) == 4 and set(entries) == {FIXTURE / name for name in LOCAL_FILES}, "exact four build entry sources required")
            for name in LOCAL_FILES:
                require(recorded(entries[FIXTURE / name], 1_048_576) == recorded(sources[name], 1_048_576), "build/source contract entry bytes agree")
            builds[key] = identity, receipt
        wasm_identity, wasm_receipt = builds["release", "wasm32-unknown-unknown"]
        native_identity, native_receipt = builds["release", "native"]
        require(recorded(native_receipt["component_manifest"]) == recorded(wasm_receipt["component_manifest"]), "same release Native/Wasm typed manifest")
        props = decode(recorded(report["props"], 18 * 1_048_576))
        _, original_props_raw = capture(ROOT / "experiments/component/props.json", 1_048_576)
        require(Path(report["props"]["path"]).resolve() == FIXTURE / "props.json"
                and report["props"]["sha256"] == current["experiments/component/composition/props.json"]
                and exact(props, {"table": decode(original_props_raw)}) and len(props["table"]["items"]) == 16, "all unchanged sixteen inventory items required")
        browser_cases, joins = [], []
        for row in report["cases"]:
            packet = decode(recorded(row["request"], 18 * 1_048_576))
            require(type(packet) is dict and set(packet) == {"schema_version", "role", "arguments"}
                    and packet["schema_version"] == "origin.component-invoke/0.1" and packet["role"] in ("init", "update", "view")
                    and packet["role"] == row["role"] and type(packet["arguments"]) is list
                    and len(packet["arguments"]) == {"init": 1, "update": 3, "view": 2}[packet["role"]], "fixed current typed role request required")
            expected = parent_behavior(packet)
            prepared = decode(recorded(row["expected"], 4 * 1_048_576))
            require(expected["status"] in ("ok", "component_error")
                    and all(exact(prepared[key], expected[key]) for key in ("status", "value", "user_error")), "independent actual-input case semantics")
            release = [profile for profile in row["profiles"] if profile["profile"] == "release"]
            require(len(release) == 1 and release[0]["native_receipt"] == native_identity
                    and release[0]["wasm_receipt"] == wasm_identity, "same fixed release product observations")
            release = release[0]
            actuals = [decode(recorded(release[engine + "_result"], MAX_RAW)) for engine in ("native", "wasm")]
            require(all(actual["schema_version"] == "origin.component-result/0.1" and actual["role"] == packet["role"]
                        and actual["stage"] == "result_encoding" and all(exact(actual[key], expected[key]) for key in expected) for actual in actuals),
                    "actual release Native/Wasm cases agree with fixed semantics")
            require(exact(deterministic(actuals[0]), deterministic(actuals[1])), "complete release DTO parity except elapsed_ns")
            browser_cases.append({"name": row["name"], "request": row["request"]["path"], "expected_status": expected["status"], "expected_value": expected["value"], "expected_user_error": expected["user_error"]})
            joins.append({"name": row["name"], "label": row["name"].replace("-", " "), "prepared_expected": row["expected"], "native_result": release["native_result"], "wasm_result": release["wasm_result"]})

        # Delegate unchanged request/result/UI/final admission to the established
        # handler. Its default copies are retained but never exposed by this graph.
        super()._prepare({"report_version": "origin.component-browser-cases/1", "timeout_ms": timeout,
                          "wasm": wasm_receipt["product"]["path"], "receipt": wasm_identity["path"],
                          "manifest": wasm_receipt["component_manifest"]["path"], "props": report["props"]["path"], "cases": browser_cases})
        unused = dict(self.record["host_assets"])
        for key, retained in unused.items():
            relative = "tools/" + key
            identity, _ = capture(ROOT / relative, 2 * 1_048_576)
            require(identity["sha256"] == current[relative] == retained["sha256"]
                    and identity["bytes"] == retained["bytes"], "unused inherited asset copy binds exact current Source")
        keep = {"bundle.json", "program.wasm", "manifest.json", "props.json", *(f"case/{index}/request.json" for index in range(79))}
        self.routes = {key: value for key, value in self.routes.items() if key in keep}
        host_assets, host_sources = {}, []

        def retain_source(relative, *, served=False, route=None):
            identity, _ = capture(ROOT / relative, 2 * 1_048_576)
            require(identity["sha256"] == current[relative], "host source differs from current receipt snapshot")
            retained = self.retain(identity["path"], self.output / "source-host" / relative, 2 * 1_048_576)
            require(retained["sha256"] == identity["sha256"], "retained host bytes changed")
            host_sources.append({"role": "current_served_host" if served else "current_server_or_admission", "source": identity, "retained": retained, "served_route": route if served else None})
            if served:
                mime = "text/html; charset=utf-8" if relative.endswith(".html") else "text/css; charset=utf-8" if relative.endswith(".css") else "text/javascript; charset=utf-8"
                self.routes[route] = Path(retained["path"]), mime, retained["sha256"], int(retained["bytes"])
                host_assets[relative] = retained

        for name in COMPONENT_ASSETS:
            retain_source("tools/component/" + name, served=True, route="" if name == "composition-browser.html" else "assets/component/" + name)
        retain_source("tools/wasm/binary.mjs", served=True, route="assets/wasm/binary.mjs")
        for relative in PROTOCOL_SOURCES:
            retain_source(relative)
        public_path = self.output / "bundle.json"
        public = decode(read_regular(public_path, 8 * 1_048_576))
        public.update(report_version="origin.composition-browser-bundle/1", probe_scope=SCOPE)
        for case, join in zip(public["cases"], joins):
            case["label"] = join["label"]
        write_json(public_path, public)
        public_raw = read_regular(public_path, 8 * 1_048_576)
        public_record = {"path": str(public_path), "sha256": digest(public_raw), "bytes": str(len(public_raw))}
        self.routes["bundle.json"] = public_path, "application/json; charset=utf-8", digest(public_raw), len(public_raw)
        proof_copies = {"report": self.retain(report_record["path"], self.output / "source-inputs/composition-provenance.json", 16 * 1_048_576),
                        "audit": self.retain(proof_record["path"], self.output / "source-inputs/composition-audit.json", 8 * 1_048_576)}
        require(proof_copies["report"]["sha256"] == report_record["sha256"] and proof_copies["audit"]["sha256"] == proof_record["sha256"], "same passed report/audit proof bytes retained")
        self.record.update(report_version="origin.composition-browser-observations/1", scope=SCOPE, package_version=version,
            host_assets=host_assets, source_host_records=host_sources, unused_component_asset_copies=unused,
            composition_report=report_record, composition_audit=proof_record, retained_composition_proofs=proof_copies,
            native_receipt=native_identity, oracle_joins=joins, public_bundle=public_record,
            allowlisted_routes={route: {"mime": value[1], "asset": {"path": str(value[0]), "sha256": value[2], "bytes": str(value[3])}} for route, value in sorted(self.routes.items())},
            admitted_inputs=[inputs[path] for path in sorted(inputs)],
            browser_binary={"path": None, "sha256": None, "unavailable_reason": "server does not observe the browser executable; external driver records actual provenance separately"},
            launch_arguments={"value": None, "unavailable_reason": "server does not observe browser launch arguments; external driver records them separately"})
        require(source_manifest(ROOT) == current, "current Source changed while preparing browser session")
        for identity in inputs.values():
            actual, _ = file_record(identity["path"], 128 * 1_048_576)
            require(actual == identity, "admitted input changed while retaining browser graph")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--report", type=Path, default=ARTIFACT_ROOT / "composition-demo/provenance.json")
    parser.add_argument("--audit", type=Path, required=True, help="matching passed independent composition audit JSON")
    parser.add_argument("--out", type=Path, required=True, help="fresh output directory below workspace artifacts")
    parser.add_argument("--port", type=int, default=0)
    parser.add_argument("--timeout-ms", type=int, default=15000)
    args = parser.parse_args()
    require(0 <= args.port <= 65535, "bounded loopback port required")
    session = CompositionSession({"report_version": "origin.composition-browser-input/1", "report": str(args.report.resolve()),
                                  "audit": str(args.audit.resolve()), "timeout_ms": args.timeout_ms}, args.out)
    server = ThreadingHTTPServer(("127.0.0.1", args.port), component_handler(session))
    server.daemon_threads = True
    print(json.dumps({"url": session.configure(server.server_port), "evidence": str(session.output / "observations.json"), "report_version": "origin.composition-browser-observations/1"}), flush=True)
    try:
        server.serve_forever(poll_interval=0.2)
    finally:
        server.server_close()


if __name__ == "__main__":
    main()
