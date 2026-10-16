"""Explicit pre-gate install of pinned comparison dependencies, never compiler deps."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[2]
CONFIG = Path(__file__).resolve().parent / "dependencies"


def record(path):
    path = Path(path).resolve(strict=True)
    return {"path": str(path), "sha256": hashlib.sha256(path.read_bytes()).hexdigest()}


def inventory(folder):
    result = []
    for path in sorted(folder.rglob("*")):
        # npm's platform-specific CLI shims are not used by the compiler/API.
        if ".bin" in path.relative_to(folder).parts:
            continue
        if path.is_symlink():
            raise ValueError("unexpected installed dependency symlink outside .bin")
        if path.is_file():
            result.append(record(path))
    return result


def prepare(output, offline=False):
    output = Path(output).resolve()
    if not output.is_relative_to(ROOT / "artifacts") or output == ROOT / "artifacts":
        raise ValueError("comparison dependency installation must be below workspace artifacts")
    output.mkdir(parents=True, exist_ok=True)
    for name in ("node_modules", "npm-cache"):
        target = output / name
        if target.is_symlink() or not target.resolve().is_relative_to(output):
            raise ValueError("dependency installation/cache escaped its explicit directory")
    for name in ("package.json", "package-lock.json"):
        target = output / name
        if target.is_symlink():
            raise ValueError("dependency configuration cannot be a symlink")
        data = (CONFIG / name).read_bytes()
        if target.exists() and target.read_bytes() != data:
            raise ValueError("existing dependency configuration differs from pinned source; use a fresh output")
        target.write_bytes(data)
    package = json.loads((output / "package.json").read_bytes())
    if package["dependencies"] != {"svelte": "5.57.2", "esbuild": "0.28.2"}:
        raise ValueError("unexpected comparison package pins")
    receipt_path = output / "preparation.json"
    if receipt_path.exists():
        previous = json.loads(receipt_path.read_bytes())
        if previous.get("status") == "passed" and previous.get("source_config") == [record(CONFIG / name) for name in ("package.json", "package-lock.json")] and previous.get("installed_files") == inventory(output / "node_modules"):
            return previous
    attempts = output / "preparation-attempts"
    attempts.mkdir(exist_ok=True)
    attempt = Path(tempfile.mkdtemp(prefix="run-", dir=attempts))
    npm = Path(shutil.which("npm.cmd" if os.name == "nt" else "npm") or "").resolve(strict=True)
    command = [str(npm), "ci", "--ignore-scripts", "--no-audit", "--no-fund", "--registry=https://registry.npmjs.org", "--cache", str(output / "npm-cache"), *(["--offline"] if offline else [])]
    completed = subprocess.run(command, cwd=output, capture_output=True, timeout=600)
    stdout, stderr = attempt / "stdout.log", attempt / "stderr.log"
    stdout.write_bytes(completed.stdout)
    stderr.write_bytes(completed.stderr)
    receipt = {"report_version": "origin.component-dependency-preparation/1", "status": "passed" if completed.returncode == 0 else "failed",
               "scope": "Explicit pinned public npm comparison fixtures with install scripts disabled; not language/compiler dependencies or a framework adoption decision.",
               "source_config": [record(CONFIG / name) for name in ("package.json", "package-lock.json")],
               "configuration": [record(output / name) for name in ("package.json", "package-lock.json")],
               "npm": record(npm), "command": command, "returncode": completed.returncode, "stdout": record(stdout), "stderr": record(stderr),
               "inventory_scope": "All installed regular package files; unused node_modules/.bin CLI shims excluded.",
               "installed_files": inventory(output / "node_modules") if completed.returncode == 0 else []}
    (attempt / "receipt.json").write_text(json.dumps(receipt, indent=2) + "\n", encoding="utf-8", newline="\n")
    receipt_path.write_text(json.dumps(receipt, indent=2) + "\n", encoding="utf-8", newline="\n")
    if completed.returncode:
        raise RuntimeError(f"comparison dependency preparation failed; retained {attempt}")
    return receipt


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out", type=Path, default=ROOT / "artifacts/component-dependencies")
    parser.add_argument("--offline", action="store_true")
    args = parser.parse_args()
    result = prepare(args.out, args.offline)
    print(json.dumps({"status": result["status"], "installed_files": len(result["installed_files"])}))
