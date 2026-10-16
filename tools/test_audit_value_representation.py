"""Synthetic retained-evidence mutation tests; no compiler/program is executed.

Every executable, source archive, build record and counter below is invented
for rejection testing. Temporary fixtures are never presented as benchmark data.
"""
from contextlib import ExitStack, contextmanager
import copy
import hashlib
import json
from pathlib import Path
import random
import shutil
import unittest
import uuid
from unittest.mock import patch
import zipfile

from audit_value_representation import AuditError, audit_document, load_json, main

ROOT = Path(__file__).resolve().parents[1]
NAMES = ["flat-copy", "record-loop", "enum-loop", "result-loop",
         "empty-record-loop", "empty-enum-loop"]
OUTPUTS = ["32768\n0\n32767\n-1\n", "16384\n", "8128\n", "5419\n43\n", "256\n", "256\n"]
EMPTY_IO = {
    "attempted_operations": 0,
    "authority": {"attempted_operations": 0, "events": [], "revocations": 0, "unrecorded_limit_rejections": 0},
    "bytes_read": 0, "bytes_written": 0, "events": [], "policy": "ambient_compatible",
    "resources": {"aborted_writers": 0, "closed_handles": 0, "events": [], "failed_writers": 0,
                  "finished_writers": 0, "live_handles": 0, "opened_handles": 0, "peak_handles": 0},
    "scoped_boundary": "directory_handles", "unrecorded_limit_rejections": 0,
}
ENGINES = ["baseline-ast", "baseline-vm", "baseline-native", "current-ast", "current-vm", "current-native"]
SCOPE = ("Paired serial fresh-process observations with two warmups and uncontrolled caches; "
         "parent observer/drain/reaper overhead included; direct-child OS memory only; "
         "no timing threshold or universal ranking")
LAYOUT_SCOPE = ("Observed provisional native Rust wrapper layout on this compiler/target; "
                "no portable byte-size or FFI guarantee; build wall includes Cargo descendants "
                "without a memory claim.")
# This source is deliberately duplicated, never imported from the producer.
PROBE = '''use std::mem::{size_of, align_of};
use origin_lang::{native_runtime::Val, host_io::Capability};
fn main() {
    for (name, size, align) in [
        ("native_Val", size_of::<Val>(), align_of::<Val>()),
        ("Option_native_Val", size_of::<Option<Val>>(), align_of::<Option<Val>>()),
        ("Capability", size_of::<Capability>(), align_of::<Capability>()),
    ] {
        println!("{name}\\t{size}\\t{align}");
    }
}
'''


def sha(data):
    return hashlib.sha256(data).hexdigest()


def manifest_hash(value):
    return sha(json.dumps(value, sort_keys=True, separators=(",", ":")).encode("utf-8"))


def write(path, data):
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_bytes(data.encode("utf-8") if isinstance(data, str) else data)
    return path


def write_json(path, value):
    return write(path, json.dumps(value, ensure_ascii=False, sort_keys=True).encode("utf-8"))


def record(path):
    return {"path": str(path), "sha256": sha(path.read_bytes())}


def rotated(index):
    names = ENGINES[:]
    random.Random(2801 + index).shuffle(names)
    return [names[i % 6:] + names[:i % 6] for i in range(9)]


def series(output, platform):
    windows = platform == "win32"
    backend = ("windows.K32GetProcessMemoryInfo.CPython_Popen_handle" if windows else
               "unix.wait4.ru_maxrss.KiB_to_bytes" if platform == "linux" else "unix.wait4.ru_maxrss.bytes")

    def sample(index, warmup=False):
        return {"returncode": 0, "stdout_sha256": sha(output), "stdout_bytes": len(output), "stderr_bytes": 0,
                "wall_ns": 1_000 + index * 13 + (1_000_000_000 if warmup else 0),
                "peak_working_set_bytes": 4_000_000 + index * 4_096,
                "peak_commit_bytes": 8_000_000 + index * 8_192 if windows else None,
                "memory_backend": backend, "memory_scope": "direct_child_lifetime_high_water_mark"}

    # Independent arithmetic progression, including very different warmups.
    return {"warmups": [sample(i, True) for i in range(2)], "samples": [sample(i) for i in range(9)],
            "summary": {"wall_ns": {"min": 1000, "median": 1052, "max": 1104, "mad": 26},
                        "peak_working_set_bytes": {"min": 4_000_000, "median": 4_016_384,
                                                   "max": 4_032_768, "mad": 8192},
                        "peak_commit_bytes": {"min": 8_000_000, "median": 8_032_768,
                                              "max": 8_065_536, "mad": 16384} if windows else None}}


class SyntheticFixture:
    def __init__(self, platform="win32", current_version="0.32.0"):
        parent = ROOT / "artifacts/value-representation-audit-tests"
        parent.mkdir(parents=True, exist_ok=True)
        self.tree = parent / ("synthetic-" + uuid.uuid4().hex)
        self.workspace = self.tree / "workspace"
        self.artifacts = self.workspace / "artifacts"
        self.artifacts.mkdir(parents=True)
        self.platform = platform
        self.suffix = ".exe" if platform == "win32" else ""
        self.old = self.artifacts / "baseline/source-synthetic"
        self.current_sources = self.runtime_sources(self.workspace, current_version)
        self.old_sources = self.runtime_sources(self.old, "0.27.0")
        current_runtime = manifest_hash(self.runtime_inventory(self.workspace))
        old_runtime = manifest_hash(self.runtime_inventory(self.old))
        self.compiler = write(self.workspace / "target/release" / ("origin" + self.suffix), b"synthetic current, never run")
        current_copy = write(self.artifacts / ("current-origin" + self.suffix), self.compiler.read_bytes())
        old_compiler = write(self.artifacts / "baseline" / ("origin" + self.suffix), b"synthetic old, never run")
        self.rustc = write(self.tree / "external" / ("rustc" + self.suffix), b"synthetic rustc, never run")
        self.cargo = write(self.tree / "external" / ("cargo" + self.suffix), b"synthetic cargo, never run")
        sources = self.inventory(self.old, self.old_sources)
        archive = self.artifacts / "baseline/source.zip"
        with zipfile.ZipFile(archive, "w") as zipped:
            for name in sources:
                zipped.writestr(name, (self.old / name).read_bytes())
        archived = {**record(archive), "files": len(sources)}
        verification = {"report_version": "origin.verification/1", "status": "passed", "exit_code": 0,
                        "steps": [{"name": "synthetic-stage-" + str(i), "status": "passed", "exit_code": 0}
                                  for i in range(37)], "sources_before": sources, "sources_after": sources,
                        "changed_sources": [], "source_sha256": manifest_hash(sources), "source_archive": archived,
                        "release_binaries": {"target/release/origin" + self.suffix: record(old_compiler)["sha256"]}}
        verification_path = write_json(self.artifacts / "baseline/verification.json", verification)
        manifest = {"version": "0.27.0", "verification_report": str(verification_path), "source_sha256": manifest_hash(sources),
                    "source_archive": archived, "runtime_source_sha256": old_runtime,
                    "release_binaries": {str(old_compiler): record(old_compiler)["sha256"]}}
        manifest_path = write_json(self.artifacts / "baseline/manifest.json", manifest)
        report = {"report_version": "origin.value-representation-comparison/1",
                  "configuration": {"warmups_per_case": 2, "samples_per_case": 9, "order_seed": 2801},
                  "environment": {"platform": platform, "os_release": "synthetic OS release, not observed",
                                  "machine": "synthetic", "processor": "" if platform == "linux" else "synthetic CPU",
                                  "logical_cpus": 1, "python": "synthetic Python, not executed",
                                  "rustc_version": "synthetic rustc target, not executed",
                                  "current_origin_version": "ORIGIN " + current_version + " (experimental)",
                                  "baseline_origin_version": "ORIGIN 0.27.0 (experimental)"},
                  "scope": SCOPE,
                  "baseline": {"version": "0.27.0", "manifest": record(manifest_path), "verification": record(verification_path),
                               "source_archive": record(archive), "workspace": str(self.old), "compiler": record(old_compiler)},
                  "current": {"version": current_version, "compiler": record(current_copy), "runtime_source_sha256": current_runtime},
                  "layouts": {"baseline": self.layout(self.old, old_runtime, 80, "baseline-layout"),
                              "current": self.layout(self.workspace, current_runtime, 40, "current-layout")}, "cases": []}
        inventory = []
        for index, (name, output) in enumerate(zip(NAMES, OUTPUTS)):
            fixture = write(self.workspace / "experiments/value-representation" / (name + ".origin"),
                            "// synthetic fixture, never compiled: " + name + "\n")
            self.current_sources.append(fixture)
            source = write(self.artifacts / "inputs" / fixture.name, fixture.read_bytes())
            # Current conformance client built a distinct retained copy of the same bytes.
            current_entry = write(self.artifacts / "conformance/files" / fixture.name, fixture.read_bytes())
            old_receipt = self.native(self.old, old_compiler, old_runtime, source, name)
            current_receipt = self.native(self.workspace, current_copy, current_runtime, current_entry, name)
            old_exe = json.loads(Path(old_receipt["path"]).read_bytes())["executable"]
            current_exe = json.loads(Path(current_receipt["path"]).read_bytes())["executable"]
            engines, queries = {}, {}
            for engine in ENGINES:
                old = engine.startswith("baseline-")
                kind = engine.split("-")[1]
                compiler = old_compiler if old else current_copy
                command = ([old_exe if old else current_exe] if kind == "native" else
                           [str(compiler), "project-run", str(source), *(["--ir-vm"] if kind == "vm" else [])])
                engines[engine] = {"command": command, "executable_sha256": record(Path(command[0]))["sha256"],
                                   **series(output.encode(), platform)}
                query_schema = ("origin.execution/0.16" if old or current_version == "0.28.0"
                                else "origin.execution/0.17")
                query = {"schema_version": query_schema, "output": output.splitlines(),
                         "metrics": {"steps": 12, "value_work": 4096, "peak_depth": 4, "named_calls": 1,
                                     "closure_calls": 0, "native_callbacks": 0, "elapsed_ns": 100 + len(engine)},
                         "io": copy.deepcopy(EMPTY_IO)}
                if kind != "ast":
                    query[kind] = {"live_slot_limit": 65536, "peak_slots": 2}
                    if kind == "native":
                        query[kind]["runtime_abi"] = "origin.native-runtime/2"
                queries[engine] = record(write_json(self.artifacts / "queries" / (name + "-" + engine + ".json"), query))
            inventory.append({"name": name, "source": fixture.name, "expected_output": output.splitlines(),
                              "error": None, "io": "none", "measure": True})
            report["cases"].append({"name": name, "source": record(source), "fixture": record(fixture), "expected_stdout": output,
                                    "baseline_native_receipt": old_receipt, "current_native_receipt": current_receipt,
                                    "query_files": queries, "sample_order": rotated(index), "engines": engines})
        self.current_sources.append(write_json(self.workspace / "experiments/value-representation/cases.json", inventory))
        report["current_source_manifest"] = self.inventory(self.workspace, self.current_sources)
        report["current_manifest_sha256"] = manifest_hash(report["current_source_manifest"])
        self.report = report

    @staticmethod
    def runtime_sources(workspace, version):
        return [write(workspace / "Cargo.toml", '[package]\nname = "origin-lang"\nversion = "' + version + '"\n'),
                write(workspace / "Cargo.lock", "# synthetic lock, never built\n"),
                write(workspace / "compiler/runtime.rs", "// synthetic runtime, never compiled\n"),
                write(workspace / "README.md", "Synthetic unit-test fixture; never real evidence.\n")]

    @staticmethod
    def inventory(workspace, paths):
        return {p.relative_to(workspace).as_posix(): record(p)["sha256"] for p in paths}

    @staticmethod
    def runtime_inventory(workspace):
        return SyntheticFixture.inventory(workspace, [workspace / "Cargo.toml", workspace / "Cargo.lock",
                                                       workspace / "compiler/runtime.rs"])

    def layout(self, workspace, runtime, width, name):
        folder = self.artifacts / name
        library = write(workspace / "target/release/deps/liborigin_lang-synthetic.rlib", b"synthetic rlib, never linked")
        probe = write(folder / "layout.rs", PROBE)
        executable = write(folder / ("layout" + self.suffix), b"synthetic layout executable, never run")
        observations = {"native_Val": {"size_bytes": width, "alignment_bytes": 8},
                        "Option_native_Val": {"size_bytes": width, "alignment_bytes": 8},
                        "Capability": {"size_bytes": 32, "alignment_bytes": 8}}
        stdout = write(folder / "observed.stdout", "".join(f"{n}\t{v['size_bytes']}\t{v['alignment_bytes']}\n"
                                                           for n, v in observations.items()))
        write(folder / "observed.stderr", b"")
        messages = [{"reason": "compiler-artifact", "target": {"name": "origin_lang"},
                     "manifest_path": str(workspace / "Cargo.toml"), "filenames": [str(library)]},
                    {"reason": "build-finished", "success": True}]
        write(folder / "cargo.stdout.jsonl", "".join(json.dumps(m) + "\n" for m in messages))
        value = {"report_version": "origin.runtime-layout/1", "workspace": str(workspace),
                 "environment": {"platform": self.platform, "machine": "synthetic", "rustc_version": "synthetic rustc target, not executed"},
                 "rustc": record(self.rustc), "cargo": record(self.cargo), "runtime_source_sha256": runtime,
                 "runtime_sources": self.runtime_inventory(workspace),
                 "cargo_command": [str(self.cargo), "build", "--offline", "--locked", "--release", "--lib",
                                   "--manifest-path", str(workspace / "Cargo.toml"), "--target-dir", str(workspace / "target"),
                                   "--message-format=json"], "cargo_build_wall_ns": 100,
                 "probe_command": [str(self.rustc), "--edition=2024", str(probe), "--extern", "origin_lang=" + str(library),
                                   "-o", str(executable), "-L", "dependency=" + str(library.parent)],
                 "library": record(library), "probe_source": record(probe), "probe_executable": record(executable),
                 "stdout": record(stdout), "observations": observations, "scope": LAYOUT_SCOPE}
        return record(write_json(folder / "report.json", value))

    def native(self, workspace, compiler, runtime, source, name):
        folder = workspace / "artifacts/value-representation-builds" / name
        generated = write(folder / "build/src/main.rs", "// synthetic generated source, never compiled: " + name + "\n")
        executable = write(folder / ("program" + self.suffix), b"synthetic native, never run")
        write(folder / "build/Cargo.toml", "[dependencies]\norigin-lang = { path = " + json.dumps(str(workspace)) + " }\n")
        write(folder / "build/Cargo.lock", (workspace / "Cargo.lock").read_text() +
              '\n[[package]]\nname = "origin-native"\nversion = "0.0.0"\ndependencies = ["origin-lang"]\n')
        write_json(folder / "emission.json", {"schema_version": "origin.native/0.2", "runtime_abi": "origin.native-runtime/2",
                                            "rust_source": generated.read_text()})
        receipt = {"schema_version": "origin.native-build/0.1", "entry": str(source), "executable": str(executable),
                   "profile": "release", "compiler_sha256": record(compiler)["sha256"], "runtime_source_sha256": runtime,
                   "generated_source_sha256": record(generated)["sha256"], "executable_sha256": record(executable)["sha256"],
                   "executable_bytes": executable.stat().st_size, "workspace_lock_sha256": record(workspace / "Cargo.lock")["sha256"],
                   "command": ["cargo", "build", "--offline", "--locked", "--manifest-path", str(folder / "build/Cargo.toml"),
                               "--target-dir", str(workspace / "target/native"), "--message-format=json", "--release"]}
        return record(write_json(folder / "receipt.json", receipt))

    def close(self):
        parent = (ROOT / "artifacts/value-representation-audit-tests").resolve()
        target = self.tree.resolve()
        if target.parent != parent or not target.name.startswith("synthetic-"):
            raise RuntimeError("refusing cleanup outside owned synthetic directory")
        shutil.rmtree(target)


@contextmanager
def changed_file(path, data):
    path = Path(path)
    before = path.read_bytes()
    try:
        write(path, data)
        yield
    finally:
        path.write_bytes(before)


@contextmanager
def changed_json(file_record, change):
    path = Path(file_record["path"])
    value = json.loads(path.read_bytes())
    change(value)
    with changed_file(path, json.dumps(value).encode("utf-8")):
        file_record["sha256"] = record(path)["sha256"]
        yield value


class ValueRepresentationAuditTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.fixture = SyntheticFixture()
        cls.addClassCleanup(cls.fixture.close)

    def check(self, report):
        return audit_document(report, self.fixture.workspace, self.fixture.artifacts)

    def rejected(self, change):
        report = copy.deepcopy(self.fixture.report)
        change(report)
        with self.assertRaises(AuditError):
            self.check(report)

    def test_valid_synthetic_evidence_never_executes_a_command(self):
        with patch("subprocess.run", side_effect=AssertionError("auditor ran a command")), \
                patch("subprocess.Popen", side_effect=AssertionError("auditor created a process")):
            result = self.check(copy.deepcopy(self.fixture.report))
        self.assertEqual(result, {"cases": 6, "engines": 6, "samples": 396,
                                  "baseline_value_bytes": 80, "current_value_bytes": 40})

    def test_retained_028_queries_keep_their_original_016_wire(self):
        fixture = SyntheticFixture(current_version="0.28.0")
        try:
            with patch("subprocess.run", side_effect=AssertionError("auditor ran a command")), \
                    patch("subprocess.Popen", side_effect=AssertionError("auditor created a process")):
                result = audit_document(fixture.report, fixture.workspace, fixture.artifacts)
            self.assertEqual(result["samples"], 396)
        finally:
            fixture.close()

    def test_query_revision_matches_each_actual_compiler_generation(self):
        for engine, wrong in [("baseline-ast", "origin.execution/0.17"),
                              ("current-ast", "origin.execution/0.16")]:
            report = copy.deepcopy(self.fixture.report)
            with self.subTest(engine=engine), changed_json(
                    report["cases"][0]["query_files"][engine],
                    lambda value: value.update(schema_version=wrong)), self.assertRaises(AuditError):
                self.check(report)

    def test_producer_version_normalization_checks_and_preserves_raw_queries(self):
        from compare_value_representation import comparable
        raw = {"schema_version": "origin.execution/0.16", "output": ["42"],
               "metrics": {"steps": 1, "elapsed_ns": 10}, "io": copy.deepcopy(EMPTY_IO)}
        original = copy.deepcopy(raw)
        old = comparable(raw, "0.27.0")
        self.assertEqual(raw, original)
        current = copy.deepcopy(raw)
        current["schema_version"] = "origin.execution/0.17"
        self.assertEqual(comparable(current, "0.29.0"), old)
        self.assertEqual(comparable(current, "0.30.0"), old)
        self.assertEqual(comparable(current, "0.31.0"), old)
        self.assertEqual(comparable(current, "0.32.0"), old)
        self.assertEqual(comparable(raw, "0.28.0"), old)
        for value, version in [(raw, "0.29.0"), (current, "0.27.0"),
                               (current, "0.28.0"), (current, "0.33.0")]:
            with self.subTest(version=version), self.assertRaises(ValueError):
                comparable(value, version)

    def test_closed_workloads_orders_counts_and_scalar_types(self):
        changes = [lambda r: r["cases"].pop(), lambda r: r["cases"][0].update(name="invented"),
                   lambda r: r["cases"][0]["engines"].pop("baseline-vm"),
                   lambda r: r["cases"][0]["query_files"].pop("current-native"),
                   lambda r: r["cases"][0]["sample_order"][0].reverse(),
                   lambda r: r["configuration"].update(warmups_per_case=True),
                   lambda r: r["configuration"].update(order_seed=2802),
                   lambda r: r["cases"][0]["engines"]["baseline-ast"]["warmups"].pop(),
                   lambda r: r["cases"][0]["engines"]["current-native"]["samples"].pop(),
                   lambda r: r["cases"][0].update(expected_stdout="wrong\n"),
                   lambda r: r["cases"][0]["engines"]["current-ast"]["command"].append("--json")]
        for change in changes:
            with self.subTest(change=changes.index(change)):
                self.rejected(change)

    def test_host_provenance_fields_are_required_typed_and_layout_bound(self):
        changes = [lambda r: r["environment"].pop("os_release"),
                   lambda r: r["environment"].update(os_release=""),
                   lambda r: r["environment"].update(machine="other-machine"),
                   lambda r: r["environment"].update(machine=""),
                   lambda r: r["environment"].update(processor=""),
                   lambda r: r["environment"].update(processor=None),
                   lambda r: r["environment"].update(logical_cpus=True),
                   lambda r: r["environment"].update(logical_cpus=0),
                   lambda r: r["environment"].update(logical_cpus=-1),
                   lambda r: r["environment"].update(logical_cpus=1.0),
                   lambda r: r["environment"].update(logical_cpus="1")]
        for change in changes:
            with self.subTest(change=changes.index(change)):
                self.rejected(change)
        report = copy.deepcopy(self.fixture.report)
        report["environment"]["logical_cpus"] = None
        self.assertEqual(self.check(report)["samples"], 396)

    def test_stats_memory_backends_output_and_nonfinite_values(self):
        def item(report):
            return report["cases"][0]["engines"]["baseline-ast"]
        changes = [lambda r: item(r)["summary"]["wall_ns"].update(max=1_000_001_000),
                   lambda r: item(r)["summary"]["peak_working_set_bytes"].update(mad=4096),
                   lambda r: item(r)["samples"][0].update(wall_ns=float("nan")),
                   lambda r: item(r)["samples"][0].update(peak_commit_bytes=None),
                   lambda r: item(r)["samples"][0].update(memory_backend="unix.wait4.ru_maxrss.bytes"),
                   lambda r: item(r)["samples"][0].update(memory_scope="process_tree"),
                   lambda r: item(r)["samples"][0].update(stdout_sha256="0" * 64),
                   lambda r: item(r)["samples"][0].update(stdout_bytes=True),
                   lambda r: item(r)["samples"][0].update(stderr_bytes=1),
                   lambda r: item(r)["samples"][0].update(returncode=1)]
        for change in changes:
            with self.subTest(change=changes.index(change)):
                self.rejected(change)

    def test_unix_retained_units_and_null_commit(self):
        for platform in ("linux", "darwin"):
            with self.subTest(platform=platform):
                fixture = SyntheticFixture(platform)
                try:
                    result = audit_document(fixture.report, fixture.workspace, fixture.artifacts)
                    self.assertEqual(result["samples"], 396)
                    fixture.report["cases"][0]["engines"]["current-native"]["samples"][0]["peak_commit_bytes"] = 1
                    with self.assertRaises(AuditError):
                        audit_document(fixture.report, fixture.workspace, fixture.artifacts)
                finally:
                    fixture.close()

    def test_baseline_failure_incomplete_stages_and_archive_extraction(self):
        for change in [lambda v: v.update(status="failed"), lambda v: v["steps"].pop(),
                       lambda v: v["steps"][1].update(exit_code=1),
                       lambda v: v.update(sources_after={}), lambda v: v.update(exit_code=False)]:
            report = copy.deepcopy(self.fixture.report)
            with changed_json(report["baseline"]["verification"], change), self.assertRaises(AuditError):
                self.check(report)
        with changed_file(self.fixture.old / "compiler/runtime.rs", "// changed extracted old runtime\n"), \
                self.assertRaises(AuditError):
            self.check(self.fixture.report)
        report = copy.deepcopy(self.fixture.report)
        archive = Path(report["baseline"]["source_archive"]["path"])
        with changed_file(archive, b"not a zip"), self.assertRaises(AuditError):
            report["baseline"]["source_archive"]["sha256"] = record(archive)["sha256"]
            self.check(report)

    def test_source_manifest_paths_and_compiler_hashes(self):
        changes = [lambda r: r["current_source_manifest"].pop("README.md"),
                   lambda r: r.update(current_manifest_sha256="0" * 64),
                   lambda r: r["current"]["compiler"].update(sha256="0" * 64),
                   lambda r: r["baseline"]["compiler"].update(path=str(self.fixture.rustc)),
                   lambda r: r["cases"][0]["source"].update(path=str(self.fixture.rustc))]
        for change in changes:
            with self.subTest(change=changes.index(change)):
                self.rejected(change)

    def test_native_runtime_source_compiler_dependency_and_emission_binding(self):
        for change in [lambda v: v.update(runtime_source_sha256="0" * 64),
                       lambda v: v.update(compiler_sha256="0" * 64), lambda v: v.update(profile="debug"),
                       lambda v: v.update(executable_bytes=True), lambda v: v["command"].pop(),
                       lambda v: v.update(generated_source_sha256="0" * 64),
                       lambda v: v.update(entry=str(self.fixture.rustc))]:
            report = copy.deepcopy(self.fixture.report)
            with changed_json(report["cases"][0]["baseline_native_receipt"], change), self.assertRaises(AuditError):
                self.check(report)
        receipt = Path(self.fixture.report["cases"][0]["baseline_native_receipt"]["path"])
        manifest = receipt.parent / "build/Cargo.toml"
        with changed_file(manifest, "origin-lang = { path = " + json.dumps(str(self.fixture.workspace)) + " }\n"), \
                self.assertRaises(AuditError):
            self.check(self.fixture.report)
        emission = receipt.parent / "emission.json"
        with changed_file(emission, json.dumps({"schema_version": "origin.native/0.2", "runtime_abi": "origin.native-runtime/2",
                                                "rust_source": "// differs from retained generated source\n"})), \
                self.assertRaises(AuditError):
            self.check(self.fixture.report)

    def test_internally_consistent_native_emission_change_still_breaks_pair(self):
        report = copy.deepcopy(self.fixture.report)
        receipt = Path(report["cases"][0]["baseline_native_receipt"]["path"])
        generated = receipt.parent / "build/src/main.rs"
        emission = receipt.parent / "emission.json"
        text = "// different but self-consistent synthetic generated source\n"
        with changed_file(generated, text), changed_file(emission, json.dumps({"schema_version": "origin.native/0.2",
                "runtime_abi": "origin.native-runtime/2", "rust_source": text})):
            with changed_json(report["cases"][0]["baseline_native_receipt"],
                              lambda v: v.update(generated_source_sha256=sha(text.encode()))), self.assertRaises(AuditError):
                self.check(report)

    def test_queries_compare_all_semantics_and_only_remove_allowed_fields(self):
        for change in [lambda v: v["metrics"].update(value_work=4097), lambda v: v["io"].update(bytes_read=1),
                       lambda v: v.update(output=["wrong"]), lambda v: v.update(schema_version="invented"),
                       lambda v: v.update(native={}), lambda v: v["metrics"].update(steps=True)]:
            report = copy.deepcopy(self.fixture.report)
            with changed_json(report["cases"][0]["query_files"]["current-ast"], change), self.assertRaises(AuditError):
                self.check(report)
        report = copy.deepcopy(self.fixture.report)
        with changed_json(report["cases"][0]["query_files"]["current-ast"], lambda v: v["metrics"].update(elapsed_ns=999999)):
            self.assertEqual(self.check(report)["samples"], 396)

    def test_pure_io_is_required_even_if_all_six_queries_change_together(self):
        for change in [lambda v: v.pop("io"), lambda v: v.update(extra=True),
                       lambda v: v["io"].update(bytes_read=False),
                       lambda v: v["io"]["authority"].update(revocations=1),
                       lambda v: v["io"]["resources"].update(events=[{}])]:
            report = copy.deepcopy(self.fixture.report)
            with ExitStack() as stack:
                for file_record in report["cases"][0]["query_files"].values():
                    stack.enter_context(changed_json(file_record, change))
                with self.assertRaises(AuditError):
                    self.check(report)

    def test_same_engine_frames_are_preserved_and_typed(self):
        for engine, change in [
                ("current-vm", lambda v: v["vm"].update(peak_slots=3)),
                ("current-native", lambda v: v["native"].update(peak_slots=3)),
                ("current-vm", lambda v: v["vm"].update(peak_slots=False)),
                ("current-native", lambda v: v["native"].update(live_slot_limit=65536.0)),
                ("current-native", lambda v: v["native"].update(runtime_abi="origin.native-runtime/3")),
                ("current-vm", lambda v: v["vm"].update(peak_slots=65537))]:
            report = copy.deepcopy(self.fixture.report)
            with changed_json(report["cases"][0]["query_files"][engine], change), self.assertRaises(AuditError):
                self.check(report)

    def test_layout_probe_toolchain_library_and_observation_binding(self):
        for change in [lambda v: v["observations"]["native_Val"].update(size_bytes=32),
                       lambda v: v["observations"]["native_Val"].update(size_bytes=40.0),
                       lambda v: v["environment"].update(machine="other-target"),
                       lambda v: v["probe_command"].pop(), lambda v: v.update(runtime_source_sha256="0" * 64),
                       lambda v: v["rustc"].update(sha256="0" * 64)]:
            report = copy.deepcopy(self.fixture.report)
            with changed_json(report["layouts"]["current"], change), self.assertRaises(AuditError):
                self.check(report)
        report = copy.deepcopy(self.fixture.report)
        layout = json.loads(Path(report["layouts"]["current"]["path"]).read_bytes())
        probe = Path(layout["probe_source"]["path"])
        with changed_file(probe, "fn main() { println!(\"made up measurements\"); }\n"):
            with changed_json(report["layouts"]["current"], lambda v: v.update(probe_source=record(probe))), \
                    self.assertRaises(AuditError):
                self.check(report)
        stdout = Path(layout["stdout"]["path"])
        with changed_file(stdout, "native_Val\t80\t8\nOption_native_Val\t80\t8\nCapability\t32\t8\n"):
            def unchanged_width(value):
                value["stdout"] = record(stdout)
                value["observations"]["native_Val"]["size_bytes"] = 80
                value["observations"]["Option_native_Val"]["size_bytes"] = 80
            with changed_json(report["layouts"]["current"], unchanged_width), self.assertRaises(AuditError):
                self.check(report)

    def test_cargo_layout_log_rejects_duplicate_keys_and_conflicting_completions(self):
        path = Path(self.fixture.report["layouts"]["current"]["path"]).parent / "cargo.stdout.jsonl"
        original = path.read_bytes()
        for suffix in [b'{"reason":"build-finished","success":false}\n',
                       b'{"reason":"build-finished","reason":"ignored","success":true}\n',
                       b'{"reason":"ignored","counter":NaN}\n']:
            with self.subTest(suffix=suffix), changed_file(path, original + suffix), self.assertRaises(AuditError):
                self.check(self.fixture.report)

    def test_layout_library_must_appear_in_retained_cargo_artifacts(self):
        report = copy.deepcopy(self.fixture.report)
        library = write(self.fixture.workspace / "target/release/deps/liborigin_lang-other.rlib", b"unrelated synthetic library")
        def replace_library(value):
            value["library"] = record(library)
            value["probe_command"][4] = "origin_lang=" + str(library)
        with changed_json(report["layouts"]["current"], replace_library), self.assertRaises(AuditError):
            self.check(report)

    def test_cli_default_environment_and_explicit_report_paths(self):
        path = write_json(self.fixture.artifacts / "measurements/value-representation.json", self.fixture.report)
        choices = [(["audit"], {"ORIGIN_ARTIFACT_DIR": str(self.fixture.artifacts)}),
                   (["audit", str(path)], {}),
                   (["audit", "--artifact-root", str(self.fixture.artifacts)], {"ORIGIN_ARTIFACT_DIR": "missing-directory"})]
        for argv, environment in choices:
            with self.subTest(argv=argv), patch("audit_value_representation.ROOT", self.fixture.workspace), \
                    patch("sys.argv", argv), patch.dict("os.environ", environment, clear=True), patch("builtins.print") as printed:
                main()
                self.assertEqual(printed.call_args.args[0], "Value representation evidence:")

    def test_changed_inventory_cannot_redefine_closed_oracle(self):
        report = copy.deepcopy(self.fixture.report)
        inventory_path = self.fixture.workspace / "experiments/value-representation/cases.json"
        inventory = json.loads(inventory_path.read_bytes())
        inventory[0]["expected_output"] = ["wrong"]
        report["cases"][0]["expected_stdout"] = "wrong\n"
        with changed_file(inventory_path, json.dumps(inventory)):
            report["current_source_manifest"] = self.fixture.inventory(self.fixture.workspace, self.fixture.current_sources)
            report["current_manifest_sha256"] = manifest_hash(report["current_source_manifest"])
            with self.assertRaises(AuditError):
                self.check(report)

    def test_duplicate_json_and_malformed_nested_evidence_are_rejected(self):
        report = copy.deepcopy(self.fixture.report)
        path = Path(report["cases"][0]["query_files"]["baseline-ast"]["path"])
        with changed_file(path, '{"output":[],"output":[]}'):
            report["cases"][0]["query_files"]["baseline-ast"] = record(path)
            with self.assertRaises(AuditError):
                self.check(report)
            with self.assertRaises(AuditError):
                load_json(path)
        report = copy.deepcopy(self.fixture.report)
        with changed_json(report["baseline"]["manifest"], lambda v: v.pop("source_sha256")), self.assertRaises(AuditError):
            self.check(report)


if __name__ == "__main__":
    unittest.main()
