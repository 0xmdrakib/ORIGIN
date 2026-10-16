"""Pair the current runtime with explicitly supplied trusted archived evidence.

The old native programs link the verified archived runtime, never the current
crate. Source/tool/executable hashes and exact logical results accompany serial
process observations. This accepts a trusted local baseline, not arbitrary
commands from a measurement report. Run the current conformance client first.
"""
import argparse
import hashlib
import json
import os
from pathlib import Path, PurePosixPath
import platform
import random
import shutil
import subprocess
import sys
import tempfile
import zipfile

from demo_support import ARTIFACT_ROOT, ROOT, package_version
from performance_demo import sample, statistics_for
from process_measure import run
from runtime_layout import manifest_digest, measure, record, runtime_manifest, sha
from verify import source_manifest

ENGINES = ["baseline-ast", "baseline-vm", "baseline-native",
           "current-ast", "current-vm", "current-native"]
CASES = ["flat-copy", "record-loop", "enum-loop", "result-loop",
         "empty-record-loop", "empty-enum-loop"]
SCOPE = "Paired serial fresh-process observations with two warmups and uncontrolled caches; parent observer/drain/reaper overhead included; direct-child OS memory only; no timing threshold or universal ranking"
FIXTURES = ROOT / "experiments/value-representation"


def load(path):
    with Path(path).open("rb") as stream:
        data = stream.read(96 * 1_048_576 + 1)
    if len(data) > 96 * 1_048_576:
        raise ValueError("baseline/report document capacity")
    return json.loads(data)


def local_file(path):
    path = Path(path).resolve(strict=True)
    if not path.is_relative_to(ROOT) or not path.is_file():
        raise ValueError("evidence file must remain inside this workspace")
    return path


def copy_checked(path, output, expected):
    path = local_file(path)
    if sha(path) != expected:
        raise ValueError("baseline evidence hash mismatch: " + str(path))
    shutil.copy2(path, output)
    if sha(path) != expected or sha(output) != expected:
        raise ValueError("evidence changed while copying")
    return record(output)


def prepare_baseline(manifest_path, output):
    manifest_path = local_file(manifest_path)
    manifest = load(manifest_path)
    if manifest.get("version") != "0.27.0":
        raise ValueError("this representation experiment requires a verified 0.27.0 baseline")
    verification = local_file(manifest["verification_report"])
    verified = load(verification)
    if (verified["status"] != "passed" or not verified["steps"]
            or any(step["status"] != "passed" for step in verified["steps"])
            or verified["sources_before"] != verified["sources_after"]
            or manifest["source_sha256"] != verified["source_sha256"]
            or manifest["source_archive"] != verified["source_archive"]):
        raise ValueError("baseline is not a matching finalized source-bound pass")
    output.mkdir(parents=True, exist_ok=True)
    expected_sources = verified["sources_before"]
    if manifest_digest(expected_sources) != manifest["source_sha256"]:
        raise ValueError("baseline source manifest digest")
    archive = copy_checked(manifest["source_archive"]["path"], output / "source.zip",
                           manifest["source_archive"]["sha256"])
    workspace = Path(tempfile.mkdtemp(prefix="source-", dir=output)).resolve()
    with zipfile.ZipFile(archive["path"]) as snapshot:
        names = snapshot.namelist()
        if len(names) != len(set(names)) or set(names) != set(expected_sources):
            raise ValueError("baseline archive source inventory")
        if sum(item.file_size for item in snapshot.infolist()) > 64 * 1_048_576:
            raise ValueError("baseline source archive capacity")
        for name in names:
            parts = PurePosixPath(name).parts
            if (not parts or name.startswith("/") or "\\" in name or ":" in name
                    or any(part in ("", ".", "..") for part in parts)
                    or PurePosixPath(name).as_posix() != name):
                raise ValueError("baseline archive path")
            path = workspace.joinpath(*parts)
            if not path.resolve().is_relative_to(workspace):
                raise ValueError("baseline archive escaped extraction root")
            data = snapshot.read(name)
            if hashlib.sha256(data).hexdigest() != expected_sources[name]:
                raise ValueError("baseline archive source hash")
            path.parent.mkdir(parents=True, exist_ok=True)
            with path.open("xb") as stream:
                stream.write(data)
    if source_manifest(workspace) != expected_sources:
        raise ValueError("extracted baseline disagrees with source archive")
    suffix = ".exe" if os.name == "nt" else ""
    candidates = [(path, digest) for path, digest in manifest["release_binaries"].items()
                  if Path(path).name == "origin" + suffix]
    verified_compilers = [digest for path, digest in verified["release_binaries"].items()
                          if Path(path).name == "origin" + suffix]
    if len(candidates) != 1 or len(verified_compilers) != 1 or candidates[0][1] != verified_compilers[0]:
        raise ValueError("baseline must contain one matching host release ORIGIN compiler")
    compiler = copy_checked(candidates[0][0], output / ("origin" + suffix), candidates[0][1])
    return {
        "version": manifest["version"],
        "manifest": copy_checked(manifest_path, output / "manifest.json", sha(manifest_path)),
        "verification": copy_checked(verification, output / "verification.json", sha(verification)),
        "source_archive": archive, "workspace": str(workspace), "compiler": compiler,
    }, expected_sources


def version(executable):
    result = run([str(executable), "--version"])
    if result.returncode or result.stderr:
        raise RuntimeError("cannot identify comparison executable")
    return result.stdout.decode("utf-8").strip()


def comparable(value, compiler_version):
    # Validate the actual archived/current wire before comparing shared fields.
    # Never relabel retained 0.16 queries as the current 0.17 contract.
    expected = {"0.27.0": "origin.execution/0.16",
                "0.28.0": "origin.execution/0.16",
                "0.29.0": "origin.execution/0.17",
                "0.30.0": "origin.execution/0.17",
                "0.31.0": "origin.execution/0.17",
                "0.32.0": "origin.execution/0.17"}.get(compiler_version)
    if expected is None or value.get("schema_version") != expected:
        raise ValueError("unsupported comparison compiler/execution revision")
    value = json.loads(json.dumps(value))
    value.pop("schema_version")
    value.pop("native", None)
    value.pop("vm", None)
    value["metrics"].pop("elapsed_ns")
    return value


def compare(baseline_path, output):
    output = Path(output).resolve()
    if not output.is_relative_to(ROOT) or output == ROOT:
        raise ValueError("comparison output must remain inside this workspace")
    output.mkdir(parents=True, exist_ok=True)
    queries, inputs = output / "queries", output / "inputs"
    queries.mkdir(exist_ok=True); inputs.mkdir(exist_ok=True)
    before = source_manifest(ROOT)
    baseline, baseline_sources = prepare_baseline(baseline_path, output / "baseline")
    current_version = package_version()
    suffix = ".exe" if os.name == "nt" else ""
    release = ROOT / "target/release" / ("origin" + suffix)
    current_compiler = copy_checked(release, output / ("current-origin" + suffix), sha(release))
    current = {"version": current_version, "compiler": current_compiler,
               "runtime_source_sha256": manifest_digest(runtime_manifest(ROOT))}
    baseline_version = version(baseline["compiler"]["path"])
    current_version_text = version(current_compiler["path"])
    assert baseline_version == "ORIGIN " + baseline["version"] + " (experimental)"
    assert current_version_text == "ORIGIN " + current_version + " (experimental)"
    current_layout_path = ARTIFACT_ROOT / "runtime-layout/report.json"
    current_layout = load(current_layout_path)
    assert current_layout["runtime_source_sha256"] == current["runtime_source_sha256"]
    old_layout_path = output / "baseline-layout"
    old_layout = measure(Path(baseline["workspace"]), old_layout_path)
    assert old_layout["environment"] == current_layout["environment"], "layout compiler/host mismatch"
    assert old_layout["observations"]["native_Val"]["size_bytes"] > current_layout["observations"]["native_Val"]["size_bytes"]
    assert old_layout["observations"]["native_Val"]["alignment_bytes"] == current_layout["observations"]["native_Val"]["alignment_bytes"]
    report = {
        "report_version": "origin.value-representation-comparison/1",
        "configuration": {"warmups_per_case": 2, "samples_per_case": 9, "order_seed": 2801},
        "environment": {"platform": sys.platform, "os_release": platform.platform(),
                        "machine": platform.machine(),
                        "processor": os.environ.get("PROCESSOR_IDENTIFIER", platform.processor()),
                        "logical_cpus": os.cpu_count(), "python": sys.version,
                        "rustc_version": current_layout["environment"]["rustc_version"],
                        "current_origin_version": current_version_text, "baseline_origin_version": baseline_version},
        "scope": SCOPE, "current_source_manifest": before, "current_manifest_sha256": manifest_digest(before),
        "baseline": baseline, "current": current,
        "layouts": {"baseline": record(old_layout_path / "report.json"), "current": record(current_layout_path)},
        "cases": [],
    }
    inventory = [case for case in load(FIXTURES / "cases.json") if case["measure"]]
    assert [case["name"] for case in inventory] == CASES, "closed representation measurement inventory"
    immutable = {current_compiler["path"]: current_compiler["sha256"],
                 baseline["compiler"]["path"]: baseline["compiler"]["sha256"]}
    for index, case in enumerate(inventory):
        name = case["name"]
        assert case["io"] == "none" and case["error"] is None and case["expected_output"]
        fixture = local_file(FIXTURES / case["source"])
        assert fixture.parent == FIXTURES and fixture.name == case["source"]
        source = inputs / fixture.name
        source.write_bytes(fixture.read_bytes())
        oracle = ("\n".join(case["expected_output"]) + "\n").encode("utf-8")
        current_receipt_path = ARTIFACT_ROOT / "value-representation-builds" / name / "receipt.json"
        new_receipt = load(current_receipt_path)
        assert new_receipt["profile"] == "release"
        assert new_receipt["compiler_sha256"] == current_compiler["sha256"]
        assert new_receipt["runtime_source_sha256"] == current["runtime_source_sha256"]
        assert Path(new_receipt["entry"]).name == fixture.name
        assert Path(new_receipt["entry"]).read_bytes() == fixture.read_bytes()
        old_output = Path(baseline["workspace"]) / "artifacts/value-representation-builds" / name
        command = [sys.executable, str(Path(baseline["workspace"]) / "tools/build_native.py"),
                   str(source), "--out", str(old_output), "--compiler", baseline["compiler"]["path"], "--release"]
        built = subprocess.run(command, capture_output=True, timeout=360)
        (output / (name + "-baseline-build.stdout.json")).write_bytes(built.stdout)
        (output / (name + "-baseline-build.stderr.log")).write_bytes(built.stderr)
        assert built.returncode == 0, (name, built.stderr[-4000:])
        old_receipt = load(old_output / "receipt.json")
        assert old_receipt["runtime_source_sha256"] == old_layout["runtime_source_sha256"]
        assert old_receipt["compiler_sha256"] == baseline["compiler"]["sha256"]
        assert old_receipt["generated_source_sha256"] == new_receipt["generated_source_sha256"], "private backing change altered emitted program"
        commands = {}
        for prefix, compiler, receipt in [("baseline", baseline["compiler"], old_receipt),
                                           ("current", current_compiler, new_receipt)]:
            commands[prefix + "-ast"] = [compiler["path"], "project-run", str(source)]
            commands[prefix + "-vm"] = [compiler["path"], "project-run", str(source), "--ir-vm"]
            commands[prefix + "-native"] = [receipt["executable"]]
        checked, query_files, engines, frame_summaries = [], {}, {}, {}
        for engine in ENGINES:
            command = commands[engine]
            executable = local_file(command[0]); immutable[str(executable)] = sha(executable)
            result = run(command + ["--metrics", "--json"], timeout=60)
            assert result.returncode == 0 and not result.stderr, (name, engine, result)
            query_path = queries / (name + "-" + engine + ".json")
            query_path.write_bytes(result.stdout)
            value = json.loads(result.stdout)
            assert value["output"] == case["expected_output"], (name, engine, value)
            kind = engine.split("-")[1]
            if kind != "ast":
                frame_summaries[engine] = value[kind]
            compiler_version = baseline["version"] if engine.startswith("baseline-") else current_version
            checked.append(comparable(value, compiler_version)); query_files[engine] = record(query_path)
            engines[engine] = {"command": command, "executable_sha256": sha(executable), "warmups": [], "samples": []}
        assert all(value == checked[0] for value in checked), (name, checked)
        for kind in ("vm", "native"):
            assert frame_summaries["baseline-" + kind] == frame_summaries["current-" + kind], "same-engine frame summary changed"
        order = ENGINES[:]; random.Random(2801 + index).shuffle(order)
        rotations = [order[i % 6:] + order[:i % 6] for i in range(9)]
        for phase, count in [("warmups", 2), ("samples", 9)]:
            for repetition in range(count):
                for engine in rotations[repetition]:
                    result = run(commands[engine], timeout=30)
                    assert result.returncode == 0 and not result.stderr and result.stdout == oracle, (name, engine, result)
                    engines[engine][phase].append(sample(result))
        for engine in engines.values():
            engine["summary"] = statistics_for(engine["samples"])
        report["cases"].append({"name": name, "source": record(source), "fixture": record(fixture),
                                "expected_stdout": oracle.decode("utf-8"),
                                "baseline_native_receipt": record(old_output / "receipt.json"),
                                "current_native_receipt": record(current_receipt_path),
                                "query_files": query_files, "sample_order": rotations, "engines": engines})
    assert before == source_manifest(ROOT), "current source changed during paired measurement"
    assert baseline_sources == source_manifest(Path(baseline["workspace"])), "baseline source changed during paired measurement"
    assert all(sha(path) == digest for path, digest in immutable.items()), "comparison executable changed"
    measurements = ARTIFACT_ROOT / "measurements"; measurements.mkdir(parents=True, exist_ok=True)
    (measurements / "value-representation.json").write_text(
        json.dumps(report, ensure_ascii=False, indent=2) + "\n", encoding="utf-8", newline="\n")
    print("Paired value representation observations: six workloads, six old/current paths, 396 children; exact outputs/logical results, archived runtime builds and layout reduction verified.")
    return report


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--baseline-manifest", type=Path, required=True,
                        help="trusted local retained baseline manifest from a finalized source-bound verification")
    parser.add_argument("--out", type=Path, default=ARTIFACT_ROOT / "value-representation-comparison")
    options = parser.parse_args()
    compare(options.baseline_manifest, options.out)
