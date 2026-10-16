"""Fresh current-Source four-product ordinary composition conformance client.

No historical baseline/seed report supplies requests or expected values. The
independent audit is a separate consumer and must rederive business semantics.
"""
import argparse
import copy
import hashlib
import json
from pathlib import Path
import re
import shutil
import time

from build_component import build, WASM
from composition_cases import current_corpus, CASE_NAMES
from composition_oracle import SourceModel, LOCAL_FILES, run_oracle
from demo_support import ROOT, ARTIFACT_ROOT, binary, package_version
from process_measure import MeasurementError, run
from verify import source_manifest, manifest_digest

FIXTURE = ROOT / "experiments/component/composition"
REQUEST_BYTES, RESPONSE_BYTES = 18 * 1_048_576, 64 * 1_048_576
RESULT_FIELDS = {"schema_version", "runtime_abi", "host_abi", "integer_encoding", "source_schema_version", "role", "status", "stage", "value", "user_error", "path", "diagnostics", "error", "metrics", "frames", "io", "bridge"}
BRIDGE_FIELDS = {"admitted_nodes", "materialized_nodes", "encoded_nodes", "invocations", "input_value_work"}
EXIT_BY_STATUS = {"ok": 0, "component_error": 1}
SCOPE = (
    "Current-Source useful sixteen-row inventory/details composition. Fresh four "
    "production builds; fixed79 typed requests and pure producer expectations; "
    "fresh native process and fresh Node/Worker per role/profile. Full direct "
    "DTO/Core/frame/bridge/IO equality excludes only elapsed_ns. Actual ordinary "
    "AST/reference/VM transcripts independently exercise the same source roles; "
    "wrapper construction/printing counters compare only among these three "
    "engines, never against direct role counters. No browser/render checkpoint, "
    "new public wire, permanent UI/backend choice or performance ranking claim."
)


def require(condition, message):
    if not condition:
        raise ValueError(message)


def sha(path):
    digest = hashlib.sha256()
    with Path(path).open("rb") as stream:
        while chunk := stream.read(1_048_576):
            digest.update(chunk)
    return digest.hexdigest()


def record(path):
    path = Path(path).resolve(strict=True)
    require(path.is_file(), "regular retained file required")
    return {"path": str(path), "sha256": sha(path), "bytes": str(path.stat().st_size)}


def unique(pairs):
    result = {}
    for key, value in pairs:
        require(key not in result, "duplicate JSON field: " + key)
        result[key] = value
    return result


def decode(raw):
    return json.loads(raw, object_pairs_hook=unique,
                      parse_constant=lambda value: (_ for _ in ()).throw(ValueError("nonfinite JSON: " + value)))


def load(path, limit=RESPONSE_BYTES):
    path = Path(path)
    require(path.is_file() and path.stat().st_size <= limit, "bounded input file required")
    with path.open("rb") as stream:
        raw = stream.read(limit + 1)
    require(len(raw) <= limit, "input grew beyond capacity")
    return decode(raw)


def write(path, value):
    path = Path(path)
    path.parent.mkdir(parents=True, exist_ok=True)
    temporary = path.with_name(path.name + ".next")
    temporary.write_text(json.dumps(value, ensure_ascii=False, indent=2) + "\n", encoding="utf-8", newline="\n")
    temporary.replace(path)


def canonical(value):
    return json.dumps(value, ensure_ascii=False, sort_keys=True, separators=(",", ":"))


class Files:
    def __init__(self):
        self.values = {}

    def check(self, item):
        require(isinstance(item, dict) and isinstance(item.get("path"), str)
                and re.fullmatch(r"[0-9a-f]{64}", item.get("sha256", "")), "complete file identity required")
        path = Path(item["path"])
        require(path.is_absolute(), "absolute retained path required")
        path = path.resolve(strict=True)
        actual = self.values.get(path)
        if actual is None:
            actual = record(path)
            self.values[path] = actual
        require(actual["sha256"] == item["sha256"] and ("bytes" not in item or actual["bytes"] == str(item["bytes"])), "bound input bytes changed")
        return path

    def add(self, path):
        return self.check(record(path))

    def tree(self, value):
        if isinstance(value, dict):
            if "path" in value and "sha256" in value:
                self.check(value)
            for child in value.values():
                self.tree(child)
        elif isinstance(value, list):
            for child in value:
                self.tree(child)

    def unchanged(self):
        for path, expected in self.values.items():
            require(record(path) == expected, "input/evidence changed during conformance")


def uint(value):
    require(type(value) is str and re.fullmatch(r"0|[1-9][0-9]*", value), "canonical unsigned observation")
    return int(value)


def semantic(value):
    return {key: value[key] for key in ("status", "value", "user_error")}


def deterministic(value):
    result = copy.deepcopy(value)
    if result["metrics"] is not None:
        del result["metrics"]["elapsed_ns"]
    return result


def validate_result(value, expected, request):
    require(type(value) is dict and set(value) == RESULT_FIELDS, "closed direct component result")
    require(value["schema_version"] == "origin.component-result/0.1" and value["host_abi"] == "origin.component-host/1"
            and value["runtime_abi"] == "origin.native-runtime/2" and value["integer_encoding"] == "canonical_decimal_strings", "unchanged direct family/ABI")
    require(canonical(semantic(value)) == canonical(semantic(expected)) and value["role"] == request["role"]
            and value["stage"] == "result_encoding" and value["error"] is None and value["source_schema_version"] is None
            and value["path"] is None and value["diagnostics"] == [], "actual typed role semantics/stage")
    require(type(value["bridge"]) is dict and set(value["bridge"]) == BRIDGE_FIELDS, "closed bridge observations")
    for number in value["bridge"].values():
        uint(number)
    metrics = value["metrics"]
    require(type(metrics) is dict and set(metrics) == {"steps", "value_work", "peak_depth", "named_calls", "closure_calls", "native_callbacks", "elapsed_ns"}, "actual Core observations required")
    for number in metrics.values():
        uint(number)
    require(uint(metrics["steps"]) <= 10000 and uint(metrics["value_work"]) <= 67108864 and uint(metrics["peak_depth"]) <= 96
            and uint(metrics["named_calls"]) >= 1 and value["bridge"]["invocations"] == "1"
            and value["bridge"]["admitted_nodes"] == value["bridge"]["materialized_nodes"], "unchanged Core/invocation limits")
    require(type(value["frames"]) is dict and set(value["frames"]) == {"live_slot_limit", "peak_slots"}
            and value["frames"]["live_slot_limit"] == "65536" and uint(value["frames"]["peak_slots"]) <= 65536, "actual bounded frames")
    zero = {"scoped_boundary": "virtual_directories", "policy": "explicit_authority",
            "authority": {"attempted_operations": "0", "unrecorded_limit_rejections": "0", "revocations": "0", "events": []},
            "resources": {**{key: "0" for key in ("live_handles", "peak_handles", "opened_handles", "closed_handles", "finished_writers", "failed_writers", "aborted_writers")}, "events": []},
            **{key: "0" for key in ("attempted_operations", "bytes_read", "bytes_written", "unrecorded_limit_rejections")}, "events": []}
    require(canonical(value["io"]) == canonical(zero), "pure deny-all IO/authority/resource observations")


def execute(command, folder, allowed=(0,), limit=RESPONSE_BYTES + 1_048_576):
    folder = Path(folder)
    folder.mkdir(parents=True, exist_ok=False)
    started, measured, failure = time.perf_counter_ns(), None, None
    try:
        measured = run(list(map(str, command)), cwd=ROOT, timeout=60, output_limit=limit)
        code, stdout, stderr = measured.returncode, measured.stdout, measured.stderr
    except MeasurementError as error:
        code, stdout, stderr = error.returncode, error.stdout, error.stderr
        failure = type(error).__name__ + ": " + str(error)
    (folder / "stdout.bin").write_bytes(stdout)
    (folder / "stderr.log").write_bytes(stderr)
    process = {"command": list(map(str, command)), "returncode": code, "stdout": record(folder / "stdout.bin"),
               "stderr": record(folder / "stderr.log"), "wall_ns": str(measured.wall_ns if measured is not None else time.perf_counter_ns() - started),
               "capture_failure": failure, "scope": "bounded invocation bookkeeping, not a performance comparison"}
    write(folder / "process.json", process)
    require(failure is None and code in allowed and not stderr, "bounded invocation failed; retained " + str(folder))
    return code, stdout, process


def main(output, compiler=None):
    output = Path(output).resolve()
    require(output.is_relative_to(ARTIFACT_ROOT) and output != ARTIFACT_ROOT and not output.exists(), "fresh gate-owned composition output required")
    before, version = source_manifest(ROOT), package_version()
    inputs = Files()
    for name in ("composition_demo.py", "composition_cases.py", "composition_oracle.py", "component_demo.py", "component_oracle.py",
                 "build_component.py", "demo_support.py", "process_measure.py", "verify.py"):
        inputs.add(ROOT / "tools" / name)
    sources = {name: record(inputs.add(FIXTURE / name)) for name in LOCAL_FILES}
    require((FIXTURE / "table.origin").read_bytes() == (ROOT / "experiments/component/inventory.origin").read_bytes(), "complete unchanged inventory business source")
    inputs.add(ROOT / "experiments/component/inventory.origin")
    props_path = inputs.add(FIXTURE / "props.json")
    props = load(props_path, REQUEST_BYTES)
    original_props_path = inputs.add(ROOT / "experiments/component/props.json")
    require(set(props) == {"table"} and props["table"] == load(original_props_path) and len(props["table"]["items"]) == 16, "all original16 items retained")
    specification_path = inputs.add(ROOT / "experiments/component/cases.json")
    cases = current_corpus(props, load(specification_path))
    require(tuple(case["name"] for case in cases) == CASE_NAMES and len(cases) == 79, "closed current79-case corpus")
    compiler = inputs.add(compiler or binary())
    node_path = shutil.which("node")
    require(node_path is not None, "Node execution host required")
    node = inputs.add(Path(node_path).absolute())
    runner = inputs.add(ROOT / "tools/component/run.mjs")
    for name in ("worker.mjs", "host.mjs", "codec.mjs", "binary.mjs"):
        inputs.add(ROOT / "tools/component" / name)
    inputs.add(ROOT / "tools/wasm/binary.mjs")
    output.mkdir(parents=True, exist_ok=False)
    report_path = output / "provenance.json"
    report = {"report_version": "origin.composition-conformance/1", "status": "running", "scope": SCOPE,
              "package_version": version, "source_manifest": before, "source_manifest_sha256": manifest_digest(before),
              "compiler": record(compiler), "producer": record(__file__), "model": record(ROOT / "tools/composition_cases.py"),
              "oracle_model": record(ROOT / "tools/composition_oracle.py"), "source_contract": {"files": sources,
                  "shared_table": record(ROOT / "experiments/component/inventory.origin"),
                  "helper_validation": "app.view validates Table first, then projects Details from the same immutable Props/State; standalone Details.view retains validation. Ordinary Source caller precondition, not package visibility authority."},
              "props": record(props_path), "table_specification": record(specification_path), "builds": [], "cases": [], "public_samples": [],
              "inventory": {"names": list(CASE_NAMES), "cases": 79, "origins": {"current_seed": 11, "current_table": 41, "additional": 27}}}
    write(report_path, report)
    def public(name, raw):
        path = output / "contracts" / (name + ".json")
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(raw)
        report["public_samples"].append(record(path))
    builds, first_manifest, worker_identities = {}, None, set()
    try:
        for profile in ("debug", "release"):
            for label, target in (("native", "native"), ("wasm", WASM)):
                folder = output / "builds" / (profile + "-" + label)
                receipt = build(FIXTURE / "app.origin", folder, compiler, profile == "release", target)
                require(receipt["source_manifest"] == before and receipt["source_manifest_sha256"] == manifest_digest(before)
                        and receipt["classification"] == "production" and receipt["compiler"]["version"] == "ORIGIN " + version + " (experimental)"
                        and receipt["compiler"]["sha256"] == record(compiler)["sha256"] and receipt["node"]["sha256"] == record(node)["sha256"], "fresh current source/compiler/Node build identity")
                inputs.tree(receipt)
                manifest = load(receipt["component_manifest"]["path"])
                if first_manifest is None:
                    first_manifest = manifest
                require(canonical(manifest) == canonical(first_manifest), "all four current static manifests agree")
                builds[profile, label] = {"receipt": receipt, "path": folder / "receipt.json"}
                inputs.add(folder / "receipt.json")
                report["builds"].append(record(folder / "receipt.json"))
                public(profile + "-" + label + "-source", Path(receipt["emission"]["path"]).read_bytes())
                write(report_path, report)
        source_model = SourceModel(first_manifest, FIXTURE)
        public("manifest", Path(builds["debug", "wasm"]["receipt"]["component_manifest"]["path"]).read_bytes())
        for name in ("source_graph", "effects"):
            public(name, Path(builds["debug", "wasm"]["receipt"][name]["path"]).read_bytes())
        for case in cases:
            folder = output / "cases" / case["name"]
            folder.mkdir(parents=True, exist_ok=False)
            request_path, expected_path = folder / "request.json", folder / "expected.json"
            expected = {**copy.deepcopy(case["expected"]), "expectation_kind": "pure_producer_model", "stage": "result_encoding",
                        "error_kind": None, "core_observation": "actual_observations_required"}
            write(request_path, case["request"]); write(expected_path, expected)
            public(case["name"] + "-invoke", request_path.read_bytes())
            item = {"name": case["name"], "origin": case["origin"], "role": case["request"]["role"], "request": record(request_path),
                    "expected": record(expected_path), "profiles": [], "source_oracle": None}
            report["cases"].append(item); write(report_path, report)
            previous = None
            for profile in ("debug", "release"):
                native, wasm = builds[profile, "native"], builds[profile, "wasm"]
                code, stdout, process = execute([native["receipt"]["product"]["path"], "--invoke", request_path], folder / profile / "native", allowed=(EXIT_BY_STATUS[expected["status"]],))
                native_result = decode(stdout); validate_result(native_result, expected, case["request"])
                wasm_folder = folder / profile / "wasm"
                wasm_folder.mkdir(parents=True, exist_ok=False)
                raw_path, observation_path = wasm_folder / "result.json", wasm_folder / "observation.json"
                command = [node, runner, "--wasm", wasm["receipt"]["product"]["path"], "--manifest", wasm["receipt"]["component_manifest"]["path"],
                           "--request", request_path, "--role", case["request"]["role"], "--out", raw_path, "--observation", observation_path, "--timeout-ms", "15000"]
                host_code, host_stdout, host_process = execute(command, wasm_folder / "process")
                observed = load(observation_path)
                require(observed["report_version"] == "origin.component-host-observation/1" and observed["terminal"] == "completed"
                        and observed["reason"] is None and observed["guest_status"] == str(EXIT_BY_STATUS[expected["status"]])
                        and observed["final_observation"] == "available" and observed["clock"]["calls"] == "2"
                        and observed["generation"] == "1" and type(observed["worker_identity"]) is str and observed["worker_identity"]
                        and observed["worker_identity"] not in worker_identities and observed["phase"] == "done" and observed["probes"] == [], "actual fresh complete Worker lifecycle")
                process_observed = observed["process"]
                require(set(process_observed) == {"timeout_ms", "stdout_bytes", "stderr_bytes", "termination", "worker_exit_code"}
                        and process_observed["timeout_ms"] == "15000" and process_observed["stdout_bytes"] == process_observed["stderr_bytes"] == "0"
                        and process_observed["termination"] == "normal" and process_observed["worker_exit_code"] in ("0", "1"), "validated result followed by normal parent Worker shutdown race")
                worker_identities.add(observed["worker_identity"])
                memory = observed["memory"]
                require(set(memory) == {"initial_bytes", "peak_bytes", "max_bytes"}
                        and 0 < uint(memory["initial_bytes"]) <= uint(memory["peak_bytes"]) <= uint(memory["max_bytes"])
                        and memory["max_bytes"] == "536870912" and observed["clock"]["kind"] == "node_hrtime_bigint"
                        and 0 <= uint(observed["clock"]["first_ns"]) <= uint(observed["clock"]["last_ns"]) < (1 << 64), "actual bounded memory/two-call clock")
                require(decode(host_stdout) == {"terminal": "completed", "guest_status": observed["guest_status"], "final_observation": "available"}, "actual host stdout join")
                inputs.tree(observed)
                require(Path(observed["raw_result"]["path"]).resolve() == raw_path.resolve()
                        and observed["request"]["sha256"] == record(request_path)["sha256"]
                        and observed["wasm"]["sha256"] == wasm["receipt"]["product"]["sha256"]
                        and observed["manifest"]["sha256"] == wasm["receipt"]["component_manifest"]["sha256"], "actual request/product/raw identities")
                wasm_result = load(raw_path); validate_result(wasm_result, expected, case["request"])
                require(uint(wasm_result["metrics"]["elapsed_ns"]) == uint(observed["clock"]["last_ns"]) - uint(observed["clock"]["first_ns"]), "actual guest elapsed interval equals its two clocks")
                fixed = canonical(deterministic(native_result))
                require(canonical(deterministic(wasm_result)) == fixed and (previous is None or previous == fixed), "full matching-profile/cross-profile direct DTO parity except elapsed")
                previous = fixed
                item["profiles"].append({"profile": profile, "native_receipt": record(native["path"]), "native_process": process,
                    "native_result": process["stdout"], "wasm_receipt": record(wasm["path"]), "wasm_process": host_process,
                    "wasm_observation": record(observation_path), "wasm_result": record(raw_path), "model_semantics_match": True, "deterministic_native_wasm_match": True})
                public(case["name"] + "-" + profile + "-native", stdout)
                public(case["name"] + "-" + profile + "-wasm", raw_path.read_bytes())
                write(report_path, report)
            oracle = run_oracle(source_model, case["request"], expected, folder / "source-oracle", compiler, execute)
            require(oracle["semantic"] == semantic(expected), "Source/direct producer semantics agree")
            for profile in item["profiles"]:
                for key in ("native_result", "wasm_result"):
                    require(semantic(load(profile[key]["path"])) == oracle["semantic"], "actual Source/four direct product semantic join")
            oracle["direct_compiled_semantics_match"] = True
            item["source_oracle"] = oracle
            for engine in ("ast", "reference", "vm"):
                public(case["name"] + "-" + engine, Path(oracle["engines"][engine]["stdout"]["path"]).read_bytes())
            write(report_path, report)
            print("composition passed: " + case["name"], flush=True)
        inputs.unchanged(); require(source_manifest(ROOT) == before, "Source changed during conformance")
        require(len(report["cases"]) == 79 and len(report["public_samples"]) == 639 and len(worker_identities) == 158, "complete current composition corpus/proof/sample counts")
        files = {str(path): item for path, item in inputs.values.items()}
        for path in output.rglob("*"):
            if path.is_file() and path != report_path:
                files[str(path.resolve())] = record(path.resolve())
        report.update(status="passed", cases_passed=79, profile_observations=158, process_observations=316,
                      source_engine_observations=237, direct_product_semantic_joins=316, worker_identities_observed=158,
                      max_core_steps=max(int(load(profile["native_result"]["path"])["metrics"]["steps"]) for row in report["cases"] for profile in row["profiles"]),
                      file_inventory_scope="All initial identities and generated retained files, excluding this self-referential provenance report.",
                      file_hashes=[files[path] for path in sorted(files)])
        write(report_path, report)
        print(json.dumps({"status": "passed", "report": record(report_path), "cases": 79, "direct_processes": 316, "source_processes": 237, "public_samples": 639}))
    except Exception as error:
        report.update(status="failed", failure={"type": type(error).__name__, "message": str(error)})
        write(report_path, report)
        raise


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out", type=Path, default=ARTIFACT_ROOT / "composition-demo")
    parser.add_argument("--compiler", type=Path)
    args = parser.parse_args()
    main(args.out, args.compiler)
