"""Limited local contract audit, NOT a standards-complete JSON Schema validator.

Run the demonstration scripts first. This checks their actual JSON plus golden
fixtures against the keyword subset used by the local schemas, resolves
local URNs and rejects unsupported schema keywords. It does not implement full
draft 2020-12 semantics, ECMA regex semantics, metaschema validation or formats.
"""
import copy
import argparse
import hashlib
import json
import os
import re
from pathlib import Path
import zipfile
from demo_support import ARTIFACT_ROOT, ROOT

options = argparse.ArgumentParser(description=__doc__)
options.add_argument("--require-generated", action="store_true",
                     help="fail unless every demonstration's required JSON files exist")
args = options.parse_args()
from ir_schema import document as ir_schema_document
from testing_schema import document as testing_schema_document
from transaction_schema import documents as transaction_schema_documents
from wasm_schema import documents as wasm_schema_documents
from component_schema import documents as component_schema_documents
from audit_component import CASE_NAMES as COMPONENT_CASE_NAMES
from audit_composition import CASE_NAMES as COMPOSITION_CASE_NAMES
SCHEMAS = [json.loads(p.read_text(encoding="utf-8"))
           for p in (ROOT / "docs/schemas").glob("*.schema.json")]
assert next(s for s in SCHEMAS if s["$id"]=="urn:origin:ir:0.2")==ir_schema_document(), "IR schema generator and published schema disagree"
assert next(s for s in SCHEMAS if s["$id"]=="urn:origin:tests:0.2")==testing_schema_document(), "test schema generator and published schema disagree"
for name, generated_schema in transaction_schema_documents().items():
    assert next(s for s in SCHEMAS if s["$id"] == generated_schema["$id"]) == generated_schema, (name, "transaction schema generator and published schema disagree")
for name, generated_schema in wasm_schema_documents().items():
    assert next(s for s in SCHEMAS if s["$id"] == generated_schema["$id"]) == generated_schema, (name, "Wasm schema generator and published schema disagree")
for name, generated_schema in component_schema_documents().items():
    assert next(s for s in SCHEMAS if s["$id"] == generated_schema["$id"]) == generated_schema, (name, "component schema generator and published schema disagree")
CURRENT_VERSIONS = {s["properties"]["schema_version"]["const"] for s in SCHEMAS}
HISTORICAL = []
PAIRED_QUERIES = ARTIFACT_ROOT / "value-representation-comparison/queries"
if PAIRED_QUERIES.is_dir() and "origin.execution/0.16" not in CURRENT_VERSIONS:
    pair = json.loads((ARTIFACT_ROOT / "measurements/value-representation.json").read_text(encoding="utf-8"))
    archive = pair["baseline"]["source_archive"]
    archive_path = Path(archive["path"]).resolve()
    assert archive_path.is_relative_to(ARTIFACT_ROOT.resolve()), "historical schema archive escaped artifacts"
    assert hashlib.sha256(archive_path.read_bytes()).hexdigest() == archive["sha256"]
    with zipfile.ZipFile(archive_path) as source_archive:
        historical = json.loads(source_archive.read("docs/schemas/execution.schema.json"))
    assert historical["$id"] == "urn:origin:execution:0.16"
    HISTORICAL.append(historical)
ALL_SCHEMAS = SCHEMAS + HISTORICAL
BY_ID = {s["$id"]: s for s in ALL_SCHEMAS}
BY_VERSION = {s["properties"]["schema_version"]["const"]: s for s in ALL_SCHEMAS}
assert len(BY_ID) == len(ALL_SCHEMAS) == len(BY_VERSION), "duplicate schema identifiers or versions"
for document in ALL_SCHEMAS:
    version = document["properties"]["schema_version"]["const"]
    assert document["$id"] == "urn:origin:" + version.removeprefix("origin.").replace("/", ":"), (document["$id"], version)
KEYWORDS = {"$schema", "$id", "$defs", "$ref", "title", "description", "type",
            "properties", "required", "additionalProperties", "items", "minItems",
            "maxItems", "minimum", "maximum", "const", "enum", "anyOf", "oneOf",
            "not", "pattern", "maxLength", "minProperties", "maxProperties", "propertyNames", "uniqueItems"}
TYPES = {"object": lambda v: isinstance(v, dict),
         "array": lambda v: isinstance(v, list),
         "string": lambda v: isinstance(v, str),
         "integer": lambda v: type(v) is int,
         "boolean": lambda v: type(v) is bool,
         "null": lambda v: v is None}
references = 0


def resolve(reference, document):
    uri, _, pointer = reference.partition("#")
    target = BY_ID[uri] if uri else document
    selected = target
    if pointer:
        assert pointer.startswith("/"), reference
        for part in pointer[1:].split("/"):
            selected = selected[part.replace("~1", "/").replace("~0", "~")]
    return selected, target


def schema_nodes(schema, document):
    global references
    assert not set(schema) - KEYWORDS, set(schema) - KEYWORDS
    if "uniqueItems" in schema:
        # This limited validator deliberately supports only the string arrays
        # used by the virtual-volume schemas, not general JSON numeric equality.
        assert schema["uniqueItems"] is True and schema.get("type") == "array"
        assert schema.get("items", {}).get("type") == "string"
    if "$ref" in schema:
        resolve(schema["$ref"], document)
        references += 1
    for key in ("properties", "$defs"):
        for child in schema.get(key, {}).values():
            schema_nodes(child, document)
    for key in ("items", "not", "propertyNames"):
        if key in schema:
            schema_nodes(schema[key], document)
    if isinstance(schema.get("additionalProperties"), dict):
        schema_nodes(schema["additionalProperties"], document)
    for key in ("anyOf", "oneOf"):
        for child in schema.get(key, []):
            schema_nodes(child, document)


def accepts(value, schema, document):
    if "$ref" in schema:
        target, owner = resolve(schema["$ref"], document)
        if not accepts(value, target, owner):
            return False
    if "type" in schema:
        types = schema["type"] if isinstance(schema["type"], list) else [schema["type"]]
        if not any(TYPES[t](value) for t in types):
            return False
    if "const" in schema and value != schema["const"]:
        return False
    if "enum" in schema and value not in schema["enum"]:
        return False
    if "not" in schema and accepts(value, schema["not"], document):
        return False
    for key in ("anyOf", "oneOf"):
        if key in schema:
            count = sum(accepts(value, s, document) for s in schema[key])
            if count == 0 or key == "oneOf" and count != 1:
                return False
    if isinstance(value, dict):
        if len(value)<schema.get("minProperties",0) or len(value)>schema.get("maxProperties",len(value)):
            return False
        if "propertyNames" in schema and not all(accepts(k, schema["propertyNames"], document) for k in value):
            return False
        if not set(schema.get("required", [])) <= set(value):
            return False
        properties = schema.get("properties", {})
        if schema.get("additionalProperties") is False and set(value) - set(properties):
            return False
        additional = schema.get("additionalProperties")
        if isinstance(additional, dict) and not all(accepts(v, additional, document) for k, v in value.items() if k not in properties):
            return False
        if not all(accepts(v, properties[k], document) for k, v in value.items() if k in properties):
            return False
    if isinstance(value, list):
        if len(value) < schema.get("minItems", 0) or len(value) > schema.get("maxItems", len(value)):
            return False
        if "items" in schema and not all(accepts(v, schema["items"], document) for v in value):
            return False
        if schema.get("uniqueItems") and (not all(isinstance(v, str) for v in value) or len(set(value)) != len(value)):
            return False
    if type(value) is int:
        if value < schema.get("minimum", value) or value > schema.get("maximum", value):
            return False
    if isinstance(value, str) and len(value)>schema.get("maxLength",len(value)):
        return False
    if isinstance(value, str) and "pattern" in schema and re.search(schema["pattern"], value) is None:
        return False
    return True


for schema in ALL_SCHEMAS:
    schema_nodes(schema, schema)
generated = {
    "composition-demo/contracts": ["debug-native-source", "debug-wasm-source", "release-native-source", "release-wasm-source", "manifest", "source_graph", "effects"]
        + [f"{case}-{view}" for case in COMPOSITION_CASE_NAMES for view in ["invoke", "debug-native", "debug-wasm", "release-native", "release-wasm", "ast", "reference", "vm"]],
    "component-demo/contracts": ["debug-native-source", "debug-wasm-source", "release-native-source", "release-wasm-source", "manifest", "source_graph", "effects"]
        + [f"{case}-{view}" for case in COMPONENT_CASE_NAMES for view in ["invoke", "debug-native", "debug-wasm", "release-native", "release-wasm"]],
    "wasm-demo/contracts": [f"{case}-{view}" for case in ["flat-copy", "record-loop", "enum-loop", "result-loop", "empty-record-loop", "empty-enum-loop", "nested-isolation", "closure-snapshot", "propagation-match", "depth-record-limit", "depth-enum-limit", "weight-record-limit", "weight-enum-limit", "copy-budget", "reader-snapshot", "writer-finished", "writer-returned-error", "writer-propagated-error", "writer-trap", "writer-missing-finish", "ambient-compatible", "ambient-explicit-denial", "unicode-narrow", "invalid-utf8", "exclusive-collision", "volume-prefix", "quota-before-create", "smoke", "smoke-large-snapshot", "operations", "collections", "high-index", "overflow", "fuel", "checkpoint"] for view in ["native-source", "ir", "ast", "vm", "native", "request", "debug-wasm", "debug-guest", "release-wasm", "release-guest"]]
        + ["checkpoint-instrumented-wasm"],
    "virtual-io-demo": [f"{case}-{mode}" for case in ["flat-copy", "record-loop", "enum-loop", "result-loop", "empty-record-loop", "empty-enum-loop", "nested-isolation", "closure-snapshot", "propagation-match", "depth-record-limit", "depth-enum-limit", "weight-record-limit", "weight-enum-limit", "copy-budget", "reader-snapshot", "writer-finished", "writer-returned-error", "writer-propagated-error", "writer-trap", "writer-missing-finish"] for mode in ["config", "ast", "reference", "vm", "native", "native-source"]]
        + [f"{case}-{mode}" for case in ["ambient-compatible", "ambient-explicit-denial", "unicode-narrow", "invalid-utf8", "exclusive-collision", "volume-prefix", "quota-before-create"] for mode in ["config", "ast", "reference", "vm", "native"]]
        + [f"{case}-{mode}" for case in ["ambient-call", "unicode-narrow", "invalid-utf8", "bulk-write", "volume-prefix"] for mode in ["check", "native-source"]]
        + [f"{case}-{mode}-error" for case in ["malformed", "unknown", "duplicate", "oversized", "wrong-version", "noncanonical-hex", "duplicate-path", "missing-root", "wrong-root-array", "wrong-root-object", "directory"] + (["fifo"] if os.name != "nt" else []) for mode in ["cli", "native"]],
    "value-representation-demo": [f"{case}-{mode}" for case in ["flat-copy", "record-loop", "enum-loop", "result-loop", "empty-record-loop", "empty-enum-loop", "nested-isolation", "closure-snapshot", "propagation-match", "depth-record-limit", "depth-enum-limit", "weight-record-limit", "weight-enum-limit", "copy-budget", "reader-snapshot", "writer-finished", "writer-returned-error", "writer-propagated-error", "writer-trap", "writer-missing-finish"] for mode in ["check", "ast", "reference", "vm", "native", "native-source"]],
    "performance-demo": [f"{case}-{mode}" for case in ["minimal", "recurrence-32", "recurrence-64", "recurrence-128", "listcopy-256", "listcopy-4096", "listcopy-32768"] for mode in ["ast", "vm", "native"]] + [f"frontend-{case}-{mode}" for case in ["functions32", "functions128", "functions512", "modules1", "modules8", "modules32"] for mode in ["check", "native"]],
    "transaction-demo": ["before", "inspection", "rename-request", "preview", "apply-request", "applied", "after", "stale", "tampered-request", "tampered", "callback-rejected", "duplicate-rejected", "pending-check", "pending-project-check", "pending-tests", "pending-inspection", "discard-request", "discarded", "discarded-check"] + (["concurrent-read", "concurrent-apply"] if os.name != "nt" else []),
    "transaction-recovery": ["cli-complete"] + [f"{mode}-{action}/{kind}" for mode in ["prepare", "truncate", "chunk", "sync", "commit", "restore"] for action in ["rollback", "complete"] for kind in ["journal", "inspection", "recovery", "report"]],
    "iteration-demo": ["inspection","ir","ast","request","preview","renamed","before-rename","reserved-request-for","reserved-request-in","reserved-for","reserved-in","format","formatted","before-format","recovery","not-iterable","immutable","escaped","lsp-renamed","lsp-effects"] + [f"oracle-{i:02d}-{engine}" for i in range(32) for engine in ["ast","vm","reference"]] + [f"{case}-{suffix}" for case in ["snapshot","captures","unicode","control","fuel","depth","callbacks","propagation"] for suffix in ["check","ast","vm","reference","native","native-source"]] + [f"io-{case}-{suffix}" for case in ["trap","break","continue","returned","propagated"] for suffix in ["check","native-source","ast","vm","reference","native"]],
    "testing-demo": [f"{case}-{engine}" for case in ["example","failures","frozen","resources"] for engine in ["ast","vm","reference"]]+["fail-fast","empty","missing-root","invalid-grant"],
    "native-demo": ["invalid-grant-ast","invalid-grant-native"] + [f"example-{i:02d}-{mode}" for i in range(33) for mode in ["ast","native","source"]] + [f"case-{i:02d}-{mode}" for i in range(12) for mode in ["ast","native","source"]] + [f"{case}-{mode}" for case in ["valid","row-error","utf8-error","trap","missing-finish","fuel","break","continue"] for mode in ["ast","native"]] + [f"measurements/{mode}-{size}-{i:02d}" for mode in ["ast","vm","native"] for size in [32,64,128] for i in range(11)],
    "vm-demo": [f"oracle-{mode}-{i:02d}" for mode in ["ast", "vm"] for i in range(48)] + [f"{case}-{mode}" for case in ["valid", "row-error", "utf8-error", "trap", "missing-finish", "fuel", "break", "continue"] for mode in ["ast", "vm"]] + [f"measurements/{mode}-{size}-{i:02d}" for mode in ["ast", "vm"] for size in [32, 64, 128] for i in range(11)],
    "ir-boundaries": ["inspection", "ir"],
    "ir-demo": ["ir", "inspection", "partial-ast", "partial-ir", "execution", "reference-execution", "io-ast", "io-ir", "trap-ast", "trap-ir"] + [f"oracle-{mode}-{i:02d}" for mode in ["ast", "ir"] for i in range(24)],
    "analysis-demo": ["inspection", "project-inspection", "execution", "accepted-name", "long-name", "recovery", "token-budget", "long-import", "reserved-import", "compound-signature", "renamed-execution", "lsp-effects"],
    "native-lists-demo": ["inspection", "profiled", "ast", "std-ast", "effects", "failed-profile", "compile-failure", "standalone-profile", "private-call", "request", "preview", "renamed-profile", "lsp-effects", "lsp-renamed-profile"] + [f"oracle-{kind}-{i:02d}" for kind in ["native", "reference"] for i in range(40)] + [f"measurements/{kind}-{size}-{i:02d}" for kind in ["native", "reference"] for size in [16, 32, 64, 128] for i in range(9)],
    "closures-demo": ["inspection", "execution", "ast", "factories-ast", "effects", "missing-capture", "duplicate-capture", "implicit-capture", "capture-write", "resource-capture", "resource-signature", "bootstrap", "request", "preview", "renamed-execution", "lsp-effects", "lsp-renamed-execution"] + [f"oracle-{i:02d}" for i in range(40)],
    "functions-demo": ["inspection", "execution", "ast", "operations-ast", "list-ast", "effects", "signature", "not-callable", "intrinsic", "bootstrap", "finalizer", "resource", "request", "preview", "renamed-execution", "lsp-effects", "lsp-renamed-execution"] + [f"oracle-{i:02d}" for i in range(40)],
    "writers-demo": ["inspection", "ast", "fs-ast", "effects", "denied", "success", "invalid-row", "missing-scope", "create-denied", "already-exists", "explicit-probe", "compatible-probe", "forgery", "bootstrap-helper", "escape", "borrow-finish", "open-outside", "generic-escape", "request", "preview", "renamed-execution", "lsp-effects", "lsp-renamed-execution", "post-write-trap", "missing-finish"] + [f"oracle-{i:02d}" for i in range(64)],
    "resources-demo": ["inspection", "ast", "fs-ast", "effects", "denied", "success", "invalid-row", "missing-scope", "create-denied", "already-exists", "explicit-probe", "compatible-probe", "forgery", "bootstrap-helper", "escape", "open-outside", "generic-escape", "request", "preview", "renamed-execution", "lsp-effects", "lsp-renamed-execution", "post-write-trap"] + [f"oracle-{i:02d}" for i in range(64)],
    "authority-demo": ["inspection", "ast", "fs-ast", "effects", "denied", "success", "invalid-row", "missing-scope", "create-denied", "already-exists", "explicit-probe", "compatible-probe", "forgery", "bootstrap-helper", "request", "preview", "renamed-execution", "lsp-effects"] + [f"oracle-{i:02d}" for i in range(64)],
    "propagation-demo": ["inspection", "ast", "result-ast", "effects", "denied", "success", "invalid-row", "overflow-row", "minimum-int", "sum-overflow", "missing", "create-denied", "already-exists", "post-write-trap", "request", "preview", "renamed-execution", "stale", "lsp-effects", "lsp-renamed-execution"] + [f"oracle-{i:02d}" for i in range(64)],
    "generics-demo": ["inspection", "execution", "ast", "effects", "request", "preview", "renamed-execution", "lsp-renamed-execution"],
    "demo": ["inspection", "request", "preview", "execution"],
    "project-demo": ["inspection", "request", "preview", "ast", "module-ast", "execution"],
    "data-demo": ["inspection", "request", "preview", "ast", "module-ast", "execution"],
    "tooling-demo": ["execution", "recovery", "clean-recovery", "previews/main.origin", "previews/stats.origin"],
    "records-demo": ["inspection", "execution", "ast", "models-ast"] +
                    [kind + "-" + view for kind in ["type", "field"] for view in ["request", "preview", "execution"]],
    "enum-demo": ["inspection", "execution", "ast", "numbers-ast", "main.origin-format", "numbers.origin-format"] +
                 [kind + "-" + view for kind in ["type", "variant", "field"] for view in ["request", "preview", "execution"]] +
                 ["standalone-" + command for command in ["ast", "inspect", "recover", "fmt"]],
    "control-flow": ["ast", "inspect", "run"],
    "io-demo": ["inspection", "denied", "run", "exists", "trap"],
    "effects-demo": ["standalone", "project", "run-project", "file-task", "skipped", "run-skipped", "trap-analysis", "lsp-before", "lsp-after"],
}
if (ARTIFACT_ROOT / "value-representation-comparison/queries").is_dir():
    generated["value-representation-comparison/queries"] = [
        f"{case}-{engine}" for case in ["flat-copy", "record-loop", "enum-loop", "result-loop", "empty-record-loop", "empty-enum-loop"]
        for engine in ["baseline-ast", "baseline-vm", "baseline-native", "current-ast", "current-vm", "current-native"]]
samples = list((ROOT / "tests/fixtures").glob("*.json"))
samples.append(ROOT / "cli/templates/origin.json")
wasm_contracts = ARTIFACT_ROOT / "wasm-demo/contracts"
wasm_provenance = ARTIFACT_ROOT / "wasm-demo/provenance.json"
if wasm_contracts.is_dir():
    if not wasm_provenance.is_file():
            raise RuntimeError("Wasm contract samples require their retained public sample index")
    wasm_report = json.loads(wasm_provenance.read_text(encoding="utf-8"))
    assert wasm_report.get("report_version") == "origin.wasm-client/1"
    indexed = wasm_report["public_samples"]
    assert isinstance(indexed, list) and (351 if args.require_generated else 1) <= len(indexed) <= 1024
    actual = {p.resolve() for p in wasm_contracts.rglob("*.json")}
    listed = set()
    for record in indexed:
        assert set(record) == {"path", "sha256"}
        path = Path(record["path"]).resolve()
        assert path.parent == wasm_contracts.resolve() and path in actual and path not in listed
        assert hashlib.sha256(path.read_bytes()).hexdigest() == record["sha256"]
        listed.add(path)
    assert listed == actual, "Wasm public contract file index does not match actual files"
component_contracts = ARTIFACT_ROOT / "component-demo/contracts"
component_provenance = ARTIFACT_ROOT / "component-demo/provenance.json"
if component_contracts.is_dir():
    if not component_provenance.is_file():
        raise RuntimeError("Component contract samples require their retained public sample index")
    component_report = json.loads(component_provenance.read_text(encoding="utf-8"))
    assert component_report.get("report_version") == "origin.component-conformance/1"
    indexed = component_report["public_samples"]
    assert isinstance(indexed, list) and (245 if args.require_generated else 1) <= len(indexed) <= 1024
    actual = {p.resolve() for p in component_contracts.rglob("*.json")}
    listed = set()
    for record in indexed:
        assert set(record) == {"path", "sha256"}
        path = Path(record["path"]).resolve()
        assert path.parent == component_contracts.resolve() and path in actual and path not in listed
        assert hashlib.sha256(path.read_bytes()).hexdigest() == record["sha256"]
        listed.add(path)
    assert listed == actual, "Component public contract file index does not match actual files"
for folder, names in generated.items():
    if args.require_generated:
        missing = [name for name in names if not (ARTIFACT_ROOT / folder / (name + ".json")).is_file()]
        if missing:
            raise RuntimeError(f"missing generated samples in {ARTIFACT_ROOT / folder}: {missing}")
    samples.extend((ARTIFACT_ROOT / folder).rglob("*.json"))
checked = negative = 0
for path in samples:
    value = json.loads(path.read_text(encoding="utf-8"))
    version = value.get("schema_version")
    assert version in BY_VERSION, (path, version)
    if path.parent.resolve() == PAIRED_QUERIES.resolve() and path.stem.endswith(("-baseline-ast", "-baseline-vm", "-baseline-native")):
        assert version == "origin.execution/0.16", (path, "historical query revision")
    else:
        assert version in CURRENT_VERSIONS, (path, "historical version in a current sample")
    schema = BY_VERSION[version]
    if path.parent.name=="iteration-demo" and path.stem in ["reserved-request-for","reserved-request-in"]:
        assert value["new_name"]==path.stem.removeprefix("reserved-request-") and not accepts(value,schema,schema),path
        repaired=copy.deepcopy(value);repaired["new_name"]="element"
        assert accepts(repaired,schema,schema),path
        negative+=1
        continue
    assert accepts(value, schema, schema), f"contract mismatch: {path}"
    checked += 1
    if version == "origin.virtual-io/0.1":
        directories = value["directories"]
        files = value["files"]
        paths = directories + [file["path"] for file in files]
        assert len(set(paths)) == len(paths), (path, "duplicate virtual seed path")
        assert sum(len(file["bytes_hex"]) // 2 for file in files) <= 8 * 1_048_576, path
        for entry in paths:
            assert entry and len(entry.encode("utf-8")) <= 4096, path
            parts = entry.split("/")
            assert len(parts) <= 128 and all(part and len(part.encode("utf-8")) <= 255 for part in parts), path
            assert "/" not in entry or entry.rsplit("/", 1)[0] in directories, (path, "missing seed parent")
        for root in [value["read_root"], value["create_root"]]:
            assert root is None or root == "" or root in directories, path
        for field, replacement in [("directories", ["data", "data"]), ("files", [{"path": "x", "bytes_hex": "00\n"}]),
                                   ("files", [{"path": "x", "bytes_hex": "FF"}]), ("source", "print(1);")]:
            wrong = copy.deepcopy(value); wrong[field] = replacement
            assert not accepts(wrong, schema, schema), (path, field)
            negative += 1
    virtual = value if version == "origin.virtual-io-result/0.1" else value.get("virtual_io")
    if virtual is not None:
        directories = virtual["directories"]
        files = virtual["files"]
        paths = [file["path"] for file in files]
        assert directories == sorted(set(directories)) and paths == sorted(set(paths)), path
        assert not set(directories) & set(paths), path
        assert len(directories) + len(paths) <= 1024, path
        assert sum(len(file["bytes_hex"]) // 2 for file in files) <= 8 * 1_048_576, path
        assert all(entry and len(entry.encode("utf-8")) <= 4096 for entry in directories + paths), path
        if "io" in value:
            assert value["io"]["scoped_boundary"] == "virtual_directories", path
        for field, replacement in [("schema_version", "origin.virtual-io-result/9"), ("boundary", "directory_handles"),
                                   ("durability", "file_sync_only"), ("directories", ["data", "data"]),
                                   ("files", [{"path": "x", "bytes_hex": "00\n"}]), ("files", [{"path": "x", "bytes_hex": "FF"}])]:
            wrong = copy.deepcopy(value)
            target = wrong if version == "origin.virtual-io-result/0.1" else wrong["virtual_io"]
            target[field] = replacement
            assert not accepts(wrong, schema, schema), (path, field)
            negative += 1
    if version=="origin.tests/0.2":
        summary=value["summary"];cases=value["cases"];sources=value["sources"];errors=value["input_errors"]
        assert summary["total"]==len(cases)==summary["passed"]+summary["failed"]+summary["skipped"],path
        kinds=[c["outcome"]["kind"] for c in cases]
        for kind in ["passed","failed","skipped"]:assert summary[kind]==kinds.count(kind),(path,kind)
        expected="stopped" if summary["skipped"] else "failed" if summary["failed"] else "passed"
        assert value["status"]==expected and [c["entry"] for c in cases]==sorted(c["entry"] for c in cases),path
        assert len(sources)+len(errors)<=value["limits"]["sources"] and not sources.keys()&errors.keys(),path
        assert value["usage"]["source_bytes"]==sum(len(s.encode('utf-8')) for s in sources.values())<=value["limits"]["source_bytes"],path
        assert value["usage"]["trace_bytes"]==sum(len(json.dumps(c,ensure_ascii=False,separators=(',',':')).encode('utf-8')) for c in cases if c['outcome']['kind']!='skipped')<=value["limits"]["trace_bytes"],path
        for case in cases:
            out=case["outcome"]
            assert case["entry"] in sources or case["entry"] in errors,path
            if out["kind"]=="failed":
                d=out["diagnostic"];assert len(d["message"].encode('utf-8'))<=4096 and d["message_truncated"]==(len(d["message"].encode('utf-8'))<d["message_bytes"]),path
                assert len((d["help"] or '').encode('utf-8'))<=4096 and d["help_truncated"]==(len((d["help"] or '').encode('utf-8'))<d["help_bytes"]),path
            runtime=out["kind"]=="passed" or out.get("phase")=="runtime"
            assert ("vm" in out)==(runtime and value["engine"]=="ir_vm"),path
            if runtime:assert out["io"]["resources"]["live_handles"]==0,path
        for key,replacement in [("engine","native"),("status","ok"),("limits",{}),("cases",[]),("sources",{f'x-{i}.origin':'' for i in range(513)})]:
            wrong=copy.deepcopy(value);wrong[key]=replacement;assert not accepts(wrong,schema,schema),(path,key);negative+=1
        wrong=copy.deepcopy(value);wrong["cases"][0]["outcome"]["kind"]="unknown";assert not accepts(wrong,schema,schema),path;negative+=1
    if version=="origin.native/0.2":
        assert len(value["rust_source"].encode("utf-8"))<=value["limits"]["source_bytes"],path
        for key,replacement in [("runtime_abi","origin.native-runtime/999"),("rust_source",False),("limits",{"source_bytes":-1})]:
            wrong=copy.deepcopy(value);wrong[key]=replacement
            assert not accepts(wrong,schema,schema),(path,key)
            negative+=1
    if "native" in value:
        assert 0<=value["native"]["peak_slots"]<=value["native"]["live_slot_limit"],path
        for key,replacement in [("runtime_abi","origin.native-runtime/999"),("peak_slots",-1),("peak_slots",True),("live_slot_limit",2**64)]:
            wrong=copy.deepcopy(value);wrong["native"][key]=replacement
            assert not accepts(wrong,schema,schema),(path,key)
            negative+=1
        wrong=copy.deepcopy(value);wrong["native"]["heap_bytes"]=0
        assert not accepts(wrong,schema,schema),path
        negative+=1
    if "analysis_budget" in value:
        budget=value["analysis_budget"]
        for key in ["identity_units","type_bytes"]:
            assert 0<=budget[key]<=budget["limits"][key],(path,key)
            for replacement in [-1,True,2**64,"0"]:
                wrong=copy.deepcopy(value);wrong["analysis_budget"][key]=replacement
                assert not accepts(wrong,schema,schema),(path,key)
                negative+=1
        wrong=copy.deepcopy(value);del wrong["analysis_budget"]["limits"]
        assert not accepts(wrong,schema,schema),path
        negative+=1
        wrong=copy.deepcopy(value);wrong["analysis_budget"]["heap_bytes"]=0
        assert not accepts(wrong,schema,schema),path
        negative+=1
    if version=="origin.ir/0.2":
        for key,replacement in [("entry",True),("script",-1),("types",[{}]),("nodes",[{}])]:
            wrong=copy.deepcopy(value);wrong[key]=replacement
            assert not accepts(wrong,schema,schema),(path,key)
            negative+=1
        wrong=copy.deepcopy(value);wrong["nodes"][0]["operation"]["kind"]="unknown"
        assert not accepts(wrong,schema,schema),path
        negative+=1
        wrong=copy.deepcopy(value);wrong["nodes"][0]["ty"]=2**32
        assert not accepts(wrong,schema,schema),path
        negative+=1
        wrong=copy.deepcopy(value);wrong["functions"][0]["creator"]=False
        assert not accepts(wrong,schema,schema),path
        negative+=1
    if path.parent.name=="ir-boundaries" and path.stem=="inspection":
        index=next(i for i,m in enumerate(value["modules"]) if len(m["path"])==1024)
        record=next(i for i,s in enumerate(value["modules"][index]["semantic"]["symbols"]) if s["kind"]=="record")
        assert len(value["modules"][index]["semantic"]["symbols"][record]["ty"]["Record"]["name"])==1282
        wrong=copy.deepcopy(value);wrong["modules"][index]["semantic"]["symbols"][record]["ty"]["Record"]["name"]+="R"
        assert not accepts(wrong,schema,schema),path
        negative+=1
    if "vm" in value:
        assert 0<=value["vm"]["peak_slots"]<=value["vm"]["live_slot_limit"],path
        for key,replacement in [("peak_slots",-1),("peak_slots",True),("live_slot_limit","65536"),("live_slot_limit",2**64)]:
            wrong=copy.deepcopy(value);wrong["vm"][key]=replacement
            assert not accepts(wrong,schema,schema),(path,key)
            negative+=1
        wrong=copy.deepcopy(value);wrong["vm"]["heap_bytes"]=0
        assert not accepts(wrong,schema,schema),path
        negative+=1
    if value.get("metrics") is not None:
        # Component reports encode integer observations as decimal strings.
        # Their schema checks canonical wire shape; the independent component
        # auditor enforces numeric ranges and cross-field relationships.
        replacements = [("steps", -1), ("steps", 10001), ("value_work", 67108865), ("peak_depth", 97), ("named_calls", True), ("closure_calls", 1.5), ("native_callbacks", -1), ("elapsed_ns", 2**64)]
        replacements += [("elapsed_ns", "01"), ("elapsed_ns", "1\n")] if value.get("integer_encoding") == "canonical_decimal_strings" else [("elapsed_ns", "100")]
        for key, replacement in replacements:
            wrong = copy.deepcopy(value)
            wrong["metrics"][key] = replacement
            assert not accepts(wrong, schema, schema), (path, key)
            negative += 1
        wrong = copy.deepcopy(value)
        del wrong["metrics"]["native_callbacks"]
        assert not accepts(wrong, schema, schema), path
        negative += 1
    wrong = copy.deepcopy(value)
    wrong["schema_version"] = "origin.incompatible/0"
    assert not accepts(wrong, schema, schema), path
    negative += 1
    if "new_name" in value:
        for name in ["record", "enum", "match", "opaque", "resource", "using", "a"*257]:
            wrong = copy.deepcopy(value)
            wrong["new_name"] = name
            assert not accepts(wrong, schema, schema), path
            negative += 1
    for key in ["expected_sources", "base_sources", "new_sources"]:
        if key in value and value[key]:
            wrong = copy.deepcopy(value)
            wrong[key][next(iter(wrong[key]))] = 7
            assert not accepts(wrong, schema, schema), (path, key)
            negative += 1
    if path.parent.name == "io-demo" and path.stem == "run":
        for key, replacement in [("bytes_read", 8388610), ("bytes_written", -1),
                                 ("events", value["io"]["events"] * 129)]:
            wrong = copy.deepcopy(value)
            wrong["io"][key] = replacement
            assert not accepts(wrong, schema, schema), (path, key)
            negative += 1
        for key, replacement in [("outcome", {"status": "error", "error": {"kind": "unknown"}}),
                                 ("outcome", {"status": "error", "error": {"kind": "system", "code": "5"}}),
                                 ("created", "false")]:
            wrong = copy.deepcopy(value)
            wrong["io"]["events"][0][key] = replacement
            assert not accepts(wrong, schema, schema), (path, key)
            negative += 1
        wrong = copy.deepcopy(value)
        del wrong["io"]["events"][0]["created"]
        assert not accepts(wrong, schema, schema), path
        negative += 1
    if path.parent.name == "io-demo" and path.stem == "inspection":
        for key, replacement in [("source_kind", "unrecognized"), ("read_only", 1)]:
            wrong = copy.deepcopy(value)
            wrong["modules"][0][key] = replacement
            assert not accepts(wrong, schema, schema), (path, key)
            negative += 1
        wrong = copy.deepcopy(value)
        library = next(m for m in wrong["modules"] if m["path"] == "std:io")
        declaration = next(s for s in library["semantic"]["symbols"] if s["id"].startswith("std:io#s"))
        declaration["id"] = declaration["id"].replace("std:io#", "std:unknown#")
        assert not accepts(wrong, schema, schema), path
        negative += 1
    if path.parent.name == "writers-demo" and path.stem == "success":
        final_index = next(i for i, e in enumerate(value["io"]["resources"]["events"]) if e["operation"] == "close_write")
        for key, replacement in [("status", "committed"), ("created", False), ("bytes", -1), ("bytes", 1048577), ("error", {"kind": "system", "code": -1})]:
            wrong = copy.deepcopy(value)
            wrong["io"]["resources"]["events"][final_index]["finalization"][key] = replacement
            assert not accepts(wrong, schema, schema), (path, key)
            negative += 1
        for key, replacement in [("finished_writers", 257), ("aborted_writers", -1), ("failed_writers", "0")]:
            wrong = copy.deepcopy(value)
            wrong["io"]["resources"][key] = replacement
            assert not accepts(wrong, schema, schema), (path, key)
            negative += 1
        wrong = copy.deepcopy(value)
        wrong["io"]["resources"]["events"][final_index]["finalization"] = None
        assert not accepts(wrong, schema, schema), path
        negative += 1
    if path.parent.name == "writers-demo" and path.stem == "inspection":
        index = next(i for i, m in enumerate(value["modules"]) if m["path"] == "task.origin")
        scope_index = next(i for i, c in enumerate(value["modules"][index]["semantic"]["resource_scopes"]) if c["protocol"] == "write")
        for key, replacement in [("protocol", "read"), ("protocol", "user"), ("finalization", "none"), ("resource_type", "Int")]:
            wrong = copy.deepcopy(value)
            wrong["modules"][index]["semantic"]["resource_scopes"][scope_index][key] = replacement
            assert not accepts(wrong, schema, schema), (path, key)
            negative += 1
        fs_index = next(i for i, m in enumerate(value["modules"]) if m["path"] == "std:fs")
        symbol_index = next(i for i, s in enumerate(value["modules"][fs_index]["semantic"]["symbols"]) if s.get("resource_finalizer"))
        for replacement in [False, 1, "true"]:
            wrong = copy.deepcopy(value)
            wrong["modules"][fs_index]["semantic"]["symbols"][symbol_index]["resource_finalizer"] = replacement
            assert not accepts(wrong, schema, schema), path
            negative += 1
    if path.parent.name == "resources-demo" and path.stem == "success":
        for key, replacement in [("live_handles", 33), ("opened_handles", 257), ("closed_handles", -1), ("peak_handles", "1")]:
            wrong = copy.deepcopy(value)
            wrong["io"]["resources"][key] = replacement
            assert not accepts(wrong, schema, schema), (path, key)
            negative += 1
        for key, replacement in [("reason", "returned"), ("reason", None), ("resource", 0), ("sequence", 0), ("authority_scope", 257)]:
            wrong = copy.deepcopy(value)
            wrong["io"]["resources"]["events"][-1][key] = replacement
            assert not accepts(wrong, schema, schema), (path, key)
            negative += 1
        wrong = copy.deepcopy(value)
        wrong["io"]["resources"]["events"][0]["reason"] = "return"
        assert not accepts(wrong, schema, schema), path
        negative += 1
        wrong = copy.deepcopy(value)
        wrong["io"]["resources"]["events"] *= 257
        assert not accepts(wrong, schema, schema), path
        negative += 1
        wrong = copy.deepcopy(value)
        del wrong["io"]["resources"]
        assert not accepts(wrong, schema, schema), path
        negative += 1
        wrong = copy.deepcopy(value)
        wrong["io"]["events"][0]["resource"] = False
        assert not accepts(wrong, schema, schema), path
        negative += 1
    if path.parent.name == "resources-demo" and path.stem == "inspection":
        index = next(i for i, m in enumerate(value["modules"]) if m["path"] == "task.origin")
        for key, replacement in [("binding", "std:unknown#s1"), ("owner", 7), ("release", "best_effort"), ("resource_type", "Int"), ("open_type", "Int"), ("error_type", "Text")]:
            wrong = copy.deepcopy(value)
            wrong["modules"][index]["semantic"]["resource_scopes"][0][key] = replacement
            assert not accepts(wrong, schema, schema), (path, key)
            negative += 1
        wrong = copy.deepcopy(value)
        del wrong["modules"][index]["semantic"]["resource_scopes"]
        assert not accepts(wrong, schema, schema), path
        negative += 1
    if path.parent.name == "resources-demo" and path.stem == "ast":
        wrong = copy.deepcopy(value)
        using = next(s for s in wrong["program"]["functions"] if s["name"]["text"] == "sum")["body"]["statements"][0]["kind"]
        assert using["kind"] == "using"
        del using["else_body"]
        assert not accepts(wrong, schema, schema), path
        negative += 1
    if path.parent.name == "authority-demo" and path.stem == "success":
        for key, replacement in [("policy", "unrestricted"), ("scoped_boundary", "canonical_paths"), ("authority", []),
                                 ("authority", {"events": []})]:
            wrong = copy.deepcopy(value)
            wrong["io"][key] = replacement
            assert not accepts(wrong, schema, schema), (path, key)
            negative += 1
        wrong = copy.deepcopy(value)
        del wrong["io"]["scoped_boundary"]
        assert not accepts(wrong, schema, schema), path
        negative += 1
        for key, replacement in [("scope", 0), ("parent", 257), ("sequence", 0),
                                 ("operation", "mint_anything"), ("path_bytes", -1),
                                 ("path_truncated", "false")]:
            wrong = copy.deepcopy(value)
            wrong["io"]["authority"]["events"][0][key] = replacement
            assert not accepts(wrong, schema, schema), (path, key)
            negative += 1
        for key, replacement in [("authority_scope", 257), ("sequence", 0)]:
            wrong = copy.deepcopy(value)
            wrong["io"]["events"][0][key] = replacement
            assert not accepts(wrong, schema, schema), (path, key)
            negative += 1
        wrong = copy.deepcopy(value)
        wrong["io"]["authority"]["events"] *= 65
        assert not accepts(wrong, schema, schema), path
        negative += 1
    if path.parent.name == "authority-demo" and path.stem == "inspection":
        module_index = next(i for i, m in enumerate(value["modules"]) if m["path"] == "std:fs")
        symbols = value["modules"][module_index]["semantic"]["symbols"]
        root_index = next(i for i, item in enumerate(symbols) if item.get("entry_only"))
        opaque_index = next(i for i, item in enumerate(symbols) if item["kind"] == "opaque")
        for replacement in [False, "true", 1]:
            wrong = copy.deepcopy(value)
            wrong["modules"][module_index]["semantic"]["symbols"][root_index]["entry_only"] = replacement
            assert not accepts(wrong, schema, schema), (path, replacement)
            negative += 1
        for key, replacement in [("id", "std:unknown#s1"), ("name", 7), ("arguments", ["Int"])]:
            wrong = copy.deepcopy(value)
            wrong["modules"][module_index]["semantic"]["symbols"][opaque_index]["ty"]["Opaque"][key] = replacement
            assert not accepts(wrong, schema, schema), (path, key)
            negative += 1
    if path.parent.name == "authority-demo" and path.stem == "fs-ast":
        wrong = copy.deepcopy(value)
        del wrong["program"]["opaques"]
        assert not accepts(wrong, schema, schema), path
        negative += 1
        wrong = copy.deepcopy(value)
        wrong["program"]["opaques"][0]["fields"] = []
        assert not accepts(wrong, schema, schema), path
        negative += 1
    if path.parent.name == "authority-demo" and path.stem == "effects":
        node_index = next(i for i, n in enumerate(value["nodes"]) if n["sites"])
        for key, replacement in [("authority", "inferred_safe"), ("authority_argument", -1),
                                 ("authority_argument", 1), ("authority_argument", "0"), ("authority_argument", False)]:
            wrong = copy.deepcopy(value)
            wrong["nodes"][node_index]["sites"][0][key] = replacement
            assert not accepts(wrong, schema, schema), (path, key)
            negative += 1
    if path.parent.name == "generics-demo" and path.stem == "inspection":
        library_index = next(i for i, m in enumerate(value["modules"]) if m["path"] == "types.origin")
        symbols = value["modules"][library_index]["semantic"]["symbols"]
        parameter_index = next(i for i, symbol in enumerate(symbols) if symbol["kind"] == "type_parameter")
        generic_index = next(i for i, symbol in enumerate(symbols) if symbol.get("type_parameters"))
        for key, replacement in [("index", 32), ("index", -1), ("owner", "std:unknown#s1"), ("name", "has space")]:
            wrong = copy.deepcopy(value)
            wrong["modules"][library_index]["semantic"]["symbols"][parameter_index]["ty"]["Parameter"][key] = replacement
            assert not accepts(wrong, schema, schema), (path, key)
            negative += 1
        for replacement in [[], ["Int"], [symbols[parameter_index]["ty"]] * 33]:
            wrong = copy.deepcopy(value)
            wrong["modules"][library_index]["semantic"]["symbols"][generic_index]["type_parameters"] = replacement
            assert not accepts(wrong, schema, schema), (path, replacement)
            negative += 1
        for replacement in [[], "Int", ["Int"] * 33]:
            wrong = copy.deepcopy(value)
            wrong["modules"][library_index]["semantic"]["symbols"][generic_index]["ty"]["Record"]["arguments"] = replacement
            assert not accepts(wrong, schema, schema), path
            negative += 1
    if path.parent.name == "propagation-demo" and path.stem == "inspection":
        module_index = next(i for i, module in enumerate(value["modules"]) if module["path"] == "task.origin")
        for key, replacement in [("function", 7), ("success_field", "std:unknown#s1"), ("error_type", "Any"), ("value_type", {"List": "Any"}), ("return_type", "Int")]:
            wrong = copy.deepcopy(value)
            wrong["modules"][module_index]["semantic"]["propagations"][0][key] = replacement
            assert not accepts(wrong, schema, schema), (path, key)
            negative += 1
        for replacement in [[], ["Int"], ["Int", "Text", "Bool"]]:
            wrong = copy.deepcopy(value)
            wrong["modules"][module_index]["semantic"]["propagations"][0]["result_type"]["Enum"]["arguments"] = replacement
            assert not accepts(wrong, schema, schema), path
            negative += 1
        for key, replacement in [("start", -1), ("end", "1")]:
            wrong = copy.deepcopy(value)
            wrong["modules"][module_index]["semantic"]["propagations"][0]["operator"][key] = replacement
            assert not accepts(wrong, schema, schema), (path, key)
            negative += 1
        wrong = copy.deepcopy(value)
        wrong["modules"][module_index]["semantic"]["references"][0]["role"] = "unknown_propagation_policy"
        assert not accepts(wrong, schema, schema), path
        negative += 1
        wrong = copy.deepcopy(value)
        del wrong["modules"][module_index]["semantic"]["propagations"][0]["error_field"]
        assert not accepts(wrong, schema, schema), path
        negative += 1
    if path.parent.name == "native-lists-demo" and path.stem == "ast":
        wrong = copy.deepcopy(value)
        wrong["program"]["statements"][0]["kind"]["value"]["kind"]["arguments"][1]["kind"]["qualifier"] = 7
        assert not accepts(wrong, schema, schema), path
        negative += 1
    if path.parent.name == "native-lists-demo" and path.stem == "inspection":
        index = next(i for i, m in enumerate(value["modules"]) if m["path"] == "std:list")
        symbols = value["modules"][index]["semantic"]["symbols"]
        symbol = next(i for i, s in enumerate(symbols) if s["name"] == "_origin_list_map")
        for replacement in [[], [2], [True], [1, 1], "1"]:
            wrong = copy.deepcopy(value)
            wrong["modules"][index]["semantic"]["symbols"][symbol]["builtin"]["callbacks"] = replacement
            assert not accepts(wrong, schema, schema), path
            negative += 1
        wrong = copy.deepcopy(value)
        del wrong["modules"][index]["semantic"]["symbols"][symbol]["builtin"]["callbacks"]
        assert not accepts(wrong, schema, schema), path
        negative += 1
        for replacement in [True, -1, 3, "1"]:
            wrong = copy.deepcopy(value)
            wrong["modules"][index]["semantic"]["symbols"][symbol]["builtin"]["parameters"][1]["value"]["result"]["value"] = replacement
            assert not accepts(wrong, schema, schema), path
            negative += 1
    if path.parent.name == "closures-demo" and path.stem == "inspection":
        index = next(i for i, m in enumerate(value["modules"]) if m["path"] == "main.origin")
        for key, replacement in [("mode", "shared_mutable"), ("symbol_id", "std:unknown#s1"), ("ty", "Any"), ("span", {"start": -1, "end": 0})]:
            wrong = copy.deepcopy(value)
            wrong["modules"][index]["semantic"]["closures"][0]["captures"][0][key] = replacement
            assert not accepts(wrong, schema, schema), (path, key)
            negative += 1
        for key, replacement in [("creator", 7), ("symbol_id", "std:unknown#s1"), ("captures", [{}] * 33)]:
            wrong = copy.deepcopy(value)
            wrong["modules"][index]["semantic"]["closures"][0][key] = replacement
            assert not accepts(wrong, schema, schema), (path, key)
            negative += 1
        symbol = next(i for i, s in enumerate(value["modules"][index]["semantic"]["symbols"]) if s["kind"] == "closure")
        for key, replacement in [("kind", "variable"), ("name", "ordinary"), ("parameters", None)]:
            wrong = copy.deepcopy(value)
            wrong["modules"][index]["semantic"]["symbols"][symbol][key] = replacement
            assert not accepts(wrong, schema, schema), (path, key)
            negative += 1
        wrong = copy.deepcopy(value)
        del wrong["modules"][index]["semantic"]["closures"]
        assert not accepts(wrong, schema, schema), path
        negative += 1
    if path.parent.name == "closures-demo" and path.stem == "ast":
        for key, replacement in [("captures", [7]), ("params", [{}] * 33), ("keyword", {"start": -1, "end": 0}), ("result", "Any")]:
            wrong = copy.deepcopy(value)
            closure = wrong["program"]["statements"][1]["kind"]["value"]["kind"]
            assert closure["kind"] == "closure"
            closure[key] = replacement
            assert not accepts(wrong, schema, schema), (path, key)
            negative += 1
    if path.parent.name == "functions-demo" and path.stem == "inspection":
        index = next(i for i, m in enumerate(value["modules"]) if m["path"] == "main.origin")
        symbols = value["modules"][index]["semantic"]["symbols"]
        symbol = next(i for i, s in enumerate(symbols) if s["name"] == "identity")
        for key, replacement in [("parameters", ["Int"] * 33), ("parameters", "Int"), ("result", "Any")]:
            wrong = copy.deepcopy(value)
            wrong["modules"][index]["semantic"]["symbols"][symbol]["ty"]["Function"][key] = replacement
            assert not accepts(wrong, schema, schema), (path, key)
            negative += 1
        wrong = copy.deepcopy(value)
        del wrong["modules"][index]["semantic"]["symbols"][symbol]["ty"]["Function"]["result"]
        assert not accepts(wrong, schema, schema), path
        negative += 1
    if path.parent.name == "functions-demo" and path.stem == "ast":
        wrong = copy.deepcopy(value)
        reference = wrong["program"]["statements"][0]["kind"]["value"]["kind"]["arguments"][1]["kind"]
        assert reference["kind"] == "function_reference"
        reference["arguments"] = []
        assert not accepts(wrong, schema, schema), path
        negative += 1
    if version == "origin.effects/0.8":
        for key, replacement in [("context", "dynamic"), ("analysis", "exact_execution"),
                                 ("effect_universe", []), ("potential_grants", ["read", "read"]),
                                 ("function_value_targets", [7])]:
            wrong = copy.deepcopy(value)
            wrong[key] = replacement
            assert not accepts(wrong, schema, schema), (path, key)
            negative += 1
        for key, replacement in [("direct", ["file_read", "file_read"]), ("transitive", ["network"]),
                                 ("entry_reachable", "true"), ("declaration", {"start": -1, "end": 0}),
                                 ("calls", [{"target": 7, "span": {"start": 0, "end": 0}}]),
                                 ("indirect_calls", [{"binding": 7, "span": {"start": 0, "end": 0}}]),
                                 ("indirect_calls", [{"binding": "s1", "span": {"start": 0, "end": 0}, "dispatch": "unknown"}])]:
            wrong = copy.deepcopy(value)
            wrong["nodes"][0][key] = replacement
            assert not accepts(wrong, schema, schema), (path, key)
            negative += 1
        wrong = copy.deepcopy(value)
        del wrong["function_value_targets"]
        assert not accepts(wrong, schema, schema), path
        negative += 1
        wrong = copy.deepcopy(value)
        del wrong["nodes"][0]["indirect_calls"]
        assert not accepts(wrong, schema, schema), path
        negative += 1
        wrong = copy.deepcopy(value)
        wrong["sources"][next(iter(wrong["sources"]))] = 7
        assert not accepts(wrong, schema, schema), path
        negative += 1
history_note = f" plus {len(HISTORICAL)} retained historical schema" if HISTORICAL else ""
print(f"Limited contract audit: {len(SCHEMAS)} current schemas{history_note}, {references} resolved references, "
      f"{checked} actual samples, {negative} version/name/shape negatives passed.")
print("Not full standards-based JSON Schema validation; see this script's documented limits.")
