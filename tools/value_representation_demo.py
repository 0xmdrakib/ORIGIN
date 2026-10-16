"""Actual boxed-value conformance across AST, reference IR, VM and native code.

This client records compiler queries and locked native receipts, not fabricated
timing samples. Historical measurements use a separate root-owned workflow.
"""
import hashlib
import json
import os
from pathlib import Path
import subprocess

from build_native import build
from demo_support import ARTIFACT_ROOT, ROOT, binary, package_version

FIXTURES = ROOT / "experiments/value-representation"
OUT = ARTIFACT_ROOT / "value-representation-demo"
BUILDS = ARTIFACT_ROOT / "value-representation-builds"
RELEASE = ROOT / "target/release" / ("origin.exe" if os.name == "nt" else "origin")


def sha(data):
    return hashlib.sha256(data).hexdigest()


def admitted_cases():
    # Host arithmetic derives the nonempty measurement oracles independently.
    focused = [
        ("flat-copy", [str(32768), "0", str(32768 - 1), "-1"], None, "none", True),
        ("record-loop", [str(sum(2 * n + 1 for n in range(128)))], None, "none", True),
        ("enum-loop", [str(sum(range(128)))], None, "none", True),
        ("result-loop", [str(sum(n for n in range(128) if n % 3)),
                         str(sum(n % 3 == 0 for n in range(128)))], None, "none", True),
        ("empty-record-loop", ["256"], None, "none", True),
        ("empty-enum-loop", ["256"], None, "none", True),
        ("nested-isolation", [json.dumps([7, 9]), json.dumps([1, 2]), json.dumps([1, 9]), "true"], None, "none", False),
        ("closure-snapshot", [json.dumps([4, 2]), json.dumps([5, 2]), json.dumps([1, 9])], None, "none", False),
        ("propagation-match", [json.dumps([1, 2]), json.dumps([8, 2]), "Err{error: Rejected{code: 7}}"], None, "none", False),
        ("depth-record-limit", None, "E0317", "none", False),
        ("depth-enum-limit", None, "E0317", "none", False),
        ("weight-record-limit", None, "E0312", "none", False),
        ("weight-enum-limit", None, "E0312", "none", False),
        ("copy-budget", None, "E0313", "none", False),
        ("reader-snapshot", ['Ok{value: [' + json.dumps("row\n") + "]}"] * 2, None, "reader", False),
        ("writer-finished", ["Ok{value: 6}"], None, "writer", False),
        ("writer-returned-error", ['Err{error: "stop"}'], None, "writer", False),
        ("writer-propagated-error", ['Err{error: "stop"}'], None, "writer", False),
        ("writer-trap", None, "E0316", "writer", False),
        ("writer-missing-finish", None, "E0280", "writer", False),
    ]
    admitted = [{"name": name, "source": name + ".origin", "expected_output": output,
                 "error": error, "io": kind, "measure": measure}
                for name, output, error, kind, measure in focused]
    inventory = json.loads((FIXTURES / "cases.json").read_text(encoding="utf-8"))
    assert inventory == admitted, "unexpected or weakened representation fixture inventory"
    assert {path.name for path in FIXTURES.glob("*.origin")} == {case["source"] for case in admitted}
    return inventory


def call(name, command, status=0):
    measured = subprocess.run([*map(str, command), "--json"], capture_output=True, timeout=60)
    assert measured.returncode == status and not measured.stderr, (
        name, measured.returncode, measured.stdout[:3000], measured.stderr[:1000])
    value = json.loads(measured.stdout)
    (OUT / (name + ".json")).write_bytes(measured.stdout)
    return value


def comparable(value):
    value = json.loads(json.dumps(value))
    value.pop("vm", None)
    value.pop("native", None)
    assert "metrics" in value
    value["metrics"].pop("elapsed_ns")
    return value


def resource_oracle(case, report, tree):
    resources = report["io"]["resources"]
    assert resources["live_handles"] == 0, (case["name"], resources)
    if case["io"] == "none":
        assert resources["opened_handles"] == resources["closed_handles"] == 0
        return
    assert report["io"]["authority"]["attempted_operations"] == 1, case["name"]
    reasons = [event["reason"] for event in resources["events"] if event["reason"] is not None]
    if case["io"] == "reader":
        assert resources["opened_handles"] == resources["closed_handles"] == 2
        assert reasons == ["return", "return"]
        assert report["io"]["bytes_read"] == 8
        assert (tree / "input.txt").read_bytes() == b"row\n"
    else:
        assert resources["opened_handles"] == resources["closed_handles"] == 1
        assert report["io"]["bytes_written"] == 6
        assert (tree / "out.txt").read_bytes() == b"prefix"
        finished = case["name"] == "writer-finished"
        assert resources["finished_writers"] == int(finished)
        assert resources["aborted_writers"] == int(not finished)
        assert resources["failed_writers"] == 0
        reason = ("return" if case["name"] in ["writer-finished", "writer-returned-error"] else
                  "propagate" if case["name"] == "writer-propagated-error" else "trap")
        assert reasons == [reason]
        close = next(event for event in resources["events"] if event["operation"] == "close_write")
        assert close["finalization"]["status"] == ("finished" if finished else "aborted")
        assert close["finalization"]["created"] is True
        assert close["finalization"]["bytes"] == 6


def main():
    for folder in [OUT, BUILDS]:
        assert folder.resolve().is_relative_to(ROOT), "representation output escaped workspace"
        folder.mkdir(parents=True, exist_ok=True)
    files = OUT / "files"
    files.mkdir(exist_ok=True)
    inventory = admitted_cases()
    provenance = {path: sha(path.read_bytes()) for path in FIXTURES.iterdir() if path.is_file()}
    compilers = [binary(), RELEASE]
    compiler_hashes = {}
    for compiler in compilers:
        version = subprocess.run([str(compiler), "--version"], capture_output=True, timeout=15)
        assert version.returncode == 0 and not version.stderr
        assert version.stdout.decode("utf-8").strip() == "ORIGIN " + package_version() + " (experimental)", "stale emitting compiler"
        compiler_hashes[compiler] = sha(compiler.read_bytes())
    receipts = []
    for case in inventory:
        name = case["name"]
        compiler = RELEASE if case["measure"] else binary()
        entry = files / case["source"]
        original = (FIXTURES / case["source"]).read_bytes()
        entry.write_bytes(original)
        check = call(name + "-check", [compiler, "project-check", entry])
        assert check["diagnostics"] == []
        print("Representation native build: " + name, flush=True)
        folder = BUILDS / name
        receipt = build(entry, folder, compiler, release=case["measure"])
        receipts.append(folder / "receipt.json")
        emitted = (folder / "emission.json").read_bytes()
        (OUT / (name + "-native-source.json")).write_bytes(emitted)
        executable = Path(receipt["executable"])
        assert sha(executable.read_bytes()) == receipt["executable_sha256"]
        reports = []
        for engine, flags in [("ast", []), ("reference", ["--ir-reference"]), ("vm", ["--ir-vm"]), ("native", [])]:
            command = [executable] if engine == "native" else [compiler, "project-run", entry, *flags]
            command.append("--metrics")
            tree = None
            if case["io"] != "none":
                tree = OUT / "io" / name / engine
                tree.mkdir(parents=True, exist_ok=True)
                (tree / "input.txt").write_bytes(b"row\n")
                destination = tree / "out.txt"
                if destination.exists():
                    destination.unlink()
                command += ["--explicit-io", "--allow-read" if case["io"] == "reader" else "--allow-create", tree]
            report = call(name + "-" + engine, command, status=int(case["error"] is not None))
            if case["error"] is None:
                assert report["output"] == case["expected_output"], (name, engine, report)
            else:
                assert [error["code"] for error in report["diagnostics"]] == [case["error"]], (name, engine, report)
                diagnostic = report["diagnostics"][0]
                assert 0 <= diagnostic["span"]["start"] < diagnostic["span"]["end"] <= len(original)
                assert report["path"] == case["source"]
            resource_oracle(case, report, tree)
            reports.append(comparable(report))
        assert reports[0] == reports[1] == reports[2] == reports[3], name
        assert entry.read_bytes() == original, "conformance source changed"
        assert sha(executable.read_bytes()) == receipt["executable_sha256"], "native executable changed"
        print("Representation conformance passed: " + name, flush=True)
    assert provenance == {path: sha(path.read_bytes()) for path in provenance}, "fixtures changed during client"
    for compiler, expected_hash in compiler_hashes.items():
        assert sha(compiler.read_bytes()) == expected_hash, "emitting compiler changed"
    (OUT / "native-receipts.txt").write_text("\n".join(map(str, receipts)) + "\n", encoding="utf-8", newline="\n")
    print("Representation: 20 actual native builds and AST/reference/VM/native output, exact diagnostic, "
          "deterministic metric and IO/cleanup comparisons passed; six release workloads retained.")


if __name__ == "__main__":
    main()
