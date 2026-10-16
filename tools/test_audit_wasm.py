"""Pure retained-data mutations; synthetic bytes are never execution evidence."""
import copy
import hashlib
import json
import os
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

from audit_performance import AuditError
from audit_wasm import (Evidence, ROOT, artifact, bounded_tree, build_evidence, check_oracle, clock_observation,
                        coverage_query, decimal, js_inventory, json_bytes, lifecycle_probes,
                        memory_observation, mutation_bytes, normalize_result, read_bounded, snapshot,
                        RUSTFLAGS, source_manifest, runtime_manifest, manifest_sha)
from test_wasm_binary import module
from wasm_binary import validate_guest
from wasm_schema import documents


def encoded(value):
    if type(value) is int:
        return str(value)
    if type(value) is dict:
        return {key: encoded(item) for key, item in value.items()}
    if type(value) is list:
        return [encoded(item) for item in value]
    return value


def good_result():
    io = {"scoped_boundary": "virtual_directories", "policy": "explicit_authority",
          "authority": {"attempted_operations": 0, "unrecorded_limit_rejections": 0, "revocations": 0, "events": []},
          "resources": {"live_handles": 0, "peak_handles": 0, "opened_handles": 0, "closed_handles": 0,
                        "finished_writers": 0, "failed_writers": 0, "aborted_writers": 0, "events": []},
          "attempted_operations": 0, "bytes_read": 0, "bytes_written": 0, "unrecorded_limit_rejections": 0, "events": []}
    return encoded({"schema_version": "origin.wasm-result/0.1", "host_abi": "origin.wasm-host/1",
                    "runtime_abi": "origin.native-runtime/2", "integer_encoding": "canonical_decimal_strings", "status": "ok",
                    "source_schema_version": "origin.execution/0.17", "error": None,
                    "frames": {"live_slot_limit": 65536, "peak_slots": 0}, "result": {"output": ["42"], "io": io,
                    "virtual_io": {"schema_version": "origin.virtual-io-result/0.1", "boundary": "virtual_directories",
                                   "durability": "memory_only", "directories": [], "files": []},
                    "metrics": {"steps": 3, "value_work": 103, "peak_depth": 4, "named_calls": 0,
                                "closure_calls": 0, "native_callbacks": 0, "elapsed_ns": 2}}})


class SyntheticBuild:
    def __init__(self, version="0.32.0"):
        self.temporary = tempfile.TemporaryDirectory(dir=ROOT / "artifacts")
        self.workspace = Path(self.temporary.name)
        self.artifacts = self.workspace / "artifacts"
        self.artifacts.mkdir()
        self.folder = self.artifacts / "guest"
        self.folder.mkdir()
        self.write(self.workspace / "Cargo.toml", '[package]\nname="origin-lang"\nversion="' + version + '"\n')
        self.write(self.workspace / "Cargo.lock", 'version=4\n[[package]]\nname="origin-lang"\nversion="' + version + '"\n')
        entry = self.workspace / "experiments/wasm/smoke.origin"
        self.write(entry, "print(42);\n")
        self.value = {"receipt_version": "origin.wasm-build/1", "entry": str(entry), "entry_sources": [self.record(entry)],
                      "profile": "debug", "classification": "production"}
        compiler = self.folder / "compiler"
        self.write(compiler, "synthetic never-executed compiler bytes")
        self.value["compiler"] = {**self.record(compiler), "version": "ORIGIN " + version + " (experimental)"}
        artifact_value = {"schema_version": "origin.wasm/0.1", "runtime_abi": "origin.native-runtime/2", "host_abi": "origin.wasm-host/1",
                          "target": "wasm32-unknown-unknown", "test_hooks": False, "rust_source": "synthetic Rust, never compiled",
                          "limits": {"source_bytes": "33554432", "request_bytes": "18874368", "response_bytes": "67108864",
                                     "stack_bytes": "16777216", "max_memory_bytes": "536870912"}}
        self.value["emission"] = self.save("emission.json", artifact_value)
        self.value["source_graph"] = self.save("graph.json", {"schema_version": "origin.ir/0.2", "context": "project",
                    "sources": [{"path": "smoke.origin", "text": "print(42);\n"}], "nodes": []})
        generated = self.folder / "build/src/lib.rs"
        self.write(generated, artifact_value["rust_source"])
        self.value["generated_source"] = self.record(generated)
        manifest = self.folder / "build/Cargo.toml"
        self.write(manifest, '[package]\nname="origin-wasm"\nversion="0.0.0"\nedition="2024"\npublish=false\n'
                   '[lib]\ncrate-type=["cdylib"]\n[dependencies]\norigin-lang={path=' + json.dumps(str(self.workspace))
                   + ',default-features=false}\n[profile.dev]\npanic="abort"\n[profile.release]\npanic="abort"\n[workspace]\n')
        self.value["cargo_manifest"] = self.record(manifest)
        lock = self.folder / "build/Cargo.lock"
        self.write(lock, (self.workspace / "Cargo.lock").read_text() + '[[package]]\nname="origin-wasm"\nversion="0.0.0"\ndependencies=["origin-lang"]\n')
        self.value["cargo_lock"] = self.record(lock)
        sysroot = self.folder / "sysroot"
        tools = {}
        for name, relative in [("rustc", "bin/rustc"), ("cargo", "bin/cargo"), ("rust_lld", "lib/rustlib/x86-test/bin/rust-lld")]:
            path = sysroot / relative; self.write(path, "synthetic " + name); tools[name] = self.record(path)
        target = sysroot / "lib/rustlib/wasm32-unknown-unknown/lib"
        self.write(target / "std.rlib", "synthetic target library")
        tools.update(rustc_version_verbose="rustc synthetic\nhost: x86-test", sysroot=str(sysroot), target_libdir=str(target),
                     target_files=[self.record(target / "std.rlib")])
        self.value["toolchain"] = tools
        node = self.folder / "node"; self.write(node, "synthetic Node")
        self.value["node"] = {**self.record(node), "version": "v24.14.1"}
        self.value["environment"] = {"RUSTC": tools["rustc"]["path"], "RUSTFLAGS": RUSTFLAGS,
                                     "CARGO_INCREMENTAL": "0", "RUSTC_WRAPPER": "", "RUSTC_WORKSPACE_WRAPPER": ""}
        self.value["command"] = [tools["cargo"]["path"], "build", "--offline", "--locked", "--manifest-path", str(manifest),
                    "--target", "wasm32-unknown-unknown", "--target-dir", str(self.workspace / "target/wasm"), "--message-format=json"]
        self.value["lock_preparation"] = {"command": [tools["cargo"]["path"], "generate-lockfile", "--offline", "--manifest-path", str(manifest)],
                    "stdout": self.save("lock.stdout", b""), "stderr": self.save("lock.stderr", b"synthetic\n")}
        self.value["cargo_stdout"] = self.save("cargo.stdout", (json.dumps({"reason": "compiler-artifact", "manifest_path": str(manifest),
                    "target": {"name": "origin_wasm", "crate_types": ["cdylib"]}, "filenames": [str(self.folder / "program.wasm")]})
                    + '\n{"reason":"build-finished","success":true}\n').encode())
        self.value["cargo_stderr"] = self.save("cargo.stderr", b"")
        self.value["build_wall_ns"] = "1"
        wasm = self.folder / "program.wasm"; self.write(wasm, module())
        self.value["wasm"] = {**self.record(wasm), "bytes": str(wasm.stat().st_size)}
        self.value["inventory"] = js_inventory(validate_guest(module()))
        manifest = source_manifest(self.workspace); runtime = runtime_manifest(self.workspace)
        self.value.update(source_manifest=manifest, source_manifest_sha256=manifest_sha(manifest), runtime_manifest=runtime,
                          runtime_source_sha256=manifest_sha(runtime), workspace_lock_sha256=manifest["Cargo.lock"])

    def write(self, path, value):
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(value.encode("utf-8") if isinstance(value, str) else value)

    def record(self, path):
        return {"path": str(path), "sha256": hashlib.sha256(path.read_bytes()).hexdigest()}

    def save(self, name, value):
        path = self.folder / name
        self.write(path, value if isinstance(value, bytes) else json.dumps(value))
        return self.record(path)

    def check(self, value):
        receipt = self.save("receipt.json", value)
        return build_evidence(Evidence(self.workspace, self.artifacts), receipt)

    def close(self):
        self.temporary.cleanup()


class WasmAuditTests(unittest.TestCase):
    def test_exact_integer_encoding_and_text_preservation(self):
        value = good_result()
        value["result"]["output"] = ["9007199254740993", "9223372036854775807", "-9223372036854775808", "001"]
        original = copy.deepcopy(value)
        with patch("subprocess.run", side_effect=AssertionError("auditor executed command")), \
                patch("subprocess.Popen", side_effect=AssertionError("auditor created process")):
            normalized = normalize_result(value)
        self.assertEqual(value, original)
        self.assertEqual(normalized["output"], original["result"]["output"])
        self.assertIs(type(normalized["metrics"]["steps"]), int)
        self.assertEqual(decimal(str(2**64 - 1), "u64"), 2**64 - 1)
        self.assertEqual(decimal(str(-(2**63)), "i64", 2**63 - 1, -(2**63)), -(2**63))
        for bad in [0, True, 1.0, "00", "01", "+1", "-0", "1e1", "1\n", "١", str(2**64), "9" * 10000]:
            with self.subTest(bad=str(bad)[:30]), self.assertRaises(AuditError):
                decimal(bad, "mutation")

    def test_numeric_aliases_unknown_fields_and_bounds_fail(self):
        mutations = [lambda v: v["result"]["metrics"].update(steps=3),
                     lambda v: v["result"]["metrics"].update(steps=True),
                     lambda v: v["result"]["metrics"].update(steps="10001"),
                     lambda v: v["result"]["io"].update(scoped_boundary="directory_handles"),
                     lambda v: v["result"]["io"]["resources"].update(live_handles="1"),
                     lambda v: v["frames"].update(peak_slots="65537"),
                     lambda v: v["frames"].update(extra="0"),
                     lambda v: v.update(extra=None), lambda v: v.update(source_schema_version="origin.execution/0.16"),
                     lambda v: v["result"].update(schema_version="origin.execution/0.17")]
        for mutate in mutations:
            value = good_result(); mutate(value)
            with self.subTest(mutation=mutations.index(mutate)), self.assertRaises(AuditError):
                normalize_result(value)

    def test_configuration_and_transport_never_fabricate_observations(self):
        for status, kind in [("configuration_error", "configuration"), ("transport_error", "response_capacity")]:
            value = good_result()
            value.update(status=status, source_schema_version=None, result=None, frames=None,
                         error={"kind": kind, "message": "final observation is unavailable; effects may have occurred"})
            self.assertIsNone(normalize_result(value))
            for mutate in [lambda v: v.update(result={}), lambda v: v.update(frames={}),
                           lambda v: v["error"].update(kind="invented"), lambda v: v["error"].update(message="x" * 513)]:
                wrong = copy.deepcopy(value); mutate(wrong)
                with self.assertRaises(AuditError):
                    normalize_result(wrong)

    def test_finished_snapshot_above_seed_cap_is_legal(self):
        value = good_result()["result"]["virtual_io"]
        value["files"] = [{"path": "a.bin", "bytes_hex": "00" * (1_048_576 + 1)}]
        snapshot(value)
        value["files"][0]["bytes_hex"] = "00" * (8 * 1_048_576)
        snapshot(value)
        value["files"][0]["bytes_hex"] += "00"
        with self.assertRaises(AuditError):
            snapshot(value)

    def test_snapshot_hex_aliases_order_parents_and_storage(self):
        for path in ["../a", "a//b", "a\\b", "NUL.txt", "a.", "a ", "CONIN$", "a/../b", "a" * 256]:
            value = good_result()["result"]["virtual_io"]
            value["files"] = [{"path": path, "bytes_hex": "00"}]
            with self.subTest(path=path[:25]), self.assertRaises(AuditError):
                snapshot(value)
        for change in [lambda v: v.update(directories=["b", "a"]),
                       lambda v: v.update(directories=["a", "a"]),
                       lambda v: v.update(files=[{"path": "a/b", "bytes_hex": "00"}]),
                       lambda v: v.update(files=[{"path": "a", "bytes_hex": "FF"}]),
                       lambda v: v.update(files=[{"path": "a", "bytes_hex": "00\n"}]),
                       lambda v: v.update(files=[{"path": "a", "bytes_hex": "0"}])]:
            value = good_result()["result"]["virtual_io"]; change(value)
            with self.assertRaises(AuditError):
                snapshot(value)

    def test_binary_inventory_projection_and_mutations(self):
        value = js_inventory(validate_guest(module()))
        self.assertEqual(value["memories"], [{"minimum": "257", "maximum": "8192", "shared": False, "memory64": False}])
        self.assertEqual(value["imports"][0]["results"], ["i64"])
        self.assertEqual(value["data_segments"], [{"memory": "0", "offset": "16777216", "bytes": "16"}])
        self.assertEqual(value["defined_functions"], "6")

    def test_request_artifact_limits_and_target_are_exact(self):
        value = {"schema_version": "origin.wasm/0.1", "runtime_abi": "origin.native-runtime/2", "host_abi": "origin.wasm-host/1",
                 "target": "wasm32-unknown-unknown", "test_hooks": False, "rust_source": "🧪",
                 "limits": {"source_bytes": "4", "request_bytes": "18874368", "response_bytes": "67108864",
                            "stack_bytes": "16777216", "max_memory_bytes": "536870912"}}
        artifact(value)
        for change in [lambda v: v["limits"].update(source_bytes="3"), lambda v: v.update(test_hooks=0),
                       lambda v: v["limits"].update(stack_bytes="16777215"), lambda v: v.update(target="wasm32-wasip1")]:
            wrong = copy.deepcopy(value); change(wrong)
            with self.assertRaises(AuditError):
                artifact(wrong)

    def test_json_duplicate_numbers_depth_and_capacity(self):
        for raw in [b'{"x":0,"x":1}', b'{"x":NaN}', b'{"x":Infinity}']:
            with self.assertRaises(AuditError):
                json_bytes(raw)
        for number in [1, 1.0]:
            with self.assertRaises(AuditError):
                bounded_tree({"x": number}, no_numbers=True)
        nested = None
        for _ in range(130):
            nested = [nested]
        with self.assertRaises(AuditError):
            bounded_tree(nested)

    def test_opened_reads_hashes_and_changed_evidence(self):
        with tempfile.TemporaryDirectory(dir=ROOT / "artifacts") as temporary:
            workspace = Path(temporary); artifacts = workspace / "artifacts"; artifacts.mkdir()
            path = artifacts / "data.json"; path.write_bytes(b'{"x":"1"}')
            record = {"path": str(path), "sha256": hashlib.sha256(path.read_bytes()).hexdigest()}
            evidence = Evidence(workspace, artifacts)
            self.assertEqual(evidence.json(record, "synthetic"), {"x": "1"})
            with self.assertRaises(AuditError):
                read_bounded(path, 2)
            with self.assertRaises(AuditError):
                read_bounded(artifacts, 100)
            path.write_bytes(b'{"x":"2"}')
            with self.assertRaises(AuditError):
                evidence.unchanged()
            with self.assertRaises(AuditError):
                evidence.file(record, "changed")

    def test_cached_file_rejects_changed_bytes_with_preserved_size_and_timestamp(self):
        with tempfile.TemporaryDirectory(dir=ROOT / "artifacts") as temporary:
            workspace = Path(temporary)
            artifacts = workspace / "artifacts"
            artifacts.mkdir()
            path = artifacts / "data.json"
            original = b'{"x":"1"}'
            path.write_bytes(original)
            before = path.stat()
            record = {"path": str(path), "sha256": hashlib.sha256(original).hexdigest()}
            evidence = Evidence(workspace, artifacts)
            evidence.file(record, "original")
            changed = b'{"x":"2"}'
            path.write_bytes(changed)
            os.utime(path, ns=(before.st_atime_ns, before.st_mtime_ns))
            self.assertEqual(path.stat().st_size, before.st_size)
            self.assertEqual(path.stat().st_mtime_ns, before.st_mtime_ns)
            for digest in (record["sha256"], hashlib.sha256(changed).hexdigest()):
                with self.assertRaises(AuditError):
                    evidence.file({"path": str(path), "sha256": digest}, "changed")

    def test_exact_clock_memory_oracles_and_coverage(self):
        normalized = normalize_result(good_result())
        clock_observation({"kind": "fixture", "calls": "2", "first_ns": str(2**63 + 1), "last_ns": str(2**63 + 3)}, normalized, True)
        with self.assertRaises(AuditError):
            clock_observation({"kind": "fixture", "calls": "2", "first_ns": "3", "last_ns": "2"})
        with self.assertRaises(AuditError):
            clock_observation({"kind": "fixture", "calls": None, "first_ns": None, "last_ns": None}, completed=True)
        memory_observation({"initial_bytes": "16842752", "peak_bytes": "16908288", "max_bytes": "536870912"})
        with self.assertRaises(AuditError):
            memory_observation({"initial_bytes": "16842752", "peak_bytes": "16842751", "max_bytes": "536870912"})
        check_oracle(normalized, "smoke")
        wrong = copy.deepcopy(normalized); wrong["output"] = ["43"]
        with self.assertRaises(AuditError):
            check_oracle(wrong, "smoke")
        self.assertEqual(coverage_query({"schema_version": "origin.ir/0.2", "nodes": [{"operation": {
            "kind": "call", "target": {"kind": "intrinsic", "intrinsic": "print"}}}]}), ({"call"}, {"print"}))

    def test_generated_public_schema_agreement(self):
        for name, document in documents().items():
            self.assertEqual(document, json.loads((ROOT / "docs/schemas" / name).read_text(encoding="utf-8")))

    def test_retained_build_graph_tools_lock_flags_and_binary_mutations(self):
        fixture = SyntheticBuild()
        try:
            with patch("subprocess.run", side_effect=AssertionError("audit executed command")), \
                    patch("subprocess.Popen", side_effect=AssertionError("audit created process")):
                self.assertEqual(fixture.check(copy.deepcopy(fixture.value))[1]["defined_functions"], 6)
            changes = [lambda v: v.update(classification="instrumented"), lambda v: v.update(profile="release"),
                       lambda v: v.update(source_manifest_sha256="0" * 64), lambda v: v.update(workspace_lock_sha256="0" * 64),
                       lambda v: v["environment"].update(RUSTFLAGS=""), lambda v: v["toolchain"].update(target_files=[]),
                       lambda v: v["inventory"]["memories"][0].update(maximum="8193"),
                       lambda v: v["inventory"]["imports"][0].update(results=["i32"]),
                       lambda v: v["compiler"].update(sha256="0" * 64), lambda v: v.update(entry_sources=[]),
                       lambda v: v["lock_preparation"]["command"].remove("--offline"),
                       lambda v: v["command"].remove("--locked")]
            for change in changes:
                wrong = copy.deepcopy(fixture.value); change(wrong)
                with self.subTest(mutation=changes.index(change)), self.assertRaises(AuditError):
                    fixture.check(wrong)
        finally:
            fixture.close()

    def test_independent_binary_probe_reconstruction(self):
        parent = module()
        for recipe in ("run_unreachable_v1", "run_memory_ceiling_then_unreachable_v1"):
            mutant = mutation_bytes(parent, recipe)
            self.assertNotEqual(parent, mutant)
            self.assertEqual(validate_guest(mutant)["exports"], validate_guest(parent)["exports"])
        foreign = mutation_bytes(parent, "foreign_clock_import_v1")
        self.assertIn(b"denied_host", foreign)
        with self.assertRaises(Exception):
            validate_guest(foreign)

    def test_package_lineage_accepts_named_history_and_rejects_unknown_future(self):
        for version in ("0.30.0", "0.31.0", "0.32.0", "0.33.0"):
            fixture = SyntheticBuild(version=version)
            try:
                with self.subTest(version=version), patch("subprocess.run", side_effect=AssertionError("audit executed command")), patch("subprocess.Popen", side_effect=AssertionError("audit created process")):
                    if version == "0.33.0":
                        with self.assertRaises(AuditError):
                            fixture.check(fixture.value)
                    else:
                        self.assertEqual(fixture.check(fixture.value)[1]["defined_functions"], 6)
            finally:
                fixture.close()


if __name__ == "__main__":
    unittest.main()
