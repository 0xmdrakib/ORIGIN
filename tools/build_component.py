"""Build a checked static component and retain actual offline build inputs."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import time
import tomllib

from verify import manifest_digest, source_manifest

ROOT = Path(__file__).resolve().parents[1]
WASM = "wasm32-unknown-unknown"
LIMITS = {"descriptor_nodes": "4096", "descriptor_work": "65536", "source_bytes": "33554432",
          "request_bytes": "18874368", "response_bytes": "67108864", "stack_bytes": "16777216",
          "max_memory_bytes": "536870912", "value_depth": "64", "value_nodes": "262144"}
RUSTFLAGS = "-C link-arg=--stack-first -C link-arg=-z -C link-arg=stack-size=16777216 -C link-arg=--max-memory=536870912"


def sha(data):
    return hashlib.sha256(data).hexdigest()


def record(path):
    path = Path(path).resolve(strict=True)
    return {"path": str(path), "sha256": sha(path.read_bytes())}


def run(command, **kwargs):
    result = subprocess.run(list(map(str, command)), cwd=ROOT, capture_output=True,
                            timeout=kwargs.pop("timeout", 60), **kwargs)
    if result.returncode:
        raise RuntimeError(f"command failed {command!r}: {result.stdout[-2000:]!r} {result.stderr[-2000:]!r}")
    return result


def build(entry, output, compiler=None, release=False, target=WASM):
    if target not in ("native", WASM):
        raise ValueError("unsupported component target")
    entry, output = Path(entry).resolve(strict=True), Path(output).resolve()
    if not entry.is_relative_to(ROOT) or not output.is_relative_to(ROOT) or output == ROOT:
        raise ValueError("component input/output must remain in the workspace")
    # An attempt gets a new directory. Failed logs cannot be overwritten by a retry.
    output.mkdir(parents=True, exist_ok=False)
    compiler = Path(compiler or ROOT / "target/debug" / ("origin.exe" if os.name == "nt" else "origin")).resolve(strict=True)
    before = source_manifest(ROOT)
    runtime = {name: digest for name, digest in before.items()
               if name in ("Cargo.toml", "Cargo.lock") or name.startswith("compiler/") and name.endswith(".rs")}
    compiler_record = record(compiler)
    version = run([compiler, "--version"])
    if version.stderr:
        raise ValueError("compiler version stderr")
    queries = {}
    for name, command_name in (("source_graph", "project-ir"), ("effects", "project-effects")):
        query = run([compiler, command_name, entry, "--json"], timeout=120)
        path = output / (name.replace("_", "-") + ".json")
        path.write_bytes(query.stdout)
        if query.stderr:
            raise ValueError("component checked query stderr")
        queries[name] = record(path)
    emitted = output / "emission.json"
    emission = run([compiler, "project-component-" + ("native" if target == "native" else "wasm"), entry, "--json"], timeout=120)
    emitted.write_bytes(emission.stdout)
    (output / "emission.stderr.log").write_bytes(emission.stderr)
    if emission.stderr:
        raise ValueError("component emission stderr")
    artifact = json.loads(emission.stdout)
    if set(artifact) != {"schema_version", "host_abi", "runtime_abi", "target", "test_hooks", "rust_source", "manifest"} or artifact["schema_version"] != "origin.component/0.1" or artifact["host_abi"] != "origin.component-host/1" or artifact["runtime_abi"] != "origin.native-runtime/2" or artifact["target"] != target or artifact["test_hooks"] is not False:
        raise ValueError("unsupported component artifact")
    sidecar = artifact["manifest"]
    if sidecar["schema_version"] != "origin.component-manifest/0.1" or sidecar["limits"] != LIMITS:
        raise ValueError("unsupported component manifest/limits")
    manifest_result = run([compiler, "project-component-manifest", entry], timeout=120)
    component_manifest = output / "component-manifest.json"
    component_manifest.write_bytes(manifest_result.stdout)
    if manifest_result.stderr or json.loads(manifest_result.stdout) != sidecar:
        raise ValueError("component emission/manifest disagreement")
    entry_sources = []
    for source in sidecar["sources"]:
        if source["path"].startswith("std:"):
            if source["read_only"] is not True:
                raise ValueError("mutable compiler-owned source")
            continue
        path = (entry.parent / source["path"]).resolve(strict=True)
        if source["read_only"] is not False or not path.is_relative_to(ROOT) or path.read_bytes() != source["text"].encode("utf-8"):
            raise ValueError("checked component source graph differs from workspace bytes")
        entry_sources.append(record(path))
    if str(entry) not in {source["path"] for source in entry_sources}:
        raise ValueError("component entry missing from source graph")
    if not isinstance(artifact["rust_source"], str) or len(artifact["rust_source"].encode()) > int(LIMITS["source_bytes"]):
        raise ValueError("generated source capacity")
    project = output / "build"
    (project / "src").mkdir(parents=True)
    generated = project / ("src/main.rs" if target == "native" else "src/lib.rs")
    generated.write_bytes(artifact["rust_source"].encode("utf-8"))
    manifest = project / "Cargo.toml"
    body = '[package]\nname = "origin-component"\nversion = "0.0.0"\nedition = "2024"\npublish = false\n\n'
    if target == WASM:
        body += '[lib]\ncrate-type = ["cdylib"]\n\n'
    body += '[dependencies]\norigin-lang = { path = ' + json.dumps(str(ROOT)) + (', default-features = false' if target == WASM else '') + ' }\n'
    if target == WASM:
        body += '\n[profile.dev]\npanic = "abort"\n\n[profile.release]\npanic = "abort"\n'
    manifest.write_text(body + '\n[workspace]\n', encoding="utf-8", newline="\n")
    lock = project / "Cargo.lock"
    lock.write_text((ROOT / "Cargo.lock").read_text(encoding="utf-8") + '\n[[package]]\nname = "origin-component"\nversion = "0.0.0"\ndependencies = ["origin-lang"]\n', encoding="utf-8", newline="\n")
    sysroot = Path(run(["rustc", "--print", "sysroot"]).stdout.decode().strip()).resolve(strict=True)
    suffix = ".exe" if os.name == "nt" else ""
    rustc, cargo = sysroot / "bin" / ("rustc" + suffix), sysroot / "bin" / ("cargo" + suffix)
    verbose = run([rustc, "--version", "--verbose"]).stdout.decode().strip()
    host = next(line[6:] for line in verbose.splitlines() if line.startswith("host: "))
    triple = host if target == "native" else WASM
    rust_lld = sysroot / "lib/rustlib" / host / "bin" / ("rust-lld" + suffix)
    target_libdir = Path(run([rustc, "--print", "target-libdir", "--target", triple]).stdout.decode().strip()).resolve(strict=True)
    target_files = [record(path) for path in sorted(target_libdir.rglob("*")) if path.is_file()]
    if not target_files:
        raise ValueError("installed target standard library is required")
    node = Path(shutil.which("node") or "").resolve(strict=True)
    node_record = {**record(node), "version": run([node, "--version"]).stdout.decode().strip()}
    environment = {"RUSTC": str(rustc), "RUSTFLAGS": RUSTFLAGS if target == WASM else "", "CARGO_INCREMENTAL": "0",
                   "RUSTC_WRAPPER": "", "RUSTC_WORKSPACE_WRAPPER": "", "RUSTC_BOOTSTRAP": ""}
    env = os.environ.copy()
    env.update(environment)
    env.pop("CARGO_ENCODED_RUSTFLAGS", None)
    preparation = [str(cargo), "generate-lockfile", "--offline", "--manifest-path", str(manifest)]
    prepared = subprocess.run(preparation, cwd=ROOT, env=env, capture_output=True, timeout=120)
    lock_stdout, lock_stderr = output / "lock.stdout.log", output / "lock.stderr.log"
    lock_stdout.write_bytes(prepared.stdout)
    lock_stderr.write_bytes(prepared.stderr)
    if prepared.returncode:
        raise RuntimeError(f"offline component lock preparation failed; see {lock_stderr}")
    known = {(item["name"], item["version"], item.get("source")): item
             for item in tomllib.loads((ROOT / "Cargo.lock").read_text(encoding="utf-8"))["package"]}
    for item in tomllib.loads(lock.read_text(encoding="utf-8"))["package"]:
        if item["name"] == "origin-component" and item["version"] == "0.0.0" and "source" not in item:
            continue
        original = known.get((item["name"], item["version"], item.get("source")))
        if original is None or item.get("checksum") != original.get("checksum"):
            raise ValueError("offline component graph differs from pinned workspace package identity")
    locked = lock.read_bytes()
    command = [str(cargo), "build", "--offline", "--locked", "--manifest-path", str(manifest), "--target", triple,
               "--target-dir", str(ROOT / "target" / ("component-native" if target == "native" else "component-wasm")),
               "--message-format=json", *(["--release"] if release else [])]
    started = time.perf_counter_ns()
    completed = subprocess.run(command, cwd=ROOT, env=env, capture_output=True, timeout=600)
    elapsed = time.perf_counter_ns() - started
    stdout, stderr = output / "build.stdout.log", output / "build.stderr.log"
    stdout.write_bytes(completed.stdout)
    stderr.write_bytes(completed.stderr)
    if completed.returncode:
        raise RuntimeError(f"component Cargo build failed; see {stderr}")
    messages = [json.loads(line) for line in completed.stdout.splitlines() if line.startswith(b"{")]
    if not messages or messages[-1] != {"reason": "build-finished", "success": True}:
        raise ValueError("missing successful Cargo terminal message")
    matching = [item for item in messages if item.get("reason") == "compiler-artifact" and item["target"]["name"] == ("origin-component" if target == "native" else "origin_component")]
    if not matching:
        raise ValueError("component compiler artifact missing")
    built = Path(matching[-1]["executable"]) if target == "native" else next(Path(name) for name in matching[-1]["filenames"] if name.endswith(".wasm"))
    product = output / ("program" + suffix if target == "native" else "program.wasm")
    shutil.copy2(built, product)
    inventory = None
    if target == WASM:
        inventory_path = output / "inventory.json"
        run([node, ROOT / "tools/component/inventory.mjs", product, inventory_path], timeout=120)
        inventory = json.loads(inventory_path.read_bytes())
    if locked != lock.read_bytes() or before != source_manifest(ROOT) or compiler_record != record(compiler) or any(item != record(item["path"]) for item in entry_sources):
        raise ValueError("component source, lock or compiler changed during build")
    receipt = {"receipt_version": "origin.component-build/1", "entry": str(entry), "entry_sources": entry_sources,
               "target": target, "profile": "release" if release else "debug", "classification": "production",
               "compiler": {**compiler_record, "version": version.stdout.decode().strip()},
               "source_manifest": before, "source_manifest_sha256": manifest_digest(before),
               "runtime_manifest": runtime, "runtime_source_sha256": manifest_digest(runtime),
               "workspace_lock_sha256": sha((ROOT / "Cargo.lock").read_bytes()),
               "emission": record(emitted), "component_manifest": record(component_manifest), **queries, "generated_source": record(generated),
               "cargo_manifest": record(manifest), "cargo_lock": record(lock), "cargo_stdout": record(stdout), "cargo_stderr": record(stderr),
               "node": node_record, "lock_preparation": {"command": preparation, "stdout": record(lock_stdout), "stderr": record(lock_stderr)},
               "toolchain": {"rustc": record(rustc), "cargo": record(cargo), "rust_lld": record(rust_lld), "rustc_version_verbose": verbose,
                             "sysroot": str(sysroot), "target_libdir": str(target_libdir), "target_files": target_files},
               "command": command, "environment": environment, "build_wall_ns": str(elapsed),
               "product": {**record(product), "bytes": str(product.stat().st_size)}, "inventory": inventory}
    (output / "receipt.json").write_text(json.dumps(receipt, indent=2) + "\n", encoding="utf-8", newline="\n")
    return receipt


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("entry", type=Path)
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--compiler", type=Path)
    parser.add_argument("--release", action="store_true")
    parser.add_argument("--target", choices=("native", WASM), default=WASM)
    args = parser.parse_args()
    print(json.dumps(build(args.entry, args.out, args.compiler, args.release, args.target), indent=2))
