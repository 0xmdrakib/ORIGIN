"""Actual static-component/native/Wasm conformance; no executable sidecar input."""
import argparse
import copy
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import time

from build_component import build, record, sha, WASM
from component_oracle import run_literal_roundtrips, run_oracle
from verify import ROOT, manifest_digest, source_manifest

FIXTURES = ROOT / "experiments/component"
MAX_I64 = (1 << 63) - 1
SCOPE = ("Reversible fixed-role typed inventory experiment; one fresh Wasm Worker/instance per role; "
         "candidate State commits only after a separately validated View. Native/Wasm deterministic counters "
         "compare directly; ordinary source-wrapper oracle counters include wrapper work and compare separately. "
         "No universal speed, memory or production-readiness claim.")


def write(path, value):
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(value, ensure_ascii=False, indent=2) + "\n", encoding="utf-8", newline="\n")
    return path


def outcome(value=None, field=None, message=None):
    return {"status": "ok" if field is None else "component_error", "value": value,
            "user_error": None if field is None else {"variant": "Invalid", "fields": {"field": field, "message": message}}}


def initial(props):
    if not props["items"]:
        return outcome(field="props", message="Use 1–16 unique items with bounded prices and stock.")
    return outcome({"revision": "0", "stocks": [item["initial_stock"] for item in props["items"]],
                    "query": "", "low_only": False, "sort": {"variant": "Sku", "fields": {}},
                    "theme": {"variant": "System", "fields": {}}, "selected_id": "0", "changed_id": "0"})


def updated(props, state, event):
    if not props["items"]:
        return outcome(field="props", message="Inventory properties are invalid.")
    ids = [item["id"] for item in props["items"]]
    if len(state["stocks"]) != len(ids):
        return outcome(field="state", message="Inventory state is invalid.")
    if state["revision"] == str(MAX_I64):
        return outcome(field="revision", message="The session revision is exhausted.")
    candidate = copy.deepcopy(state)
    candidate["changed_id"] = "0"
    kind, fields = event["variant"], event["fields"]
    if kind == "Adjust":
        delta = int(fields["delta"])
        if delta not in (-1, 1):
            return outcome(field="delta", message="Change stock by exactly one unit.")
        if fields["id"] not in ids:
            return outcome(field="id", message="That item is not in this inventory.")
        index = ids.index(fields["id"])
        stock = int(candidate["stocks"][index]) + delta
        if not 0 <= stock <= 1_000_000:
            return outcome(field="stock", message="Stock must stay between zero and one million.")
        candidate["stocks"][index] = str(stock)
        candidate["changed_id"] = fields["id"]
    elif kind == "Filter":
        if len(fields["query"]) > 64:
            return outcome(field="query", message="Search is limited to 64 characters.")
        candidate["query"] = fields["query"]
    elif kind == "LowOnly":
        candidate["low_only"] = fields["enabled"]
    elif kind == "SortBy":
        candidate["sort"] = copy.deepcopy(fields["order"])
    elif kind == "Select":
        if fields["id"] != "0" and fields["id"] not in ids:
            return outcome(field="id", message="That item is not in this inventory.")
        candidate["selected_id"] = fields["id"]
    elif kind == "SetTheme":
        candidate["theme"] = copy.deepcopy(fields["theme"])
    elif kind == "Reset":
        candidate = initial(props)["value"]
    else:
        raise ValueError("closed fixture Event")
    candidate["revision"] = str(int(state["revision"]) + 1)
    return outcome(candidate)


def money(cents):
    return f"{cents // 100}.{cents % 100:02d}"


def viewed(props, state):
    pairs = list(zip(props["items"], map(int, state["stocks"])))
    sort = state["sort"]["variant"]
    ordered = sorted(pairs, key=lambda pair: int(pair[0]["id"]) if sort == "Sku" else pair[1] if sort == "Stock" else -int(pair[0]["price_cents"]) * pair[1])
    rows = [{"key": item["id"], "title": item["title"], "price_text": money(int(item["price_cents"])),
             "stock_text": str(stock), "value_text": money(int(item["price_cents"]) * stock),
             "low": stock <= int(item["low_threshold"]), "selected": item["id"] == state["selected_id"],
             "can_decrease": stock > 0, "can_increase": stock < 1_000_000}
            for item, stock in ordered if state["query"] in item["title"] and (not state["low_only"] or stock <= int(item["low_threshold"]))]
    low = sum(stock <= int(item["low_threshold"]) for item, stock in pairs)
    shown = f"{len(rows)} of {len(pairs)}"
    return outcome({"title": props["title"], "currency": props["currency"], "revision": state["revision"],
                    "query": state["query"], "low_only": state["low_only"], "sort": copy.deepcopy(state["sort"]),
                    "theme": copy.deepcopy(state["theme"]), "rows": rows, "shown_text": shown,
                    "units_text": str(sum(stock for _, stock in pairs)),
                    "total_text": money(sum(int(item["price_cents"]) * stock for item, stock in pairs)),
                    "low_text": str(low), "changed_key": "" if state["changed_id"] == "0" else state["changed_id"],
                    "summary": f"{shown} items shown. {low} items at low stock."})


def corpus(props, specification):
    cases = []
    def add(name, role, arguments, expected):
        cases.append({"name": name, "request": {"schema_version": "origin.component-invoke/0.1", "role": role,
                                                "arguments": copy.deepcopy(arguments)}, "expected": copy.deepcopy(expected)})
    def mount(name, supplied):
        first = initial(supplied)
        add(name + "-init", "init", [supplied], first)
        add(name + "-view", "view", [supplied, first["value"]], viewed(supplied, first["value"]))
        return first["value"]
    state = mount("initial", props)
    for item in specification["transitions"]:
        expected = updated(props, state, item["event"])
        add(item["name"], "update", [props, state, item["event"]], expected)
        if expected["status"] == "ok":
            state = expected["value"]
            add(item["name"] + "-view", "view", [props, state], viewed(props, state))
    base = initial(props)["value"]
    invalid = copy.deepcopy(props)
    invalid["items"] = []
    add("invalid-props", "init", [invalid], initial(invalid))
    invalid_state = copy.deepcopy(base)
    invalid_state["stocks"] = []
    reset = {"variant": "Reset", "fields": {}}
    add("invalid-state", "update", [props, invalid_state, reset], updated(props, invalid_state, reset))
    exhausted = copy.deepcopy(base)
    exhausted["revision"] = str(MAX_I64)
    add("revision-exhausted", "update", [props, exhausted, reset], updated(props, exhausted, reset))
    maximum = copy.deepcopy(base)
    maximum["stocks"][1] = "1000000"
    event = {"variant": "Adjust", "fields": {"id": "102", "delta": "1"}}
    add("stock-maximum", "update", [props, maximum, event], updated(props, maximum, event))
    large = copy.deepcopy(props)
    for item in large["items"]:
        item.update(price_cents="1000000000", initial_stock="1000000")
    mount("large-value", large)
    hostile = copy.deepcopy(props)
    hostile["title"] = "<img src=x onerror=alert(1)>"
    hostile["items"][0]["title"] = "<script>alert(2)</script>"
    mount("hostile-text", hostile)
    unicode_state = copy.deepcopy(base)
    unicode_state["query"] = "🧪"
    add("unicode-filter", "view", [props, unicode_state], viewed(props, unicode_state))
    if len(cases) != 41 or len({case["name"] for case in cases}) != 41:
        raise ValueError("closed component case inventory changed")
    return cases


def semantic(result):
    return {key: result[key] for key in ("status", "value", "user_error")}


def deterministic(result):
    result = copy.deepcopy(result)
    if result["metrics"] is not None:
        del result["metrics"]["elapsed_ns"]
    return result


def execute(command, directory, allowed=(0,), timeout=120):
    directory.mkdir(parents=True, exist_ok=False)
    started = time.perf_counter_ns()
    try:
        result = subprocess.run(list(map(str, command)), cwd=ROOT, capture_output=True, timeout=timeout)
    except subprocess.TimeoutExpired as error:
        (directory / "stdout.bin").write_bytes(error.stdout or b"")
        (directory / "stderr.log").write_bytes(error.stderr or b"")
        raise
    elapsed = time.perf_counter_ns() - started
    stdout, stderr = directory / "stdout.bin", directory / "stderr.log"
    stdout.write_bytes(result.stdout)
    stderr.write_bytes(result.stderr)
    if result.returncode not in allowed or result.stderr:
        raise RuntimeError(f"component client command failed {result.returncode}; retained {directory}")
    return result, {"command": list(map(str, command)), "returncode": result.returncode,
                    "stdout": record(stdout), "stderr": record(stderr), "wall_ns": str(elapsed)}


def main(output, compiler=None, smoke_only=False):
    output = Path(output).resolve()
    if not output.is_relative_to(ROOT) or output == ROOT:
        raise ValueError("component artifacts must remain in workspace")
    output.mkdir(parents=True, exist_ok=False)
    before = source_manifest(ROOT)
    compiler = Path(compiler or ROOT / "target/debug" / ("origin.exe" if os.name == "nt" else "origin")).resolve(strict=True)
    node = Path(shutil.which("node") or "").resolve(strict=True)
    specification = json.loads((FIXTURES / "cases.json").read_bytes())
    props = json.loads((FIXTURES / "props.json").read_bytes())
    cases = corpus(props, specification)
    if smoke_only:
        cases = cases[:2]
    report = {"report_version": "origin.component-conformance/1", "scope": SCOPE, "smoke_only": smoke_only,
              "status": "running", "source_manifest": before, "source_manifest_sha256": manifest_digest(before),
              "compiler": record(compiler), "native_oracle_profiles": ["debug", "release"],
              "fixtures": [record(FIXTURES / name) for name in ("inventory.origin", "props.json", "cases.json")],
              "builds": [], "cases": [], "negative_cases": [], "public_samples": [], "oracle_literals": None, "benchmark": None}
    report_path = output / "provenance.json"
    contracts = output / "contracts"
    def save():
        write(report_path, report)
    def public(name, data):
        path = contracts / (name + ".json")
        if isinstance(data, bytes):
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(data)
        else:
            write(path, data)
        result = record(path)
        report["public_samples"].append(result)
        return result
    save()
    try:
        benchmark_receipt = None
        if not smoke_only:
            benchmark_output = output.parent / "component-benchmark"
            _, benchmark_process = execute([node, ROOT / "tools/component/build-benchmark.mjs", ROOT / "artifacts/component-dependencies", benchmark_output, manifest_digest(before)], output / "benchmark-build", timeout=120)
            benchmark_receipt = benchmark_output / "receipt.json"
            report["benchmark"] = {"receipt": record(benchmark_receipt), "process": benchmark_process}
        products = {}
        for profile in ("debug", "release"):
            for target in ("native", WASM):
                print(f"component build {profile} {target}", flush=True)
                folder = output.parent / "component-builds" / (profile + "-" + ("native" if target == "native" else "wasm"))
                receipt = build(FIXTURES / "inventory.origin", folder, compiler, profile == "release", target)
                products[profile, target] = receipt
                report["builds"].append(record(folder / "receipt.json"))
                public(profile + "-" + ("native" if target == "native" else "wasm") + "-source", Path(receipt["emission"]["path"]).read_bytes())
        manifest = json.loads(Path(products["debug", WASM]["component_manifest"]["path"]).read_bytes())
        public("manifest", manifest)
        for name in ("source_graph", "effects"):
            public(name, Path(products["debug", WASM][name]["path"]).read_bytes())
        batch = write(output / "baseline-requests.json", [{"name": case["name"], "request": case["request"]} for case in cases])
        baseline_path = output / "baseline-outcomes.json"
        _, baseline_process = execute([node, ROOT / "tools/component/baseline-run.mjs", batch, baseline_path], output / "baseline-process")
        report["baseline"] = {"requests": record(batch), "outcomes": record(baseline_path), "process": baseline_process}
        baseline = json.loads(baseline_path.read_bytes())
        if baseline != [{"name": case["name"], **case["expected"]} for case in cases]:
            raise ValueError("independent JS BigInt and Python fixture oracles disagree")
        literals = run_literal_roundtrips(compiler, output / "oracle-literals")
        report["oracle_literals"] = {"entry": record(literals["entry"]), "files": {key: record(path) for key, path in literals["files"].items()}, "commands": literals["commands"]}
        browser_cases = []
        for case in cases:
            print("component case " + case["name"], flush=True)
            request = write(output / "requests" / (case["name"] + ".json"), case["request"])
            public(case["name"] + "-invoke", request.read_bytes())
            oracle = run_oracle(manifest, case["request"], output / "oracles" / case["name"], compiler)
            if semantic(oracle) != case["expected"]:
                raise ValueError("ordinary source oracle mismatch " + case["name"])
            item = {"name": case["name"], "role": case["request"]["role"], "request": record(request), "expected": case["expected"],
                    "oracle": {"entry": record(oracle["entry"]), "source_sha256": oracle["source_sha256"],
                               "files": {engine: record(path) for engine, path in oracle["files"].items()}, "commands": oracle["commands"]}, "profiles": []}
            for profile in ("debug", "release"):
                native = products[profile, "native"]
                native_process, native_record = execute([native["product"]["path"], "--invoke", request], output / "native" / profile / case["name"], allowed=(0, 1))
                native_result = json.loads(native_process.stdout)
                if semantic(native_result) != case["expected"] or native_process.returncode != (case["expected"]["status"] != "ok"):
                    raise ValueError("native component oracle mismatch " + case["name"])
                public(case["name"] + "-" + profile + "-native", native_process.stdout)
                wasm = products[profile, WASM]
                guest_path = output / "guest" / profile / case["name"]
                guest_path.mkdir(parents=True)
                raw, observation = guest_path / "result.json", guest_path / "observation.json"
                _, process = execute([node, ROOT / "tools/component/run.mjs", "--wasm", wasm["product"]["path"], "--manifest", wasm["component_manifest"]["path"], "--request", request, "--role", case["request"]["role"], "--out", raw, "--observation", observation], guest_path / "process")
                host = json.loads(observation.read_bytes())
                if host["terminal"] != "completed" or host["final_observation"] != "available":
                    raise ValueError("Wasm role unavailable " + case["name"] + " " + str(host))
                result = json.loads(raw.read_bytes())
                if deterministic(result) != deterministic(native_result):
                    raise ValueError("native/Wasm exact deterministic role mismatch " + case["name"])
                public(case["name"] + "-" + profile + "-wasm", raw.read_bytes())
                item["profiles"].append({"profile": profile, "native_receipt": report["builds"][(0 if profile == "debug" else 2)],
                                         "native_query": native_record, "wasm_receipt": report["builds"][(1 if profile == "debug" else 3)],
                                         "observation": record(observation), "result": record(raw), "process": process})
            browser_cases.append({"name": case["name"], "request": str(request), "expected_status": case["expected"]["status"],
                                  "expected_value": case["expected"]["value"], "expected_user_error": case["expected"]["user_error"]})
            report["cases"].append(item)
            save()
        selected = products["release", WASM]
        browser_manifest = {"report_version": "origin.component-browser-cases/1", "wasm": selected["product"]["path"],
              "receipt": str(Path(selected["product"]["path"]).parent / "receipt.json"), "manifest": selected["component_manifest"]["path"],
              "props": str(FIXTURES / "props.json"), "timeout_ms": 15000, "cases": browser_cases}
        if benchmark_receipt is not None:
            browser_manifest["benchmark"] = {"receipt": str(benchmark_receipt)}
        write(output / "browser-cases.json", browser_manifest)
        run_negatives(output, products, cases[0]["request"], node, report, save, public)
        if source_manifest(ROOT) != before:
            raise ValueError("component sources changed during conformance")
        report["status"] = "passed"
        save()
        print(json.dumps({"status": "passed", "cases": len(cases), "profiles": 2, "negatives": len(report["negative_cases"]), "report": str(report_path)}), flush=True)
    except Exception as error:
        report.update(status="failed", failure=str(error))
        save()
        raise


def run_negatives(output, products, init_request, node, report, save, public):
    def encoded(value):
        return json.dumps(value, ensure_ascii=False, separators=(",", ":")).encode()
    negatives = []
    valid = encoded(init_request)
    negatives.append(("duplicate-field", valid.replace(b'"role":"init"', b'"role":"init","role":"view"'), "real", "lifecycle", "invalid_request"))
    negatives.append(("duplicate-nested-field", valid.replace(b'"id":"9007199254740993"', b'"id":"9007199254740993","id":"102"', 1), "real", "run", "invalid_request"))
    for name, transform in [
        ("unknown-field", lambda request: request.update(callback="print")),
        ("numeric-int", lambda request: request["arguments"][0]["items"][0].update(id=42)),
        ("noncanonical-int", lambda request: request["arguments"][0]["items"][0].update(id="01")),
        ("overflow-int", lambda request: request["arguments"][0]["items"][0].update(id=str(MAX_I64 + 1))),
        ("newline-int", lambda request: request["arguments"][0]["items"][0].update(id="1\n")),
        ("wrong-role", lambda request: request.update(role="constructor")),
        ("wrong-arity", lambda request: request.update(arguments=[])),
        ("future-schema", lambda request: request.update(schema_version="origin.component-invoke/future")),
        ("unknown-record-field", lambda request: request["arguments"][0].update(unchecked=True)),
        ("oversize-text", lambda request: request["arguments"][0].update(title="x" * (1048576 + 1))),
    ]:
        packet = copy.deepcopy(init_request)
        transform(packet)
        negatives.append((name, encoded(packet), "real", "run", "invalid_request"))
    wrong_enum = {"schema_version": "origin.component-invoke/0.1", "role": "update", "arguments": [init_request["arguments"][0], initial(init_request["arguments"][0])["value"], {"variant": "constructor", "fields": {}}]}
    negatives.append(("wrong-enum", encoded(wrong_enum), "real", "run", "invalid_request"))
    negatives.extend([
        ("wire-depth", b"[" * 198 + b"null" + b"]" * 198, "real", "run", "invalid_request"),
        ("invalid-utf8", b"\xff", "real", "run", "invalid_request"),
        ("oversize-request", b" " * (18874368 + 1), "real", "run", "rejected"),
        ("lifecycle-valid", valid, "real", "lifecycle", "ok"),
        ("cancel-before-start", valid, "real", "cancel_before_start", "unavailable"),
    ])
    for mode in ("number", "negative", "overflow", "throw", "backwards", "reenter", "above_safe_integer", "above_signed_integer"):
        negatives.append(("clock-" + mode, valid, mode, "run", "ok" if mode.startswith("above_") else "unavailable"))
    wasm = products["release", WASM]
    for name, data, clock, action, expected in negatives:
        folder = output / "negative" / name
        folder.mkdir(parents=True)
        request = folder / "request.bin"
        request.write_bytes(data)
        raw, observation = folder / "result.json", folder / "observation.json"
        _, process = execute([node, ROOT / "tools/component/run.mjs", "--wasm", wasm["product"]["path"], "--manifest", wasm["component_manifest"]["path"], "--request", request, "--out", raw, "--observation", observation, "--clock-mode", clock, "--action", action], folder / "process")
        host = json.loads(observation.read_bytes())
        result = json.loads(raw.read_bytes()) if raw.exists() else None
        native_record = None
        if expected in ("ok", "invalid_request"):
            if host["terminal"] != "completed" or result["status"] != expected:
                raise ValueError("component negative mismatch " + name)
            if expected == "invalid_request" and (host["clock"]["calls"] != "0" or host["final_observation"] != "not_started" or any(result[key] is not None for key in ("metrics", "frames", "io")) or any(number != "0" for number in result["bridge"].values())):
                raise ValueError("invalid component request executed " + name)
            if action == "lifecycle":
                before = next(item for item in host["probes"] if item["phase"] == "before")
                after = next(item for item in host["probes"] if item["phase"] == "after")
                if [item["result"] for item in before["values"]] != ["1", "0", "0", "0", "3", "3", "0"] or [item["result"] for item in after["values"]] != ["3", "3", "0"] or "once-terminal" not in after["second_run"]:
                    raise ValueError("accepted component request was reusable " + name)
            if expected == "invalid_request":
                native, native_record = execute([products["release", "native"]["product"]["path"], "--invoke", request], folder / "native", allowed=(2,))
                if json.loads(native.stdout) != result:
                    raise ValueError("native/Wasm admission mismatch " + name)
                public(name + "-negative-native", native.stdout)
            else:
                expected_init = report["cases"][0]["expected"]
                if semantic(result) != expected_init:
                    raise ValueError("host clock altered typed outcome " + name)
        elif host["terminal"] != expected or host["final_observation"] != "unavailable":
            raise ValueError("component unavailable outcome mismatch " + name)
        if result is not None:
            public(name + "-negative-result", raw.read_bytes())
        report["negative_cases"].append({"name": name, "expected": expected, "clock_mode": clock, "action": action,
                                          "request": record(request), "observation": record(observation), "result": record(raw) if raw.exists() else None, "native_query": native_record, "process": process})
        save()


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out", type=Path, default=Path(os.environ.get("ORIGIN_ARTIFACT_DIR", ROOT / "artifacts")) / "component-demo")
    parser.add_argument("--compiler", type=Path)
    parser.add_argument("--smoke-only", action="store_true")
    args = parser.parse_args()
    main(args.out, args.compiler, args.smoke_only)
