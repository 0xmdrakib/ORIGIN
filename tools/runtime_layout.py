"""Measure the provisional native Rust bridge layout on one actual toolchain.

This is a private representation observation, not a source-language size
primitive or portable FFI guarantee. Cargo supplies the exact library and native
link search paths; invoking a resolved rustup symlink is deliberately avoided.
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import platform
import subprocess
import sys
import time

from demo_support import ARTIFACT_ROOT, ROOT
from performance_demo import installed_command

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


def sha(path):
    return hashlib.sha256(Path(path).read_bytes()).hexdigest()


def runtime_manifest(workspace):
    workspace = Path(workspace).resolve(strict=True)
    paths = [workspace / "Cargo.toml", workspace / "Cargo.lock",
             *(workspace / "compiler").rglob("*.rs")]
    return {p.relative_to(workspace).as_posix(): sha(p) for p in sorted(paths)}


def manifest_digest(manifest):
    return hashlib.sha256(json.dumps(manifest, sort_keys=True,
                                     separators=(",", ":")).encode("utf-8")).hexdigest()


def record(path):
    return {"path": str(Path(path).resolve(strict=True)), "sha256": sha(path)}


def measure(workspace, output):
    workspace, output = Path(workspace).resolve(strict=True), Path(output).resolve()
    if not workspace.is_relative_to(ROOT) or not output.is_relative_to(ROOT) or output == ROOT:
        raise ValueError("layout workspace/output must remain inside this workspace")
    output.mkdir(parents=True, exist_ok=True)
    before = runtime_manifest(workspace)
    rustc, cargo = installed_command("rustc"), installed_command("cargo")
    rustc_sha, cargo_sha = sha(rustc), sha(cargo)
    version = subprocess.run([rustc, "--version", "--verbose"], capture_output=True, timeout=30)
    if version.returncode or version.stderr:
        raise RuntimeError("cannot identify layout compiler")
    command = [cargo, "build", "--offline", "--locked", "--release", "--lib",
               "--manifest-path", str(workspace / "Cargo.toml"),
               "--target-dir", str(workspace / "target"), "--message-format=json"]
    started = time.perf_counter_ns()
    built = subprocess.run(command, cwd=workspace, capture_output=True, timeout=300)
    build_wall = time.perf_counter_ns() - started
    (output / "cargo.stdout.jsonl").write_bytes(built.stdout)
    (output / "cargo.stderr.log").write_bytes(built.stderr)
    if built.returncode:
        raise RuntimeError("layout library build failed; see " + str(output / "cargo.stderr.log"))
    messages = [json.loads(line) for line in built.stdout.splitlines() if line.startswith(b"{")]
    libraries = [Path(name).resolve(strict=True) for message in messages
                 if message.get("reason") == "compiler-artifact" and message["target"]["name"] == "origin_lang"
                 for name in message["filenames"] if name.endswith(".rlib")]
    if len(libraries) != 1 or not libraries[0].is_relative_to(workspace / "target"):
        raise RuntimeError("Cargo did not identify exactly one workspace runtime library")
    dependencies = sorted({str(Path(name).resolve(strict=True).parent) for message in messages
                           if message.get("reason") == "compiler-artifact"
                           for name in message["filenames"] if name.endswith(".rlib")})
    linked = sorted({path for message in messages if message.get("reason") == "build-script-executed"
                     for path in message["linked_paths"]})
    source = output / "layout.rs"
    source.write_text(PROBE, encoding="utf-8", newline="\n")
    executable = output / ("layout.exe" if os.name == "nt" else "layout")
    probe_command = [rustc, "--edition=2024", str(source), "--extern",
                     "origin_lang=" + str(libraries[0]), "-o", str(executable)]
    for directory in dependencies:
        probe_command.extend(["-L", "dependency=" + directory])
    for directory in linked:
        probe_command.extend(["-L", directory])
    compiled = subprocess.run(probe_command, cwd=workspace, capture_output=True, timeout=60)
    (output / "rustc.stdout.log").write_bytes(compiled.stdout)
    (output / "rustc.stderr.log").write_bytes(compiled.stderr)
    if compiled.returncode:
        raise RuntimeError("layout probe link failed; see " + str(output / "rustc.stderr.log"))
    observed = subprocess.run([str(executable)], capture_output=True, timeout=30)
    (output / "observed.stdout").write_bytes(observed.stdout)
    (output / "observed.stderr").write_bytes(observed.stderr)
    if observed.returncode or observed.stderr:
        raise RuntimeError("layout observation failed")
    values = {}
    for line in observed.stdout.decode("ascii").splitlines():
        name, size, align = line.split("\t")
        if name in values:
            raise RuntimeError("duplicate layout observation")
        size, align = int(size), int(align)
        if size < 1 or align < 1 or align & (align - 1) or size % align:
            raise RuntimeError("invalid layout observation")
        values[name] = {"size_bytes": size, "alignment_bytes": align}
    if set(values) != {"native_Val", "Option_native_Val", "Capability"}:
        raise RuntimeError("incomplete layout observations")
    if before != runtime_manifest(workspace) or rustc_sha != sha(rustc) or cargo_sha != sha(cargo):
        raise RuntimeError("layout runtime/tool changed during observation")
    report = {
        "report_version": "origin.runtime-layout/1", "workspace": str(workspace),
        "environment": {"platform": sys.platform, "machine": platform.machine(),
                        "rustc_version": version.stdout.decode("utf-8").strip()},
        "rustc": {"path": rustc, "sha256": rustc_sha},
        "cargo": {"path": cargo, "sha256": cargo_sha},
        "runtime_source_sha256": manifest_digest(before), "runtime_sources": before,
        "cargo_command": command, "cargo_build_wall_ns": build_wall,
        "probe_command": probe_command, "library": record(libraries[0]),
        "probe_source": record(source), "probe_executable": record(executable),
        "stdout": record(output / "observed.stdout"), "observations": values,
        "scope": "Observed provisional native Rust wrapper layout on this compiler/target; no portable byte-size or FFI guarantee; build wall includes Cargo descendants without a memory claim.",
    }
    (output / "report.json").write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8", newline="\n")
    return report


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--workspace", type=Path, default=ROOT)
    parser.add_argument("--out", type=Path, default=ARTIFACT_ROOT / "runtime-layout")
    options = parser.parse_args()
    result = measure(options.workspace, options.out)
    print("Observed native Rust bridge layout:", json.dumps(result["observations"], sort_keys=True))
