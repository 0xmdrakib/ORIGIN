"""Run the current engineering gate and retain evidence. This is not a readiness certificate."""
import argparse
from dataclasses import dataclass
from datetime import datetime, timezone
import hashlib
import json
import os
from pathlib import Path
import platform
import subprocess
import sys
import tempfile
import time
import zipfile

ROOT = Path(__file__).resolve().parents[1]
SOURCE_DIRS = ("compiler", "cli", "tests", "examples", "experiments", "docs", "tools", ".github")
SOURCE_FILES = ("Cargo.toml", "Cargo.lock", "README.md", "rustfmt.toml",
                "rust-toolchain.toml", ".gitignore", ".gitattributes")


@dataclass(frozen=True)
class Step:
    name: str
    command: tuple[str, ...]


def timestamp():
    return datetime.now(timezone.utc).isoformat()


def digest(data):
    return hashlib.sha256(data).hexdigest()


def source_manifest(root):
    paths = [root / name for name in SOURCE_FILES if (root / name).is_file()]
    for name in SOURCE_DIRS:
        paths.extend(p for p in (root / name).rglob("*")
                     if p.is_file() and "__pycache__" not in p.parts)
    return {p.relative_to(root).as_posix(): digest(p.read_bytes()) for p in sorted(paths)}


def manifest_digest(manifest):
    return digest(json.dumps(manifest, sort_keys=True, separators=(",", ":")).encode("utf-8"))


def archive_sources(root, run_dir, manifest):
    path = run_dir / "source.zip"
    with zipfile.ZipFile(path, "w", compression=zipfile.ZIP_DEFLATED, compresslevel=9) as archive:
        for name, expected in manifest.items():
            source = root / name
            if not source.resolve().is_relative_to(root):
                raise RuntimeError(f"source archive target escapes workspace: {name}")
            data = source.read_bytes()
            if digest(data) != expected:
                raise RuntimeError(f"source changed before archival: {name}")
            entry = zipfile.ZipInfo(name, date_time=(1980, 1, 1, 0, 0, 0))
            entry.create_system = 3
            entry.external_attr = 0o100644 << 16
            entry.compress_type = zipfile.ZIP_DEFLATED
            archive.writestr(entry, data, compresslevel=9)
    with zipfile.ZipFile(path) as archive:
        if set(archive.namelist()) != set(manifest) or any(digest(archive.read(name)) != expected for name, expected in manifest.items()):
            raise RuntimeError("source archive does not reproduce its manifest")
    return {"path": str(path), "sha256": digest(path.read_bytes()), "files": len(manifest)}


def write_json(path, value):
    # Same-directory replace prevents consumers from observing a partial JSON file.
    with tempfile.NamedTemporaryFile(mode="w", encoding="utf-8", newline="\n",
                                     dir=path.parent, delete=False) as stream:
        temporary = Path(stream.name)
        json.dump(value, stream, ensure_ascii=False, indent=2)
        stream.write("\n")
    try:
        os.replace(temporary, path)
    finally:
        temporary.unlink(missing_ok=True)


def run_verification(root, output, steps, timeout=900):
    """Sequential fail-fast runner; a changed source tree cannot receive a pass."""
    root, output = root.resolve(), output.resolve()
    output.mkdir(parents=True, exist_ok=True)
    latest, lock = output / "latest.json", output / "running.lock"
    try:
        with lock.open("x", encoding="utf-8") as stream:
            stream.write(str(os.getpid()) + "\n")
    except FileExistsError:
        print(f"Verification already owns {lock}; inspect its process before removing a stale lock.", flush=True)
        return 2, latest
    run_dir = None
    report = {"report_version": "origin.verification/1", "status": "running",
              "started_at": timestamp(), "root": str(root), "steps": [],
              "command_timeout_seconds": timeout,
              "host": {"platform": sys.platform, "machine": platform.machine(),
                       "python": sys.version, "python_executable": sys.executable},
              "scope": "Current prototype regression gate; not full-language completion or production certification."}
    exit_code = 1
    active = None

    def save():
        write_json(run_dir / "report.json", report)
        write_json(latest, report)

    try:
        run_dir = Path(tempfile.mkdtemp(prefix="run-", dir=output))
        report["run_directory"] = str(run_dir)
        report["steps"] = [{"name": s.name, "command": list(s.command), "status": "pending"} for s in steps]
        save()  # Replace any prior green result before probing or executing tools.
        if not steps:
            raise ValueError("verification requires at least one step")
        before = source_manifest(root)
        report["sources_before"] = before
        report["source_sha256"] = manifest_digest(before)
        report["source_archive"] = archive_sources(root, run_dir, before)
        env = os.environ.copy()
        env.update({"ORIGIN_ARTIFACT_DIR": str(run_dir / "samples"),
                    "CARGO_TARGET_DIR": str(root / "target"), "CARGO_TERM_COLOR": "never",
                    "PYTHONUTF8": "1", "PYTHONOPTIMIZE": "0", "PYTHONDONTWRITEBYTECODE": "1"})
        report["artifact_directory"] = env["ORIGIN_ARTIFACT_DIR"]
        save()
        for number, step in enumerate(steps, 1):
            active = report["steps"][number - 1]
            log_path = run_dir / f"{number:02d}.log"
            active.update(status="running", started_at=timestamp(), log=str(log_path))
            save()
            print(f"[{number}/{len(steps)}] {step.name}", flush=True)
            started = time.monotonic()
            try:
                with log_path.open("wb") as log:
                    completed = subprocess.run(step.command, cwd=root, env=env, stdout=log,
                                               stderr=subprocess.STDOUT, timeout=timeout, check=False)
                active.update(exit_code=completed.returncode,
                              status="passed" if completed.returncode == 0 else "failed")
            except subprocess.TimeoutExpired:
                active.update(status="timed_out", error=f"direct child exceeded {timeout} seconds")
            except OSError as error:
                active.update(status="failed", error=str(error))
            active.update(duration_seconds=round(time.monotonic() - started, 3), finished_at=timestamp())
            save()
            print(f"  {active['status']} ({active['duration_seconds']}s); log: {log_path}", flush=True)
            if active["status"] != "passed":
                report["failure"] = f"step failed: {step.name}"
                if "error" in active:
                    print(active["error"], flush=True)
                with log_path.open("rb") as log:
                    log.seek(0, os.SEEK_END)
                    log.seek(max(0, log.tell() - 16_384))
                    print("Failure output (last 16384 bytes):", flush=True)
                    print(log.read().decode("utf-8", errors="replace"), flush=True)
                break
        else:
            exit_code = 0
    except KeyboardInterrupt:
        exit_code = 130
        report["failure"] = "verification interrupted"
        if active is not None and active["status"] == "running":
            active["status"] = "interrupted"
    except Exception as error:
        report["failure"] = f"{type(error).__name__}: {error}"
    finally:
        try:
            if "sources_before" in report:
                after = source_manifest(root)
                report["sources_after"] = after
                report["changed_sources"] = sorted(k for k in report["sources_before"].keys() | after.keys()
                                                   if report["sources_before"].get(k) != after.get(k))
                if report["changed_sources"]:
                    exit_code = 1
                    report.setdefault("failure", "source tree changed during verification")
            if run_dir is not None:
                samples = run_dir / "samples"
                report["artifacts"] = {p.relative_to(run_dir).as_posix(): digest(p.read_bytes())
                                       for p in sorted(samples.rglob("*")) if p.is_file()}
                suffix = ".exe" if os.name == "nt" else ""
                report["debug_binaries"] = {str(p.relative_to(root)): digest(p.read_bytes())
                                            for name in ["origin", "origin-lsp"]
                                            if (p := root / "target/debug" / (name + suffix)).is_file()}
                report["release_binaries"] = {str(p.relative_to(root)): digest(p.read_bytes())
                                              for name in ["origin", "origin-lsp"]
                                              if (p := root / "target/release" / (name + suffix)).is_file()}
                report.update(status="passed" if exit_code == 0 else "interrupted" if exit_code == 130 else "failed",
                              exit_code=exit_code, finished_at=timestamp())
                for step in report["steps"]:
                    if step["status"] == "pending":
                        step["status"] = "not_run"
                    if "log" in step and (log_path := Path(step["log"])).is_file():
                        step["log_sha256"] = digest(log_path.read_bytes())
                save()
        except Exception as error:
            exit_code = 1
            print(f"Could not finalize verification evidence: {error}", file=sys.stderr, flush=True)
        finally:
            lock.unlink(missing_ok=True)
    print(f"Verification exit {exit_code}; report: {latest}", flush=True)
    return exit_code, latest


def plan(fetch=False, value_baseline=None):
    python = (sys.executable, "-X", "utf8")
    steps = [Step("Rust environment", ("rustc", "--version", "--verbose")),
             Step("Cargo environment", ("cargo", "--version")),
             Step("Verification failure regressions", python + ("-m", "unittest", "discover", "-s", "tools", "-p", "test_*.py")),
             Step("Browser supervisor lifecycle regressions", ("node", "tools/wasm/test-browser-supervisor.mjs")),
             Step("Typed component host/controller regressions", ("node", "--test", "--test-concurrency=1", "tools/component/test-host.mjs", "tools/component/test-controller.mjs", "tools/component/test-supervisor.mjs", "tools/component/test-renderer.mjs", "tools/component/test-renderer-focus.mjs")),
             Step("Composed component queue/atomic/input/motion regressions", ("node", "--test", "--test-concurrency=1", "tools/component/test-controller-queue.mjs", "tools/component/test-atomic-renderer.mjs", "tools/component/test-owned-filter.mjs", "tools/component/test-deferred-highlight.mjs")),
             Step("Bounded semantic View tree regressions", ("node", "--test", "--test-concurrency=1", "tools/component/test-tree-renderer.mjs")),
             Step("Source integrity", python + ("tools/audit_sources.py",))]
    if fetch:
        steps.append(Step("Fetch pinned dependencies", ("cargo", "fetch", "--locked")))
    steps.extend([
        Step("Rust format", ("cargo", "fmt", "--all", "--", "--check")),
        Step("Rust lint", ("cargo", "clippy", "--offline", "--locked", "--all-targets", "--", "-D", "warnings")),
        Step("Portable host regressions without native filesystem", ("cargo", "test", "--offline", "--locked", "--no-default-features", "--lib", "--test", "portable_indices", "--test", "virtual_io")),
        Step("Portable Wasm library compilation", ("cargo", "check", "--offline", "--locked", "--no-default-features", "--lib", "--target", "wasm32-unknown-unknown")),
        Step("Debug regressions", ("cargo", "test", "--offline", "--locked")),
        Step("Release regressions", ("cargo", "test", "--offline", "--locked", "--release")),
        Step("Build both CLI binaries", ("cargo", "build", "--offline", "--locked", "--bins")),
    ])
    for script, extra in [("algorithms_demo", ()), ("semantic_demo", ()), ("project_demo", ()),
                          ("project_demo", ("--data",)), ("records_demo", ()), ("errors_demo", ()),
                          ("tooling_demo", ()), ("editor_demo", ()), ("io_demo", ()), ("effects_demo", ()), ("generics_demo", ()), ("propagation_demo", ()), ("authority_demo", ()), ("resources_demo", ()), ("writers_demo", ()), ("functions_demo", ()), ("closures_demo", ()), ("native_lists_demo", ()), ("analysis_demo", ()), ("ir_demo", ()), ("vm_demo", ()), ("native_demo", ()), ("testing_demo", ()), ("iteration_demo", ())]:
        steps.append(Step("CLI client: " + script + (" data" if extra else ""), python + ("tools/" + script + ".py",) + extra))
    steps.append(Step("CLI client: transaction_demo", python + ("tools/transaction_demo.py",)))
    steps.append(Step("CLI client: performance_demo", python + ("tools/performance_demo.py",)))
    steps.append(Step("Independent process measurement audit", python + ("tools/audit_performance.py",)))
    steps.append(Step("Native runtime layout observation", python + ("tools/runtime_layout.py",)))
    steps.append(Step("CLI client: value_representation_demo", python + ("tools/value_representation_demo.py",)))
    steps.append(Step("CLI client: virtual_io_demo", python + ("tools/virtual_io_demo.py",)))
    steps.append(Step("Build explicitly instrumented Wasm emitter", ("cargo", "build", "--offline", "--locked", "--bin", "origin", "--features", "wasm-test-hooks", "--target-dir", "target/wasm-emitter")))
    steps.append(Step("Compiled Wasm conformance client", python + ("tools/wasm_demo.py",)))
    steps.append(Step("Independent Wasm evidence audit", python + ("tools/audit_wasm.py",)))
    steps.append(Step("Typed component native/Wasm conformance client", python + ("tools/component_demo.py",)))
    steps.append(Step("Independent typed component evidence audit", python + ("tools/audit_component.py",)))
    steps.append(Step("Useful composed component native/Wasm/source conformance client", python + ("tools/composition_demo.py",)))
    steps.append(Step("Independent composed component evidence audit", python + ("tools/audit_composition.py",)))
    if value_baseline is not None:
        steps.append(Step("Paired historical value representation observations", python + (
            "tools/compare_value_representation.py", "--baseline-manifest", str(Path(value_baseline).resolve()))))
        steps.append(Step("Independent paired representation audit", python + ("tools/audit_value_representation.py",)))
    steps.append(Step("Generated contract audit", python + ("tools/audit_contracts.py", "--require-generated")))
    return steps


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--fetch", action="store_true", help="fetch locked Cargo dependencies once; later commands stay offline")
    parser.add_argument("--value-baseline", type=Path,
                        help="also compare against explicitly trusted local historical executable/archive evidence")
    parser.add_argument("--timeout", type=float, default=900, help="timeout in seconds for each direct child (default: 900)")
    args = parser.parse_args()
    if not 0 < args.timeout < float("inf"):
        parser.error("--timeout must be a positive finite number")
    return run_verification(ROOT, ROOT / "artifacts/verification", plan(args.fetch, args.value_baseline), args.timeout)[0]


if __name__ == "__main__":
    sys.exit(main())
