"""Independent retained-evidence audit for the private value experiment.

No producer or process runner is imported and no recorded command is executed.
Hashes, source relationships, observations, oracles and statistics are checked;
this is consistency evidence, not an attestation against a fabricated history.
"""
import argparse
import copy
import json
import os
from pathlib import Path, PurePosixPath
import re
import stat
import zipfile

from audit_performance import (
    AuditError, Auditor, digest, file_sha, finite_tree, integer, load_json,
    object_fields, require, rotations, sha_bytes,
)

ROOT = Path(__file__).resolve().parents[1]
NAMES = ["flat-copy", "record-loop", "enum-loop", "result-loop",
         "empty-record-loop", "empty-enum-loop"]
# Closed arithmetic oracles are independent of the producer and mutable inventory.
ORACLES = {
    "flat-copy": "32768\n0\n32767\n-1\n",
    "record-loop": "16384\n",
    "enum-loop": str(sum(range(128))) + "\n",
    "result-loop": str(sum(n for n in range(128) if n % 3)) + "\n43\n",
    "empty-record-loop": "256\n", "empty-enum-loop": "256\n",
}
ENGINES = ["baseline-ast", "baseline-vm", "baseline-native",
           "current-ast", "current-vm", "current-native"]
EMPTY_IO = {
    "attempted_operations": 0,
    "authority": {"attempted_operations": 0, "events": [], "revocations": 0, "unrecorded_limit_rejections": 0},
    "bytes_read": 0, "bytes_written": 0, "events": [], "policy": "ambient_compatible",
    "resources": {"aborted_writers": 0, "closed_handles": 0, "events": [], "failed_writers": 0,
                  "finished_writers": 0, "live_handles": 0, "opened_handles": 0, "peak_handles": 0},
    "scoped_boundary": "directory_handles", "unrecorded_limit_rejections": 0,
}
SCOPE = ("Paired serial fresh-process observations with two warmups and uncontrolled caches; "
         "parent observer/drain/reaper overhead included; direct-child OS memory only; "
         "no timing threshold or universal ranking")
LAYOUT_SCOPE = ("Observed provisional native Rust wrapper layout on this compiler/target; "
                "no portable byte-size or FFI guarantee; build wall includes Cargo descendants "
                "without a memory claim.")
SOURCE_DIRS = ("compiler", "cli", "tests", "examples", "experiments", "docs", "tools", ".github")
SOURCE_FILES = ("Cargo.toml", "Cargo.lock", "README.md", "rustfmt.toml", "rust-toolchain.toml",
                ".gitignore", ".gitattributes")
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


def manifest_sha(manifest):
    return sha_bytes(json.dumps(manifest, sort_keys=True, separators=(",", ":")).encode("utf-8"))


def relative_name(name):
    require(isinstance(name, str) and name and "\\" not in name and ":" not in name,
            "normalized manifest path")
    path = PurePosixPath(name)
    require(not path.is_absolute() and all(p not in ("", ".", "..") for p in path.parts)
            and path.as_posix() == name, "confined manifest path")
    return path


def source_manifest(workspace):
    files = [workspace / name for name in SOURCE_FILES if (workspace / name).is_file()]
    for name in SOURCE_DIRS:
        files.extend(p for p in (workspace / name).rglob("*")
                     if p.is_file() and "__pycache__" not in p.parts)
    result = {}
    for path in sorted(files):
        require(path.resolve(strict=True).is_relative_to(workspace), "source manifest escapes workspace")
        result[path.relative_to(workspace).as_posix()] = file_sha(path)
    return result


def runtime_manifest(workspace):
    paths = [workspace / "Cargo.toml", workspace / "Cargo.lock", *(workspace / "compiler").rglob("*.rs")]
    return {p.relative_to(workspace).as_posix(): file_sha(p) for p in sorted(paths)}


def directory(value, under, label):
    require(isinstance(value, str) and Path(value).is_absolute(), label + " absolute directory")
    path = Path(value).resolve(strict=True)
    require(path.is_dir() and path.is_relative_to(under), label + " confined directory")
    return path


def artifact_file(audit, record, label):
    path = audit.file(record, label)
    require(path.is_relative_to(audit.artifact_root), label + " outside retained artifacts")
    return path


def package_version(workspace):
    text = (workspace / "Cargo.toml").read_text(encoding="utf-8")
    package = re.search(r"(?ms)^\[package\]\s*\n(.*?)(?=^\[|\Z)", text)
    version = re.search(r'^version\s*=\s*"([0-9A-Za-z.+-]+)"\s*$', package[1], re.M) if package else None
    require(version is not None, "literal runtime package version")
    return version[1]


def baseline_evidence(audit, value, platform):
    object_fields(value, ["version", "manifest", "verification", "source_archive", "workspace", "compiler"], "baseline")
    require(value["version"] == "0.27.0", "baseline version")
    manifest = load_json(artifact_file(audit, value["manifest"], "baseline manifest"))
    verification = load_json(artifact_file(audit, value["verification"], "baseline verification"))
    archive = artifact_file(audit, value["source_archive"], "baseline archive")
    compiler = artifact_file(audit, value["compiler"], "baseline compiler")
    workspace = directory(value["workspace"], audit.artifact_root, "archived workspace")
    require(workspace != audit.workspace, "baseline must be an extracted distinct workspace")
    require(manifest["version"] == value["version"], "baseline manifest version")
    require(verification["report_version"] == "origin.verification/1"
            and verification["status"] == "passed" and type(verification["exit_code"]) is int
            and verification["exit_code"] == 0, "baseline verification success")
    require(isinstance(verification["steps"], list) and len(verification["steps"]) == 37
            and all(isinstance(s, dict) and s.get("status") == "passed" and type(s.get("exit_code")) is int
                    and s["exit_code"] == 0 for s in verification["steps"]), "baseline all stages passed")
    sources = verification["sources_before"]
    require(isinstance(sources, dict) and sources and sources == verification["sources_after"]
            and verification["changed_sources"] == [], "baseline source stability")
    require(len(sources) <= 20_000, "baseline source count")
    for name, checksum in sources.items():
        relative_name(name)
        digest(checksum, "baseline source")
    source_sha = manifest_sha(sources)
    require(source_sha == verification["source_sha256"] == manifest["source_sha256"], "baseline manifest digest")
    archive_sha = file_sha(archive)
    require(archive_sha == verification["source_archive"]["sha256"] == manifest["source_archive"]["sha256"],
            "baseline archive provenance")
    require(type(verification["source_archive"]["files"]) is int
            and verification["source_archive"]["files"] == manifest["source_archive"]["files"] == len(sources),
            "baseline archive file count")
    with zipfile.ZipFile(archive) as zipped:
        entries = zipped.infolist()
        require(len(entries) == len(sources) and {e.filename for e in entries} == set(sources), "baseline zip exact entries")
        total = 0
        for entry in entries:
            relative_name(entry.filename)
            total += entry.file_size
            require(not entry.is_dir() and not stat.S_ISLNK(entry.external_attr >> 16)
                    and entry.file_size <= 4 * 1_048_576 and total <= 256 * 1_048_576, "baseline zip capacities/kind")
            require(sha_bytes(zipped.read(entry)) == sources[entry.filename], "baseline zip source hash")
            extracted = audit.path(str(workspace / entry.filename), "extracted baseline source")
            require(extracted.is_relative_to(workspace) and file_sha(extracted) == sources[entry.filename],
                    "extracted archived source hash")
    require(source_manifest(workspace) == sources, "extracted baseline complete source inventory")
    runtime_sha = manifest_sha(runtime_manifest(workspace))
    require(runtime_sha == manifest["runtime_source_sha256"], "archived runtime digest")
    suffix = ".exe" if platform == "windows" else ""
    expected_binary = "origin" + suffix
    verified_hashes = [checksum for name, checksum in verification["release_binaries"].items()
                       if name.replace("\\", "/").rsplit("/", 1)[-1] == expected_binary]
    manifest_hashes = [checksum for name, checksum in manifest["release_binaries"].items()
                       if name.replace("\\", "/").rsplit("/", 1)[-1] == expected_binary]
    require(verified_hashes == manifest_hashes == [file_sha(compiler)], "baseline verified compiler hash")
    require(package_version(workspace) == value["version"], "archived package version")
    return workspace, compiler, runtime_sha


def checked_tool(audit, record, name):
    object_fields(record, ["path", "sha256"], "layout tool")
    path = audit.path(record["path"], "layout tool", contained=False)
    require(Path(record["path"]).name.lower() in (name, name + ".exe"), "layout tool proxy identity")
    digest(record["sha256"], "layout tool")
    require(file_sha(path) == record["sha256"], "layout tool file hash")


def layout_evidence(audit, record, workspace, runtime_sha):
    report_path = artifact_file(audit, record, "layout report")
    layout = load_json(report_path)
    object_fields(layout, ["report_version", "workspace", "environment", "rustc", "cargo", "runtime_source_sha256",
                           "runtime_sources", "cargo_command", "cargo_build_wall_ns", "probe_command", "library",
                           "probe_source", "probe_executable", "stdout", "observations", "scope"], "layout")
    require(layout["report_version"] == "origin.runtime-layout/1" and layout["scope"] == LAYOUT_SCOPE, "layout version/scope")
    require(Path(layout["workspace"]).resolve(strict=True) == workspace, "layout runtime workspace")
    require(layout["runtime_sources"] == runtime_manifest(workspace)
            and layout["runtime_source_sha256"] == runtime_sha == manifest_sha(layout["runtime_sources"]), "layout runtime binding")
    object_fields(layout["environment"], ["platform", "machine", "rustc_version"], "layout environment")
    require(all(isinstance(v, str) and v for v in layout["environment"].values()), "layout environment values")
    checked_tool(audit, layout["rustc"], "rustc")
    checked_tool(audit, layout["cargo"], "cargo")
    integer(layout["cargo_build_wall_ns"], "layout build wall", 1)
    require(layout["cargo_command"] == [layout["cargo"]["path"], "build", "--offline", "--locked", "--release", "--lib",
                                        "--manifest-path", str(workspace / "Cargo.toml"), "--target-dir", str(workspace / "target"),
                                        "--message-format=json"], "layout Cargo command")
    library = audit.file(layout["library"], "layout library")
    require(library.is_relative_to(workspace / "target/release") and library.suffix == ".rlib", "layout runtime library location")
    probe_source = artifact_file(audit, layout["probe_source"], "layout probe source")
    probe_executable = artifact_file(audit, layout["probe_executable"], "layout probe executable")
    stdout = artifact_file(audit, layout["stdout"], "layout stdout")
    require(probe_source.parent == probe_executable.parent == stdout.parent == report_path.parent
            and probe_source.name == "layout.rs" and stdout.name == "observed.stdout", "layout retained output locations")
    require(probe_source.read_bytes() == PROBE.encode("utf-8"), "layout exact measuring probe")
    cargo_log = audit.path(str(report_path.parent / "cargo.stdout.jsonl"), "layout Cargo artifact log")
    require(cargo_log.stat().st_size <= 32 * 1_048_576, "layout Cargo log capacity")
    def pairs(items):
        result = {}
        for key, value in items:
            require(key not in result, "duplicate Cargo JSON key")
            result[key] = value
        return result
    messages = [json.loads(line, object_pairs_hook=pairs) for line in cargo_log.read_bytes().splitlines()
                if line.startswith(b"{")]
    require(all(isinstance(m, dict) for m in messages), "layout Cargo message objects")
    finite_tree(messages)
    completed = [m for m in messages if m.get("reason") == "build-finished"]
    require(len(completed) == 1 and completed[0].get("success") is True, "layout Cargo success record")
    matching = [m for m in messages if m.get("reason") == "compiler-artifact" and m.get("target", {}).get("name") == "origin_lang"
                and str(library) in [str(Path(p).resolve(strict=True)) for p in m.get("filenames", []) if p.endswith(".rlib")]]
    require(len(matching) == 1 and Path(matching[0]["manifest_path"]).resolve(strict=True) == workspace / "Cargo.toml",
            "layout Cargo library/source correspondence")
    dependencies = sorted({str(Path(p).resolve(strict=True).parent) for m in messages if m.get("reason") == "compiler-artifact"
                           for p in m.get("filenames", []) if p.endswith(".rlib")})
    linked = sorted({p for m in messages if m.get("reason") == "build-script-executed" for p in m["linked_paths"]})
    command = [layout["rustc"]["path"], "--edition=2024", str(probe_source), "--extern", "origin_lang=" + str(library),
               "-o", str(probe_executable)]
    for path in dependencies:
        command += ["-L", "dependency=" + path]
    for path in linked:
        command += ["-L", path]
    require(layout["probe_command"] == command, "layout exact linked probe command")
    require((report_path.parent / "observed.stderr").read_bytes() == b"", "layout observation stderr")
    observations = {}
    for line in stdout.read_text(encoding="ascii").splitlines():
        name, size, align = line.split("\t")
        require(name not in observations, "duplicate layout observation")
        size, align = int(size), int(align)
        integer(size, "layout size", 1)
        integer(align, "layout alignment", 1)
        require(not align & (align - 1) and size % align == 0, "layout alignment/size")
        observations[name] = {"size_bytes": size, "alignment_bytes": align}
    require(set(observations) == {"native_Val", "Option_native_Val", "Capability"}
            and observations == layout["observations"], "layout observations match actual retained stdout")
    for item in layout["observations"].values():
        object_fields(item, ["size_bytes", "alignment_bytes"], "layout observation")
        integer(item["size_bytes"], "reported layout size", 1)
        integer(item["alignment_bytes"], "reported layout alignment", 1)
    return layout


def native_evidence(audit, record, workspace, compiler, runtime_sha, source):
    receipt_path = artifact_file(audit, record, "native receipt")
    receipt = load_json(receipt_path)
    object_fields(receipt, ["schema_version", "entry", "executable", "profile", "compiler_sha256", "runtime_source_sha256",
                           "generated_source_sha256", "executable_sha256", "executable_bytes", "workspace_lock_sha256", "command"], "native receipt")
    require(receipt["schema_version"] == "origin.native-build/0.1" and receipt["profile"] == "release", "native receipt version/profile")
    entry = audit.path(receipt["entry"], "native receipt entry")
    require(entry.name == source.name and entry.read_bytes() == source.read_bytes()
            and receipt["compiler_sha256"] == file_sha(compiler)
            and receipt["runtime_source_sha256"] == runtime_sha, "native compiler/runtime/source binding")
    executable = audit.path(receipt["executable"], "native executable")
    require(executable.parent == receipt_path.parent and executable.is_relative_to(audit.artifact_root), "native copied executable location")
    digest(receipt["executable_sha256"], "native executable")
    integer(receipt["executable_bytes"], "native executable bytes", 1)
    require(file_sha(executable) == receipt["executable_sha256"] and executable.stat().st_size == receipt["executable_bytes"], "native executable bytes/hash")
    folder = receipt_path.parent
    generated = audit.path(str(folder / "build/src/main.rs"), "native generated source")
    emission = load_json(folder / "emission.json")
    require(emission["schema_version"] == "origin.native/0.2" and emission["runtime_abi"] == "origin.native-runtime/2", "native emission version/ABI")
    require(file_sha(generated) == receipt["generated_source_sha256"] == sha_bytes(emission["rust_source"].encode("utf-8")), "native emitted/generated source hash")
    require(receipt["workspace_lock_sha256"] == file_sha(workspace / "Cargo.lock"), "native workspace lock hash")
    manifest = (folder / "build/Cargo.toml").read_text(encoding="utf-8")
    dependency = re.search(r'origin-lang\s*=\s*\{\s*path\s*=\s*("(?:[^"\\]|\\.)*")\s*\}', manifest)
    require(dependency is not None and Path(json.loads(dependency[1])).resolve(strict=True) == workspace,
            "native dependency uses the stated runtime workspace")
    expected_lock = (workspace / "Cargo.lock").read_text(encoding="utf-8") + '\n[[package]]\nname = "origin-native"\nversion = "0.0.0"\ndependencies = ["origin-lang"]\n'
    require((folder / "build/Cargo.lock").read_text(encoding="utf-8") == expected_lock, "native exact locked graph")
    require(receipt["command"] == ["cargo", "build", "--offline", "--locked", "--manifest-path", str(folder / "build/Cargo.toml"),
                                    "--target-dir", str(workspace / "target/native"), "--message-format=json", "--release"], "native build command")
    return receipt


def exact_typed_value(value, expected, label):
    require(type(value) is type(expected), label + " scalar/container type")
    if isinstance(expected, dict):
        object_fields(value, expected, label)
        for key in expected:
            exact_typed_value(value[key], expected[key], label + "." + key)
    else:
        require(value == expected, label + " exact value")


def comparable_query(value, output, engine, current_version):
    kind = engine.split("-")[1]
    object_fields(value, ["schema_version", "output", "io", "metrics", *([kind] if kind != "ast" else [])], "query execution")
    expected_schema = ("origin.execution/0.16" if engine.startswith("baseline-") else
                       {"0.28.0": "origin.execution/0.16", "0.29.0": "origin.execution/0.17", "0.30.0": "origin.execution/0.17", "0.31.0": "origin.execution/0.17", "0.32.0": "origin.execution/0.17"}.get(current_version))
    require(expected_schema is not None and value.get("schema_version") == expected_schema
            and value.get("output") == output, "query execution/output oracle")
    exact_typed_value(value["io"], EMPTY_IO, "pure workload IO")
    if kind != "ast":
        frame = value[kind]
        object_fields(frame, ["live_slot_limit", "peak_slots", *(["runtime_abi"] if kind == "native" else [])], "query frame summary")
        integer(frame["live_slot_limit"], "query live slot limit")
        integer(frame["peak_slots"], "query peak slots")
        require(frame["live_slot_limit"] == 65_536 and frame["peak_slots"] <= frame["live_slot_limit"], "query slot bounds")
        if kind == "native":
            require(frame["runtime_abi"] == "origin.native-runtime/2", "query native runtime ABI")
    metrics = value.get("metrics")
    object_fields(metrics, ["steps", "value_work", "peak_depth", "named_calls", "closure_calls", "native_callbacks", "elapsed_ns"], "query metrics")
    for key, metric in metrics.items():
        integer(metric, "query metric " + key)
    require(metrics["steps"] <= 10_000 and metrics["value_work"] <= 64 * 1_048_576 and metrics["peak_depth"] <= 96, "query logical limits")
    result = copy.deepcopy(value)
    result.pop("schema_version")
    result.pop("vm", None)
    result.pop("native", None)
    result["metrics"].pop("elapsed_ns")
    return result


def _audit_document(report, workspace=ROOT, artifact_root=None):
    finite_tree(report)
    object_fields(report, ["report_version", "configuration", "environment", "scope", "current_source_manifest",
                           "current_manifest_sha256", "baseline", "current", "layouts", "cases"], "comparison report")
    require(report["report_version"] == "origin.value-representation-comparison/1" and report["scope"] == SCOPE, "comparison version/scope")
    require(report["configuration"] == {"warmups_per_case": 2, "samples_per_case": 9, "order_seed": 2801}
            and all(type(v) is int for v in report["configuration"].values()), "comparison configuration")
    audit = Auditor(workspace, artifact_root or Path(workspace) / "artifacts")
    environment = report["environment"]
    object_fields(environment, ["platform", "os_release", "machine", "processor", "logical_cpus", "python", "rustc_version",
                                "current_origin_version", "baseline_origin_version"], "environment")
    require(all(isinstance(v, str) and v for key, v in environment.items()
                if key not in ("processor", "logical_cpus")), "environment nonempty strings")
    require(isinstance(environment["processor"], str)
            and (environment["processor"] or environment["platform"] == "linux"), "environment processor string")
    if environment["logical_cpus"] is not None:
        integer(environment["logical_cpus"], "environment logical CPU count", 1)
    platform = {"win32": "windows", "linux": "linux", "darwin": "darwin"}.get(environment["platform"])
    require(platform is not None, "memory platform")
    actual_manifest = source_manifest(audit.workspace)
    require(actual_manifest == report["current_source_manifest"]
            and manifest_sha(actual_manifest) == report["current_manifest_sha256"], "current complete source manifest")
    baseline_workspace, baseline_compiler, baseline_runtime = baseline_evidence(audit, report["baseline"], platform)
    current = report["current"]
    object_fields(current, ["version", "compiler", "runtime_source_sha256"], "current runtime")
    require(current["version"] == package_version(audit.workspace)
            and current["version"] in ("0.28.0", "0.29.0", "0.30.0", "0.31.0", "0.32.0"), "current package version")
    current_compiler = artifact_file(audit, current["compiler"], "current compiler")
    suffix = ".exe" if platform == "windows" else ""
    require(file_sha(current_compiler) == file_sha(audit.workspace / "target/release" / ("origin" + suffix)), "current release compiler correspondence")
    current_runtime = manifest_sha(runtime_manifest(audit.workspace))
    require(current["runtime_source_sha256"] == current_runtime, "current runtime digest")
    require(environment["current_origin_version"] == "ORIGIN " + current["version"] + " (experimental)"
            and environment["baseline_origin_version"] == "ORIGIN 0.27.0 (experimental)", "reported compiler versions")
    object_fields(report["layouts"], ["baseline", "current"], "paired layouts")
    layouts = [layout_evidence(audit, report["layouts"][side], root, runtime)
               for side, root, runtime in [("baseline", baseline_workspace, baseline_runtime),
                                           ("current", audit.workspace, current_runtime)]]
    require(layouts[0]["environment"] == layouts[1]["environment"]
            and layouts[1]["environment"]["platform"] == environment["platform"]
            and layouts[1]["environment"]["machine"] == environment["machine"]
            and layouts[1]["environment"]["rustc_version"] == environment["rustc_version"], "same measured layout toolchain/target")
    require(layouts[0]["rustc"] == layouts[1]["rustc"] and layouts[0]["cargo"] == layouts[1]["cargo"], "same retained layout tools")
    for name in ("native_Val", "Option_native_Val"):
        old, new = [layout["observations"][name] for layout in layouts]
        require(old["size_bytes"] > new["size_bytes"] and old["alignment_bytes"] == new["alignment_bytes"], "measured wrapper width reduction/alignment")
    require(layouts[0]["observations"]["Capability"] == layouts[1]["observations"]["Capability"], "capability layout preserved")
    inventory = load_json(audit.workspace / "experiments/value-representation/cases.json")
    require(isinstance(inventory, list) and len(inventory) <= 128, "fixture inventory")
    measured = []
    for item in inventory:
        object_fields(item, ["name", "source", "expected_output", "error", "io", "measure"], "fixture case")
        require(type(item["measure"]) is bool and item["io"] in ("none", "reader", "writer"), "fixture policy")
        require(isinstance(item["source"], str) and re.fullmatch(r"[a-z][a-z0-9-]*\.origin", item["source"]), "fixture source name")
        if item["measure"]:
            require(item["error"] is None and item["io"] == "none" and isinstance(item["expected_output"], list)
                    and item["expected_output"] and all(isinstance(v, str) for v in item["expected_output"]), "measured fixture oracle")
            measured.append(item)
    require([item["name"] for item in measured] == NAMES, "exact measured fixture inventory")
    require(isinstance(report["cases"], list) and len(report["cases"]) == len(NAMES), "exact six paired workloads")
    for index, (case, item) in enumerate(zip(report["cases"], measured)):
        object_fields(case, ["name", "source", "fixture", "expected_stdout", "baseline_native_receipt", "current_native_receipt",
                             "query_files", "sample_order", "engines"], "comparison case")
        require(case["name"] == item["name"], "comparison case order/name")
        fixture = audit.file(case["fixture"], "actual workload fixture")
        require(fixture == audit.workspace / "experiments/value-representation" / item["source"], "workload fixture location")
        source = artifact_file(audit, case["source"], "retained workload source")
        require(source.name == fixture.name and source.read_bytes() == fixture.read_bytes(), "retained source exact fixture bytes/name")
        output = ORACLES[item["name"]]
        require(item["expected_output"] == output.splitlines()
                and case["expected_stdout"] == output, "independent paired output oracle")
        receipts = [native_evidence(audit, case[side + "_native_receipt"], root, compiler, runtime, source)
                    for side, root, compiler, runtime in [("baseline", baseline_workspace, baseline_compiler, baseline_runtime),
                                                          ("current", audit.workspace, current_compiler, current_runtime)]]
        require(receipts[0]["generated_source_sha256"] == receipts[1]["generated_source_sha256"], "private backing preserves emitted code")
        object_fields(case["query_files"], ENGINES, "retained query inventory")
        object_fields(case["engines"], ENGINES, "paired engine inventory")
        require(case["sample_order"] == rotations(ENGINES, 2801 + index), "deterministic paired rotation")
        queries, frames = [], {}
        for engine in ENGINES:
            side, kind = engine.split("-")
            position = 0 if side == "baseline" else 1
            compiler = baseline_compiler if side == "baseline" else current_compiler
            receipt = receipts[position]
            command = ([receipt["executable"]] if kind == "native" else
                       [str(compiler), "project-run", str(source), *(["--ir-vm"] if kind == "vm" else [])])
            series = case["engines"][engine]
            object_fields(series, ["command", "executable_sha256", "warmups", "samples", "summary"], "engine series")
            require(series["command"] == command, "exact paired engine command")
            audit.executable(series["command"], series["executable_sha256"], "paired engine")
            audit.series(series, sha_bytes(output.encode("utf-8")), len(output.encode("utf-8")), platform)
            query_file = artifact_file(audit, case["query_files"][engine], "actual retained query")
            query = load_json(query_file)
            queries.append(comparable_query(query, item["expected_output"], engine, current["version"]))
            if kind != "ast":
                frames[engine] = query[kind]
        require(all(value == queries[0] for value in queries), "all six exact query semantics/meters/IO")
        require(frames["baseline-vm"] == frames["current-vm"]
                and frames["baseline-native"] == frames["current-native"], "paired same-engine exact frame summaries")
    return {"cases": len(NAMES), "engines": len(ENGINES), "samples": audit.samples,
            "baseline_value_bytes": layouts[0]["observations"]["native_Val"]["size_bytes"],
            "current_value_bytes": layouts[1]["observations"]["native_Val"]["size_bytes"]}


def audit_document(report, workspace=ROOT, artifact_root=None):
    try:
        return _audit_document(report, workspace, artifact_root)
    except AuditError:
        raise
    except (KeyError, TypeError, ValueError, AttributeError, OSError, UnicodeError, zipfile.BadZipFile) as error:
        raise AuditError("malformed or unavailable retained evidence: " + str(error)) from error


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("report", type=Path, nargs="?")
    parser.add_argument("--artifact-root", type=Path)
    arguments = parser.parse_args()
    configured = os.environ.get("ORIGIN_ARTIFACT_DIR")
    root = (arguments.artifact_root or (Path(configured) if configured else None)
            or (arguments.report.resolve().parent.parent if arguments.report else ROOT / "artifacts"))
    report = arguments.report or root / "measurements/value-representation.json"
    result = audit_document(load_json(report), ROOT, root)
    print("Value representation evidence:", json.dumps(result, sort_keys=True))


if __name__ == "__main__":
    main()
