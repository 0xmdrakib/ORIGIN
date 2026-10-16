"""Mutation tests with SYNTHETIC performance data; no benchmark is executed.

Small stand-in executable/source files and invented counters exercise audit
rejection. They are temporary test fixtures, never retained as real evidence.
"""
import copy
import hashlib
import json
from pathlib import Path
import random
import shutil
import unittest
import uuid
from unittest.mock import patch

from audit_performance import AuditError, SCOPE_TEXT, audit_document, load_json

ROOT = Path(__file__).resolve().parents[1]
CASES = [("minimal", "minimal", 0), ("recurrence-32", "recurrence", 32),
         ("recurrence-64", "recurrence", 64), ("recurrence-128", "recurrence", 128),
         ("listcopy-256", "listcopy", 256), ("listcopy-4096", "listcopy", 4096),
         ("listcopy-32768", "listcopy", 32768)]
ENGINES = ["ast", "vm", "native", "python", "node", "rust"]
FRONTEND = [("functions32", "functions", 32), ("functions128", "functions", 128),
            ("functions512", "functions", 512), ("modules1", "modules", 1),
            ("modules8", "modules", 8), ("modules32", "modules", 32)]


def sha(data):
    return hashlib.sha256(data).hexdigest()


def write(path, data):
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_bytes(data.encode("utf-8") if isinstance(data, str) else data)
    return path


def record(path):
    return {"path": str(path), "sha256": sha(path.read_bytes())}


def write_json(path, value):
    write(path, json.dumps(value, ensure_ascii=False, sort_keys=True).encode("utf-8"))


def rotated(names, seed):
    names = names[:]
    random.Random(seed).shuffle(names)
    return [names[i % len(names):] + names[:i % len(names)] for i in range(9)]


def series(output, platform):
    windows = platform == "win32"
    backend = ("windows.K32GetProcessMemoryInfo.CPython_Popen_handle" if windows else
               "unix.wait4.ru_maxrss.KiB_to_bytes" if platform == "linux" else "unix.wait4.ru_maxrss.bytes")
    def sample(index, warmup=False):
        return {"returncode": 0, "stdout_sha256": sha(output), "stdout_bytes": len(output),
                "stderr_bytes": 0, "wall_ns": 1_000 + index * 13 + (1_000_000_000 if warmup else 0),
                "peak_working_set_bytes": 4_000_000 + index * 4_096,
                "peak_commit_bytes": 8_000_000 + index * 8_192 if windows else None,
                "memory_backend": backend, "memory_scope": "direct_child_lifetime_high_water_mark"}
    # Independent arithmetic-progression expectations, not the auditor's stats.
    summary = {"wall_ns": {"min": 1_000, "median": 1_052, "max": 1_104, "mad": 26},
               "peak_working_set_bytes": {"min": 4_000_000, "median": 4_016_384,
                                          "max": 4_032_768, "mad": 8_192},
               "peak_commit_bytes": {"min": 8_000_000, "median": 8_032_768,
                                     "max": 8_065_536, "mad": 16_384} if windows else None}
    return {"warmups": [sample(i, True) for i in range(2)],
            "samples": [sample(i) for i in range(9)], "summary": summary}


class SyntheticFixture:
    def __init__(self, platform="win32"):
        parent = ROOT / "artifacts/performance-audit-tests"
        parent.mkdir(parents=True, exist_ok=True)
        self.tree = parent / ("synthetic-" + uuid.uuid4().hex)
        self.workspace = self.tree / "workspace"
        self.artifacts = self.workspace / "artifacts"
        self.artifacts.mkdir(parents=True)
        suffix = ".exe" if platform == "win32" else ""
        fixtures = self.workspace / "experiments/performance"
        fixtures.mkdir(parents=True)
        for source in (ROOT / "experiments/performance").iterdir():
            if source.is_file():
                write(fixtures / source.name, source.read_bytes())
        cargo = write(self.workspace / "Cargo.toml", '[package]\nname = "synthetic-fixture"\nversion = "0.27.0"\n')
        lock = write(self.workspace / "Cargo.lock", "# synthetic lock, not build evidence\n")
        kernel = write(self.workspace / "compiler/kernel.rs", "// synthetic unit fixture, never compiled\n")
        library = write(self.workspace / "compiler/library.origin", "// synthetic standard-source fixture\n")
        cli = write(self.workspace / "cli/main.rs", "// synthetic unit fixture, never compiled\n")
        tool_paths = []
        for name in ["process_measure.py", "performance_demo.py", "test_process_measure.py",
                     "test_performance_demo.py", "build_native.py"]:
            tool_paths.append(write(self.workspace / "tools" / name, "# synthetic test fixture\n"))
        compiler = write(self.workspace / "target/release" / ("origin" + suffix), b"synthetic executable, never run\n")
        python = write(self.tree / "external" / ("python" + suffix), b"synthetic external Python, never run\n")
        node = write(self.tree / "external" / ("node" + suffix), b"synthetic external Node, never run\n")
        rustc = write(self.tree / "external" / ("rustc" + suffix), b"synthetic external rustc, never run\n")
        builds = self.artifacts / "performance-builds"
        rust = write(builds / ("baseline" + suffix), b"synthetic Rust baseline, never run\n")
        runtime_manifest = {path.relative_to(self.workspace).as_posix(): sha(path.read_bytes())
                            for path in [cargo, lock, kernel]}
        runtime_sha = sha(json.dumps(runtime_manifest, sort_keys=True, separators=(",", ":")).encode())
        report = {"report_version": "origin.process-measurements/1",
                  "configuration": {"warmups_per_case": 2, "samples_per_case": 9, "order_seed": 2701,
                                    "unix_wait4_poll_interval_ns": 1_000_000},
                  "environment": {"platform": platform, "machine": "synthetic-test-machine",
                                  "processor": "synthetic", "logical_cpus": 1, "python": "synthetic Python",
                                  "node": "synthetic Node", "rustc": "synthetic rustc",
                                  "origin_version": "ORIGIN 0.27.0 (experimental)"},
                  "scope": SCOPE_TEXT, "provenance": {"files": []},
                  "builds": {"rust_baseline": {"command": [str(rustc), "--edition=2024", "-O", "-C",
                                                          "overflow-checks=on", str(fixtures / "baseline.rs"),
                                                          "-o", str(rust)], "wall_ns": 123,
                                               "source_sha256": sha((fixtures / "baseline.rs").read_bytes()),
                                               "executable": str(rust), "executable_sha256": sha(rust.read_bytes())},
                             "native": []}, "execution_cases": [], "frontend_cases": []}
        provenance = [*fixtures.iterdir(), cargo, lock, kernel, library, cli, *tool_paths]
        report["provenance"]["files"] = [record(path) for path in sorted(provenance)]
        out = self.artifacts / "performance-demo"
        for index, (name, kind, size) in enumerate(CASES):
            template = fixtures / ("minimal.origin" if kind == "minimal" else kind + ".origin.in")
            entry = write(out / "files" / (name + ".origin"), template.read_text().replace("__SIZE__", str(size)))
            # Modular exponentiation is only for oracle bytes; no measured code runs.
            output = (b"42\n" if kind == "minimal" else (str(pow(48271, size, 2147483647)) + "\n").encode()
                      if kind == "recurrence" else f"{size}\n0\n{size - 1}\n-1\n".encode())
            folder = builds / name
            executable = write(folder / ("program" + suffix), b"synthetic native, never run\n")
            generated = write(folder / "build/src/main.rs", "// synthetic generated source, never compiled\n")
            write(folder / "build/Cargo.toml", "# synthetic native manifest\n")
            write(folder / "build/Cargo.lock", "# synthetic native lock\n")
            emitted = {"schema_version": "origin.native/0.2", "runtime_abi": "origin.native-runtime/2",
                       "rust_source": generated.read_text()}
            write_json(folder / "emission.json", emitted)
            receipt = {"schema_version": "origin.native-build/0.1", "entry": str(entry),
                       "executable": str(executable), "profile": "release",
                       "compiler_sha256": sha(compiler.read_bytes()), "runtime_source_sha256": runtime_sha,
                       "generated_source_sha256": sha(generated.read_bytes()),
                       "executable_sha256": sha(executable.read_bytes()), "executable_bytes": executable.stat().st_size,
                       "workspace_lock_sha256": sha(lock.read_bytes()),
                       "command": ["cargo", "build", "--offline", "--locked", "--manifest-path",
                                   str(folder / "build/Cargo.toml"), "--target-dir", str(self.workspace / "target/native"),
                                   "--message-format=json", "--release"]}
            write_json(folder / "receipt.json", receipt)
            report["builds"]["native"].append({"case": name, "build_wall_ns": 321, "receipt": receipt})
            commands = {"ast": [str(compiler), "project-run", str(entry)],
                        "vm": [str(compiler), "project-run", str(entry), "--ir-vm"],
                        "native": [str(executable)], "python": [str(python), str(fixtures / "baseline.py"), kind, str(size)],
                        "node": [str(node), str(fixtures / "baseline.js"), kind, str(size)],
                        "rust": [str(rust), kind, str(size)]}
            engines = {engine: {"command": command, "executable_sha256": sha(Path(command[0]).read_bytes()),
                                **series(output, platform)} for engine, command in commands.items()}
            for engine in ["ast", "vm", "native"]:
                query = {"output": output.decode().splitlines(), "metrics": {"steps": 1, "elapsed_ns": 99 + index}}
                if engine != "ast":
                    query[engine] = {}
                write_json(out / (name + "-" + engine + ".json"), query)
            report["execution_cases"].append({"name": name, "kind": kind, "size": size,
                                             "expected_stdout": output.decode(), "source": record(entry),
                                             "sample_order": rotated(ENGINES, 2701 + index), "engines": engines})
        for index, (name, axis, scale) in enumerate(FRONTEND):
            folder = out / "files" / ("synthetic-frontend-" + name)
            if axis == "functions":
                content = "".join(f"fn work{i}(n:Int)->Int{{return n+{i};}}\n" for i in range(scale))
                write(folder / "main.origin", content + "print(work0(42));\n")
            else:
                part = "".join(f"fn work{i}(n:Int)->Int{{return n+{i};}}\n" for i in range(16))
                for i in range(scale):
                    write(folder / f"part{i:02d}.origin", part)
                imports = "".join(f'import "part{i:02d}.origin" as module{i};\n' for i in range(scale))
                write(folder / "main.origin", imports + "print(module0.work0(42));\n")
            entry = folder / "main.origin"
            modes = {}
            for mode in ["check", "native"]:
                value = {"diagnostics": []} if mode == "check" else {
                    "schema_version": "origin.native/0.2", "runtime_abi": "origin.native-runtime/2",
                    "rust_source": "// synthetic frontend result\n"}
                query_path = out / ("frontend-" + name + "-" + mode + ".json")
                write_json(query_path, value)
                output = query_path.read_bytes()
                modes[mode] = {"command": [str(compiler), "project-check" if mode == "check" else "project-native",
                                           str(entry), "--json"], **series(output, platform),
                               "stdout_sha256": sha(output), "stdout_bytes": len(output)}
            report["frontend_cases"].append({"name": name, "axis": axis, "scale": scale, "entry": str(entry),
                                            "sources": [record(path) for path in sorted(folder.glob("*.origin"))],
                                            "sample_order": rotated(["check", "native"], 2708 + index), "modes": modes})
        self.report = report

    def close(self):
        parent = (ROOT / "artifacts/performance-audit-tests").resolve()
        target = self.tree.resolve()
        if target.parent != parent or not target.name.startswith("synthetic-"):
            raise RuntimeError("refusing synthetic fixture cleanup outside owned directory")
        shutil.rmtree(target)


class PerformanceAuditTests(unittest.TestCase):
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

    def test_valid_synthetic_report_never_executes_recorded_commands(self):
        with patch("subprocess.run", side_effect=AssertionError("auditor executed a command")):
            result = self.check(copy.deepcopy(self.fixture.report))
        self.assertEqual((result["execution_cases"], result["frontend_cases"], result["samples"]), (7, 6, 594))

    def test_exact_workloads_oracles_and_counts(self):
        changes = [lambda r: r["execution_cases"].pop(), lambda r: r["frontend_cases"].pop(),
                   lambda r: r["execution_cases"][1].update(expected_stdout="1\n"),
                   lambda r: r["execution_cases"][0].update(size=False),
                   lambda r: r["frontend_cases"][0].update(scale=33),
                   lambda r: r["execution_cases"][0]["engines"]["ast"]["warmups"].pop(),
                   lambda r: r["execution_cases"][0]["engines"]["ast"]["samples"].pop(),
                   lambda r: r["execution_cases"][0]["engines"].pop("rust")]
        for change in changes:
            with self.subTest(change=change):
                self.rejected(change)

    def test_sample_numbers_outputs_and_platform_memory(self):
        for key, value in [("wall_ns", True), ("wall_ns", 0), ("wall_ns", float("inf")),
                           ("wall_ns", 2**64), ("peak_working_set_bytes", -1),
                           ("peak_commit_bytes", None), ("returncode", 1), ("stderr_bytes", 1),
                           ("stdout_bytes", True), ("stdout_sha256", "0" * 64),
                           ("memory_scope", "whole_process_tree"),
                           ("memory_backend", "unix.wait4.ru_maxrss.bytes")]:
            with self.subTest(key=key, value=value):
                self.rejected(lambda r: r["execution_cases"][0]["engines"]["ast"]["samples"][0].update({key: value}))

    def test_statistics_exclude_warmups_and_reject_fabricated_summaries(self):
        report = copy.deepcopy(self.fixture.report)
        report["execution_cases"][0]["engines"]["ast"]["warmups"][0]["wall_ns"] = 4_000_000_000
        self.check(report)
        for field, value in [("median", 1053), ("mad", 27), ("min", True), ("max", float("nan"))]:
            with self.subTest(field=field):
                self.rejected(lambda r: r["execution_cases"][0]["engines"]["ast"]["summary"]["wall_ns"].update({field: value}))
        self.rejected(lambda r: r["frontend_cases"][0]["modes"]["native"]["samples"][0].update(stdout_bytes=1))

    def test_command_rotation_and_source_provenance_mutations(self):
        for change in [lambda r: r["execution_cases"][0]["sample_order"][0].reverse(),
                       lambda r: r["frontend_cases"][0]["sample_order"][0].reverse(),
                       lambda r: r["execution_cases"][0]["engines"]["vm"]["command"].pop(),
                       lambda r: r["execution_cases"][0]["engines"]["python"]["command"].append("--extra"),
                       lambda r: r["provenance"]["files"][0].update(sha256="0" * 64),
                       lambda r: r["provenance"]["files"].pop(),
                       lambda r: r["execution_cases"][0]["source"].update(sha256="0" * 64),
                       lambda r: r["execution_cases"][0]["engines"]["native"].update(executable_sha256="0" * 64),
                       lambda r: r["builds"]["rust_baseline"]["command"].__setitem__(4, "overflow-checks=off"),
                       lambda r: r["builds"]["native"][0]["receipt"].update(generated_source_sha256="0" * 64)]:
            with self.subTest(change=change):
                self.rejected(change)
        external = self.fixture.tree / "external/python.exe"
        self.rejected(lambda r: r["provenance"]["files"][0].update(path=str(external), sha256=sha(external.read_bytes())))

    def test_changed_retained_sources_emission_and_receipt_fail(self):
        paths = [self.fixture.artifacts / "performance-builds/minimal/build/src/main.rs",
                 self.fixture.artifacts / "performance-builds/minimal/emission.json",
                 self.fixture.artifacts / "performance-builds/minimal/receipt.json",
                 self.fixture.artifacts / "performance-demo/frontend-functions32-native.json"]
        for path in paths:
            before = path.read_bytes()
            try:
                write(path, before + b"\nchanged")
                with self.subTest(path=path.name), self.assertRaises((AuditError, json.JSONDecodeError)):
                    self.check(copy.deepcopy(self.fixture.report))
            finally:
                write(path, before)
        report = copy.deepcopy(self.fixture.report)
        source = Path(report["frontend_cases"][0]["entry"])
        before = source.read_bytes()
        try:
            write(source, before.replace(b"return n+0", b"return n+999", 1))
            report["frontend_cases"][0]["sources"][0] = record(source)
            with self.assertRaises(AuditError):
                self.check(report)
        finally:
            write(source, before)

    def test_linux_and_darwin_memory_units_and_null_commit(self):
        for platform in ["linux", "darwin"]:
            fixture = SyntheticFixture(platform)
            try:
                result = audit_document(fixture.report, fixture.workspace, fixture.artifacts)
                self.assertEqual(result["samples"], 594)
                changed = copy.deepcopy(fixture.report)
                changed["execution_cases"][0]["engines"]["ast"]["samples"][0]["peak_commit_bytes"] = 1
                with self.assertRaises(AuditError):
                    audit_document(changed, fixture.workspace, fixture.artifacts)
                changed = copy.deepcopy(fixture.report)
                changed["execution_cases"][0]["engines"]["ast"]["samples"][0]["memory_backend"] = (
                    "unix.wait4.ru_maxrss.bytes" if platform == "linux" else "unix.wait4.ru_maxrss.KiB_to_bytes")
                with self.assertRaises(AuditError):
                    audit_document(changed, fixture.workspace, fixture.artifacts)
            finally:
                fixture.close()

    def test_json_loader_rejects_nonfinite_and_duplicate_fields(self):
        path = self.fixture.tree / "synthetic-invalid.json"
        for text in ['{"wall":NaN}', '{"wall":Infinity}', '{"wall":1,"wall":2}']:
            write(path, text)
            with self.subTest(text=text), self.assertRaises(AuditError):
                load_json(path)


if __name__ == "__main__":
    unittest.main()
