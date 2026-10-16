"""Actual one-shot Wasm/Worker conformance against current AST, VM and native."""
import argparse
import copy
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess

from build_native import build as build_native, runtime_digest
from build_wasm import build as build_wasm
from demo_support import ROOT, ARTIFACT_ROOT, binary, package_version
from process_measure import run
from verify import source_manifest, manifest_digest

OUT = ARTIFACT_ROOT / "wasm-demo"
CONTRACTS = OUT / "contracts"
BUILDS = ARTIFACT_ROOT / "wasm-builds"
NATIVE = ARTIFACT_ROOT / "wasm-native-builds"
FIXTURES = ROOT / "experiments/wasm"
PROFILES = ["debug", "release"]
OPERATIONS = ["int", "bool", "text", "load", "function_reference", "closure", "list", "index", "field", "construct", "variant", "propagate", "unary", "binary", "call", "bind", "assign", "block", "scope", "if", "while", "for", "match", "using", "break", "continue", "return", "discard"]
INTRINSICS = ["print", "len", "push", "slice", "range", "split", "join", "trim", "parse_int", "to_text", "assert", "io_read", "io_write_new", "fs_read_root", "fs_create_root", "fs_read_scope", "fs_create_scope", "fs_read_text", "fs_write_text_new", "fs_open_read", "fs_read_line", "fs_open_write", "fs_write_text", "fs_finish_write", "list_map", "list_filter", "list_fold"]
NAMES = ["flat-copy", "record-loop", "enum-loop", "result-loop", "empty-record-loop", "empty-enum-loop", "nested-isolation", "closure-snapshot", "propagation-match", "depth-record-limit", "depth-enum-limit", "weight-record-limit", "weight-enum-limit", "copy-budget", "reader-snapshot", "writer-finished", "writer-returned-error", "writer-propagated-error", "writer-trap", "writer-missing-finish", "ambient-compatible", "ambient-explicit-denial", "unicode-narrow", "invalid-utf8", "exclusive-collision", "volume-prefix", "quota-before-create", "smoke", "smoke-large-snapshot", "operations", "collections", "high-index", "overflow", "fuel", "checkpoint"]
IMMUTABLE = {}
NODE = Path(shutil.which("node") or "").resolve()


def sha(data):
    return hashlib.sha256(data).hexdigest()


def remember(path):
    path = Path(path).resolve(strict=True)
    digest = sha(path.read_bytes())
    if path in IMMUTABLE:
        assert IMMUTABLE[path] == digest, ("retained evidence changed", path)
    IMMUTABLE[path] = digest
    return {"path": str(path), "sha256": digest}


def parse(data):
    def pairs(items):
        value = {}
        for key, item in items:
            assert key not in value, ("duplicate JSON field", key)
            value[key] = item
        return value
    return json.loads(data, object_pairs_hook=pairs, parse_constant=lambda value: (_ for _ in ()).throw(ValueError(value)))


def save(path, value):
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(value, ensure_ascii=False, indent=2) + "\n", encoding="utf-8", newline="\n")
    return remember(path)


def call(name, command, status=0):
    completed = run([*map(str, command), "--json"], cwd=ROOT, timeout=60, output_limit=96 * 1048576)
    assert completed.returncode == status and not completed.stderr, (name, completed.returncode, completed.stdout[:3000], completed.stderr[:1000])
    path = CONTRACTS / (name + ".json"); path.write_bytes(completed.stdout)
    return parse(completed.stdout), remember(path)


def string_ints(value):
    if type(value) is int:
        return str(value)
    if isinstance(value, list):
        return [string_ints(item) for item in value]
    if isinstance(value, dict):
        return {key: string_ints(item) for key, item in value.items()}
    return value


def comparable(value):
    value = copy.deepcopy(value)
    value.pop("native", None); value.pop("vm", None)
    value["metrics"].pop("elapsed_ns")
    return value


def guest_comparable(value):
    value = copy.deepcopy(value["result"])
    value["metrics"].pop("elapsed_ns")
    return value


def native_receipt(case, compiler, runtime):
    source = (ROOT / case["source"]).resolve(strict=True)
    # Existing conformance builds are reused only after the current runtime,
    # emitting compiler and exact source/executable bytes have been checked.
    name = case["name"]
    candidates = [NATIVE / source.stem / "receipt.json", ARTIFACT_ROOT / "value-representation-builds" / name / "receipt.json",
                  ARTIFACT_ROOT / "virtual-io-builds" / source.stem / "receipt.json"]
    selected = None
    compiler_sha = remember(compiler)["sha256"]
    for path in candidates:
        if path.is_file():
            candidate = parse(path.read_bytes())
            if candidate.get("runtime_source_sha256") == runtime and candidate.get("compiler_sha256") == compiler_sha and candidate.get("profile") == "debug" and Path(candidate["entry"]).read_bytes() == source.read_bytes():
                selected = path
                break
    if selected is None:
        selected = candidates[0]
        print("Wasm oracle native build: " + source.stem, flush=True)
        build_native(source, selected.parent, compiler, release=False)
    receipt = parse(selected.read_bytes()); folder = selected.parent
    executable = Path(receipt["executable"]).resolve(strict=True)
    assert executable.is_relative_to(ROOT) and sha(executable.read_bytes()) == receipt["executable_sha256"]
    assert receipt["workspace_lock_sha256"] == remember(ROOT / "Cargo.lock")["sha256"]
    assert sha((folder / "build/src/main.rs").read_bytes()) == receipt["generated_source_sha256"]
    assert Path(receipt["entry"]).name == source.name and Path(receipt["entry"]).read_bytes() == source.read_bytes()
    fresh, _ = call(name + "-native-source", [compiler, "project-native", receipt["entry"]])
    assert fresh == parse((folder / "emission.json").read_bytes())
    for path in [selected, executable, source, Path(receipt["entry"]), folder / "build/src/main.rs", folder / "emission.json", folder / "build/Cargo.toml", folder / "build/Cargo.lock"]:
        remember(path)
    return receipt, remember(selected)


def observe(name, receipt, request, classification="production", clock="real", action="run", timeout=15000):
    raw, path = CONTRACTS / (name + "-guest.json"), OUT / (name + "-observation.json")
    command = [NODE, ROOT / "tools/wasm/run.mjs", "--wasm", receipt["wasm"]["path"], "--request", request,
               "--out", raw, "--observation", path, "--classification", classification, "--clock-mode", clock,
               "--action", action, "--timeout-ms", str(timeout)]
    completed = run(list(map(str, command)), cwd=ROOT, timeout=timeout / 1000 + 15, output_limit=65536)
    assert completed.returncode == 0 and not completed.stderr, (name, completed.stdout, completed.stderr)
    observation = parse(path.read_bytes())
    remember(path); remember(request); remember(receipt["wasm"]["path"])
    assert observation["wasm"]["sha256"] == receipt["wasm"]["sha256"]
    assert observation["request"]["sha256"] == sha(Path(request).read_bytes())
    assert observation["process"]["stdout_bytes"] == observation["process"]["stderr_bytes"] == "0"
    guest = None
    if observation["raw_result"] is not None:
        assert observation["raw_result"]["sha256"] == remember(raw)["sha256"]
        guest = parse(raw.read_bytes())
    return observation, guest, remember(path)


def negative_cases(smoke, checkpoint, instrumented, request, checkpoint_request):
    results = []
    base = parse(Path(request).read_bytes())
    invalid = {
        "empty-request": b"", "invalid-utf8": b"\xff", "malformed": b"{", "data-injection": json.dumps({**base, "source": "print(999);"}).encode(),
        "duplicate": b'{"schema_version":"origin.virtual-io/0.1",' + Path(request).read_bytes()[1:],
        "future-version": json.dumps({**base, "schema_version": "origin.virtual-io/9"}).encode(),
        "hex-newline": json.dumps({**base, "files": [{"path": "x", "bytes_hex": "00\n"}]}).encode(),
        "numeric-root": json.dumps({**base, "read_root": 0}).encode(),
        "parent-traversal": json.dumps({**base, "files": [{"path": "../x", "bytes_hex": ""}]}).encode(),
        "oversized-request": b" " * (18874368 + 1),
    }
    for name, data in invalid.items():
        path = OUT / "invalid" / (name + ".txt"); path.parent.mkdir(exist_ok=True); path.write_bytes(data)
        observation, guest, record = observe("negative-" + name, smoke, path)
        expected = "rejected" if name == "oversized-request" else "completed"
        assert observation["terminal"] == expected and observation["guest_status"] == (None if expected == "rejected" else "2")
        if guest is not None:
            assert guest["status"] == "configuration_error" and guest["result"] is guest["frames"] is guest["source_schema_version"] is None
        results.append({"name": name, "observation": record, "expected_terminal": expected, "expected_status": None if expected == "rejected" else "2"})
    for clock in ["above_safe_integer", "above_signed_integer", "number", "negative", "overflow", "throw", "backwards", "reenter"]:
        observation, guest, record = observe("clock-" + clock, smoke, request, clock=clock)
        accepted = clock in ("above_safe_integer", "above_signed_integer")
        assert observation["terminal"] == ("completed" if accepted else "unavailable")
        if accepted:
            assert guest["result"]["output"] == ["42"] and guest["result"]["metrics"]["elapsed_ns"] == "1"
        else:
            assert observation["raw_result"] is None and observation["guest_status"] is None
        results.append({"name": "clock-" + clock, "observation": record, "expected_terminal": "completed" if accepted else "unavailable", "expected_status": "0" if accepted else None})
    observation, guest, record = observe("lifecycle", smoke, request, action="lifecycle")
    assert observation["terminal"] == "completed" and len(observation["probes"]) == 2
    assert [item["result"] for item in observation["probes"][0]["values"]] == ["1", "0", "0", "0", "3", "3", "0"]
    assert [item["result"] for item in observation["probes"][1]["values"]] == ["3", "3", "0"]
    assert observation["probes"][1]["second_run"] != "accepted"
    results.append({"name": "lifecycle", "observation": record, "expected_terminal": "completed", "expected_status": "0"})
    for action in ["throw_at_checkpoint", "terminate_at_checkpoint"]:
        observation, guest, record = observe(action, instrumented, checkpoint_request, "instrumented", action=action)
        assert observation["terminal"] == "unavailable" and observation["checkpoint"]["observed"] and observation["raw_result"] is None and guest is None
        assert observation["process"]["termination"] == ("checkpoint" if action == "terminate_at_checkpoint" else "normal")
        results.append({"name": action, "observation": record, "expected_terminal": "unavailable", "expected_status": None})
    observation, guest, record = observe("instrumented-completed", instrumented, checkpoint_request, "instrumented")
    assert observation["terminal"] == "completed" and observation["checkpoint"]["calls"] == "1"
    assert guest["result"]["output"] == ["Ok{value: 6}", "__origin_wasm_checkpoint__", "Ok{value: 6}"]
    assert guest["result"]["io"]["resources"]["finished_writers"] == "1" and guest["result"]["virtual_io"]["files"] == [{"path": "out.txt", "bytes_hex": b"prefix".hex()}]
    results.append({"name": "instrumented-completed", "observation": record, "expected_terminal": "completed", "expected_status": "0"})
    observation, guest, record = observe("worker-timeout", smoke, request, timeout=1)
    assert observation["terminal"] == "unavailable" and observation["process"]["termination"] == "timeout" and guest is None
    results.append({"name": "worker-timeout", "observation": record, "expected_terminal": "unavailable", "expected_status": None})
    for recipe in ["run_unreachable_v1", "run_memory_ceiling_then_unreachable_v1", "foreign_clock_import_v1"]:
        mutant = OUT / "invalid" / (recipe + ".wasm")
        command = [NODE, ROOT / "tools/wasm/mutate.mjs", smoke["wasm"]["path"], mutant, recipe]
        completed = run(list(map(str, command)), cwd=ROOT, timeout=30, output_limit=65536)
        assert completed.returncode == 0 and not completed.stderr, completed.stderr
        fake = {"wasm": {"path": str(mutant), "sha256": remember(mutant)["sha256"]}}
        observation, guest, record = observe(recipe, fake, request)
        assert observation["terminal"] == "unavailable" and guest is None and observation["raw_result"] is None
        if recipe == "run_memory_ceiling_then_unreachable_v1":
            assert observation["memory"]["peak_bytes"] == observation["memory"]["max_bytes"] == "536870912"
            assert observation["clock"]["calls"] == "1", "ceiling checkpoint was not reached"
        results.append({"name": recipe, "observation": record, "mutation": remember(str(mutant) + ".mutation.json"), "expected_terminal": "unavailable", "expected_status": None})
    return results


def main():
    parser = argparse.ArgumentParser(description=__doc__); parser.add_argument("--smoke-only", action="store_true")
    args = parser.parse_args()
    assert ARTIFACT_ROOT.is_relative_to(ROOT)
    for directory in [OUT, CONTRACTS, BUILDS, NATIVE]:
        directory.mkdir(parents=True, exist_ok=True)
    inventory_path = FIXTURES / "cases.json"; remember(inventory_path)
    inventory = parse(inventory_path.read_bytes())
    assert [case["name"] for case in inventory] == NAMES and len({case["name"] for case in inventory}) == 35
    assert {path.name for path in FIXTURES.glob("*.origin")} == {"smoke.origin", "operations.origin", "collections.origin", "high-index.origin", "overflow.origin", "fuel.origin", "checkpoint.origin"}
    if args.smoke_only:
        inventory = [case for case in inventory if case["name"] == "smoke"]
    compiler = binary(); remember(compiler)
    version = subprocess.run([str(compiler), "--version"], capture_output=True, timeout=15)
    assert version.returncode == 0 and not version.stderr and version.stdout.decode().strip() == "ORIGIN " + package_version() + " (experimental)"
    runtime = runtime_digest(); before = source_manifest(ROOT)
    cases, operations, intrinsics, queries, browser = [], set(), set(), [], []
    built = {}
    for case in inventory:
        name = case["name"]; source = ROOT / case["source"]; remember(source)
        request_path = CONTRACTS / (name + "-request.json"); request = save(request_path, case["request"])
        native, native_record = native_receipt(case, compiler, runtime)
        ir, ir_record = call(name + "-ir", [compiler, "project-ir", source]); queries.append(ir_record)
        for node in ir["nodes"]:
            operation = node["operation"]; operations.add(operation["kind"])
            if operation["kind"] == "call" and operation["target"]["kind"] == "intrinsic":
                intrinsics.add(operation["target"]["intrinsic"])
        baseline = None
        native_query = None
        for engine, command in [("ast", [compiler, "project-run", source]), ("vm", [compiler, "project-run", source, "--ir-vm"]), ("native", [native["executable"]])]:
            value, query = call(name + "-" + engine, [*command, "--metrics", "--virtual-io", request_path], int(case["error"] is not None))
            if case["error"] is None:
                assert value["output"] == case["expected_output"], (name, engine, value.get("output"))
            else:
                assert [item["code"] for item in value["diagnostics"]] == [case["error"]]
            assert value["virtual_io"] == case["expected_snapshot"] and value["io"]["resources"]["live_handles"] == 0
            if baseline is None:
                baseline = comparable(value)
            else:
                assert comparable(value) == baseline, (name, engine, "native/AST/VM disagreement")
            if engine == "native":
                native_query, native_value = query, value
        expected = string_ints(baseline); expected.pop("schema_version")
        for profile in PROFILES:
            key = (str(source), profile)
            build_path = BUILDS / source.stem / profile
            if key not in built:
                print("Wasm build: " + source.stem + " " + profile, flush=True)
                built[key] = build_wasm(source, build_path, compiler, profile == "release")
            receipt = built[key]; receipt_record = remember(build_path / "receipt.json")
            label = name + "-" + profile
            emission_path = CONTRACTS / (label + "-wasm.json"); emission_path.write_bytes((build_path / "emission.json").read_bytes()); remember(emission_path)
            observation, guest, observed = observe(label, receipt, request_path)
            assert observation["terminal"] == "completed" and observation["guest_status"] == ("1" if case["error"] else "0"), (label, observation)
            assert guest_comparable(guest) == expected, (label, "Wasm semantic/counter mismatch", guest_comparable(guest), expected)
            assert guest["frames"] == string_ints({key: value for key, value in native_value["native"].items() if key != "runtime_abi"})
            assert observation["clock"]["calls"] == "2" and int(guest["result"]["metrics"]["elapsed_ns"]) >= 0
            cases.append({"name": name, "profile": profile, "classification": "production", "receipt": receipt_record, "request": request,
                          "observation": observed, "native_query": native_query, "native_receipt": native_record, "ir_query": ir_record,
                          "expected_output": case["expected_output"], "error": case["error"], "expected_snapshot": case["expected_snapshot"]})
            browser.append({"name": label, "profile": profile, "test_hooks": False, "wasm": receipt["wasm"]["path"], "request": str(request_path), "receipt": receipt_record["path"]})
        print("Wasm conformance passed: " + name + " both profiles", flush=True)
    negatives, instrumented_receipts = [], []
    if not args.smoke_only:
        assert operations == set(OPERATIONS), ("operation coverage", operations ^ set(OPERATIONS))
        assert intrinsics == set(INTRINSICS), ("intrinsic coverage", intrinsics ^ set(INTRINSICS))
        instrumented_compiler = ROOT / "target/wasm-emitter/debug" / ("origin.exe" if os.name == "nt" else "origin")
        remember(instrumented_compiler)
        folder = BUILDS / "checkpoint/instrumented-debug"
        instrumented = build_wasm(FIXTURES / "checkpoint.origin", folder, instrumented_compiler, instrumented=True)
        instrumented_receipts.append(remember(folder / "receipt.json"))
        smoke = built[(str(FIXTURES / "smoke.origin"), "debug")]
        checkpoint = built[(str(FIXTURES / "checkpoint.origin"), "debug")]
        emission_path = CONTRACTS / "checkpoint-instrumented-wasm.json"; emission_path.write_bytes((folder / "emission.json").read_bytes()); remember(emission_path)
        negatives = negative_cases(smoke, checkpoint, instrumented, CONTRACTS / "smoke-request.json", CONTRACTS / "checkpoint-request.json")
        for mode in ["wrong-number", "overflow", "backwards", "above-safe-integer", "above-signed-integer"]:
            browser.append({"name": "clock-" + mode, "profile": "debug", "test_hooks": False, "wasm": smoke["wasm"]["path"], "request": str(CONTRACTS / "smoke-request.json"), "receipt": str(BUILDS / "smoke/debug/receipt.json"), "clock_mode": mode})
        for action in ["run", "throw-at-checkpoint", "terminate-at-checkpoint"]:
            browser.append({"name": "instrumented-" + action, "profile": "debug", "test_hooks": True, "wasm": instrumented["wasm"]["path"], "request": str(CONTRACTS / "checkpoint-request.json"), "receipt": str(folder / "receipt.json"), "action": action})
    assert runtime == runtime_digest() and before == source_manifest(ROOT), "source changed during Wasm conformance"
    for path, digest in IMMUTABLE.items():
        assert sha(path.read_bytes()) == digest, ("evidence changed", path)
    save(OUT / "browser-cases.json", {"report_version": "origin.wasm-browser-cases/1", "cases": browser})
    report = {"report_version": "origin.wasm-client/1", "scope": "Actual offline compiled Wasm, one-shot Node Workers and bounded virtual storage; separately identified binary probes are not compiler-built programs; no disk durability or universal performance claim",
              "runtime_source_sha256": runtime, "source_manifest_sha256": manifest_digest(before), "smoke_only": args.smoke_only, "native_oracle_profile": "debug",
              "cases": cases, "negative_cases": negatives,
              "instrumented_receipts": instrumented_receipts,
              "coverage": {"operations": sorted(operations), "intrinsics": sorted(intrinsics), "queries": queries},
              "public_samples": [remember(path) for path in sorted(CONTRACTS.glob("*.json"))],
              "retained_files": [{"path": str(path), "sha256": digest} for path, digest in sorted(IMMUTABLE.items())]}
    save(OUT / "provenance.json", report)
    print(f"Wasm conformance: {len(cases)} profile cases, {len(negatives)} adversarial/lifecycle cases, {len(operations)} IR operations and {len(intrinsics)} intrinsics passed.", flush=True)


if __name__ == "__main__":
    main()
