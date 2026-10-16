"""Correctness-matched full-process latency and OS peak-memory observations.

This serial client records observations without speed thresholds. Ordinary
stdout is identical across execution paths; compiler JSON/metering queries are
verified separately. Native build durations cover the complete build helper;
no Cargo/rustc/linker process-tree memory claim is made.
"""
import hashlib
import json
import os
from pathlib import Path
import platform
import random
import shutil
import statistics
import subprocess
import sys
import tempfile
import time

from build_native import build
from demo_support import ARTIFACT_ROOT, ROOT
from process_measure import UNIX_POLL_INTERVAL_SECONDS, run


SEED = 2701
WARMUPS = 2
SAMPLES = 9
ENGINES = ["ast", "vm", "native", "python", "node", "rust"]
FIXTURES = ROOT / "experiments/performance"
OUT = ARTIFACT_ROOT / "performance-demo"
BUILDS = ARTIFACT_ROOT / "performance-builds"
MEASUREMENTS = ARTIFACT_ROOT / "measurements"
RELEASE = ROOT / "target/release" / ("origin.exe" if os.name == "nt" else "origin")


def sha(data):
    return hashlib.sha256(data).hexdigest()


def file_record(path):
    path = Path(path).resolve()
    if not path.is_relative_to(ROOT):
        raise RuntimeError("measurement provenance file escaped workspace: " + str(path))
    return {"path": str(path), "sha256": sha(path.read_bytes())}


def save(name, data):
    json.loads(data)
    (OUT / (name + ".json")).write_bytes(data)


def version(command):
    measured = run(command, timeout=30)
    assert measured.returncode == 0 and not measured.stderr, (command, measured)
    return measured.stdout.decode("utf-8").strip()


def installed_command(name):
    path = shutil.which(name)
    if not path:
        raise RuntimeError("performance suite requires installed " + name)
    # Preserve the selected command's name. In particular, Unix rustup proxies
    # can be symlinks to rustup, whose dispatch depends on the invoked argv[0].
    # Canonicalizing a command is different from resolving a file for hashing.
    return str(Path(path).absolute())


def order(labels, case_index):
    values = list(labels)
    random.Random(SEED + case_index).shuffle(values)
    return [values[i % len(values):] + values[:i % len(values)] for i in range(SAMPLES)]


def sample(result):
    return {
        "returncode": result.returncode,
        "stdout_sha256": sha(result.stdout),
        "stdout_bytes": len(result.stdout),
        "stderr_bytes": len(result.stderr),
        "wall_ns": result.wall_ns,
        "peak_working_set_bytes": result.peak_working_set_bytes,
        "peak_commit_bytes": result.peak_commit_bytes,
        "memory_backend": result.memory_backend,
        "memory_scope": result.memory_scope,
    }


def statistics_for(samples):
    result = {}
    for key in ("wall_ns", "peak_working_set_bytes", "peak_commit_bytes"):
        values = [s[key] for s in samples]
        if all(v is None for v in values):
            result[key] = None
            continue
        assert all(isinstance(v, int) and v > 0 for v in values), (key, values)
        median = statistics.median(values)
        result[key] = {
            "min": min(values), "median": median, "max": max(values),
            "mad": statistics.median(abs(v - median) for v in values),
        }
    return result


def expected(case):
    if case["kind"] == "minimal":
        return b"42\n"
    if case["kind"] == "recurrence":
        # Modular exponentiation is independent of the baselines' update loop.
        return (str(pow(48271, case["size"], 2147483647)) + "\n").encode("ascii")
    assert case["kind"] == "listcopy"
    return f"{case['size']}\n0\n{case['size'] - 1}\n-1\n".encode("ascii")


def comparable(value):
    value = json.loads(json.dumps(value))
    value.pop("vm", None)
    value.pop("native", None)
    value["metrics"].pop("elapsed_ns")
    return value


def query(name, command, cap=1_048_576):
    measured = run([*command, "--json"], timeout=60, output_limit=cap)
    assert measured.returncode == 0 and not measured.stderr, (name, measured)
    save(name, measured.stdout)
    return json.loads(measured.stdout)


def frontend_tree(axis, scale):
    folder = Path(tempfile.mkdtemp(prefix=f"frontend-{axis}{scale}-", dir=OUT / "files"))
    if axis == "functions":
        lines = [f"fn work{i}(n:Int)->Int{{return n+{i};}}" for i in range(scale)]
        (folder / "main.origin").write_text("\n".join(lines) + "\nprint(work0(42));\n",
                                          encoding="utf-8", newline="\n")
    else:
        imports = []
        for module in range(scale):
            filename = f"part{module:02d}.origin"
            text = "\n".join(f"fn work{i}(n:Int)->Int{{return n+{i};}}" for i in range(16))
            (folder / filename).write_text(text + "\n", encoding="utf-8", newline="\n")
            imports.append(f'import "{filename}" as module{module};')
        (folder / "main.origin").write_text("\n".join(imports) + "\nprint(module0.work0(42));\n",
                                          encoding="utf-8", newline="\n")
    return folder


def main():
    for folder in (OUT, BUILDS, MEASUREMENTS):
        if not folder.resolve().is_relative_to(ROOT):
            raise RuntimeError("performance output must remain inside workspace")
        folder.mkdir(parents=True, exist_ok=True)
    (OUT / "files").mkdir(exist_ok=True)
    if not RELEASE.is_file():
        raise RuntimeError("build the release ORIGIN CLI before running performance_demo.py")
    node = installed_command("node")
    rustc = installed_command("rustc")
    inventory = json.loads((FIXTURES / "cases.json").read_text(encoding="utf-8"))
    admitted = [("minimal", "minimal", 0, "minimal.origin")]
    admitted += [(f"recurrence-{n}", "recurrence", n, "recurrence.origin.in") for n in (32, 64, 128)]
    admitted += [(f"listcopy-{n}", "listcopy", n, "listcopy.origin.in") for n in (256, 4096, 32768)]
    assert inventory == [{"name": name, "kind": kind, "size": size, "origin": source}
                         for name, kind, size, source in admitted], "unexpected performance inventory"
    provenance_paths = [*FIXTURES.iterdir(), ROOT / "Cargo.toml", ROOT / "Cargo.lock",
                        ROOT / "tools/process_measure.py", ROOT / "tools/performance_demo.py",
                        ROOT / "tools/test_process_measure.py", ROOT / "tools/test_performance_demo.py",
                        ROOT / "tools/build_native.py"]
    provenance_paths += [p for folder in (ROOT / "compiler", ROOT / "cli")
                         for p in folder.rglob("*") if p.is_file() and p.suffix in (".rs", ".origin")]
    provenance = [file_record(p) for p in sorted(set(provenance_paths)) if p.is_file()]
    report = {
        "report_version": "origin.process-measurements/1",
        "configuration": {"warmups_per_case": WARMUPS, "samples_per_case": SAMPLES,
                          "order_seed": SEED,
                          "unix_wait4_poll_interval_ns": int(UNIX_POLL_INTERVAL_SECONDS * 1_000_000_000)},
        "environment": {
            "platform": sys.platform, "machine": platform.machine(),
            "processor": os.environ.get("PROCESSOR_IDENTIFIER", platform.processor()),
            "logical_cpus": os.cpu_count(), "python": sys.version,
            "node": version([node, "--version"]),
            "rustc": version([rustc, "--version", "--verbose"]),
            "origin_version": version([str(RELEASE), "--version"]),
        },
        "scope": "Serial full-process observations with two warmups and uncontrolled caches; wall_ns includes parent observer, pipe-drain and reaper overhead; Unix wait4 polling interval 1000000 ns; direct-child memory only; no speed threshold or universal ranking",
        "provenance": {"files": provenance},
        "builds": {"rust_baseline": None, "native": []},
        "execution_cases": [], "frontend_cases": [],
    }
    immutable_executables = {str(RELEASE): sha(RELEASE.read_bytes()),
                             sys.executable: sha(Path(sys.executable).read_bytes()),
                             node: sha(Path(node).read_bytes())}
    rust_exe = BUILDS / ("baseline.exe" if os.name == "nt" else "baseline")
    rust_command = [rustc, "--edition=2024", "-O", "-C", "overflow-checks=on",
                    str(FIXTURES / "baseline.rs"), "-o", str(rust_exe)]
    started = time.perf_counter_ns()
    compiled = subprocess.run(rust_command, capture_output=True, timeout=180, cwd=ROOT)
    rust_wall = time.perf_counter_ns() - started
    (BUILDS / "rust-build.stdout.log").write_bytes(compiled.stdout)
    (BUILDS / "rust-build.stderr.log").write_bytes(compiled.stderr)
    assert compiled.returncode == 0, ("Rust baseline compilation failed", compiled.stderr[:4000])
    immutable_executables[str(rust_exe)] = sha(rust_exe.read_bytes())
    report["builds"]["rust_baseline"] = {
        "command": rust_command, "wall_ns": rust_wall,
        "source_sha256": sha((FIXTURES / "baseline.rs").read_bytes()),
        "executable": str(rust_exe), "executable_sha256": immutable_executables[str(rust_exe)],
    }

    for case_index, case in enumerate(inventory):
        name = case["name"]
        source = (FIXTURES / case["origin"]).read_text(encoding="utf-8")
        if case["kind"] != "minimal":
            assert source.count("__SIZE__") == 1
            source = source.replace("__SIZE__", str(case["size"]))
        entry = OUT / "files" / (name + ".origin")
        entry.write_text(source, encoding="utf-8", newline="\n")
        oracle = expected(case)
        source_record = file_record(entry)
        started = time.perf_counter_ns()
        receipt = build(entry, BUILDS / name, RELEASE, release=True)
        build_wall = time.perf_counter_ns() - started
        report["builds"]["native"].append({"case": name, "build_wall_ns": build_wall, "receipt": receipt})
        native = Path(receipt["executable"])
        immutable_executables[str(native)] = sha(native.read_bytes())
        commands = {
            "ast": [str(RELEASE), "project-run", str(entry)],
            "vm": [str(RELEASE), "project-run", str(entry), "--ir-vm"],
            "native": [str(native)],
            "python": [sys.executable, str(FIXTURES / "baseline.py"), case["kind"], str(case["size"])],
            "node": [node, str(FIXTURES / "baseline.js"), case["kind"], str(case["size"])],
            "rust": [str(rust_exe), case["kind"], str(case["size"])],
        }
        correctness = []
        for engine in ("ast", "vm", "native"):
            value = query(name + "-" + engine, [*commands[engine], "--metrics"])
            assert value["output"] == oracle.decode("ascii").splitlines(), (name, engine, value)
            correctness.append(comparable(value))
        assert correctness[0] == correctness[1] == correctness[2], (name, correctness)
        rotations = order(ENGINES, case_index)
        engines = {engine: {"command": command,
                            "executable_sha256": immutable_executables[command[0]],
                            "warmups": [], "samples": []}
                   for engine, command in commands.items()}
        for phase, count in (("warmups", WARMUPS), ("samples", SAMPLES)):
            for repetition in range(count):
                for engine in rotations[repetition]:
                    measured = run(commands[engine], timeout=30)
                    assert measured.returncode == 0 and not measured.stderr and measured.stdout == oracle, (
                        name, engine, measured)
                    engines[engine][phase].append(sample(measured))
        for engine in engines.values():
            engine["summary"] = statistics_for(engine["samples"])
        assert file_record(entry) == source_record, "execution source changed during measurements"
        report["execution_cases"].append({
            "name": name, "kind": case["kind"], "size": case["size"],
            "expected_stdout": oracle.decode("ascii"), "source": source_record,
            "sample_order": rotations, "engines": engines,
        })

    frontend_specs = [("functions", n) for n in (32, 128, 512)]
    frontend_specs += [("modules", n) for n in (1, 8, 32)]
    for index, (axis, scale) in enumerate(frontend_specs):
        name = axis + str(scale)
        folder = frontend_tree(axis, scale)
        entry = folder / "main.origin"
        sources = [file_record(path) for path in sorted(folder.glob("*.origin"))]
        commands = {"check": [str(RELEASE), "project-check", str(entry), "--json"],
                    "native": [str(RELEASE), "project-native", str(entry), "--json"]}
        rotations = order(["check", "native"], len(inventory) + index)
        modes = {mode: {"command": command, "warmups": [], "samples": []}
                 for mode, command in commands.items()}
        for phase, count in (("warmups", WARMUPS), ("samples", SAMPLES)):
            for repetition in range(count):
                for mode in rotations[repetition]:
                    measured = run(commands[mode], timeout=60, output_limit=64 * 1_048_576)
                    assert measured.returncode == 0 and not measured.stderr, (name, mode, measured)
                    value = json.loads(measured.stdout)
                    if mode == "check":
                        assert value["diagnostics"] == []
                    else:
                        assert value["schema_version"] == "origin.native/0.2"
                        assert value["runtime_abi"] == "origin.native-runtime/2"
                        assert len(value["rust_source"].encode("utf-8")) <= 32 * 1_048_576
                    digest = sha(measured.stdout)
                    if "stdout_sha256" not in modes[mode]:
                        modes[mode]["stdout_sha256"] = digest
                        modes[mode]["stdout_bytes"] = len(measured.stdout)
                        save("frontend-" + name + "-" + mode, measured.stdout)
                    assert modes[mode]["stdout_sha256"] == digest, "frontend emission changed between samples"
                    modes[mode][phase].append(sample(measured))
        for mode in modes.values():
            mode["summary"] = statistics_for(mode["samples"])
        assert sources == [file_record(path) for path in sorted(folder.glob("*.origin"))]
        report["frontend_cases"].append({"name": name, "axis": axis, "scale": scale,
                                         "entry": str(entry), "sources": sources,
                                         "sample_order": rotations, "modes": modes})

    assert provenance == [file_record(record["path"]) for record in provenance], "benchmark provenance changed"
    for executable, digest in immutable_executables.items():
        assert sha(Path(executable).read_bytes()) == digest, "measured executable changed"
    for built in report["builds"]["native"]:
        receipt = built["receipt"]
        emitted = json.loads((BUILDS / built["case"] / "emission.json").read_bytes())
        assert sha(emitted["rust_source"].encode("utf-8")) == receipt["generated_source_sha256"]
    (MEASUREMENTS / "process.json").write_text(
        json.dumps(report, ensure_ascii=False, indent=2) + "\n", encoding="utf-8", newline="\n")
    print("Performance: seven correctness-matched six-engine workloads, two warmups/nine rotating samples, "
          "six frontend scaling cases, direct-child OS peak memory and reproducible hashes recorded; "
          "no timing threshold or universal ranking asserted.")


if __name__ == "__main__":
    main()
