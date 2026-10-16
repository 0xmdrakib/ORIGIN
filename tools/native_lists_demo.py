"""Independent native/reference list oracles, measurements and framed LSP client."""
import hashlib
import json
import os
from pathlib import Path
import platform
import random
import statistics
import subprocess
import tempfile
import time
from demo_support import ARTIFACT_ROOT, ROOT, binary, package_version
from editor_demo import frame, read_frames, position, offset, request, notify

output = ARTIFACT_ROOT / "native-lists-demo"
output.mkdir(parents=True, exist_ok=True)
entry = ROOT / "examples/performance/lists.origin"
original = entry.read_bytes()


def save(name, value):
    path = output / (name + ".json")
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(value, ensure_ascii=False, indent=2) + "\n", encoding="utf-8", newline="\n")
    return value


def cli(name, *args, status=0, executable=None):
    started = time.perf_counter_ns()
    result = subprocess.run([str(executable or binary()), *map(str, args), "--json"], capture_output=True, timeout=30)
    wall = time.perf_counter_ns() - started
    assert result.returncode == status and not result.stderr, (result.returncode, result.stdout, result.stderr)
    value = json.loads(result.stdout)
    if name is not None:
        save(name, value)
    return value, wall


inspection, _ = cli("inspection", "project-inspect", entry)
assert inspection["schema_version"] == "origin.project/0.16"
modules = {m["path"]: m for m in inspection["modules"]}
sources = {p: m["source"] for p, m in modules.items()}
std = modules["std:list"]
assert std["source"] == (ROOT / "compiler/stdlib/list.origin").read_text(encoding="utf-8")
profiled, _ = cli("profiled", "project-run", entry, "--metrics")
assert profiled["output"] == ["128"] and profiled["metrics"]["native_callbacks"] == 128
ast, _ = cli("ast", "ast", entry)
assert ast["program"]["statements"][0]["kind"]["value"]["kind"]["arguments"][1]["kind"]["qualifier"] is None
cli("std-ast", "ast", ROOT / "compiler/stdlib/list.origin")
effects, _ = cli("effects", "project-effects", entry)
assert effects["schema_version"] == "origin.effects/0.8"
assert sum(c["dispatch"] == "native_callback" for n in effects["nodes"] for c in n["indirect_calls"]) == 3


def resolve_rule(rule, arguments):
    kind = rule["kind"]
    value = rule.get("value")
    if kind == "exact":
        return value
    if kind == "argument":
        return arguments[value]
    if kind == "element":
        return arguments[value]["List"]
    if kind == "return":
        return arguments[value]["Function"]["result"]
    if kind == "list_of":
        return {"List": resolve_rule(value, arguments)}
    if kind == "callable":
        return {"Function": {"parameters": [resolve_rule(r, arguments) for r in value["parameters"]], "result": resolve_rule(value["result"], arguments)}}
    raise AssertionError(rule)


# Interpret the transport's type rules independently against rigid source
# headers. Unknown callback rules cannot silently be treated as pure or Any.
symbols = {s["name"]: s for s in std["semantic"]["symbols"]}
for name, callback in [("map", 1), ("filter", 1), ("fold", 2)]:
    header = symbols[name]
    contract = symbols["_origin_list_" + name]["builtin"]
    assert contract["callbacks"] == [callback]
    assert "List" in header["parameters"][0]
    for index, rule in enumerate(contract["parameters"]):
        if rule["kind"] != "list":
            assert resolve_rule(rule, header["parameters"]) == header["parameters"][index]
    assert resolve_rule(contract["result"], header["parameters"]) == header["ty"]
    node = next(n for n in effects["nodes"] if n["path"] == "std:list" and n["name"] == name)
    assert len(node["indirect_calls"]) == 1 and node["indirect_calls"][0]["dispatch"] == "native_callback"
    assert any(r["role"] == "callback" and r["owner"] == header["id"] and r["span"] == node["indirect_calls"][0]["span"] for r in std["semantic"]["references"])

work = Path(tempfile.mkdtemp(prefix="oracles-", dir=output))
reference = (ROOT / "experiments/collections/reference.origin").read_bytes()
(work / "reference.origin").write_bytes(reference)
rng = random.Random(1901)
for case in range(40):
    values = [rng.randrange(-12, 13) for _ in range(case % 13)]
    factor, amount, threshold = rng.randrange(-3, 4), rng.randrange(-8, 9), rng.randrange(-10, 11)
    mapped = [n * factor + amount for n in values]
    kept = [n for n in mapped if n > threshold]
    expected = [str(n) for n in values] + [json.dumps(mapped), json.dumps(kept), str(7 + sum(kept))]
    reports = []
    for label, module in [("native", "std:list"), ("reference", "reference.origin")]:
        source = f'import "{module}" as list;let factor={factor};var amount={amount};let threshold={threshold};'
        source += 'let transform=fn [amount,factor](n:Int)->Int{print(n);return n*factor+amount;};amount=999;'
        source += f'let input:List<Int>={json.dumps(values)};let mapped=list.map(input,transform);let kept=list.filter(mapped,fn [threshold](n:Int)->Bool{{return n>threshold;}});print(mapped);print(kept);print(list.fold(kept,7,fn [](a:Int,b:Int)->Int{{return a+b;}}));'
        path = work / f"{label}-{case:02d}.origin"
        path.write_text(source, encoding="utf-8", newline="\n")
        report, _ = cli(f"oracle-{label}-{case:02d}", "project-run", path, "--metrics")
        assert report["output"] == expected, (case, label, report)
        assert report["metrics"]["native_callbacks"] == (len(values) * 2 + len(kept) if label == "native" else 0)
        assert report["metrics"]["closure_calls"] == len(values) * 2 + len(kept)
        reports.append(report)
    assert reports[0]["output"] == reports[1]["output"]

for name, command, source, code in [
    ("failed-profile", "project-run", 'import "std:list" as list;fn bad(n:Int)->Int{return n/(n-2);}list.map([0,1,2,3],fn bad);', "E0304"),
    ("compile-failure", "run", 'print(missing);', "E0206"),
]:
    path = work / (name + ".origin")
    path.write_text(source, encoding="utf-8", newline="\n")
    report, _ = cli(name, command, path, "--metrics", status=1)
    assert report["diagnostics"][0]["code"] == code
    if name == "failed-profile":
        assert report["metrics"]["native_callbacks"] == 3 and "output" not in report
    else:
        assert "metrics" not in report
path = work / "standalone.origin"
path.write_text('fn inc(n:Int)->Int{return n+1;}print(inc(2));', encoding="utf-8", newline="\n")
report, _ = cli("standalone-profile", "run", path, "--metrics")
assert report["output"] == ["3"] and report["metrics"]["named_calls"] == 1
path = work / "private.origin"
path.write_text('import "std:list" as list;list._origin_list_map([1],fn [](n:Int)->Int{return n;});', encoding="utf-8", newline="\n")
report, _ = cli("private-call", "project-check", path, status=1)
assert report["diagnostics"][0]["code"] == "E0207"

target = next(s for s in modules["lists.origin"]["semantic"]["symbols"] if s["name"] == "increment")
save("request", {"schema_version": "origin.project-rename/0.15", "expected_sources": sources, "symbol_id": target["id"], "new_name": "advance"})
preview, _ = cli("preview", "project-rename", entry, output / "request.json")
copy = Path(tempfile.mkdtemp(prefix="renamed-", dir=output))
(copy / "lists.origin").write_text(preview["new_sources"]["lists.origin"], encoding="utf-8", newline="\n")
renamed, _ = cli("renamed-profile", "project-run", copy / "lists.origin", "--metrics")
assert renamed["output"] == ["128"] and renamed["metrics"]["native_callbacks"] == 128

# Native contract hover, readonly callback parameter navigation and fresh
# checked effects remain available through the normal framed LSP surface.
text = "// unsaved বাংলা😀\r\n" + sources["lists.origin"]
uri = entry.as_uri()
std_uri = "origin-stdlib:/list.origin"
std_text = std["source"]
callback_at = std_text.index("_origin_list_map(values, transform)") + len("_origin_list_map(values, ")
native_at = std_text.index("_origin_list_map")
callback_query = {"textDocument": {"uri": std_uri}, "position": position(std_text, callback_at)}
native_query = {**callback_query, "position": position(std_text, native_at)}
user_query = {"textDocument": {"uri": uri}, "position": position(text, text.index("fn increment") + len("fn "))}
messages = [request(1, "initialize", {"rootUri": entry.parent.as_uri(), "initializationOptions": {"entry": "lists.origin"}, "capabilities": {"workspace": {"workspaceEdit": {"documentChanges": True}}}}), notify("initialized", {}), notify("textDocument/didOpen", {"textDocument": {"uri": uri, "languageId": "origin", "version": 3, "text": text}}), request(2, "origin/virtualDocument", {"uri": std_uri}), request(3, "textDocument/definition", callback_query), request(4, "textDocument/hover", native_query), request(5, "textDocument/prepareRename", callback_query), request(6, "origin/effects", {}), request(7, "textDocument/rename", {**user_query, "newName": "advance"})]
broken = text.replace("return value + 1;", "return false;")
assert broken != text
messages += [notify("textDocument/didChange", {"textDocument": {"uri": uri, "version": 4}, "contentChanges": [{"text": broken}]}), request(8, "origin/effects", {}), notify("textDocument/didChange", {"textDocument": {"uri": uri, "version": 5}, "contentChanges": [{"text": text}]}), request(9, "origin/effects", {}), request(10, "shutdown", None), notify("exit", None)]
result = subprocess.run([str(binary("origin-lsp")), "--stdio"], input=b"".join(map(frame, messages)), capture_output=True, timeout=30)
assert result.returncode == 0 and not result.stderr, (result.returncode, result.stderr)
replies = read_frames(result.stdout)
by_id = {m["id"]: m for m in replies if "id" in m}
assert all("error" not in by_id[i] for i in [1, 2, 3, 4, 6, 7, 9, 10]), by_id
assert by_id[2]["result"]["text"] == std_text and by_id[2]["result"]["readOnly"]
assert by_id[3]["result"]["uri"] == std_uri and by_id[3]["result"]["range"]["start"] == position(std_text, std_text.index("transform: Fn"))
assert '"callbacks"' in by_id[4]["result"]["contents"]["value"]
assert "error" in by_id[5] and "error" in by_id[8]
assert by_id[6]["result"] == by_id[9]["result"]
save("lsp-effects", by_id[6]["result"])
changes = by_id[7]["result"]["documentChanges"]
assert len(changes) == 1 and changes[0]["textDocument"]["version"] == 3
changed = text
for edit in sorted(changes[0]["edits"], key=lambda e: offset(text, e["range"]["start"]), reverse=True):
    a, b = offset(text, edit["range"]["start"]), offset(text, edit["range"]["end"])
    assert text[a:b] == "increment"
    changed = changed[:a] + edit["newText"] + changed[b:]
(copy / "lists.origin").write_text(changed, encoding="utf-8", newline="\n")
renamed, _ = cli("lsp-renamed-profile", "project-run", copy / "lists.origin", "--metrics")
assert renamed["output"] == ["128"] and renamed["metrics"]["native_callbacks"] == 128
(output / "lsp-transcript.txt").write_text(json.dumps({"client": messages, "server": replies}, ensure_ascii=False, indent=2) + "\n", encoding="utf-8", newline="\n")

# Runtime timings exclude source loading/checking and JSON transport. Separate
# CLI wall observations include them. No timing threshold determines a pass.
release = ROOT / "target/release" / ("origin.exe" if os.name == "nt" else "origin")
assert release.is_file(), "build release CLI before native list measurements"
digest = lambda path: hashlib.sha256(path.read_bytes()).hexdigest()
release_hash = digest(release)
version = subprocess.run([str(release), "--version"], capture_output=True, text=True, check=True).stdout.strip()
assert version == "ORIGIN " + package_version() + " (experimental)", version
measurements = {"report_version": "origin.list-measurements/1", "scope": "Fixed-size Int increment map; interpreter-native helper versus preserved source helper; no cross-language/native-backend claim", "environment": {"platform": platform.platform(), "machine": platform.machine(), "processor": os.environ.get("PROCESSOR_IDENTIFIER", platform.processor()), "rustc": subprocess.run(["rustc", "--version", "--verbose"], capture_output=True, text=True, check=True).stdout, "binary": str(release), "binary_sha256": release_hash, "binary_version": version}, "warmups_per_case": 2, "samples_per_case": 9, "cases": []}
for size in [16, 32, 64, 128]:
    folders = {}
    for label, module in [("native", "std:list"), ("reference", "reference.origin")]:
        folder = Path(tempfile.mkdtemp(prefix=f"bench-{label}-{size}-", dir=output))
        (folder / "reference.origin").write_bytes(reference)
        (folder / "main.origin").write_text(f'import "{module}" as list;fn inc(n:Int)->Int{{return n+1;}}let values=list.map(range(0,{size}),fn inc);print(len(values));', encoding="utf-8", newline="\n")
        folders[label] = folder
        for _ in range(2):
            warmup, _ = cli(None, "project-run", folder / "main.origin", "--metrics", executable=release)
            assert warmup["output"] == [str(size)]
    samples = {"native": [], "reference": []}
    for sample in range(9):
        order = ["native", "reference"] if sample % 2 == 0 else ["reference", "native"]
        for label in order:
            report, wall = cli(f"measurements/{label}-{size}-{sample:02d}", "project-run", folders[label] / "main.origin", "--metrics", executable=release)
            assert report["output"] == [str(size)]
            assert report["metrics"]["native_callbacks"] == (size if label == "native" else 0)
            samples[label].append({"metrics": report["metrics"], "cli_wall_ns": wall})
    case = {"size": size}
    for label in ["native", "reference"]:
        counters = [{k: v for k, v in s["metrics"].items() if k != "elapsed_ns"} for s in samples[label]]
        assert all(c == counters[0] for c in counters)
        case[label] = {"counters": counters[0], "execution_ns_median": statistics.median(s["metrics"]["elapsed_ns"] for s in samples[label]), "execution_ns_min": min(s["metrics"]["elapsed_ns"] for s in samples[label]), "execution_ns_max": max(s["metrics"]["elapsed_ns"] for s in samples[label]), "source_sha256": digest(folders[label] / "main.origin"), "reference_sha256": digest(folders[label] / "reference.origin"), "samples": samples[label]}
    case["value_work_ratio_reference_over_native"] = case["reference"]["counters"]["value_work"] / case["native"]["counters"]["value_work"]
    case["execution_median_ratio_reference_over_native"] = case["reference"]["execution_ns_median"] / max(1, case["native"]["execution_ns_median"])
    measurements["cases"].append(case)
assert digest(release) == release_hash
for a, b in zip(measurements["cases"], measurements["cases"][1:]):
    assert b["native"]["counters"]["value_work"] <= 2 * a["native"]["counters"]["value_work"]
assert measurements["cases"][-1]["value_work_ratio_reference_over_native"] > 5
measurement_dir = ARTIFACT_ROOT / "measurements"
measurement_dir.mkdir(parents=True, exist_ok=True)
(measurement_dir / "lists.json").write_text(json.dumps(measurements, ensure_ascii=False, indent=2) + "\n", encoding="utf-8", newline="\n")
assert entry.read_bytes() == original
largest = measurements["cases"][-1]
print(f"Native lists: 40 paired independent oracles, exact callback contracts/effects, failure metrics, CLI/LSP readonly/rename/repair passed. At 128 Ints: {largest['native']['counters']['value_work']} native vs {largest['reference']['counters']['value_work']} reference logical value-work units.")
print("Release timing observations, raw samples, source/binary hashes and environment saved to measurements/lists.json; timing is not a pass threshold.")
