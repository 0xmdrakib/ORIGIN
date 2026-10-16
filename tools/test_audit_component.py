"""Pure hostile-record regressions; synthetic IR is never execution evidence."""
import copy
import json
from pathlib import Path
import unittest
from unittest.mock import patch

from audit_component import (AuditError, BRIDGE, EFFECTS, FIXED_LIMITS, ROOT, audit_invoke,
                             audit_manifest, audit_result, artifact, benchmark_measurements, browser_control_url, build_evidence, decode_transcript, Evidence, final_observation,
                             inventory_semantics, json_bytes, oracle_source, typed_data)
from component_schema import documents
from test_audit_wasm import SyntheticBuild
from test_wasm_binary import module, name, section, unsigned, vector
from wasm_binary import Reader, validate_component_guest
from audit_wasm import js_inventory, source_manifest, runtime_manifest, manifest_sha


def fixture():
    standard = (ROOT / "compiler/stdlib/result.origin").read_text(encoding="utf-8")
    sources = [{"path": "component.origin", "text": "// synthetic fixture\n", "read_only": False},
               {"path": "std:result", "text": standard, "read_only": True}]
    result_symbol = "std:result#s" + str(standard.encode().index(b"enum Result") + len(b"enum "))
    primitives = [{"kind": "int"}, {"kind": "text"}]
    types = primitives + [{"kind": "nominal", "declaration": i, "arguments": []} for i in range(5)]
    types += [{"kind": "parameter", "parameter": 0}, {"kind": "parameter", "parameter": 1},
              {"kind": "nominal", "declaration": 5, "arguments": [3, 6]},
              {"kind": "nominal", "declaration": 5, "arguments": [5, 6]},
              {"kind": "function", "parameters": [2], "result": 9},
              {"kind": "function", "parameters": [2, 3, 4], "result": 9},
              {"kind": "function", "parameters": [2, 3], "result": 10}]
    declarations = []
    for i, (name, kind, fields, variants) in enumerate([
        ("P", "record", [0], []), ("S", "record", [1], []), ("E", "enum", [], [0]),
        ("V", "record", [3], []), ("U", "enum", [], [1]), ("std:result#Result", "enum", [], [2, 3])]):
        declarations.append({"symbol": result_symbol if i == 5 else "component.origin#d" + str(i),
                             "runtime_name": name, "kind": kind, "parameters": [0, 1] if i == 5 else [], "fields": fields, "variants": variants})
    ir = {"schema_version": "origin.ir/0.2", "context": "project", "entry": 0, "script": 0, "sources": sources,
          "types": types, "declarations": declarations,
          "fields": [{"name": name, "ty": ty} for name, ty in [("x", 1), ("n", 0), ("n", 0), ("x", 1), ("x", 1), ("value", 7), ("error", 8)]],
          "variants": [{"name": name, "fields": fields} for name, fields in [("Set", [2]), ("Bad", [4]), ("Ok", [5]), ("Err", [6])]],
          "functions": [], "nodes": [{"operation": {"kind": "block", "statements": []}}]}
    for index, role in enumerate(("script", "init", "update", "view")):
        ir["functions"].append({"kind": "script" if index == 0 else "named", "name": role, "symbol": "component.origin#" + role,
                                 "location": {"source": 0, "span": {"start": 0, "end": 0}}, "generic_parameters": [], "captures": [],
                                 "entry_only": False, "resource_finalizer": False, "signature": 10 + index,
                                 "body": 0, "nodes": {"start": 0, "end": 0}})
    def field(name, index):
        return {"name": name, "type_id": str(index)}
    def nominal(index, kind, declaration, name, **extra):
        return {"id": str(index), "kind": kind, "declaration": str(declaration), "arguments": [], "runtime_name": name, **extra}
    rows = [nominal(0, "record", 0, "P", fields=[field("x", 1)]), {"id": "1", "kind": "text"},
            nominal(2, "record", 1, "S", fields=[field("n", 8)]),
            nominal(3, "enum", 2, "E", variants=[{"name": "Set", "fields": [field("n", 8)]}]),
            nominal(4, "record", 3, "V", fields=[field("x", 1)]),
            nominal(5, "enum", 4, "U", variants=[{"name": "Bad", "fields": [field("x", 1)]}])]
    for index, value in ((6, 2), (7, 4)):
        outer = nominal(index, "enum", 5, "std:result#Result", variants=[{"name": "Ok", "fields": [field("value", value)]}, {"name": "Err", "fields": [field("error", 5)]}])
        outer["arguments"] = [str(value), "5"]
        rows.append(outer)
    rows.append({"id": "8", "kind": "int"})
    exports = [{"role": role, "function": str(index), "symbol": "component.origin#" + role, "path": "component.origin",
                "span": {"start": "0", "end": "0"}, "parameters": parameters, "result": result, "transitive_effects": []}
               for index, (role, parameters, result) in enumerate((("init", ["0"], "6"), ("update", ["0", "2", "3"], "6"), ("view", ["0", "2"], "7")), 1)]
    manifest = {"schema_version": "origin.component-manifest/0.1", "host_abi": "origin.component-host/1", "runtime_abi": "origin.native-runtime/2",
                "context": "project", "entry": "component.origin", "sources": sources,
                "models": dict(zip(("props", "state", "event", "view", "error"), ("0", "2", "3", "4", "5"))),
                "types": rows, "exports": exports,
                "limits": {"descriptor_nodes": "4096", "descriptor_work": "65536", "source_bytes": "33554432", **FIXED_LIMITS}}
    effects = {"schema_version": "origin.effects/0.8", "context": "project", "sources": {s["path"]: s["text"] for s in sources},
               "effect_universe": list(EFFECTS), "function_value_targets": [], "nodes": [
                   {"id": e["symbol"], "direct": [], "transitive": [], "calls": [], "indirect_calls": [], "sites": []} for e in exports]}
    request = {"schema_version": "origin.component-invoke/0.1", "role": "init", "arguments": [{"x": "a"}]}
    return manifest, ir, effects, request


def result_fixture():
    manifest, _, _, request = fixture()
    io = {"attempted_operations": "0", "bytes_read": "0", "bytes_written": "0", "unrecorded_limit_rejections": "0", "events": [],
          "policy": "explicit_authority", "scoped_boundary": "virtual_directories",
          "authority": {"attempted_operations": "0", "unrecorded_limit_rejections": "0", "revocations": "0", "events": []},
          "resources": {**dict.fromkeys(("live_handles", "peak_handles", "opened_handles", "closed_handles", "finished_writers", "failed_writers", "aborted_writers"), "0"), "events": []}}
    result = {"schema_version": "origin.component-result/0.1", "runtime_abi": "origin.native-runtime/2", "host_abi": "origin.component-host/1",
              "integer_encoding": "canonical_decimal_strings", "source_schema_version": None, "role": "init", "status": "ok", "stage": "result_encoding",
              "value": {"n": "1"}, "user_error": None, "path": None, "diagnostics": [], "error": None,
              "metrics": {"steps": "1", "value_work": "500", "peak_depth": "1", "named_calls": "1", "closure_calls": "0", "native_callbacks": "0", "elapsed_ns": "9"},
              "frames": {"live_slot_limit": "65536", "peak_slots": "1"}, "io": io,
              "bridge": {"admitted_nodes": "2", "materialized_nodes": "2", "encoded_nodes": "2", "invocations": "1", "input_value_work": "100"}}
    return manifest, request, result


class SyntheticComponentBuild(SyntheticBuild):
    def __init__(self, version="0.32.0"):
        super().__init__(version=version)
        manifest, ir, effects, _ = fixture()
        entry = self.workspace / "experiments/component/component.origin"
        self.write(entry, manifest["sources"][0]["text"])
        self.write(self.workspace / "compiler/stdlib/result.origin", manifest["sources"][1]["text"])
        value = self.value
        value.update(receipt_version="origin.component-build/1", target="wasm32-unknown-unknown", entry=str(entry), entry_sources=[self.record(entry)])
        emitted = {"schema_version": "origin.component/0.1", "host_abi": "origin.component-host/1", "runtime_abi": "origin.native-runtime/2",
                   "target": value["target"], "test_hooks": False, "rust_source": "synthetic Rust, never compiled", "manifest": manifest}
        value["emission"] = self.save("component-emission.json", emitted)
        value["component_manifest"] = self.save("component-manifest.json", manifest)
        value["source_graph"] = self.save("component-ir.json", ir)
        value["effects"] = self.save("component-effects.json", effects)
        cargo_path = Path(value["cargo_manifest"]["path"])
        self.write(cargo_path, cargo_path.read_text().replace("origin-wasm", "origin-component"))
        value["cargo_manifest"] = self.record(cargo_path)
        lock_path = Path(value["cargo_lock"]["path"])
        self.write(lock_path, lock_path.read_text().replace("origin-wasm", "origin-component"))
        value["cargo_lock"] = self.record(lock_path)
        value["environment"]["RUSTC_BOOTSTRAP"] = ""
        value["command"][value["command"].index("--target-dir") + 1] = str(self.workspace / "target/component-wasm")
        messages = [{"reason": "compiler-artifact", "manifest_path": str(cargo_path), "target": {"name": "origin_component", "crate_types": ["cdylib"]}, "filenames": [value["wasm"]["path"]]},
                    {"reason": "build-finished", "success": True}]
        value["cargo_stdout"] = self.save("component-cargo.stdout", ("\n".join(json.dumps(m) for m in messages) + "\n").encode())
        reader, binary = Reader(module()), bytearray()
        binary.extend(reader.take(8))
        while reader.remaining():
            identity, length = reader.byte(), reader.unsigned()
            payload = bytes(reader.take(length))
            if identity == 7:
                entries, changed = Reader(payload), []
                for _ in range(entries.unsigned()):
                    label, kind, index = entries.name(), entries.byte(), entries.unsigned()
                    changed.append(name(label.replace("origin_wasm_", "origin_component_", 1)) + bytes([kind]) + unsigned(index))
                payload = vector(changed)
            binary.extend(section(identity, payload))
        product_path = Path(value.pop("wasm")["path"])
        self.write(product_path, bytes(binary))
        value["product"] = {**self.record(product_path), "bytes": str(len(binary))}
        value["inventory"] = js_inventory(validate_component_guest(bytes(binary)))
        source, runtime = source_manifest(self.workspace), runtime_manifest(self.workspace)
        value.update(source_manifest=source, source_manifest_sha256=manifest_sha(source), runtime_manifest=runtime,
                     runtime_source_sha256=manifest_sha(runtime), workspace_lock_sha256=source["Cargo.lock"])

    def check(self, value):
        return build_evidence(Evidence(self.workspace, self.artifacts), self.save("component-receipt.json", value))


class ComponentAuditTests(unittest.TestCase):
    def reject(self, function, *args):
        with self.assertRaises(AuditError):
            function(*args)

    def test_nominal_model_and_canonical_result_rederived_from_ir(self):
        manifest, ir, effects, _ = fixture()
        self.assertIs(audit_manifest(manifest, ir, effects), manifest)
        for mutate in [lambda m, i: m["types"][2].update(runtime_name="P"),
                       lambda m, i: m["exports"][1]["parameters"].__setitem__(1, "0"),
                       lambda m, i: i["declarations"][5].update(symbol="component.origin#Result"),
                       lambda m, i: m["types"][6]["arguments"].__setitem__(0, "4"),
                       lambda m, i: m["sources"][0].update(text="changed"),
                       lambda m, i: m["exports"][0]["span"].update(end="1")]:
            a, b, e = copy.deepcopy((manifest, ir, effects))
            mutate(a, b)
            self.reject(audit_manifest, a, b, e)

    def test_hidden_variant_function_and_resource_rejected(self):
        manifest, ir, effects, _ = fixture()
        for replacement in ({"kind": "function", "parameters": [], "result": 0}, {"kind": "parameter", "parameter": 999}):
            altered = copy.deepcopy(ir)
            altered["types"][0] = replacement
            self.reject(audit_manifest, manifest, altered, effects)
        altered = copy.deepcopy(ir)
        altered["declarations"][4]["kind"] = "resource"
        self.reject(audit_manifest, manifest, altered, effects)

    def test_effect_closure_is_recomputed_even_if_summary_is_forged_empty(self):
        manifest, ir, effects, _ = fixture()
        helper = {"id": "helper", "direct": ["file_read"], "transitive": ["file_read"], "calls": [], "indirect_calls": [], "sites": [{"effect": "file_read"}]}
        effects["nodes"].append(helper)
        effects["nodes"][0]["calls"] = [{"target": "helper"}]
        self.reject(audit_manifest, manifest, ir, effects)
        effects["nodes"][0]["calls"] = []
        effects["nodes"][0]["indirect_calls"] = [{"binding": "cb"}]
        effects["function_value_targets"] = ["helper"]
        self.reject(audit_manifest, manifest, ir, effects)

    def test_ir_direct_host_call_cannot_disappear_from_effect_sites(self):
        manifest, ir, effects, _ = fixture()
        ir["nodes"].append({"operation": {"kind": "call", "target": {"kind": "intrinsic", "intrinsic": "print"}}})
        ir["functions"][1]["nodes"] = {"start": 1, "end": 2}
        self.reject(audit_manifest, manifest, ir, effects)

    def test_unused_host_function_value_is_distinct_from_reachable_callback(self):
        manifest, ir, effects, _ = fixture()
        helper = copy.deepcopy(ir["functions"][1])
        helper.update(name="helper", symbol="helper", nodes={"start": 1, "end": 2})
        ir["functions"].append(helper)
        ir["nodes"] += [{"operation": {"kind": "call", "target": {"kind": "intrinsic", "intrinsic": "io_read"}}},
                        {"operation": {"kind": "function_reference", "function": 4}}]
        ir["functions"][1]["nodes"] = {"start": 2, "end": 3}
        effects["nodes"].append({"id": "helper", "direct": ["file_read"], "transitive": ["file_read"], "sites": [{"effect": "file_read"}], "calls": [], "indirect_calls": []})
        effects["function_value_targets"] = ["helper"]
        self.assertIs(audit_manifest(manifest, ir, effects), manifest)
        ir["nodes"].append({"operation": {"kind": "call", "target": {"kind": "intrinsic", "intrinsic": "list_map"}}})
        ir["functions"][1]["nodes"]["end"] = 4
        self.reject(audit_manifest, manifest, ir, effects)

    def test_int64_uses_expected_type_and_never_guesses_numeric_text(self):
        manifest, _, _, _ = fixture()
        for value in (str(-(2**63)), str(2**63 - 1), str(2**53 + 1)):
            self.assertEqual(typed_data(manifest, "8", value)["weight"], 32)
        for value in (1, "01", "-0", "+1", str(2**63), str(-(2**63)-1), "1\n"):
            self.reject(typed_data, manifest, "8", value)
        self.assertEqual(typed_data(manifest, "1", "0001")["weight"], 36)

    def test_unicode_unknown_fields_variants_and_arity_are_strict(self):
        manifest, _, _, request = fixture()
        for value in ({"x": "a", "extra": None}, {"x": "\ud800"}, {"missing": "a"}):
            self.reject(typed_data, manifest, "0", value)
        for value in ({"variant": "Unknown", "fields": {}}, {"variant": "Set", "fields": {"n": "1"}, "type": "3"}):
            self.reject(typed_data, manifest, "3", value)
        request["arguments"].append({})
        self.reject(audit_invoke, manifest, request)

    def test_materialization_counts_and_work_are_not_root_weight_only(self):
        manifest, _, _, request = fixture()
        observed = audit_invoke(manifest, request)
        # Text a costs33, P{x:a} weighs67 and costs67: two nodes,100 work.
        self.assertEqual((observed["admitted_nodes"], observed["materialized_nodes"], observed["input_value_work"]), (2, 2, 100))
        manifest["types"][1] = {"id": "1", "kind": "unit"}
        request["arguments"] = [{"x": None}]
        self.assertEqual(audit_invoke(manifest, request)["input_value_work"], 66)

    def test_canonical_field_name_order_controls_partial_budget_prefix(self):
        manifest, _, _, _ = fixture()
        manifest["types"][0]["fields"] = [{"name": "z", "type_id": "1"}, {"name": "a", "type_id": "8"}]
        value = typed_data(manifest, "0", {"z": "ab", "a": "1"})
        self.assertEqual(value["constructors"][:2], [32, 34])
        self.assertEqual(value["work"], 32 + 34 + (32 + 1 + 1 + 32 + 1 + 34))

    def test_recursive_enum_typed_depth_and_wire_wrappers_are_distinct(self):
        manifest, _, _, _ = fixture()
        manifest["types"][3]["variants"] = [{"name": "End", "fields": []}, {"name": "Next", "fields": [{"name": "next", "type_id": "3"}]}]
        value = {"variant": "End", "fields": {}}
        for _ in range(63):
            value = {"variant": "Next", "fields": {"next": value}}
        raw = json.dumps(value).encode()
        self.assertEqual(typed_data(manifest, "3", json_bytes(raw, wire=True))["nodes"], 64)
        self.reject(typed_data, manifest, "3", {"variant": "Next", "fields": {"next": value}})

    def test_wire_node_guard_admits_enum_overhead_above_typed_node_limit(self):
        # 100000 language enum values require300000 JSON value nodes. The wire
        # guard must not reuse262144, while each array stays below65536.
        encoded = b'{"variant":"End","fields":{}}'
        array = b"[" + b",".join([encoded] * 50_000) + b"]"
        value = json_bytes(b"[" + array + b"," + array + b"]", wire=True)
        self.assertEqual([len(part) for part in value], [50_000, 50_000])

    def test_duplicate_numbers_nonfinite_surrogates_and_wire_depth_rejected(self):
        for raw in (b'{"a":null,"a":true}', b'{"a":1}', b'NaN', b'"\\ud800"', b'{} null', b'[' * 198 + b'null' + b']' * 198):
            with self.assertRaises(AuditError):
                json_bytes(raw, wire=True)
        self.reject(json_bytes, b'{"duration":1e999}')

    def test_typed_ok_and_err_have_exact_entry_ledgers(self):
        manifest, request, result = result_fixture()
        self.assertEqual(audit_result(manifest, request, result, 0)["value"], {"n": "1"})
        result.update(status="component_error", value=None, user_error={"variant": "Bad", "fields": {"x": "bad"}})
        self.assertEqual(audit_result(manifest, request, result, 1)["status"], "component_error")
        for field, value in (("input_value_work", "67"), ("encoded_nodes", "3"), ("invocations", "0"), ("admitted_nodes", "1")):
            bad = copy.deepcopy(result)
            bad["bridge"][field] = value
            self.reject(audit_result, manifest, request, bad, 1)

    def test_protocol_error_is_not_source_diagnostic_or_fake_zero_ledger(self):
        manifest, request, result = result_fixture()
        request["schema_version"] = "future"
        result.update(status="invalid_request", stage="admission", role=None, value=None, metrics=None, frames=None, io=None,
                      bridge=dict.fromkeys(BRIDGE, "0"), error={"kind": "admission", "message": "unsupported"})
        self.assertEqual(audit_result(manifest, request, result, 2)["status"], "invalid_request")
        valid = copy.deepcopy(request)
        valid["schema_version"] = "origin.component-invoke/0.1"
        self.reject(audit_result, manifest, valid, result, 2)
        result["metrics"] = {"steps": "0"}
        self.reject(audit_result, manifest, request, result, 2)

    def test_entry_invariant_can_fail_before_named_call_starts(self):
        manifest, request, result = result_fixture()
        result.update(status="backend_error", stage="invocation", value=None, error={"kind": "backend_invariant", "message": "invariant"})
        result["bridge"].update(encoded_nodes="0", invocations="0")
        result["metrics"].update(named_calls="0", value_work="100")
        self.assertEqual(audit_result(manifest, request, result, 3)["bridge"]["invocations"], "0")
        result["diagnostics"] = [{"code": "E0399"}]
        self.reject(audit_result, manifest, request, result, 3)

    def test_complete_backend_facts_and_precore_stack_failure_remain_distinct(self):
        manifest, request, result = result_fixture()
        result.update(status="backend_error", stage="invocation", value=None, error={"kind": "backend_invariant", "message": "invariant"})
        result["bridge"].update(encoded_nodes="0", invocations="0")
        result["metrics"].update(named_calls="0", value_work="100")
        self.assertEqual(final_observation(audit_result(manifest, request, result, 3)), "available")
        result.update(stage="admission", role=None, metrics=None, frames=None, io=None,
                      error={"kind": "runtime_stack", "message": "stack unavailable"}, bridge=dict.fromkeys(BRIDGE, "0"))
        self.assertEqual(final_observation(audit_result(manifest, request, result, 3)), "not_started")
        self.assertEqual(final_observation(None), "unavailable")
        result["metrics"] = {"steps": "0"}
        self.reject(audit_result, manifest, request, result, 3)

    def test_actual_io_and_json_number_mutations_rejected(self):
        manifest, request, result = result_fixture()
        for mutate in (lambda r: r["io"].update(bytes_read="1"), lambda r: r["metrics"].update(steps=1),
                       lambda r: r.update(virtual_io={}), lambda r: r.update(value={"n": "9223372036854775808"})):
            bad = copy.deepcopy(result)
            mutate(bad)
            self.reject(audit_result, manifest, request, bad, 0)

    def test_artifact_is_separate_family_and_fixed_bounded_target(self):
        manifest, _, _, _ = fixture()
        value = {"schema_version": "origin.component/0.1", "host_abi": "origin.component-host/1", "runtime_abi": "origin.native-runtime/2",
                 "target": "wasm32-unknown-unknown", "test_hooks": False, "rust_source": "// static", "manifest": manifest}
        self.assertIs(artifact(value), value)
        for key, replacement in (("target", "javascript"), ("schema_version", "origin.wasm/0.1"), ("test_hooks", True)):
            bad = copy.deepcopy(value)
            bad[key] = replacement
            self.reject(artifact, bad)

    def test_four_generated_contracts_are_exact_and_do_not_widen_old_wires(self):
        generated = documents()
        self.assertEqual(len(generated), 4)
        for name, document in generated.items():
            self.assertEqual(document, json.loads((ROOT / "docs/schemas" / name).read_text(encoding="utf-8")))
            self.assertTrue(document["$id"].endswith(":0.1"))
        self.assertEqual(json.loads((ROOT / "docs/schemas/execution.schema.json").read_text())["$id"], "urn:origin:execution:0.17")

    def test_actual_work_limit_preserves_successful_materialization_prefix(self):
        manifest, _, _, request = fixture()
        first = len(manifest["types"])
        manifest["types"][0]["fields"] = [{"name": "child", "type_id": str(first)}]
        for index in range(first, first + 62):
            manifest["types"].append({"id": str(index), "kind": "record", "declaration": "0", "arguments": [], "runtime_name": "P",
                                       "fields": [{"name": "child", "type_id": str(index + 1) if index < first + 61 else "1"}]})
        data = "x" * 1_048_576
        for _ in range(63):
            data = {"child": data}
        request["arguments"] = [data]
        observed = audit_invoke(manifest, request)
        self.assertEqual((observed["admitted_nodes"], observed["materialized_nodes"], observed["materialization_complete"]), (64, 63, False))
        self.assertLess(observed["input_value_work"], 64 * 1_048_576)

    def test_complete_synthetic_build_audit_never_runs_commands(self):
        synthetic = SyntheticComponentBuild()
        try:
            with patch("subprocess.run", side_effect=AssertionError("auditor executed a command")), patch("subprocess.Popen", side_effect=AssertionError("auditor started a process")):
                audited = synthetic.check(synthetic.value)
                self.assertEqual(audited["manifest"]["models"]["state"], "2")
                for mutate in (lambda r: r["environment"].update(RUSTC_BOOTSTRAP="1"),
                               lambda r: r.update(classification="instrumented"),
                               lambda r: r["toolchain"].update(target_files=[]),
                               lambda r: r["inventory"]["imports"][0].update(module="foreign"),
                               lambda r: r["product"].update(bytes="1")):
                    bad = copy.deepcopy(synthetic.value)
                    mutate(bad)
                    self.reject(synthetic.check, bad)
        finally:
            synthetic.close()

    def test_changed_checked_sidecar_and_source_identity_break_build_audit(self):
        synthetic = SyntheticComponentBuild()
        try:
            bad = copy.deepcopy(synthetic.value)
            sidecar = json.loads(Path(bad["component_manifest"]["path"]).read_text())
            sidecar["types"][2]["runtime_name"] = "other"
            bad["component_manifest"] = synthetic.save("mutated-sidecar.json", sidecar)
            self.reject(synthetic.check, bad)
            bad = copy.deepcopy(synthetic.value)
            bad["entry_sources"] = []
            self.reject(synthetic.check, bad)
        finally:
            synthetic.close()

    def test_package_lineage_accepts_named_history_and_rejects_unknown_future(self):
        for version in ("0.31.0", "0.32.0", "0.33.0"):
            synthetic = SyntheticComponentBuild(version=version)
            try:
                with self.subTest(version=version), patch("subprocess.run", side_effect=AssertionError("audit executed command")), patch("subprocess.Popen", side_effect=AssertionError("audit created process")):
                    if version == "0.33.0":
                        self.reject(synthetic.check, synthetic.value)
                    else:
                        self.assertEqual(synthetic.check(synthetic.value)["manifest"]["models"]["state"], "2")
            finally:
                synthetic.close()

    def test_ordinary_oracle_wrapper_quotes_input_and_decodes_expected_types(self):
        manifest, _, _, request = fixture()
        manifest["sources"][0]["path"] = "inventory.origin"
        request["arguments"] = [{"x": '\"); print(99); //\nবাংলা'}]
        wrapper = oracle_source(manifest, request)
        self.assertIn('match init(P(x:' + json.dumps(request["arguments"][0]["x"], ensure_ascii=True) + ')) {', wrapper)
        self.assertTrue(wrapper.startswith(manifest["sources"][0]["text"]))
        self.assertEqual(decode_transcript(manifest, "init", ["origin.component-oracle/2", "ok", "9007199254740993", "end"]),
                         {"status": "ok", "value": {"n": "9007199254740993"}, "user_error": None})
        self.reject(decode_transcript, manifest, "init", ["origin.component-oracle/2", "ok", "01", "end"])
        self.reject(decode_transcript, manifest, "init", ["origin.component-oracle/2", "ok", "1", "end", "injected"])

    def test_independent_inventory_oracle_retains_large_ids_and_integer_money(self):
        props = json.loads((ROOT / "experiments/component/props.json").read_text(encoding="utf-8"))
        request = {"role": "init", "arguments": [props]}
        state = inventory_semantics(request)["value"]
        updated = inventory_semantics({"role": "update", "arguments": [props, state, {"variant": "Adjust", "fields": {"id": "9007199254740993", "delta": "1"}}]})
        self.assertEqual(updated["value"]["stocks"][0], "19")
        self.assertEqual(updated["value"]["revision"], "1")
        for item in props["items"]:
            item.update(price_cents="1000000000", initial_stock="1000000")
        state = inventory_semantics({"role": "init", "arguments": [props]})["value"]
        view = inventory_semantics({"role": "view", "arguments": [props, state]})["value"]
        self.assertEqual(view["total_text"], "160000000000000.00")
        self.assertEqual(view["units_text"], "16000000")

    def test_browser_comparison_recomputes_raw_stats_without_timing_threshold(self):
        metrics = ("mount_commit_ms", "mount_next_frame_ms", "event_commit_ms", "event_next_frame_ms", "render_commit_ms", "render_next_frame_ms")
        canonical = ["origin", "plain_js", "svelte"]
        page = {"visibility_state": "visible", "has_focus": False}
        value = {"report_version": "origin.component-browser-benchmark/1", "status": "passed", "page_start": page, "page_end": page,
                 "scope": "four fresh Workers; evidence-retention HTTP; not paint or INP; Caches are uncontrolled; no universal ranking",
                 "configuration": {"warmups": 2, "samples": 9, "canonical_order": canonical, "rotation": "left by repetition modulo three", "comparison_motion_disabled": True},
                 "framework_receipt_sha256": "0" * 64, "local_uncompressed_asset_payloads": [], "repetitions": [], "violations": [], "role_attempts": 44}
        for index in range(11):
            order = canonical[index % 3:] + canonical[:index % 3]
            value["repetitions"].append({"index": index, "warmup": index < 2, "order": order, "page_start": page, "page_end": page, "engines": [
                {"engine": engine, "render_backend": "svelte_compiled_keyed_template" if engine == "svelte" else "shared_typed_dom_renderer",
                 **{metric: index + 1 for metric in metrics}, "typed_view_equal": True, "rendered_rows": "16", "page_start": page, "page_end": page} for engine in order]})
        summary = benchmark_measurements(value, 44)
        self.assertEqual(summary["stats"]["origin"]["mount_commit_ms"], {"samples": 9, "median_ms": 7, "mad_ms": 2, "min_ms": 3, "max_ms": 11})
        for mutate in (lambda v: v["repetitions"][2].update(warmup=True),
                       lambda v: v["repetitions"][2]["order"].reverse(),
                       lambda v: v["repetitions"][2]["engines"][0].update(typed_view_equal=False),
                       lambda v: v["repetitions"][2]["engines"][0].update(render_commit_ms=float("nan")),
                       lambda v: v["repetitions"][2]["engines"][0].update(render_commit_ms=10, render_next_frame_ms=1),
                       lambda v: v["repetitions"][2]["engines"][0]["page_start"].update(visibility_state="hidden"),
                       lambda v: v["page_end"].update(has_focus=1),
                       lambda v: v.update(role_attempts=4)):
            bad = copy.deepcopy(value)
            mutate(bad)
            self.reject(benchmark_measurements, bad, 44)

    def test_actual_control_url_is_exact_for_workbench_and_benchmark_profiles(self):
        report = {"loopback_origin": "http://127.0.0.1:1234", "benchmark": None}
        base = report["loopback_origin"] + "/s/" + "a" * 48 + "/"
        self.assertTrue(browser_control_url(report, base))
        self.assertFalse(browser_control_url(report, base + "benchmark.html"))
        report["benchmark"] = {}
        self.assertTrue(browser_control_url(report, base + "benchmark.html"))
        for wrong in (base, base + "benchmark.html?extra=1", base.replace("1234", "1235") + "benchmark.html", base + "../benchmark.html"):
            self.assertFalse(browser_control_url(report, wrong))


if __name__ == "__main__":
    unittest.main()
