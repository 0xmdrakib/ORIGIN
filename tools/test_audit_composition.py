"""Application and hostile-evidence regressions; synthetic records are not proof."""
import copy
import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import audit_component as g
import audit_composition as a
from test_audit_component import result_fixture


def props():
    return {"table": json.loads((a.ROOT / "experiments/component/props.json").read_text(encoding="utf-8"))}


def specification():
    return json.loads((a.ROOT / "experiments/component/cases.json").read_text(encoding="utf-8"))


def source_descriptor():
    manifest, request, result = result_fixture()
    names = {"P": "app.origin#Props", "S": "app.origin#State", "E": "app.origin#Event", "V": "app.origin#View", "U": "table.origin#UiError"}
    for row in manifest["types"]:
        if row.get("runtime_name") in names:
            row["runtime_name"] = names[row["runtime_name"]]
    # Longer synthetic nominal names change logical input construction work.
    # Describe that fixture honestly; never relax the real evidence validator.
    admitted = g.audit_invoke(manifest, request)
    for field in ("admitted_nodes", "materialized_nodes", "input_value_work"):
        result["bridge"][field] = str(admitted[field])
    result["metrics"]["value_work"] = str(max(500, admitted["input_value_work"]))
    return manifest, request, result


class CompositionBusinessTests(unittest.TestCase):
    def test_independent_corpus_retains_full16_rows_and_exact79_order(self):
        corpus = a.independent_requests(props(), specification())
        self.assertEqual(tuple(corpus), a.CASE_NAMES)
        self.assertEqual(len(corpus), 79)
        self.assertEqual(len(corpus["seed-init"]["arguments"][0]["table"]["items"]), 16)
        self.assertEqual(corpus["seed-select-large-id"]["arguments"][2]["fields"]["event"]["fields"]["id"], "9007199254740993")
        self.assertEqual(len(corpus["table-reject-long-filter"]["arguments"][2]["fields"]["event"]["fields"]["query"]), 65)

    def test_reordered_or_dropped_specification_is_rejected(self):
        for mutate in (lambda s: s["transitions"].reverse(), lambda s: s["transitions"].pop(), lambda s: s["additional_cases"].pop()):
            supplied = specification()
            mutate(supplied)
            with self.assertRaises(g.AuditError):
                a.independent_requests(props(), supplied)

    def test_seed_state_chain_is_independent_and_immutable(self):
        supplied = props()
        original = copy.deepcopy(supplied)
        requests = a.independent_seed_requests(supplied)
        selected = a.parent_behavior(requests["select-large-id"])["value"]
        increased = a.parent_behavior(requests["details-increase"])["value"]
        self.assertEqual(selected["table"]["stocks"][0], "18")
        self.assertEqual(increased["table"]["stocks"][0], "19")
        self.assertEqual(increased["table"]["changed_id"], "9007199254740993")
        self.assertEqual(requests["view-increased"]["arguments"][1], increased)
        self.assertEqual(supplied, original)
        self.assertEqual(requests["view-initial"]["arguments"][1]["table"]["revision"], "0")

    def test_details_remains_selected_when_table_filters_it_out(self):
        supplied = props()
        state = {"table": a.initial_state(supplied["table"])}
        state["table"].update(selected_id="9007199254740993", query="বাংলা")
        view = a.parent_behavior(a.packet(supplied, "view", state))["value"]
        self.assertEqual([row["key"] for row in view["table"]["rows"]], ["105"])
        children = view["details"]["root"]["fields"]["children"]
        self.assertEqual(children[1]["fields"]["value"], "SKU 9007199254740993")
        self.assertEqual(children[3]["fields"]["event"], {"variant": "Decrease", "fields": {}})

    def test_details_bounds_and_no_selection_are_domain_errors(self):
        requests = a.independent_extra_requests(props())
        for name, field in (("details-decrease-zero", "stock"), ("details-increase-max", "stock"), ("no-selection-decrease", "id")):
            with self.subTest(name=name):
                result = a.parent_behavior(requests[name])
                self.assertEqual(result["status"], "component_error")
                self.assertEqual(result["user_error"]["fields"]["field"], field)
                self.assertIsNone(result["value"])

    def test_validation_order_precedes_detail_mapping_and_revision(self):
        supplied = props()
        state = {"table": a.initial_state(supplied["table"])}
        state["table"].update(revision=str(a.MAX_I64), stocks=[])
        invalid = copy.deepcopy(supplied)
        invalid["table"]["items"] = []
        for own_props, own_state, field in ((invalid, state, "props"), (supplied, state, "state")):
            result = a.parent_behavior(a.packet(own_props, "update", own_state, a.detail("Increase")))
            self.assertEqual(result["user_error"]["fields"]["field"], field)
        state["table"]["stocks"] = [item["initial_stock"] for item in supplied["table"]["items"]]
        result = a.parent_behavior(a.packet(supplied, "update", state, a.detail("Increase")))
        self.assertEqual(result["user_error"]["fields"]["field"], "revision")

    def test_unicode_scalar_limit_uses_characters_not_utf8_bytes(self):
        supplied = props()
        state = {"table": a.initial_state(supplied["table"])}
        for count, status in ((64, "ok"), (65, "component_error")):
            result = a.parent_behavior(a.packet(supplied, "update", state, a.enum("Table", event=a.enum("Filter", query="😀" * count))))
            self.assertEqual(result["status"], status)

    def test_sort_ties_stay_in_original_order_and_totals_ignore_filter(self):
        supplied = {"title": "T", "currency": "USD", "items": [
            {"id": str(identity), "title": title, "price_cents": "125", "initial_stock": "2", "low_threshold": "2"}
            for identity, title in ((3, "second"), (1, "first"), (2, "third"))]}
        state = a.initial_state(supplied)
        state["sort"] = a.enum("Stock")
        full = a.table_behavior("view", supplied, state)["value"]
        self.assertEqual([row["key"] for row in full["rows"]], ["3", "1", "2"])
        state["query"] = "first"
        filtered = a.table_behavior("view", supplied, state)["value"]
        self.assertEqual(filtered["shown_text"], "1 of 3")
        self.assertEqual((filtered["units_text"], filtered["total_text"], filtered["low_text"]), ("6", "7.50", "3"))

    def test_high_integer_money_and_hostile_text_are_exact_data(self):
        requests = a.independent_requests(props(), specification())
        large = a.parent_behavior(requests["table-large-value-view"])["value"]["table"]
        self.assertEqual((large["total_text"], large["units_text"]), ("160000000000000.00", "16000000"))
        hostile = a.parent_behavior(requests["view-selected-hostile-text"])["value"]
        self.assertEqual(hostile["details"]["root"]["fields"]["children"][0]["fields"]["value"], "Selected: <script>alert(2)</script>")


class CompositionDirectEvidenceTests(unittest.TestCase):
    def test_only_elapsed_is_excluded_from_direct_parity(self):
        manifest, request, native = result_fixture()
        guest = copy.deepcopy(native)
        guest["metrics"]["elapsed_ns"] = "999"
        expected = g.semantic(native)
        fixed, maximum = a.direct_result_join(manifest, request, native, guest, expected, 0)
        self.assertEqual(maximum, 1)
        self.assertNotIn("elapsed_ns", fixed["metrics"])
        for change in (lambda r: r["metrics"].update(steps="2"), lambda r: r["frames"].update(peak_slots="2"), lambda r: r["bridge"].update(encoded_nodes="3"), lambda r: r["io"].update(bytes_written="1"), lambda r: r["value"].update(n="2")):
            altered = copy.deepcopy(guest)
            change(altered)
            with self.subTest(altered=altered), self.assertRaises(g.AuditError):
                a.direct_result_join(manifest, request, native, altered, expected, 0)

    def test_forged_private_semantics_or_cross_profile_counters_rejected(self):
        manifest, request, native = result_fixture()
        forged = copy.deepcopy(g.semantic(native))
        forged["value"]["n"] = "9"
        with self.assertRaises(g.AuditError):
            a.direct_result_join(manifest, request, native, native, forged, 0)
        prior = g.deterministic(native)
        prior["metrics"]["steps"] = "2"
        with self.assertRaises(g.AuditError):
            a.direct_result_join(manifest, request, native, native, g.semantic(native), 0, previous=prior)

    def test_literal_worker_exit1_requires_complete_valid_settlement(self):
        observed = {"terminal": "completed", "reason": None, "phase": "done", "guest_status": "0", "generation": "1", "final_observation": "available", "probes": [],
                    "clock": {"kind": "node_hrtime_bigint", "calls": "2"},
                    "process": {"timeout_ms": "15000", "stdout_bytes": "0", "stderr_bytes": "0", "termination": "normal", "worker_exit_code": "1"}}
        self.assertEqual(a.normal_worker(observed, 0), "1")
        for mutate in (lambda r: r.update(terminal="unavailable"), lambda r: r.update(phase="running"), lambda r: r.update(reason="timeout"),
                       lambda r: r["process"].update(stderr_bytes="1"), lambda r: r["process"].update(worker_exit_code="2"), lambda r: r["clock"].update(calls="1")):
            altered = copy.deepcopy(observed)
            mutate(altered)
            with self.assertRaises(g.AuditError):
                a.normal_worker(altered, 0)

    def test_source_and_version_forgery_rejected_before_product_use(self):
        class Evidence:
            workspace = a.ROOT
        document = {"scope": "synthetic", "report_version": "origin.composition-conformance/1", "status": "passed", "source_manifest": {"Cargo.toml": "a" * 64}, "source_manifest_sha256": "0" * 64, "package_version": "0.31.0"}
        with patch.object(g, "source_manifest", return_value={"Cargo.toml": "b" * 64}), patch.object(g, "package_version", return_value="0.32.0"):
            with self.assertRaises(g.AuditError):
                a.current_binding(Evidence(), document)

    def test_missing_public_capture_and_record_hash_mismatch_rejected(self):
        with tempfile.TemporaryDirectory() as directory:
            workspace = Path(directory)
            output = workspace / "artifacts/composition-demo"
            output.mkdir(parents=True)
            evidence = g.Evidence(workspace, workspace / "artifacts")
            with self.assertRaises(g.AuditError):
                a.audit_public_samples(evidence, [], {}, output)
            path = output / "request.json"
            path.write_bytes(b"{}"); record = a.file_record(path)
            path.write_bytes(b"[]")
            with self.assertRaises(g.AuditError):
                evidence.file(record, "tampered actual request")


class CompositionSourceEvidenceTests(unittest.TestCase):
    def setUp(self):
        self.temporary = tempfile.TemporaryDirectory()
        self.addCleanup(self.temporary.cleanup)
        # Windows runner TEMP may use an 8.3 alias; evidence records and
        # production producers use resolved absolute paths.
        self.workspace = Path(self.temporary.name).resolve(strict=True)
        self.folder = self.workspace / "artifacts/case/source-oracle"
        self.folder.mkdir(parents=True)
        self.manifest, self.request, direct = source_descriptor()
        self.expected = g.semantic(direct)
        self.originals = {name: ("// synthetic original " + name + "\n").encode() for name in a.LOCAL_FILES}
        entry = self.folder / "app.origin"
        entry.write_bytes(self.originals["app.origin"] + a.expected_suffix(self.manifest, self.request).encode())
        copies = []
        for name in a.LOCAL_FILES[1:]:
            path = self.folder / name
            path.write_bytes(self.originals[name]); copies.append(a.file_record(path))
        self.compiler = self.workspace / "synthetic-origin.exe"
        self.value = {"entry": a.file_record(entry), "local_module_copies": copies,
                      "original_app_prefix": {"bytes": str(len(self.originals["app.origin"])), "sha256": a.hashlib.sha256(self.originals["app.origin"]).hexdigest()},
                      "engines": {}, "semantic": self.expected, "all_source_engines_match": True, "direct_compiled_semantics_match": True,
                      "wrapper_metrics_scope": "Includes argument construction and print transcript; compares only among Source engines, never direct component Core/bridge counters."}
        normalized = g.audit_result(self.manifest, self.request, direct)
        self.executed = {"schema_version": "origin.execution/0.17", "output": [a.TRANSCRIPT, "ok", "1", "end"], "io": normalized["io"], "metrics": normalized["metrics"]}
        self.executed["io"]["scoped_boundary"] = "directory_handles"
        self.frames = normalized["frames"]
        self.schema = json.loads((a.ROOT / "docs/schemas/execution.schema.json").read_text(encoding="utf-8"))
        self.write_engines()

    def write_engines(self, mutate=None):
        for engine, flags in (("ast", []), ("reference", ["--ir-reference"]), ("vm", ["--ir-vm"])):
            folder = self.folder / engine
            folder.mkdir(exist_ok=True)
            report = copy.deepcopy(self.executed)
            if engine == "vm":
                report["vm"] = copy.deepcopy(self.frames)
            if mutate is not None:
                mutate(engine, report)
            (folder / "stdout.bin").write_text(json.dumps(report), encoding="utf-8")
            (folder / "stderr.log").write_bytes(b"")
            process = {"command": [str(self.compiler), "project-run", str(self.folder / "app.origin"), *flags, "--explicit-io", "--metrics", "--json"],
                       "returncode": 0, "stdout": a.file_record(folder / "stdout.bin"), "stderr": a.file_record(folder / "stderr.log"), "wall_ns": "1", "capture_failure": None,
                       "scope": "bounded invocation bookkeeping, not a performance comparison"}
            (folder / "process.json").write_text(json.dumps(process), encoding="utf-8")
            self.value["engines"][engine] = process

    def audit(self):
        return a.source_oracle_evidence(g.Evidence(self.workspace, self.workspace / "artifacts"), self.value, self.manifest, self.request, self.expected,
                                        self.originals, self.compiler, self.folder, self.schema)

    def test_complete_typed_caller_and_numeric_triplet_are_admitted(self):
        self.assertEqual(self.audit(), 1)

    def test_precomputed_output_printer_or_changed_argument_is_rejected(self):
        entry = self.folder / "app.origin"
        original = entry.read_bytes()
        for old, new in ((b"print(value.n);", b"print(1);"), (b'x:"a"', b'x:"forged"')):
            self.assertIn(old, original)
            entry.write_bytes(original.replace(old, new, 1))
            self.value["entry"] = a.file_record(entry)
            with self.assertRaises(g.AuditError):
                self.audit()
        entry.write_bytes(original)

    def test_forged_transcript_trailing_tokens_or_wrong_result_rejected(self):
        for output in ([a.TRANSCRIPT, "ok", "2", "end"], [a.TRANSCRIPT, "ok", "1", "end", "extra"], [a.TRANSCRIPT, "ok"]):
            self.write_engines(lambda engine, report: report.update(output=output))
            with self.assertRaises(g.AuditError):
                self.audit()

    def test_source_counter_divergence_or_io_effect_not_hidden_by_semantics(self):
        def unequal(engine, report):
            if engine == "reference":
                report["metrics"]["steps"] = 2
        def physical_effect(engine, report):
            report["io"]["bytes_written"] = 1
        def fabricated_frame(engine, report):
            if engine == "vm":
                report["vm"]["peak_slots"] = 65537
        for mutate in (unequal, physical_effect, fabricated_frame):
            self.write_engines(mutate)
            with self.assertRaises(g.AuditError):
                self.audit()

    def test_changed_copied_module_or_recorded_command_rejected(self):
        path = self.folder / "details.origin"
        path.write_bytes(b"// different module\n")
        self.value["local_module_copies"][0] = a.file_record(path)
        with self.assertRaises(g.AuditError):
            self.audit()
        path.write_bytes(self.originals["details.origin"])
        self.value["local_module_copies"][0] = a.file_record(path)
        self.value["engines"]["ast"]["command"][1] = "run"
        with self.assertRaises(g.AuditError):
            self.audit()

    def test_literal_injection_is_a_single_preserved_text_token(self):
        literal = '"); print("injected"); // বাংলা 😀'
        token = a.literal(self.manifest, "1", literal)
        self.assertEqual(a.normalized_source_tokens(token), [("text", literal)])
        self.assertNotEqual(a.normalized_source_tokens('print("ok");'), a.normalized_source_tokens('print("ok");print("forged");'))


if __name__ == "__main__":
    unittest.main()
