"""Build a checked one-shot Wasm guest offline and retain its complete inputs."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import time
import tomllib

from verify import source_manifest, manifest_digest

ROOT = Path(__file__).resolve().parents[1]
TARGET = "wasm32-unknown-unknown"
LIMITS = {"source_bytes": "33554432", "request_bytes": "18874368", "response_bytes": "67108864",
          "stack_bytes": "16777216", "max_memory_bytes": "536870912"}
RUSTFLAGS = "-C link-arg=--stack-first -C link-arg=-z -C link-arg=stack-size=16777216 -C link-arg=--max-memory=536870912"


def sha(data):
    return hashlib.sha256(data).hexdigest()


def record(path):
    path = Path(path).resolve(strict=True)
    return {"path": str(path), "sha256": sha(path.read_bytes())}


def run(command, **kwargs):
    value = subprocess.run(list(map(str, command)), cwd=ROOT, capture_output=True, timeout=kwargs.pop("timeout", 60), **kwargs)
    if value.returncode:
        raise RuntimeError(f"command failed {command!r}: {value.stdout[-2000:]!r} {value.stderr[-2000:]!r}")
    return value


def build(entry, output, compiler=None, release=False, instrumented=False):
    entry, output = Path(entry).resolve(strict=True), Path(output).resolve()
    if not entry.is_relative_to(ROOT) or not output.is_relative_to(ROOT) or output == ROOT:
        raise ValueError("Wasm input/output must remain in the workspace")
    output.mkdir(parents=True, exist_ok=True)
    compiler = Path(compiler or ROOT / "target/debug" / ("origin.exe" if os.name == "nt" else "origin")).resolve(strict=True)
    before = source_manifest(ROOT)
    runtime = {name: digest for name, digest in before.items() if name in ("Cargo.toml", "Cargo.lock") or name.startswith("compiler/") and name.endswith(".rs")}
    compiler_record = record(compiler)
    version = run([compiler, "--version"])
    if version.stderr:
        raise ValueError("compiler version stderr")
    graph = run([compiler, "project-ir", entry, "--json"], timeout=120)
    if graph.stderr:
        raise ValueError("checked source graph stderr")
    graph_path = output / "source-graph.json"; graph_path.write_bytes(graph.stdout)
    source_graph = json.loads(graph.stdout)
    entry_sources = []
    for source in source_graph["sources"]:
        if source["path"].startswith("std:"):
            continue
        path = (entry.parent / source["path"]).resolve(strict=True)
        if not path.is_relative_to(ROOT) or path.read_bytes() != source["text"].encode("utf-8"):
            raise ValueError("checked source graph differs from workspace bytes")
        entry_sources.append(record(path))
    if str(entry) not in {source["path"] for source in entry_sources}:
        raise ValueError("entry missing from checked source graph")
    emission = run([compiler, "project-wasm", entry, "--json"], timeout=120)
    if emission.stderr:
        raise ValueError("Wasm emission stderr")
    artifact = json.loads(emission.stdout)
    if set(artifact) != {"schema_version", "runtime_abi", "host_abi", "target", "test_hooks", "rust_source", "limits"} or artifact["schema_version"] != "origin.wasm/0.1" or artifact["runtime_abi"] != "origin.native-runtime/2" or artifact["host_abi"] != "origin.wasm-host/1" or artifact["target"] != TARGET or type(artifact["test_hooks"]) is not bool or artifact["test_hooks"] != instrumented or artifact["limits"] != LIMITS:
        raise ValueError("unsupported Wasm source/classification/limits")
    emitted = output / "emission.json"; emitted.write_bytes(emission.stdout)
    project = output / "build"; (project / "src").mkdir(parents=True, exist_ok=True)
    generated = project / "src/lib.rs"; generated.write_bytes(artifact["rust_source"].encode("utf-8"))
    features = ', features = ["wasm-test-hooks"]' if instrumented else ""
    manifest = project / "Cargo.toml"
    manifest.write_text('[package]\nname = "origin-wasm"\nversion = "0.0.0"\nedition = "2024"\npublish = false\n\n[lib]\ncrate-type = ["cdylib"]\n\n[dependencies]\norigin-lang = { path = ' + json.dumps(str(ROOT)) + ', default-features = false' + features + ' }\n\n[profile.dev]\npanic = "abort"\n\n[profile.release]\npanic = "abort"\n\n[workspace]\n', encoding="utf-8", newline="\n")
    lock = project / "Cargo.lock"
    lock.write_text((ROOT / "Cargo.lock").read_text(encoding="utf-8") + '\n[[package]]\nname = "origin-wasm"\nversion = "0.0.0"\ndependencies = ["origin-lang"]\n', encoding="utf-8", newline="\n")
    sysroot = Path(run(["rustc", "--print", "sysroot"]).stdout.decode().strip()).resolve(strict=True)
    suffix = ".exe" if os.name == "nt" else ""
    rustc, cargo = sysroot / "bin" / ("rustc" + suffix), sysroot / "bin" / ("cargo" + suffix)
    verbose = run([rustc, "--version", "--verbose"]).stdout.decode().strip()
    host = next(line[6:] for line in verbose.splitlines() if line.startswith("host: "))
    rust_lld = sysroot / "lib/rustlib" / host / "bin" / ("rust-lld" + suffix)
    target_libdir = Path(run([rustc, "--print", "target-libdir", "--target", TARGET]).stdout.decode().strip()).resolve(strict=True)
    target_files = [record(path) for path in sorted(target_libdir.rglob("*")) if path.is_file()]
    if not target_files:
        raise ValueError("installed Wasm standard library is required")
    node = Path(shutil.which("node") or "").resolve(strict=True)
    node_record = {**record(node), "version": run([node, "--version"]).stdout.decode().strip()}
    environment = {"RUSTC": str(rustc), "RUSTFLAGS": RUSTFLAGS, "CARGO_INCREMENTAL": "0", "RUSTC_WRAPPER": "", "RUSTC_WORKSPACE_WRAPPER": ""}
    env = os.environ.copy(); env.update(environment)
    env.pop("CARGO_ENCODED_RUSTFLAGS", None)
    # Cargo prunes inactive optional native dependencies for this no-default
    # guest. Prepare only that local graph offline, then forbid all lock edits.
    preparation = [str(cargo), "generate-lockfile", "--offline", "--manifest-path", str(manifest)]
    prepared = run(preparation, env=env)
    lock_stdout, lock_stderr = output / "lock.stdout.log", output / "lock.stderr.log"
    lock_stdout.write_bytes(prepared.stdout); lock_stderr.write_bytes(prepared.stderr)
    workspace_packages = tomllib.loads((ROOT / "Cargo.lock").read_text(encoding="utf-8"))["package"]
    known = {(item["name"], item["version"], item.get("source")): item for item in workspace_packages}
    selected = tomllib.loads(lock.read_text(encoding="utf-8"))["package"]
    for item in selected:
        if item["name"] == "origin-wasm" and item["version"] == "0.0.0" and "source" not in item:
            continue
        original = known.get((item["name"], item["version"], item.get("source")))
        if original is None or item.get("checksum") != original.get("checksum"):
            raise ValueError("offline Wasm graph differs from pinned workspace package identity")
    locked = lock.read_bytes()
    command = [str(cargo), "build", "--offline", "--locked", "--manifest-path", str(manifest), "--target", TARGET, "--target-dir", str(ROOT / "target/wasm"), "--message-format=json", *(["--release"] if release else [])]
    started = time.perf_counter_ns()
    completed = subprocess.run(command, cwd=ROOT, env=env, capture_output=True, timeout=600)
    elapsed = time.perf_counter_ns() - started
    stdout, stderr = output / "build.stdout.log", output / "build.stderr.log"
    stdout.write_bytes(completed.stdout); stderr.write_bytes(completed.stderr)
    if completed.returncode:
        raise RuntimeError(f"Wasm Cargo build failed; see {stderr}")
    messages = [json.loads(line) for line in completed.stdout.splitlines() if line.startswith(b"{")]
    if not messages or messages[-1] != {"reason": "build-finished", "success": True}:
        raise ValueError("missing successful Cargo terminal message")
    built = next(Path(filename) for item in reversed(messages) if item.get("reason") == "compiler-artifact" and item["target"]["name"] == "origin_wasm" for filename in item["filenames"] if filename.endswith(".wasm"))
    wasm = output / "program.wasm"; shutil.copyfile(built, wasm)
    inventory_path = output / "inventory.json"
    run([node, ROOT / "tools/wasm/inventory.mjs", wasm, inventory_path, *(["--instrumented"] if instrumented else [])], timeout=120)
    inventory = json.loads(inventory_path.read_bytes())
    if locked != lock.read_bytes() or before != source_manifest(ROOT) or compiler_record != record(compiler):
        raise ValueError("source, lock or compiler changed during Wasm build")
    # Generated project inputs are separately hashed even when their entry is an
    # exact byte copy of an archived experiment under the artifact directory.
    if before != source_manifest(ROOT) or any(item != record(item["path"]) for item in entry_sources):
        raise ValueError("source changed during checked source graph/build capture")
    receipt = {"receipt_version": "origin.wasm-build/1", "entry": str(entry), "entry_sources": entry_sources,
               "profile": "release" if release else "debug", "classification": "instrumented" if instrumented else "production",
               "compiler": {**compiler_record, "version": version.stdout.decode().strip()},
               "source_manifest": before, "source_manifest_sha256": manifest_digest(before),
               "runtime_manifest": runtime, "runtime_source_sha256": manifest_digest(runtime),
               "workspace_lock_sha256": sha((ROOT / "Cargo.lock").read_bytes()),
               "emission": record(emitted), "source_graph": record(graph_path), "generated_source": record(generated), "cargo_manifest": record(manifest), "cargo_lock": record(lock),
               "cargo_stdout": record(stdout), "cargo_stderr": record(stderr), "node": node_record,
               "lock_preparation": {"command": preparation, "stdout": record(lock_stdout), "stderr": record(lock_stderr)},
               "toolchain": {"rustc": record(rustc), "cargo": record(cargo), "rust_lld": record(rust_lld), "rustc_version_verbose": verbose,
                             "sysroot": str(sysroot), "target_libdir": str(target_libdir), "target_files": target_files},
               "command": command, "environment": environment, "build_wall_ns": str(elapsed),
               "wasm": {**record(wasm), "bytes": str(wasm.stat().st_size)}, "inventory": inventory}
    (output / "receipt.json").write_text(json.dumps(receipt, indent=2) + "\n", encoding="utf-8", newline="\n")
    return receipt


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("entry", type=Path); parser.add_argument("--out", type=Path, default=ROOT / "artifacts/wasm-build")
    parser.add_argument("--compiler", type=Path); parser.add_argument("--release", action="store_true"); parser.add_argument("--instrumented", action="store_true")
    args = parser.parse_args()
    print(json.dumps(build(args.entry, args.out, args.compiler, args.release, args.instrumented), indent=2))
