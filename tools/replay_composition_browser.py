"""Replay completed captured composition requests in fresh fixed Native processes.

The current Source conformance proof is independently rechecked before choosing
its one release Native product. Evidence never supplies a command to execute.
Unavailable browser attempts remain unavailable without a fabricated ledger.
"""
import argparse
import json
from pathlib import Path
import time

from audit_composition import audit as audit_composition
from composition_demo import Files, canonical, decode, deterministic, load, record, require, write
from demo_support import ROOT, package_version
from process_measure import MeasurementError, run
from verify import manifest_digest, source_manifest

MAXIMUM = 64 * 1_048_576
EXIT_BY_STATUS = {"ok": 0, "component_error": 1, "invalid_request": 2, "program_error": 1, "backend_error": 3}
DTO_FIELDS = {"schema_version", "runtime_abi", "host_abi", "integer_encoding", "source_schema_version", "role", "status", "stage", "value", "user_error", "path", "diagnostics", "error", "metrics", "frames", "io", "bridge"}


def replay(browser_report, composition_report, composition_proof, output):
    browser_path = Path(browser_report).resolve(strict=True)
    compiled_path = Path(composition_report).resolve(strict=True)
    proof_path = Path(composition_proof).resolve(strict=True)
    output = Path(output).resolve()
    artifact_root = (ROOT / "artifacts").resolve(strict=True)
    require(all(path.is_relative_to(artifact_root) for path in (browser_path, compiled_path, proof_path, output))
            and output != artifact_root and not output.exists()
            and not output.is_relative_to(browser_path.parent) and not output.is_relative_to(compiled_path.parent),
            "workspace evidence and new distinct replay output required")
    before = source_manifest(ROOT)
    source_sha = manifest_digest(before)
    inputs = Files()
    for path in (__file__, ROOT / "tools/composition_demo.py", ROOT / "tools/audit_composition.py",
                 ROOT / "tools/audit_component.py", ROOT / "tools/process_measure.py", ROOT / "tools/verify.py"):
        inputs.add(path)
    browser_path, compiled_path, proof_path = map(inputs.add, (browser_path, compiled_path, proof_path))
    browser, compiled, proof = (load(path, 32 * 1_048_576) for path in (browser_path, compiled_path, proof_path))
    require(browser["report_version"] == "origin.composition-browser-observations/1" and browser["status"] == "captured"
            and browser["source_manifest_sha256"] == source_sha and browser["package_version"] == package_version()
            and browser["bundle_profile"] == "release" and browser["final"]["status"] == "captured"
            and browser["final"]["attempts"] == len(browser["attempts"]), "settled exact-current-Source browser capture required")
    require(browser["composition_report"] == record(compiled_path) and browser["composition_audit"] == record(proof_path),
            "explicit conformance report/proof must be the actual browser prerequisites")
    require(proof == audit_composition(compiled_path, artifact_root=compiled_path.parent.parent)
            and proof["status"] == "passed" and proof["report"] == record(compiled_path)
            and proof["source_manifest_sha256"] == source_sha, "fresh independent read-only conformance audit must reproduce provided proof")
    require(compiled["report_version"] == "origin.composition-conformance/1" and compiled["status"] == "passed"
            and compiled["source_manifest"] == before and compiled["source_manifest_sha256"] == source_sha
            and compiled["cases_passed"] == 79, "current complete useful composition corpus required")
    known = {}
    for case in compiled["cases"]:
        packet = load(inputs.check(case["request"]), 18 * 1_048_576)
        release = next(row for row in case["profiles"] if row["profile"] == "release")
        actual = load(inputs.check(release["native_result"]), MAXIMUM)
        key = canonical(packet)
        if key not in known:
            known[key] = {"case_names": [], "native_result": release["native_result"], "actual": actual}
        require(canonical(deterministic(known[key]["actual"])) == canonical(deterministic(actual)), "duplicate known requests must retain identical Native observations")
        known[key]["case_names"].append(case["name"])
    receipts = [(item, load(inputs.check(item), 32 * 1_048_576)) for item in compiled["builds"]]
    selected = [(item, value) for item, value in receipts if value["profile"] == "release" and value["target"] == "native"]
    require(len(selected) == 1, "one fixed current release Native product required")
    receipt_record, receipt = selected[0]
    require(browser["native_receipt"] == receipt_record and receipt["receipt_version"] == "origin.component-build/1"
            and receipt["classification"] == "production" and receipt["source_manifest"] == before
            and receipt["source_manifest_sha256"] == source_sha, "same Source/profile/production Native receipt")
    inputs.tree(receipt)
    product = inputs.check(receipt["product"])
    require(product.is_relative_to(compiled_path.parent), "audited production product remains in current conformance output")
    manifest_path = inputs.check(receipt["component_manifest"])
    manifest = load(manifest_path)
    require(manifest["entry"] == "app.origin" and [item["role"] for item in manifest["exports"]] == ["init", "update", "view"], "fixed parent component roles")
    require(record(inputs.check(browser["bundle"]["manifest"]))["sha256"] == record(manifest_path)["sha256"], "Native and browser typed manifests identical")
    output.mkdir(parents=True, exist_ok=False)
    report_path = output / "report.json"
    report = {"report_version": "origin.composition-browser-native-replay/1", "status": "running",
              "source_manifest": before, "source_manifest_sha256": source_sha, "package_version": package_version(),
              "browser_report": record(browser_path), "composition_report": record(compiled_path), "composition_audit": record(proof_path),
              "native_receipt": receipt_record, "producer": record(__file__), "attempts": [],
              "scope": "Fresh fixed release Native process per completed captured browser input. Full DTO/counter parity excludes only elapsed_ns. Unavailable attempts have no Native replay/fabricated final ledger. Process capture wall times are bookkeeping; independent business/DOM/driver audit remains separate."}
    write(report_path, report)
    completed = unavailable = known_joins = dynamic_joins = 0
    try:
        for index, attempt in enumerate(browser["attempts"]):
            require(attempt["index"] == str(index) and attempt["observation"] is not None, "ordered settled actual attempt")
            request_path = inputs.check(attempt["request"])
            request = load(request_path, 18 * 1_048_576)
            observed = attempt["observation"]
            row = {"index": str(index), "browser_name": attempt["request_metadata"]["name"], "browser_request": attempt["request"],
                   "browser_response": attempt["response"], "browser_terminal": observed["terminal"], "native_process": None,
                   "native_result": None, "request_copy": None, "deterministic_native_browser_match": None, "known_request_native_join": None}
            report["attempts"].append(row)
            if observed["terminal"] != "completed":
                require(observed["final_observation"] == "unavailable" and observed["reason"] is not None, "actual unavailable attempt remains unavailable")
                if attempt["response"] is not None:
                    inputs.check(attempt["response"])
                unavailable += 1
                write(report_path, report)
                continue
            require(attempt["response"] is not None and observed["reason"] is None and observed["phase"] == "done", "complete actual guest response")
            response = load(inputs.check(attempt["response"]), MAXIMUM)
            require(set(response) == DTO_FIELDS and response["schema_version"] == "origin.component-result/0.1"
                    and response["role"] == request["role"] and response["status"] in EXIT_BY_STATUS
                    and str(EXIT_BY_STATUS[response["status"]]) == observed["guest_status"], "actual raw DTO/exit contract")
            fixed = known.get(canonical(request))
            if fixed is None:
                dynamic_joins += 1
            else:
                require(canonical(deterministic(fixed["actual"])) == canonical(deterministic(response)), "known exact input/direct Native observation join")
                row["known_request_native_join"] = {"case_names": fixed["case_names"], "native_result": fixed["native_result"], "request_match": "exact_typed_data_after_strict_admission"}
                known_joins += 1
            folder = output / f"{index:03d}"
            folder.mkdir(exist_ok=False)
            request_copy = folder / "request.bin"
            request_copy.write_bytes(request_path.read_bytes())
            row["request_copy"] = record(request_copy)
            require(row["request_copy"]["sha256"] == attempt["request"]["sha256"], "byte-identical captured input")
            command = [str(product), "--invoke", str(request_copy)]
            measured, failure, started = None, None, time.perf_counter_ns()
            try:
                measured = run(command, cwd=ROOT, timeout=60, output_limit=MAXIMUM + 1_048_576)
                code, stdout, stderr = measured.returncode, measured.stdout, measured.stderr
            except MeasurementError as error:
                code, stdout, stderr = error.returncode, error.stdout, error.stderr
                failure = type(error).__name__ + ": " + str(error)
            stdout_path, stderr_path = folder / "stdout.bin", folder / "stderr.log"
            stdout_path.write_bytes(stdout)
            stderr_path.write_bytes(stderr)
            process = {"command": command, "returncode": code, "stdout": record(stdout_path), "stderr": record(stderr_path),
                       "wall_ns": str(measured.wall_ns if measured is not None else time.perf_counter_ns() - started), "capture_failure": failure,
                       "scope": "Fresh Native replay capture bookkeeping, not a performance comparison."}
            write(folder / "process.json", process)
            row["native_process"], row["native_result"] = process, process["stdout"]
            write(report_path, report)
            require(failure is None and stderr == b"" and code == EXIT_BY_STATUS[response["status"]], "fresh Native capture/exit failed; retained evidence")
            actual = decode(stdout)
            require(set(actual) == DTO_FIELDS and canonical(deterministic(actual)) == canonical(deterministic(response)), "full Native/browser DTO mismatch except elapsed_ns")
            row["deterministic_native_browser_match"] = True
            completed += 1
            write(report_path, report)
            print(f"Native browser replay passed: {index} {row['browser_name']}", flush=True)
        inputs.unchanged()
        require(source_manifest(ROOT) == before, "frozen Source changed during replay")
        files = {str(path): value for path, value in inputs.values.items()}
        for path in output.rglob("*"):
            if path.is_file() and path != report_path:
                files[str(path.resolve())] = record(path)
        report.update(status="passed", attempt_count=len(report["attempts"]), completed_native_joins=completed,
                      unavailable_without_replay=unavailable, known_request_native_joins=known_joins, dynamic_completed_native_joins=dynamic_joins,
                      file_inventory_scope="All producer input and generated files, excluding this self-referential report.",
                      file_hashes=[files[path] for path in sorted(files)])
        write(report_path, report)
        print(json.dumps({"status": "passed", "report": record(report_path), "completed_native_joins": completed, "unavailable_without_replay": unavailable}))
        return report
    except Exception as error:
        report.update(status="failed", failure={"type": type(error).__name__, "message": str(error)})
        write(report_path, report)
        raise


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--browser-report", type=Path, required=True)
    parser.add_argument("--composition-report", type=Path, required=True)
    parser.add_argument("--composition-audit", type=Path, required=True)
    parser.add_argument("--out", type=Path, required=True)
    args = parser.parse_args()
    replay(args.browser_report, args.composition_report, args.composition_audit, args.out)


if __name__ == "__main__":
    main()
