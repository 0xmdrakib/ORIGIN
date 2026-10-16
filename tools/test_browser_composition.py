"""Current composition admission regressions; no TCP, compiler or guest execution.

Synthetic products/reports are transport fixtures, never production evidence.
The business oracle and Source snapshot/version are isolated; the real session,
file admission, inherited retention and closed route construction are exercised.
Actual Source semantics and independent report auditing have separate gates.
"""
from contextlib import ExitStack
import copy
import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import browser_component as component
import browser_composition as browser
import browser_wasm as transport
from verify import ROOT, manifest_digest


class Inputs:
    def __init__(self, root, item_count=16):
        self.root = root.resolve()
        self.fixture = self.root / "experiments/component/composition"
        self.data = self.root / "artifacts/admitted"
        self.counter = 0
        self.version = "0.32.0"
        paths = {"tools/component/" + name for name in (*component.ASSETS, *browser.COMPONENT_ASSETS)}
        paths.update(browser.PROTOCOL_SOURCES)
        paths.add("tools/wasm/binary.mjs")
        for relative in sorted(paths):
            self.put(self.root / relative, ("synthetic inert host asset: " + relative).encode())
        self.sources = {name: self.put(self.fixture / name, ("ordinary synthetic " + name).encode())
                        for name in browser.LOCAL_FILES}
        shared = self.put(self.root / "experiments/component/table.origin",
                          (self.fixture / "table.origin").read_bytes())
        props = {"items": [{"id": str(index)} for index in range(item_count)]}
        self.put_json(self.root / "experiments/component/props.json", props)
        self.props = self.put_json(self.fixture / "props.json", {"table": props})
        paths.update("experiments/component/composition/" + name for name in (*browser.LOCAL_FILES, "props.json"))
        paths.update(("experiments/component/table.origin", "experiments/component/props.json"))
        self.source_paths = tuple(sorted(paths))
        snapshot = self.snapshot(self.root)
        source_sha = manifest_digest(snapshot)
        typed_manifest = self.put_json(self.data / "typed-manifest.json", {"synthetic": "not executable"})
        self.receipts = []
        identities = []
        for profile in ("debug", "release"):
            for target in ("native", "wasm32-unknown-unknown"):
                folder = self.data / profile / target
                receipt = {"receipt_version": "origin.component-build/1", "profile": profile, "target": target,
                           "classification": "production", "source_manifest": snapshot,
                           "source_manifest_sha256": source_sha,
                           "compiler": {"version": "ORIGIN " + self.version + " (experimental)"},
                           "entry": str(self.fixture / "app.origin"),
                           "entry_sources": list(self.sources.values()),
                           "product": self.put(folder / "inert-product.bin", b"synthetic never-executed product"),
                           "component_manifest": typed_manifest}
                path = folder / "receipt.json"
                identities.append(self.put_json(path, receipt))
                self.receipts.append((path, receipt))
        self.expected = {"status": "ok", "value": {"synthetic": True}, "user_error": None}
        self.request_path = self.data / "request.json"
        request = self.put_json(self.request_path, {"schema_version": "origin.component-invoke/0.1",
                                                  "role": "init", "arguments": [{"table": props}]})
        expected = self.put_json(self.data / "expected.json", self.expected)
        results = {}
        for engine, elapsed in (("native", "1"), ("wasm", "2")):
            results[engine] = self.put_json(self.data / (engine + "-result.json"), {
                "schema_version": "origin.component-result/0.1", "role": "init", "stage": "result_encoding",
                **self.expected, "metrics": {"elapsed_ns": elapsed, "core_steps": "3"}})
        cases = [{"name": name, "role": "init", "request": request, "expected": expected,
                  "profiles": [{"profile": "release", "native_receipt": identities[2], "wasm_receipt": identities[3],
                                "native_result": results["native"], "wasm_result": results["wasm"]}]}
                 for name in browser.CASE_NAMES]
        self.report = {"report_version": "origin.composition-conformance/1", "status": "passed",
                       "package_version": self.version, "source_manifest": snapshot, "source_manifest_sha256": source_sha,
                       "cases_passed": 79, "profile_observations": 158, "process_observations": 316,
                       "source_engine_observations": 237, "direct_product_semantic_joins": 316,
                       "source_contract": {"files": self.sources, "shared_table": shared},
                       "builds": identities, "props": self.props, "cases": cases}
        self.proof = {"report_version": "origin.composition-audit/1", "status": "passed",
                      "package_version": self.version, "source_manifest_sha256": source_sha,
                      "build_receipts": 4, "cases": 79, "profile_observations": 158, "process_observations": 316,
                      "source_engine_observations": 237, "direct_product_semantic_joins": 316, "public_samples": 639}
        self.report_path, self.proof_path = self.data / "report.json", self.data / "audit.json"
        self.persist()

    def put(self, path, raw):
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(raw)
        return {"path": str(path), "sha256": browser.digest(raw), "bytes": str(len(raw))}

    def put_json(self, path, value):
        return self.put(path, (json.dumps(value, sort_keys=True, indent=2) + "\n").encode())

    def snapshot(self, _root):
        return {name: browser.digest((self.root / name).read_bytes()) for name in self.source_paths}

    def persist(self, bind=True):
        identity = self.put_json(self.report_path, self.report)
        if bind:
            self.proof["report"] = identity
        self.put_json(self.proof_path, self.proof)

    def change_receipt(self, index, change):
        path, receipt = self.receipts[index]
        change(receipt)
        self.report["builds"][index] = self.put_json(path, receipt)
        self.persist()

    def session(self, *, spec_change=None, output=None):
        self.counter += 1
        specification = {"report_version": "origin.composition-browser-input/1", "report": str(self.report_path),
                         "audit": str(self.proof_path), "timeout_ms": 15000}
        if spec_change:
            specification.update(spec_change)
        with ExitStack() as stack:
            for module in (browser, component, transport):
                stack.enter_context(patch.object(module, "ROOT", self.root))
                stack.enter_context(patch.object(module, "source_manifest", self.snapshot))
            stack.enter_context(patch.object(browser, "FIXTURE", self.fixture))
            stack.enter_context(patch.object(browser, "package_version", return_value=self.version))
            stack.enter_context(patch.object(browser, "parent_behavior", return_value=self.expected))
            return browser.CompositionSession(specification, output or self.root / "artifacts" / ("session-" + str(self.counter)))


class CompositionAdmission(unittest.TestCase):
    def setUp(self):
        self.temporary = tempfile.TemporaryDirectory(prefix="composition-admission-", dir=ROOT / "artifacts")
        self.addCleanup(self.temporary.cleanup)
        self.inputs = Inputs(Path(self.temporary.name) / "workspace")

    def test_fixed_graph_retains_current_bytes_and_all_requests_without_old_routes(self):
        session = self.inputs.session()
        routes = {"", "bundle.json", "program.wasm", "manifest.json", "props.json", "assets/wasm/binary.mjs"}
        routes.update("assets/component/" + name for name in browser.COMPONENT_ASSETS if not name.endswith(".html"))
        routes.update("case/" + str(index) + "/request.json" for index in range(79))
        self.assertEqual(set(session.routes), routes)
        self.assertEqual((len(session.record["host_assets"]), len(session.record["source_host_records"])), (16, 23))
        self.assertEqual(len(session.record["unused_component_asset_copies"]), 14)
        self.assertEqual(len(session.record["oracle_joins"]), 79)
        self.assertIsNone(session.record["benchmark"])
        self.assertIsNone(session.record["browser_binary"]["path"])
        self.assertIsNone(session.record["launch_arguments"]["value"])
        public = browser.decode(Path(session.record["public_bundle"]["path"]).read_bytes())
        self.assertEqual(public["report_version"], "origin.composition-browser-bundle/1")
        self.assertEqual([row["name"] for row in public["cases"]], list(browser.CASE_NAMES))
        for row in session.record["source_host_records"]:
            self.assertEqual(Path(row["source"]["path"]).read_bytes(), Path(row["retained"]["path"]).read_bytes())
        for key in ("report", "audit"):
            self.assertEqual(session.record["retained_composition_proofs"][key]["sha256"],
                             session.record["composition_" + key]["sha256"])

    def test_specification_rejects_extra_authority_and_boolean_deadline(self):
        for mutation in ({"action": "execute arbitrary code"}, {"timeout_ms": True}, {"timeout_ms": 60001}):
            with self.subTest(mutation=mutation), self.assertRaises(ValueError):
                self.inputs.session(spec_change=mutation)

    def test_independent_proof_requires_passed_current_snapshot_and_exact_report(self):
        original = copy.deepcopy(self.inputs.proof)
        for key, value in (("status", "failed"), ("source_manifest_sha256", "0" * 64), ("public_samples", 638)):
            self.inputs.proof = {**original, key: value}
            self.inputs.persist()
            with self.subTest(key=key), self.assertRaisesRegex(ValueError, "independent current-Source audit"):
                self.inputs.session()
        self.inputs.proof = original
        self.inputs.proof["report"] = self.inputs.put(self.inputs.data / "other-report.json", self.inputs.report_path.read_bytes())
        self.inputs.persist(bind=False)
        with self.assertRaisesRegex(ValueError, "these exact report bytes"):
            self.inputs.session()

    def test_full_current_report_rejects_missing_case_and_stale_source(self):
        original = copy.deepcopy(self.inputs.report)
        for mutate in (lambda report: report["cases"].pop(), lambda report: report.update(source_manifest_sha256="0" * 64)):
            self.inputs.report = copy.deepcopy(original)
            mutate(self.inputs.report)
            self.inputs.persist()
            with self.assertRaisesRegex(ValueError, "complete passed current-Source"):
                self.inputs.session()

    def test_exact_four_source_contract_and_receipt_entry_membership(self):
        sources = self.inputs.report["source_contract"]["files"]
        extra = sources["app.origin"]
        sources["hidden.origin"] = extra
        self.inputs.persist()
        with self.assertRaisesRegex(ValueError, "exact four ordinary"):
            self.inputs.session()
        del sources["hidden.origin"]
        self.inputs.change_receipt(0, lambda receipt: receipt["entry_sources"].append(receipt["entry_sources"][0]))
        with self.assertRaisesRegex(ValueError, "exact four build entry"):
            self.inputs.session()

    def test_instrumented_product_and_changed_product_bytes_are_rejected(self):
        self.inputs.change_receipt(0, lambda receipt: receipt.update(classification="instrumented"))
        with self.assertRaisesRegex(ValueError, "production role bundle"):
            self.inputs.session()
        self.inputs.change_receipt(0, lambda receipt: receipt.update(classification="production"))
        product = Path(self.inputs.receipts[0][1]["product"]["path"])
        product.write_bytes(product.read_bytes() + b"changed")
        with self.assertRaisesRegex(ValueError, "recorded bytes/hash changed"):
            self.inputs.session()

    def test_fifteen_items_cannot_replace_the_useful_sixteen_item_fixture(self):
        inputs = Inputs(Path(self.temporary.name) / "fifteen-items", item_count=15)
        with self.assertRaisesRegex(ValueError, "sixteen inventory items"):
            inputs.session()

    def test_wrong_role_arity_and_cross_engine_dto_difference_are_rejected(self):
        packet = browser.decode(self.inputs.request_path.read_bytes())
        self.inputs.report["cases"][0]["request"] = self.inputs.put_json(self.inputs.request_path, {**packet, "arguments": []})
        self.inputs.persist()
        with self.assertRaisesRegex(ValueError, "fixed current typed role"):
            self.inputs.session()
        request = self.inputs.put_json(self.inputs.request_path, packet)
        for row in self.inputs.report["cases"]:
            row["request"] = request
        result_path = self.inputs.data / "wasm-result.json"
        result = browser.decode(result_path.read_bytes())
        result["metrics"]["core_steps"] = "4"
        identity = self.inputs.put_json(result_path, result)
        for row in self.inputs.report["cases"]:
            row["profiles"][0]["wasm_result"] = identity
        self.inputs.persist()
        with self.assertRaisesRegex(ValueError, "complete release DTO parity"):
            self.inputs.session()

    def test_late_input_mutation_cannot_produce_a_prepared_graph(self):
        original = component.Session._prepare
        def mutate_after_retention(session, specification):
            original(session, specification)
            path = self.inputs.data / "native-result.json"
            path.write_bytes(path.read_bytes() + b" ")
        with patch.object(component.Session, "_prepare", mutate_after_retention):
            with self.assertRaisesRegex(ValueError, "admitted input changed"):
                self.inputs.session()

    def test_evidence_output_is_fresh_and_confined(self):
        for output in (self.inputs.root / "outside-artifacts", self.inputs.root / "artifacts"):
            with self.subTest(output=output), self.assertRaisesRegex(ValueError, "below workspace artifacts"):
                self.inputs.session(output=output)
        existing = self.inputs.root / "artifacts/existing"
        existing.mkdir()
        with self.assertRaises(FileExistsError):
            self.inputs.session(output=existing)


if __name__ == "__main__":
    unittest.main()
