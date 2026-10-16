"""Independently audit retained process-performance evidence; never run commands.

This checks internal consistency, bounded workload oracles, retained bytes and
provenance. It is not an attestation that untrusted timing data was acquired by
the stated instrument, and imports neither the client nor its process runner.
"""
import argparse
import hashlib
import json
import math
import os
from pathlib import Path
import random
import re
import statistics

ROOT = Path(__file__).resolve().parents[1]
CASES = [("minimal", "minimal", 0)] + [
    (f"recurrence-{n}", "recurrence", n) for n in [32, 64, 128]
] + [(f"listcopy-{n}", "listcopy", n) for n in [256, 4096, 32768]]
FRONTEND = [(f"functions{n}", "functions", n) for n in [32, 128, 512]] + [
    (f"modules{n}", "modules", n) for n in [1, 8, 32]
]
ENGINES = ["ast", "vm", "native", "python", "node", "rust"]
SCOPE = "direct_child_lifetime_high_water_mark"
SCOPE_TEXT = "Serial full-process observations with two warmups and uncontrolled caches; wall_ns includes parent observer, pipe-drain and reaper overhead; Unix wait4 polling interval 1000000 ns; direct-child memory only; no speed threshold or universal ranking"


class AuditError(ValueError):
    pass


def require(condition, message):
    if not condition:
        raise AuditError(message)


def object_fields(value, fields, label):
    require(isinstance(value, dict) and set(value) == set(fields), label + " fields")


def integer(value, label, minimum=0):
    require(type(value) is int and minimum <= value <= 2**64 - 1, label + " integer/range")


def digest(value, label):
    require(isinstance(value, str) and len(value) == 64
            and all(c in "0123456789abcdef" for c in value), label + " SHA256")


def finite_tree(value):
    if isinstance(value, float):
        require(math.isfinite(value), "nonfinite numeric value")
    elif isinstance(value, dict):
        for child in value.values():
            finite_tree(child)
    elif isinstance(value, list):
        for child in value:
            finite_tree(child)


def load_json(path, limit=96 * 1_048_576):
    def pairs(items):
        result = {}
        for key, value in items:
            require(key not in result, "duplicate JSON key: " + key)
            result[key] = value
        return result
    def constant(value):
        raise AuditError("nonfinite JSON constant: " + value)
    with Path(path).open("rb") as stream:
        data = stream.read(limit + 1)
    require(len(data) <= limit, "JSON document capacity")
    return json.loads(data, object_pairs_hook=pairs, parse_constant=constant)


def sha_bytes(data):
    return hashlib.sha256(data).hexdigest()


def file_sha(path):
    hasher = hashlib.sha256()
    with path.open("rb") as stream:
        for chunk in iter(lambda: stream.read(1_048_576), b""):
            hasher.update(chunk)
    return hasher.hexdigest()


def oracle(kind, size):
    if kind == "minimal":
        return b"42\n"
    if kind == "recurrence":
        return (str(pow(48271, size, 2147483647)) + "\n").encode("ascii")
    return f"{size}\n0\n{size - 1}\n-1\n".encode("ascii")


def rotations(names, seed):
    order = list(names)
    random.Random(seed).shuffle(order)
    return [order[index % len(order):] + order[:index % len(order)] for index in range(9)]


def stats(values):
    median = statistics.median(values)
    return {"min": min(values), "median": median, "max": max(values),
            "mad": statistics.median([abs(value - median) for value in values])}


class Auditor:
    def __init__(self, workspace, artifact_root):
        self.workspace = Path(workspace).resolve(strict=True)
        self.artifact_root = Path(artifact_root).resolve(strict=True)
        require(self.artifact_root.is_relative_to(self.workspace), "artifact root escapes workspace")
        self.files = {}
        self.samples = 0

    def path(self, value, label, contained=True):
        require(isinstance(value, str) and Path(value).is_absolute(), label + " absolute path")
        try:
            path = Path(value).resolve(strict=True)
        except (OSError, RuntimeError) as error:
            raise AuditError(label + " unavailable file") from error
        require(path.is_file(), label + " regular file")
        require(not contained or path.is_relative_to(self.workspace), label + " escapes workspace")
        return path

    def file(self, item, label):
        object_fields(item, ["path", "sha256"], label)
        path = self.path(item["path"], label)
        digest(item["sha256"], label)
        actual = file_sha(path)
        require(actual == item["sha256"], label + " file hash")
        self.files[str(path)] = actual
        return path

    def output_file(self, path, sha, size, label):
        path = self.path(str(path), label)
        digest(sha, label)
        integer(size, label + " byte count", 1)
        require(path.stat().st_size == size and file_sha(path) == sha, label + " retained output bytes/hash")

    def sample(self, sample, expected_sha, expected_size, platform):
        object_fields(sample, ["returncode", "stdout_sha256", "stdout_bytes", "stderr_bytes",
                               "wall_ns", "peak_working_set_bytes", "peak_commit_bytes",
                               "memory_backend", "memory_scope"], "sample")
        integer(sample["returncode"], "sample returncode")
        require(sample["returncode"] == 0, "sample unsuccessful child")
        integer(sample["stdout_bytes"], "sample stdout bytes", 1)
        digest(sample["stdout_sha256"], "sample stdout")
        require(sample["stdout_sha256"] == expected_sha and sample["stdout_bytes"] == expected_size,
                "sample output oracle/hash/size")
        integer(sample["stderr_bytes"], "sample stderr bytes")
        require(sample["stderr_bytes"] == 0, "sample stderr is not empty")
        integer(sample["wall_ns"], "sample wall", 1)
        integer(sample["peak_working_set_bytes"], "sample peak memory", 1)
        require(sample["memory_scope"] == SCOPE, "sample memory scope")
        if platform == "windows":
            backend = "windows.K32GetProcessMemoryInfo.CPython_Popen_handle"
            integer(sample["peak_commit_bytes"], "sample peak commit", 1)
        elif platform == "linux":
            backend = "unix.wait4.ru_maxrss.KiB_to_bytes"
            require(sample["peak_commit_bytes"] is None, "Unix commit must be null")
        else:
            backend = "unix.wait4.ru_maxrss.bytes"
            require(sample["peak_commit_bytes"] is None, "Unix commit must be null")
        require(sample["memory_backend"] == backend, "sample memory backend/platform")
        self.samples += 1

    def series(self, item, expected_sha, expected_size, platform):
        require(isinstance(item["warmups"], list) and len(item["warmups"]) == 2,
                "warmup count")
        require(isinstance(item["samples"], list) and len(item["samples"]) == 9,
                "measured sample count")
        for sample in item["warmups"] + item["samples"]:
            self.sample(sample, expected_sha, expected_size, platform)
        summary = item["summary"]
        object_fields(summary, ["wall_ns", "peak_working_set_bytes", "peak_commit_bytes"], "summary")
        for key in ["wall_ns", "peak_working_set_bytes", "peak_commit_bytes"]:
            if key == "peak_commit_bytes" and platform != "windows":
                require(summary[key] is None, "Unix commit summary must be null")
                continue
            object_fields(summary[key], ["min", "median", "max", "mad"], "summary " + key)
            for field, value in summary[key].items():
                integer(value, "summary " + key + "." + field)
            require(summary[key] == stats([sample[key] for sample in item["samples"]]),
                    "summary statistics exclude warmups and match samples: " + key)

    def executable(self, command, sha, label, contained=True):
        require(isinstance(command, list) and command and all(isinstance(s, str) and s for s in command),
                label + " command argv")
        path = self.path(command[0], label + " executable", contained)
        digest(sha, label + " executable")
        require(file_sha(path) == sha, label + " executable hash")
        return path


def audit_document(report, workspace=ROOT, artifact_root=None):
    """Validate one already loaded report; tests use clearly synthetic fixtures."""
    finite_tree(report)
    object_fields(report, ["report_version", "configuration", "environment", "scope", "provenance",
                           "builds", "execution_cases", "frontend_cases"], "report")
    require(report["report_version"] == "origin.process-measurements/1", "report version")
    require(report["configuration"] == {"warmups_per_case": 2, "samples_per_case": 9, "order_seed": 2701,
                                        "unix_wait4_poll_interval_ns": 1_000_000}
            and all(type(v) is int for v in report["configuration"].values()), "measurement configuration")
    require(report["scope"] == SCOPE_TEXT, "measurement scope")
    audit = Auditor(workspace, artifact_root or Path(workspace) / "artifacts")
    environment = report["environment"]
    object_fields(environment, ["platform", "machine", "processor", "logical_cpus", "python",
                                "node", "rustc", "origin_version"], "environment")
    require(all(isinstance(environment[k], str) for k in environment if k != "logical_cpus"),
            "environment strings")
    require(all(environment[k] for k in ["platform", "machine", "python", "node", "rustc", "origin_version"]),
            "environment identification")
    if environment["logical_cpus"] is not None:
        integer(environment["logical_cpus"], "logical CPUs", 1)
    platform_text = environment["platform"].lower()
    platform = "windows" if platform_text.startswith(("windows", "win32")) else (
        "linux" if platform_text.startswith("linux") else "darwin" if platform_text.startswith(("darwin", "macos")) else None)
    require(platform is not None, "unsupported memory platform")
    object_fields(report["provenance"], ["files"], "provenance")
    require(isinstance(report["provenance"]["files"], list) and report["provenance"]["files"],
            "provenance inventory")
    provenance = {}
    for item in report["provenance"]["files"]:
        path = audit.file(item, "provenance")
        require(path not in provenance, "duplicate provenance path")
        provenance[path] = item["sha256"]
    require(isinstance(report["execution_cases"], list) and len(report["execution_cases"]) == 7,
            "exact seven execution cases")
    require(isinstance(report["frontend_cases"], list) and len(report["frontend_cases"]) == 6,
            "exact six frontend cases")
    # Build/command provenance and retained source relations are checked below.
    return _audit_cases(audit, report, provenance, platform)


def _audit_cases(audit, report, provenance, platform):
    workspace, artifacts = audit.workspace, audit.artifact_root
    fixtures = workspace / "experiments/performance"
    out, builds = artifacts / "performance-demo", artifacts / "performance-builds"
    suffix = ".exe" if platform == "windows" else ""
    compiler = audit.path(str(workspace / "target/release" / ("origin" + suffix)), "release compiler")
    compiler_sha = file_sha(compiler)
    manifest = (workspace / "Cargo.toml").read_text(encoding="utf-8")
    package = re.search(r"(?ms)^\[package\]\s*\n(.*?)(?=^\[|\Z)", manifest)
    version = re.search(r'^version\s*=\s*"([0-9A-Za-z.+-]+)"\s*$', package[1], re.M) if package else None
    require(version is not None, "literal Cargo package version")
    require(report["environment"]["origin_version"] == "ORIGIN " + version[1] + " (experimental)",
            "compiler version provenance")
    expected_provenance = {path.resolve() for path in fixtures.iterdir() if path.is_file()}
    expected_provenance.update(workspace / path for path in [
        "Cargo.toml", "Cargo.lock", "tools/process_measure.py", "tools/performance_demo.py",
        "tools/test_process_measure.py", "tools/test_performance_demo.py", "tools/build_native.py"])
    expected_provenance.update(path.resolve() for folder in [workspace / "compiler", workspace / "cli"]
                               for path in folder.rglob("*") if path.is_file() and path.suffix in [".rs", ".origin"])
    require(set(provenance) == expected_provenance, "complete exact source provenance inventory")
    native_inputs = [workspace / "Cargo.toml", workspace / "Cargo.lock", *(workspace / "compiler").rglob("*.rs")]
    native_manifest = {path.relative_to(workspace).as_posix(): file_sha(path) for path in sorted(native_inputs)}
    runtime_sha = sha_bytes(json.dumps(native_manifest, sort_keys=True, separators=(",", ":")).encode("utf-8"))
    lock_sha = file_sha(workspace / "Cargo.lock")
    expected_inventory = [{"name": name, "kind": kind, "size": size,
                           "origin": "minimal.origin" if kind == "minimal" else kind + ".origin.in"}
                          for name, kind, size in CASES]
    require(load_json(fixtures / "cases.json") == expected_inventory, "trusted workload inventory")
    object_fields(report["builds"], ["rust_baseline", "native"], "builds")
    rust = report["builds"]["rust_baseline"]
    object_fields(rust, ["command", "wall_ns", "source_sha256", "executable", "executable_sha256"], "Rust build")
    integer(rust["wall_ns"], "Rust build wall", 1)
    rust_executable = audit.path(rust["executable"], "Rust baseline")
    require(rust_executable == (builds / ("baseline" + suffix)).resolve(), "Rust baseline output location")
    require(rust["executable_sha256"] == file_sha(rust_executable), "Rust build executable hash")
    require(rust["source_sha256"] == file_sha(fixtures / "baseline.rs"), "Rust build source hash")
    rust_command = rust["command"]
    require(isinstance(rust_command, list) and len(rust_command) == 8, "Rust build command")
    rustc = audit.path(rust_command[0], "installed rustc", contained=False)
    require(Path(rust_command[0]).name.lower() in ["rustc", "rustc.exe"], "Rust compiler identity")
    require(rust_command[1:] == ["--edition=2024", "-O", "-C", "overflow-checks=on",
                                str(fixtures / "baseline.rs"), "-o", str(rust_executable)],
            "Rust build command flags/source/output")
    native = report["builds"]["native"]
    require(isinstance(native, list) and len(native) == len(CASES), "native build count")
    receipts = {}
    for record, (name, _, _) in zip(native, CASES):
        object_fields(record, ["case", "build_wall_ns", "receipt"], "native build")
        require(record["case"] == name, "native build case order")
        integer(record["build_wall_ns"], "native build wall", 1)
        receipt = record["receipt"]
        object_fields(receipt, ["schema_version", "entry", "executable", "profile", "compiler_sha256",
                                "runtime_source_sha256", "generated_source_sha256", "executable_sha256",
                                "executable_bytes", "workspace_lock_sha256", "command"], "native receipt")
        folder = builds / name
        receipt_file = audit.path(str(folder / "receipt.json"), "retained native receipt")
        require(load_json(receipt_file) == receipt, "inline and retained build receipts differ")
        require(receipt["schema_version"] == "origin.native-build/0.1" and receipt["profile"] == "release",
                "native build contract/profile")
        entry = audit.path(receipt["entry"], "native entry")
        require(entry == (out / "files" / (name + ".origin")).resolve(), "native entry location")
        executable = audit.path(receipt["executable"], "native executable")
        require(executable == (folder / ("program" + suffix)).resolve(), "native executable location")
        integer(receipt["executable_bytes"], "native executable bytes", 1)
        require(receipt["executable_bytes"] == executable.stat().st_size, "native executable byte count")
        for key, expected in [("compiler_sha256", compiler_sha), ("runtime_source_sha256", runtime_sha),
                              ("executable_sha256", file_sha(executable)), ("workspace_lock_sha256", lock_sha)]:
            digest(receipt[key], "native receipt " + key)
            require(receipt[key] == expected, "native receipt " + key)
        generated = audit.path(str(folder / "build/src/main.rs"), "generated native source")
        digest(receipt["generated_source_sha256"], "generated native source")
        require(receipt["generated_source_sha256"] == file_sha(generated), "generated native source hash")
        emitted = load_json(audit.path(str(folder / "emission.json"), "retained native emission"))
        require(emitted.get("schema_version") == "origin.native/0.2"
                and emitted.get("runtime_abi") == "origin.native-runtime/2"
                and isinstance(emitted.get("rust_source"), str), "native emission contract")
        require(sha_bytes(emitted["rust_source"].encode("utf-8")) == receipt["generated_source_sha256"],
                "native emission/source correspondence")
        require(receipt["command"] == ["cargo", "build", "--offline", "--locked", "--manifest-path",
                                       str(folder / "build/Cargo.toml"), "--target-dir", str(workspace / "target/native"),
                                       "--message-format=json", "--release"], "native build command")
        audit.path(str(folder / "build/Cargo.toml"), "native build manifest")
        audit.path(str(folder / "build/Cargo.lock"), "native build lock")
        receipts[name] = receipt

    shared_executables = {}
    for index, (case, (name, kind, size)) in enumerate(zip(report["execution_cases"], CASES)):
        object_fields(case, ["name", "kind", "size", "expected_stdout", "source", "sample_order", "engines"], "execution case")
        integer(case["size"], "execution case size")
        require((case["name"], case["kind"], case["size"]) == (name, kind, size), "execution case identity/order")
        expected = oracle(kind, size)
        require(case["expected_stdout"] == expected.decode("ascii"), "independent workload oracle")
        source = audit.file(case["source"], "execution source")
        require(source == (out / "files" / (name + ".origin")).resolve(), "execution source location")
        template = (fixtures / ("minimal.origin" if kind == "minimal" else kind + ".origin.in")).read_text(encoding="utf-8")
        require(template.count("__SIZE__") == (0 if kind == "minimal" else 1), "trusted template size marker")
        require(source.read_bytes() == template.replace("__SIZE__", str(size)).encode("utf-8"),
                "execution source/template correspondence")
        require(case["sample_order"] == rotations(ENGINES, 2701 + index), "execution deterministic sample rotation")
        object_fields(case["engines"], ENGINES, "execution engines")
        for engine in ENGINES:
            item = case["engines"][engine]
            object_fields(item, ["command", "executable_sha256", "warmups", "samples", "summary"], "execution engine")
            executable = audit.executable(item["command"], item["executable_sha256"], engine,
                                          contained=engine not in ["python", "node"])
            if engine == "ast":
                expected_command = [str(compiler), "project-run", str(source)]
            elif engine == "vm":
                expected_command = [str(compiler), "project-run", str(source), "--ir-vm"]
            elif engine == "native":
                expected_command = [receipts[name]["executable"]]
            elif engine == "rust":
                expected_command = [str(rust_executable), kind, str(size)]
            else:
                command_name = Path(item["command"][0]).name.lower()
                require((re.fullmatch(r"python(?:[0-9]+(?:\.[0-9]+)*)?(?:\.exe)?", command_name) is not None)
                        if engine == "python" else command_name in ["node", "node.exe"],
                        engine + " installed executable identity")
                expected_command = [item["command"][0], str(fixtures / ("baseline.py" if engine == "python" else "baseline.js")), kind, str(size)]
            require(item["command"] == expected_command, engine + " command provenance")
            if engine in ["python", "node"]:
                if engine not in shared_executables:
                    shared_executables[engine] = (item["command"][0], str(executable), item["executable_sha256"])
                require(shared_executables[engine] == (item["command"][0], str(executable), item["executable_sha256"]),
                        engine + " executable changed across cases")
            audit.series(item, sha_bytes(expected), len(expected), platform)
        checked = []
        for engine in ["ast", "vm", "native"]:
            query = load_json(audit.path(str(out / (name + "-" + engine + ".json")), "execution query"))
            require(query.get("output") == expected.decode("ascii").splitlines(), "execution query output oracle")
            query.pop("vm", None)
            query.pop("native", None)
            require(isinstance(query.get("metrics"), dict), "execution query metrics")
            query["metrics"].pop("elapsed_ns", None)
            checked.append(query)
        require(checked[0] == checked[1] == checked[2], "execution query engine equivalence")

    for index, (case, (name, axis, scale)) in enumerate(zip(report["frontend_cases"], FRONTEND)):
        object_fields(case, ["name", "axis", "scale", "entry", "sources", "sample_order", "modes"], "frontend case")
        integer(case["scale"], "frontend scale", 1)
        require((case["name"], case["axis"], case["scale"]) == (name, axis, scale), "frontend axes/scales/order")
        entry = audit.path(case["entry"], "frontend entry")
        require(entry.name == "main.origin" and entry.is_relative_to(out / "files"), "frontend entry location")
        require(isinstance(case["sources"], list), "frontend source inventory")
        sources = {}
        for source in case["sources"]:
            path = audit.file(source, "frontend source")
            require(path.parent == entry.parent and path.name not in sources, "frontend source identity")
            sources[path.name] = path.read_bytes()
        functions = lambda count: "\n".join(f"fn work{i}(n:Int)->Int{{return n+{i};}}" for i in range(count)) + "\n"
        if axis == "functions":
            expected_sources = {"main.origin": (functions(scale) + "print(work0(42));\n").encode("utf-8")}
        else:
            expected_sources = {f"part{i:02d}.origin": functions(16).encode("utf-8") for i in range(scale)}
            imports = "\n".join(f'import "part{i:02d}.origin" as module{i};' for i in range(scale))
            expected_sources["main.origin"] = (imports + "\nprint(module0.work0(42));\n").encode("utf-8")
        require(sources == expected_sources, "frontend scale/source content")
        require({path.name for path in entry.parent.glob("*.origin")} == set(sources), "frontend full source inventory")
        require(case["sample_order"] == rotations(["check", "native"], 2701 + len(CASES) + index),
                "frontend deterministic sample rotation")
        object_fields(case["modes"], ["check", "native"], "frontend modes")
        for mode in ["check", "native"]:
            item = case["modes"][mode]
            object_fields(item, ["command", "warmups", "samples", "summary", "stdout_sha256", "stdout_bytes"], "frontend mode")
            expected_command = [str(compiler), "project-check" if mode == "check" else "project-native", str(entry), "--json"]
            require(item["command"] == expected_command, "frontend command provenance")
            output_path = out / ("frontend-" + name + "-" + mode + ".json")
            audit.output_file(output_path, item["stdout_sha256"], item["stdout_bytes"], "frontend query")
            query = load_json(output_path)
            if mode == "check":
                require(query.get("diagnostics") == [], "frontend check failed")
            else:
                require(query.get("schema_version") == "origin.native/0.2"
                        and query.get("runtime_abi") == "origin.native-runtime/2"
                        and isinstance(query.get("rust_source"), str)
                        and len(query["rust_source"].encode("utf-8")) <= 32 * 1_048_576,
                        "frontend native emission contract/capacity")
            audit.series(item, item["stdout_sha256"], item["stdout_bytes"], platform)
    return {"execution_cases": len(CASES), "frontend_cases": len(FRONTEND), "samples": audit.samples,
            "source_files": len(audit.files)}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    default_root = Path(os.environ.get("ORIGIN_ARTIFACT_DIR", ROOT / "artifacts"))
    parser.add_argument("--report", type=Path, default=default_root / "measurements/process.json")
    options = parser.parse_args()
    report_path = options.report.resolve(strict=True)
    summary = audit_document(load_json(report_path), ROOT, report_path.parent.parent)
    print(f"Independent performance audit passed: {summary['execution_cases']} execution cases, "
          f"{summary['frontend_cases']} frontend cases, {summary['samples']} captured children.")


if __name__ == "__main__":
    main()
