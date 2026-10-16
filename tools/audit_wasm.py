"""Independent retained Wasm evidence audit; never execute recorded commands.

Reads bounded binary/JSON records, source/tool hashes and actual responses.
Structural parsing is not full Wasm instruction validation or an attestation
against a fabricated local history. Engine execution and browser observations
remain separately retained evidence. No producer/JS adapter is imported.
"""
import argparse
import copy
import hashlib
import json
import os
from pathlib import Path
import re
import stat
import tomllib
import unicodedata

from audit_performance import AuditError, digest, file_sha, load_json, object_fields, require
from audit_value_representation import manifest_sha, package_version, runtime_manifest, source_manifest
from wasm_binary import BinaryError, MAX_MEMORY_BYTES, PAGE_BYTES, STACK_BYTES, Reader, validate_guest

ROOT = Path(__file__).resolve().parents[1]
REQUEST_BYTES = 18 * 1_048_576
RESPONSE_BYTES = 64 * 1_048_576
UNSIGNED = re.compile(r"(?:0|[1-9][0-9]{0,19})\Z")
SIGNED = re.compile(r"(?:0|-?[1-9][0-9]{0,18})\Z")
RUSTFLAGS = "-C link-arg=--stack-first -C link-arg=-z -C link-arg=stack-size=16777216 -C link-arg=--max-memory=536870912"
OPERATIONS = set("int bool text load function_reference closure list index field construct variant propagate unary binary call bind assign block scope if while for match using break continue return discard".split())
INTRINSICS = set("print len push slice range split join trim parse_int to_text assert io_read io_write_new fs_read_root fs_create_root fs_read_scope fs_create_scope fs_read_text fs_write_text_new fs_open_read fs_read_line fs_open_write fs_write_text fs_finish_write list_map list_filter list_fold".split())
NAMES = "flat-copy record-loop enum-loop result-loop empty-record-loop empty-enum-loop nested-isolation closure-snapshot propagation-match depth-record-limit depth-enum-limit weight-record-limit weight-enum-limit copy-budget reader-snapshot writer-finished writer-returned-error writer-propagated-error writer-trap writer-missing-finish ambient-compatible ambient-explicit-denial unicode-narrow invalid-utf8 exclusive-collision volume-prefix quota-before-create smoke smoke-large-snapshot operations collections high-index overflow fuel checkpoint".split()
ORACLES = {
    "flat-copy": ["32768", "0", "32767", "-1"], "record-loop": [str(128 * 128)],
    "enum-loop": [str(sum(range(128)))], "result-loop": [str(sum(n for n in range(128) if n % 3)), "43"],
    "empty-record-loop": ["256"], "empty-enum-loop": ["256"],
    "nested-isolation": ["[7, 9]", "[1, 2]", "[1, 9]", "true"],
    "closure-snapshot": ["[4, 2]", "[5, 2]", "[1, 9]"],
    "propagation-match": ["[1, 2]", "[8, 2]", 'Err{error: Rejected{code: 7}}'],
    "reader-snapshot": ['Ok{value: ["row\\n"]}', 'Ok{value: ["row\\n"]}'],
    "writer-finished": ["Ok{value: 6}"], "writer-returned-error": ['Err{error: "stop"}'],
    "writer-propagated-error": ['Err{error: "stop"}'],
    "ambient-compatible": ['Ok{text: "value"}', "Ok{bytes: 3}", 'Ok{text: "new"}'],
    "ambient-explicit-denial": ["Err{error: AuthorityDenied{}}", "Err{bytes: 0, created: false, error: AuthorityDenied{}}", "Err{error: AuthorityDenied{}}"],
    "unicode-narrow": ['Ok{value: "হ্যালো 🧪\\n"}', "Err{error: InvalidPath{}}", "Ok{value: 3}"],
    "invalid-utf8": ["Err{error: InvalidUtf8{}}"] * 3,
    "exclusive-collision": ["Err{error: {bytes: 0, created: false, error: AlreadyExists{}}}"],
    "volume-prefix": ["Err{error: {bytes: 3, created: true, error: LimitReached{}}}"] * 3,
    "quota-before-create": ["Err{error: {bytes: 0, created: false, error: LimitReached{}}}"],
    "smoke": ["42"], "smoke-large-snapshot": ["42"], "operations": ["[5, 2]", "7", "[2, 3]", "[2, 3]", "6", "7", "2", str(2**53 + 3), str(2**63 - 1), str(-(2**63)), '<img src=x onerror=alert(1)><script>alert(2)</script>'],
    "collections": ["2", "3", "[1, 2, 3]", "[2, 3]", "ab", "[2, 3, 4]", '["a", "b", ""]', "a🧪b", "ন", str(2**53 + 1), str(2**63 - 1)],
    "checkpoint": ["Ok{value: 6}", "__origin_wasm_checkpoint__", "Ok{value: 6}"],
}
ERRORS = {"depth-record-limit": "E0317", "depth-enum-limit": "E0317", "weight-record-limit": "E0312",
          "weight-enum-limit": "E0312", "copy-budget": "E0313", "writer-trap": "E0316", "writer-missing-finish": "E0280",
          "high-index": "E0310", "overflow": "E0302", "fuel": "E0300"}


def read_bounded(path, limit, collect=True):
    """Pin a regular file; bound both allocation and hashing if it grows."""
    path = Path(path)
    require(stat.S_ISREG(path.stat().st_mode), "evidence must be regular")
    descriptor = os.open(path, os.O_RDONLY | getattr(os, "O_BINARY", 0) | getattr(os, "O_NONBLOCK", 0))
    with os.fdopen(descriptor, "rb") as stream:
        before = os.fstat(stream.fileno())
        require(stat.S_ISREG(before.st_mode) and before.st_size <= limit, "evidence type/byte capacity")
        total, parts, hasher = 0, [], hashlib.sha256()
        while True:
            chunk = stream.read(min(1_048_576, limit - total + 1))
            if not chunk:
                break
            total += len(chunk)
            require(total <= limit, "evidence grew beyond capacity")
            hasher.update(chunk)
            if collect:
                parts.append(chunk)
        after = os.fstat(stream.fileno())
    signature = lambda item: (item.st_size, item.st_mtime_ns, item.st_ino)
    require(total == before.st_size and signature(before) == signature(after) == signature(path.stat()),
            "evidence changed during opened read")
    return (b"".join(parts) if collect else None), signature(before), hasher.hexdigest()


def json_bytes(data):
    def pairs(items):
        result = {}
        for key, value in items:
            require(key not in result, "duplicate JSON field: " + key)
            result[key] = value
        return result
    def constant(value):
        raise AuditError("nonfinite JSON constant: " + value)
    value = json.loads(data, object_pairs_hook=pairs, parse_constant=constant)
    bounded_tree(value)
    return value


def decimal(value, label, maximum=2**64 - 1, minimum=0):
    pattern = SIGNED if minimum < 0 else UNSIGNED
    require(type(value) is str and pattern.fullmatch(value) is not None, label + " canonical decimal string")
    number = int(value)
    require(minimum <= number <= maximum, label + " range")
    return number


def exact(left, right):
    return json.dumps(left, ensure_ascii=False, sort_keys=True, separators=(",", ":"), allow_nan=False) == json.dumps(
        right, ensure_ascii=False, sort_keys=True, separators=(",", ":"), allow_nan=False)


class Evidence:
    def __init__(self, workspace=ROOT, artifact_root=None):
        self.workspace = Path(workspace).resolve(strict=True)
        self.root = Path(artifact_root or self.workspace / "artifacts").resolve(strict=True)
        require(self.root.is_relative_to(self.workspace), "artifact root confined to workspace")
        self.files = {}
        self.builds = {}
        self.source = None

    def file(self, record, label, external=False, maximum=128 * 1_048_576):
        require(isinstance(record, dict) and set(record) in ({"path", "sha256"}, {"path", "sha256", "bytes"}), label + " record")
        require(type(record["path"]) is str, label + " path")
        path = Path(record["path"]).resolve(strict=True)
        require(path.is_file() and (external or path.is_relative_to(self.workspace)), label + " regular confined file")
        digest(record["sha256"], label)
        # Size and timestamps can remain unchanged after a rewrite. Rehash
        # every use, retaining the first observation as the audit boundary.
        _, signature, actual = read_bounded(path, maximum, collect=False)
        if path not in self.files:
            self.files[path] = (signature, actual)
        require(self.files[path] == (signature, actual), label + " changed since first read")
        require(actual == record["sha256"], label + " retained bytes/hash")
        if "bytes" in record:
            require(decimal(record["bytes"], label + " bytes", maximum) == signature[0], label + " exact byte count")
        return path

    def read(self, record, label, maximum=128 * 1_048_576, external=False):
        path = self.file(record, label, external, maximum)
        data, signature, actual = read_bounded(path, maximum)
        require(self.files[path] == (signature, actual), label + " changed before parse")
        return data

    def json(self, record, label, maximum=96 * 1_048_576):
        return json_bytes(self.read(record, label, maximum))

    def unchanged(self):
        for path, (signature, expected) in self.files.items():
            _, actual_signature, actual = read_bounded(path, signature[0], collect=False)
            require(signature == actual_signature and actual == expected, "retained evidence changed: " + str(path))


def bounded_tree(value, no_numbers=False):
    pending, count = [(value, 0)], 0
    while pending:
        item, depth = pending.pop()
        count += 1
        require(count <= 262_144 and depth <= 128, "JSON tree capacity")
        if type(item) in (int, float):
            require(not no_numbers, "guest JSON numeric value forbidden")
        elif isinstance(item, dict):
            pending.extend((child, depth + 1) for child in item.values())
        elif isinstance(item, list):
            pending.extend((child, depth + 1) for child in item)


def schema_value(value, schema, owner, schemas):
    """Validate/recover explicitly string-encoded integer fields only.

    Ordinary numeric-looking Text/output/path values remain strings. This small
    consumer covers the source contracts used here, not general JSON Schema.
    """
    if "$ref" in schema:
        uri, _, pointer = schema["$ref"].partition("#")
        document = schemas[uri] if uri else owner
        selected = document
        for part in pointer.split("/")[1:]:
            selected = selected[part.replace("~1", "/").replace("~0", "~")]
        return schema_value(value, selected, document, schemas)
    for combinator in ("oneOf", "anyOf"):
        if combinator in schema:
            successes = []
            for branch in schema[combinator]:
                try:
                    successes.append(schema_value(value, branch, owner, schemas))
                except AuditError:
                    pass
            require(len(successes) == 1 if combinator == "oneOf" else bool(successes), "source schema alternatives")
            return successes[0]
    kind = schema.get("type")
    kinds = kind if isinstance(kind, list) else [kind]
    if "integer" in kinds:
        signed = schema.get("minimum", -1) < 0
        return decimal(value, "guest integer", min(schema.get("maximum", 2**63 - 1 if signed else 2**64 - 1),
                       2**63 - 1 if signed else 2**64 - 1), max(schema.get("minimum", -(2**63) if signed else 0),
                       -(2**63) if signed else 0))
    actual = ("null" if value is None else "boolean" if type(value) is bool else "string" if type(value) is str
              else "array" if type(value) is list else "object" if type(value) is dict else "invalid")
    require(kind is None or actual in kinds, "source field type")
    if "const" in schema:
        require(exact(value, schema["const"]), "source constant")
    if "enum" in schema:
        require(any(exact(value, item) for item in schema["enum"]), "source enum")
    if isinstance(value, str):
        require(len(value) <= schema.get("maxLength", len(value)), "source string capacity")
        if "pattern" in schema:
            require(re.search(schema["pattern"], value) is not None, "source string pattern")
    if isinstance(value, list):
        require(schema.get("minItems", 0) <= len(value) <= schema.get("maxItems", len(value)), "source array capacity")
        if schema.get("uniqueItems"):
            require(all(type(item) is str for item in value) and len(set(value)) == len(value), "source unique strings")
        return [schema_value(item, schema["items"], owner, schemas) if "items" in schema else item for item in value]
    if isinstance(value, dict):
        properties = schema.get("properties", {})
        require(set(schema.get("required", [])) <= set(value), "missing source fields")
        require(schema.get("additionalProperties") is not False or set(value) <= set(properties), "unknown source fields")
        return {key: schema_value(item, properties.get(key, schema.get("additionalProperties", {})), owner, schemas)
                for key, item in value.items()}
    return value


def virtual_path(value):
    require(type(value) is str and value and len(value.encode("utf-8")) <= 4096, "virtual snapshot path bytes")
    parts = value.split("/")
    require(len(parts) <= 128, "virtual snapshot path depth")
    for part in parts:
        require(part not in ("", ".", "..") and len(part.encode("utf-8")) <= 255
                and not part.endswith((".", " ")) and not any(
                    unicodedata.category(character) == "Cc" or character in '\\:<>"|?*' for character in part),
                "portable virtual snapshot component")
        stem = part.split(".")[0].rstrip(" ").translate(str.maketrans("abcdefghijklmnopqrstuvwxyz", "ABCDEFGHIJKLMNOPQRSTUVWXYZ"))
        require(stem not in {"CON", "PRN", "AUX", "NUL", "CONIN$", "CONOUT$", "CLOCK$"}
                and not (stem[:3] in ("COM", "LPT") and stem[3:] in list("123456789") + ["¹", "²", "³"]),
                "reserved virtual snapshot component")


def snapshot(value):
    object_fields(value, ["schema_version", "boundary", "durability", "directories", "files"], "virtual snapshot")
    require(value["schema_version"] == "origin.virtual-io-result/0.1"
            and value["boundary"] == "virtual_directories" and value["durability"] == "memory_only",
            "virtual snapshot boundary/durability")
    require(type(value["directories"]) is list and type(value["files"]) is list
            and len(value["directories"]) + len(value["files"]) <= 1024, "virtual snapshot entry capacity")
    directories = value["directories"]
    require(all(type(path) is str for path in directories) and directories == sorted(set(directories)), "sorted unique directories")
    paths, total = [], 0
    for file in value["files"]:
        object_fields(file, ["path", "bytes_hex"], "snapshot file")
        encoded = file["bytes_hex"]
        require(type(encoded) is str and len(encoded) <= 16 * 1_048_576
                and re.fullmatch(r"(?:[0-9a-f]{2})*", encoded) is not None, "canonical bounded raw snapshot bytes")
        total += len(encoded) // 2
        paths.append(file["path"])
    require(all(type(path) is str for path in paths) and paths == sorted(set(paths))
            and not set(paths) & set(directories) and total <= 8 * 1_048_576, "snapshot unique paths/total bytes")
    for path in directories + paths:
        virtual_path(path)
        parent = path.rsplit("/", 1)[0] if "/" in path else ""
        require(not parent or parent in directories, "explicit snapshot parent")


def normalize_result(value, workspace=ROOT):
    bounded_tree(value, no_numbers=True)
    object_fields(value, ["schema_version", "host_abi", "runtime_abi", "integer_encoding", "status",
                          "source_schema_version", "result", "frames", "error"], "guest result")
    require(value["schema_version"] == "origin.wasm-result/0.1" and value["host_abi"] == "origin.wasm-host/1"
            and value["runtime_abi"] == "origin.native-runtime/2"
            and value["integer_encoding"] == "canonical_decimal_strings", "guest result ABI/encoding")
    status = value["status"]
    if status in ("configuration_error", "transport_error"):
        require(all(value[key] is None for key in ("source_schema_version", "result", "frames")), "no phantom execution observations")
        object_fields(value["error"], ["kind", "message"], "guest rejection error")
        require(value["error"]["kind"] == {"configuration_error": "configuration", "transport_error": "response_capacity"}[status]
                and type(value["error"]["message"]) is str and len(value["error"]["message"]) <= 512,
                "guest rejection vocabulary/message")
        if status == "transport_error":
            require("final observation is unavailable" in value["error"]["message"], "transport effects/observation disclosure")
        return None
    require(status in ("ok", "program_error") and value["error"] is None, "guest completed status")
    lineage = "origin.execution/0.17" if status == "ok" else "origin.diagnostics/0.17"
    require(value["source_schema_version"] == lineage, "exact source contract lineage")
    result = value["result"]
    object_fields(result, ["output" if status == "ok" else "path", *([] if status == "ok" else ["diagnostics"]),
                          "io", "virtual_io", "metrics"], "guest source payload")
    folder = Path(workspace) / "docs/schemas"
    schemas = {item["$id"]: item for item in [load_json(folder / (name + ".schema.json"))
               for name in ("execution", "diagnostics", "virtual-io-result")]}
    execution = schemas["urn:origin:execution:0.17"]
    document = schemas["urn:origin:" + ("execution:0.17" if status == "ok" else "diagnostics:0.17")]
    normalized = {key: schema_value(item, document["properties"][key], document, schemas) for key, item in result.items()}
    require(normalized["io"]["scoped_boundary"] == "virtual_directories", "actual virtual boundary")
    snapshot(normalized["virtual_io"])
    io = normalized["io"]
    require(io["bytes_read"] <= 8 * 1_048_576 and io["bytes_written"] <= 8 * 1_048_576,
            "guest transfer limits")
    resources = io["resources"]
    require(resources["live_handles"] == 0 and resources["peak_handles"] <= 32
            and resources["opened_handles"] == resources["closed_handles"], "normal fresh guest cleanup")
    metrics = normalized["metrics"]
    require(metrics["steps"] <= 10_000 and metrics["value_work"] <= 64 * 1_048_576 and metrics["peak_depth"] <= 96,
            "preserved logical limits")
    frame = schema_value(value["frames"], execution["$defs"]["vm_stats"], execution, schemas)
    require(frame["live_slot_limit"] == 65_536 and frame["peak_slots"] <= 65_536, "guest frame bounds")
    if status == "program_error":
        require(len(normalized["diagnostics"]) == 1, "single current runtime diagnostic")
    else:
        require(sum(len(text.encode("utf-8")) + 1 for text in normalized["output"]) <= 1_048_576,
                "retained complete output bound")
    return {"schema_version": lineage, **normalized, "native": {"runtime_abi": "origin.native-runtime/2", **frame}}


def semantic_query(value):
    value = copy.deepcopy(value)
    value.get("metrics", {}).pop("elapsed_ns", None)
    return value


def artifact(value):
    object_fields(value, ["schema_version", "runtime_abi", "host_abi", "target", "test_hooks", "rust_source", "limits"], "Wasm source artifact")
    require(value["schema_version"] == "origin.wasm/0.1" and value["runtime_abi"] == "origin.native-runtime/2"
            and value["host_abi"] == "origin.wasm-host/1" and value["target"] == "wasm32-unknown-unknown"
            and type(value["test_hooks"]) is bool and type(value["rust_source"]) is str, "Wasm source ABI/target/types")
    limits = value["limits"]
    object_fields(limits, ["source_bytes", "request_bytes", "response_bytes", "stack_bytes", "max_memory_bytes"], "Wasm source limits")
    maximum = decimal(limits["source_bytes"], "emission source bound", 32 * 1_048_576)
    require(len(value["rust_source"].encode("utf-8")) <= maximum, "actual UTF-8 generated source bound")
    require({key: limits[key] for key in limits if key != "source_bytes"} == {
        "request_bytes": str(REQUEST_BYTES), "response_bytes": str(RESPONSE_BYTES),
        "stack_bytes": str(STACK_BYTES), "max_memory_bytes": str(MAX_MEMORY_BYTES)}, "fixed guest transport/stack/memory ceilings")
    return value


def js_inventory(value):
    """Independent projection into the producer's documented inventory DTO."""
    names = ["custom", "type", "import", "function", "table", "memory", "global",
             "export", "start", "element", "code", "data", "data_count"]
    globals_ = [{"value_type": item["type"], "mutable": item["mutable"], "initial": str(item["initial"])}
                for item in value["globals"]]
    exports = []
    for item in value["exports"]:
        entry = {"name": item["name"], "kind": item["kind"], "index": str(item["index"])}
        if item["kind"] == "function":
            entry.update(item["signature"])
        elif item["kind"] == "global":
            entry.update(globals_[item["index"]])
        exports.append(entry)
    return {"format": "wasm32", "byte_length": str(value["bytes"]), "types": value["types"],
            "imports": [{"module": item["module"], "name": item["name"], "kind": item["kind"],
                         "type_index": str(item["type_index"]), **item["signature"]} for item in value["imports"]],
            "exports": exports, "globals": globals_, "start": None,
            "memories": [{"minimum": str(item["initial"]), "maximum": str(item["maximum"]),
                          "shared": False, "memory64": False} for item in value["memories"]],
            "tables": [{"element_type": item["element"], "minimum": str(item["initial"]),
                        "maximum": None if item["maximum"] is None else str(item["maximum"])} for item in value["tables"]],
            "sections": [{"id": str(item["id"]), "name": names[item["id"]], "bytes": str(item["bytes"]),
                          **({"custom_name": item["custom_name"]} if item["id"] == 0 else {})} for item in value["sections"]],
            "data_segments": [{"memory": None if item["passive"] else str(item["memory_index"]),
                               "offset": None if item["passive"] else str(item["offset"]), "bytes": str(item["bytes"])}
                              for item in value["data_segments"]], "defined_functions": str(value["defined_functions"])}


def build_evidence(evidence, record):
    path = evidence.file(record, "Wasm build receipt", maximum=8 * 1_048_576)
    if record["sha256"] in evidence.builds:
        return evidence.builds[record["sha256"]]
    value = evidence.json(record, "Wasm build receipt", 8 * 1_048_576)
    object_fields(value, ["receipt_version", "entry", "entry_sources", "profile", "classification", "compiler",
                         "source_manifest", "source_manifest_sha256", "runtime_manifest", "runtime_source_sha256",
                         "workspace_lock_sha256", "emission", "source_graph", "generated_source", "cargo_manifest", "cargo_lock",
                         "lock_preparation", "cargo_stdout", "cargo_stderr", "node", "toolchain", "command", "environment",
                         "build_wall_ns", "wasm", "inventory"], "Wasm build receipt")
    require(value["receipt_version"] == "origin.wasm-build/1" and value["profile"] in ("debug", "release")
            and value["classification"] in ("production", "instrumented"), "Wasm receipt version/profile/classification")
    if evidence.source is None:
        evidence.source = source_manifest(evidence.workspace), runtime_manifest(evidence.workspace)
    manifest, runtime = evidence.source
    require(value["source_manifest"] == manifest and value["source_manifest_sha256"] == manifest_sha(manifest)
            and value["runtime_manifest"] == runtime and value["runtime_source_sha256"] == manifest_sha(runtime)
            and value["workspace_lock_sha256"] == manifest["Cargo.lock"], "Wasm exact current source/runtime/lock binding")
    object_fields(value["compiler"], ["path", "sha256", "version"], "Wasm emitting compiler")
    evidence.file({key: value["compiler"][key] for key in ("path", "sha256")}, "Wasm compiler")
    version = package_version(evidence.workspace)
    require(version in ("0.30.0", "0.31.0", "0.32.0") and value["compiler"]["version"] == "ORIGIN " + version + " (experimental)",
            "source-bound current Wasm compiler version")
    emitted = artifact(evidence.json(value["emission"], "Wasm emission"))
    require(emitted["test_hooks"] == (value["classification"] == "instrumented"), "emission test-hook classification")
    require(evidence.read(value["generated_source"], "generated Rust", 32 * 1_048_576) == emitted["rust_source"].encode("utf-8"),
            "retained generated Rust equals checked emission")
    graph = evidence.json(value["source_graph"], "checked source graph")
    require(graph["schema_version"] == "origin.ir/0.2" and graph["context"] == "project", "source graph lineage")
    entry = Path(value["entry"]).resolve(strict=True)
    require(entry.is_relative_to(evidence.workspace), "entry confined to workspace")
    expected_sources = {}
    for item in graph["sources"]:
        if item["path"].startswith("std:"):
            name = item["path"].removeprefix("std:")
            # Bundled checked text is also source-authoritative, not a mutable entry copy.
            require(name in ("io", "fs", "result", "list"), "known standard source identity")
            bundled = evidence.workspace / "compiler/stdlib" / (name + ".origin")
            require(bundled.is_file() and read_bounded(bundled, 1_048_576)[0] == item["text"].encode("utf-8"), "sealed standard source")
            continue
        source = (entry.parent / item["path"]).resolve(strict=True)
        require(source.is_relative_to(evidence.workspace), "source graph path confinement")
        expected_sources[str(source)] = hashlib.sha256(item["text"].encode("utf-8")).hexdigest()
    require(type(value["entry_sources"]) is list and len(value["entry_sources"]) <= 64, "entry source capacity")
    actual_sources = {}
    for item in value["entry_sources"]:
        source = evidence.file(item, "entry graph source", maximum=1_048_576)
        require(str(source) not in actual_sources, "duplicate source record")
        actual_sources[str(source)] = item["sha256"]
    require(actual_sources == expected_sources and str(entry) in actual_sources, "exact nonstandard source graph files")
    manifest_path = evidence.file(value["cargo_manifest"], "guest Cargo manifest", maximum=1_048_576)
    cargo = tomllib.loads(evidence.read(value["cargo_manifest"], "guest Cargo manifest", 1_048_576).decode("utf-8"))
    features = ["wasm-test-hooks"] if emitted["test_hooks"] else None
    dependency = {"path": str(evidence.workspace), "default-features": False}
    if features:
        dependency["features"] = features
    require(cargo == {"package": {"name": "origin-wasm", "version": "0.0.0", "edition": "2024", "publish": False},
                      "lib": {"crate-type": ["cdylib"]}, "dependencies": {"origin-lang": dependency},
                      "profile": {"dev": {"panic": "abort"}, "release": {"panic": "abort"}}, "workspace": {}},
            "exact guest Cargo dependency/features/panic profiles")
    selected = tomllib.loads(evidence.read(value["cargo_lock"], "guest Cargo lock", 2 * 1_048_576).decode("utf-8"))["package"]
    known = {(item["name"], item["version"], item.get("source")): item
             for item in tomllib.loads(read_bounded(evidence.workspace / "Cargo.lock", 2 * 1_048_576)[0].decode("utf-8"))["package"]}
    identities = set()
    for item in selected:
        identity = item["name"], item["version"], item.get("source")
        require(identity not in identities, "duplicate locked package identity")
        identities.add(identity)
        if identity == ("origin-wasm", "0.0.0", None):
            require(item == {"name": "origin-wasm", "version": "0.0.0", "dependencies": ["origin-lang"]}, "guest lock root")
        else:
            require(identity in known and item.get("checksum") == known[identity].get("checksum"), "offline pinned package identity/checksum")
    require(("origin-wasm", "0.0.0", None) in identities and ("origin-lang", version, None) in identities,
            "locked guest and current runtime")
    toolchain = value["toolchain"]
    object_fields(toolchain, ["rustc", "cargo", "rust_lld", "rustc_version_verbose", "sysroot", "target_libdir", "target_files"], "toolchain")
    sysroot = Path(toolchain["sysroot"]).resolve(strict=True)
    target = Path(toolchain["target_libdir"]).resolve(strict=True)
    require(target == sysroot / "lib/rustlib/wasm32-unknown-unknown/lib" and sysroot.is_dir(), "explicit Wasm sysroot target")
    host_lines = [line[6:] for line in toolchain["rustc_version_verbose"].splitlines() if line.startswith("host: ")]
    require(len(host_lines) == 1 and re.fullmatch(r"[A-Za-z0-9_-]+", host_lines[0]), "reported rustc host identity")
    suffix = ".exe" if (sysroot / "bin/rustc.exe").is_file() else ""
    for name, expected in [("rustc", sysroot / "bin" / ("rustc" + suffix)), ("cargo", sysroot / "bin" / ("cargo" + suffix)),
                           ("rust_lld", sysroot / "lib/rustlib" / host_lines[0] / "bin" / ("rust-lld" + suffix))]:
        require(evidence.file(toolchain[name], name, external=True) == expected, "explicit sysroot tool path")
    require(type(toolchain["target_files"]) is list and 1 <= len(toolchain["target_files"]) <= 1024, "target library inventory capacity")
    target_paths = [evidence.file(item, "target library", external=True) for item in toolchain["target_files"]]
    require(target_paths == sorted(set(target_paths)) == sorted(item.resolve(strict=True) for item in target.rglob("*") if item.is_file()),
            "complete current target library inventory")
    object_fields(value["node"], ["path", "sha256", "version"], "Node executable")
    evidence.file({key: value["node"][key] for key in ("path", "sha256")}, "Node executable", external=True)
    require(re.fullmatch(r"v[0-9]+\.[0-9]+\.[0-9]+", value["node"]["version"]) is not None, "retained Node version")
    require(value["environment"] == {"RUSTC": toolchain["rustc"]["path"], "RUSTFLAGS": RUSTFLAGS,
                                     "CARGO_INCREMENTAL": "0", "RUSTC_WRAPPER": "", "RUSTC_WORKSPACE_WRAPPER": ""},
            "exact guest build flags/disabled wrappers")
    command = [toolchain["cargo"]["path"], "build", "--offline", "--locked", "--manifest-path", str(manifest_path),
               "--target", "wasm32-unknown-unknown", "--target-dir", str(evidence.workspace / "target/wasm"), "--message-format=json"]
    if value["profile"] == "release":
        command.append("--release")
    require(value["command"] == command, "exact recorded guest build command")
    preparation = value["lock_preparation"]
    object_fields(preparation, ["command", "stdout", "stderr"], "offline lock preparation")
    require(preparation["command"] == [toolchain["cargo"]["path"], "generate-lockfile", "--offline", "--manifest-path", str(manifest_path)],
            "offline lock preparation command")
    for item in (preparation["stdout"], preparation["stderr"], value["cargo_stderr"]):
        evidence.file(item, "retained build log", maximum=32 * 1_048_576)
    messages = [json_bytes(line) for line in evidence.read(value["cargo_stdout"], "Cargo JSON log", 32 * 1_048_576).splitlines() if line.startswith(b"{")]
    require(messages and exact(messages[-1], {"reason": "build-finished", "success": True}), "actual Cargo terminal success")
    matching = [item for item in messages if item.get("reason") == "compiler-artifact" and item.get("target", {}).get("name") == "origin_wasm"]
    require(len(matching) == 1 and Path(matching[0]["manifest_path"]).resolve(strict=True) == manifest_path
            and matching[0]["target"]["crate_types"] == ["cdylib"]
            and any(filename.endswith(".wasm") for filename in matching[0]["filenames"]), "Cargo cdylib artifact/source correspondence")
    decimal(value["build_wall_ns"], "build interval")
    data = evidence.read(value["wasm"], "compiled Wasm")
    inventory = validate_guest(data, emitted["test_hooks"])
    require(exact(js_inventory(inventory), value["inventory"]), "independent binary/producer inventory agreement")
    evidence.builds[record["sha256"]] = (value, inventory)
    return value, inventory


def memory_observation(value, inventory=None):
    object_fields(value, ["initial_bytes", "peak_bytes", "max_bytes"], "observed memory")
    initial = decimal(value["initial_bytes"], "initial memory", MAX_MEMORY_BYTES, STACK_BYTES)
    peak = decimal(value["peak_bytes"], "observed memory high water", MAX_MEMORY_BYTES, initial)
    require(value["max_bytes"] == str(MAX_MEMORY_BYTES) and initial % PAGE_BYTES == peak % PAGE_BYTES == 0,
            "observed memory ceiling/pages")
    if inventory is not None:
        require(initial == inventory["memories"][0]["initial"] * PAGE_BYTES, "actual linked initial memory")


def clock_observation(value, normalized=None, completed=False):
    object_fields(value, ["kind", "calls", "first_ns", "last_ns"], "observed clock")
    require(type(value["kind"]) is str and value["kind"], "clock kind")
    if value["calls"] is None:
        require(not completed and value["first_ns"] is None and value["last_ns"] is None, "unavailable clock observation")
        return
    calls = decimal(value["calls"], "clock calls")
    if calls:
        first = decimal(value["first_ns"], "first clock")
        last = decimal(value["last_ns"], "last clock", minimum=first)
        if normalized is not None:
            require(calls == 2 and normalized["metrics"]["elapsed_ns"] == last - first,
                    "actual guest elapsed clock observations")
    else:
        require(value["first_ns"] is None and value["last_ns"] is None and normalized is None, "no fabricated clock readings")


def lifecycle_probes(value):
    require(type(value) is list and len(value) == 2, "lifecycle probe batches")
    before, after = value
    for batch in value:
        require(batch["type"] == "probes" and batch["generation"] == "1" and type(batch["identity"]) is str, "lifecycle owner")
    expected_before = [("abi", [], "1"), ("request_ptr", [], "0"), ("response_ptr", [], "0"),
                       ("response_len", [], "0"), ("run", [], "3"), ("request_begin", ["18874369"], "3"),
                       ("request_ptr", [], "0")]
    expected_after = [("request_begin", ["0"], "3"), ("run", [], "3"), ("request_ptr", [], "0")]
    for batch, expected in [(before, expected_before), (after, expected_after)]:
        require(exact(batch["values"], [{"name": name, "args": args, "result": result} for name, args, result in expected]),
                "actual wrong-state/capacity probe observations")
    require(after["second_run"] == "once-terminal or reentrant host invocation", "once-terminal adapter rejection")


def observation_evidence(evidence, record, build=None):
    value = evidence.json(record, "Node host observation", 2 * 1_048_576)
    object_fields(value, ["report_version", "generation", "worker_identity", "classification", "terminal", "reason", "phase",
                         "guest_status", "raw_result", "memory", "clock", "checkpoint", "process", "wasm", "request", "probes"],
                  "Node host observation")
    require(value["report_version"] == "origin.wasm-host-observation/1" and value["classification"] in ("production", "instrumented")
            and value["generation"] == "1" and re.fullmatch(r"[0-9a-f]{8}(?:-[0-9a-f]{4}){3}-[0-9a-f]{12}", value["worker_identity"]),
            "Node observation protocol/owner")
    require(value["terminal"] in ("completed", "unavailable", "rejected")
            and value["phase"] in ("instantiate", "request", "run", "checkpoint", "response", "done"), "Node terminal/phase")
    require(value["guest_status"] is None or value["guest_status"] in ("0", "1", "2", "3"), "guest run status")
    wasm_path = evidence.file(value["wasm"], "observed Wasm")
    evidence.file(value["request"], "observed request", maximum=REQUEST_BYTES + 1)
    inventory = None
    if build is not None:
        receipt, inventory = build
        require(value["classification"] == receipt["classification"]
                and value["wasm"]["sha256"] == receipt["wasm"]["sha256"]
                and wasm_path.stat().st_size == decimal(receipt["wasm"]["bytes"], "receipt Wasm bytes"), "observation exact built artifact")
    if value["memory"] is not None:
        memory_observation(value["memory"], inventory)
    checkpoint = value["checkpoint"]
    object_fields(checkpoint, ["observed", "calls"], "checkpoint observation")
    calls = decimal(checkpoint["calls"], "checkpoint calls")
    require(type(checkpoint["observed"]) is bool and checkpoint["observed"] == bool(calls)
            and (value["classification"] == "instrumented" or calls == 0), "test-only checkpoint import")
    process = value["process"]
    object_fields(process, ["timeout_ms", "stdout_bytes", "stderr_bytes", "termination", "worker_exit_code"], "Node process observation")
    decimal(process["timeout_ms"], "deadline", 120000, 1)
    require(decimal(process["stdout_bytes"], "stdout bytes") + decimal(process["stderr_bytes"], "stderr bytes") <= 131072,
            "bounded retained worker stdio")
    require(process["termination"] in ("normal", "timeout", "checkpoint", "worker_error", "output_capacity", "shutdown_timeout", "shutdown_output_capacity"),
            "supervisor termination vocabulary")
    if process["worker_exit_code"] is not None:
        decimal(process["worker_exit_code"], "worker exit", 2**31 - 1, -(2**31))
    normalized = raw = None
    if value["raw_result"] is not None:
        raw = evidence.json(value["raw_result"], "actual raw guest response", RESPONSE_BYTES)
        normalized = normalize_result(raw, evidence.workspace)
        require(str(["ok", "program_error", "configuration_error", "transport_error"].index(raw["status"])) == value["guest_status"],
                "raw guest status matches export")
    if value["terminal"] == "completed":
        require(value["guest_status"] in ("0", "1", "2") and raw is not None and value["phase"] == "done"
                and value["reason"] is None and value["memory"] is not None, "completed observation actual data")
    else:
        require(type(value["reason"]) is str and value["reason"] and len(value["reason"]) <= 1024, "truthful unavailable/rejected reason")
        if value["terminal"] == "rejected":
            require(value["guest_status"] is None and raw is None, "rejected admission has no phantom DTO")
        # Even forensic raw bytes cannot restore an unavailable final observation.
        normalized = None
    clock_observation(value["clock"], normalized, value["terminal"] == "completed")
    require(type(value["probes"]) is list and len(value["probes"]) <= 2, "bounded lifecycle probes")
    if value["probes"]:
        lifecycle_probes(value["probes"])
        require(all(batch["identity"] == value["worker_identity"] for batch in value["probes"]), "lifecycle Worker identity")
    return value, normalized, raw


def native_evidence(evidence, record, build, query):
    receipt = evidence.json(record, "native oracle receipt", 2 * 1_048_576)
    object_fields(receipt, ["schema_version", "entry", "executable", "profile", "compiler_sha256", "runtime_source_sha256",
                           "generated_source_sha256", "executable_sha256", "executable_bytes", "workspace_lock_sha256", "command"], "native receipt")
    native_entry, guest_entry = Path(receipt["entry"]).resolve(strict=True), Path(build["entry"]).resolve(strict=True)
    require(receipt["schema_version"] == "origin.native-build/0.1" and receipt["profile"] == "debug"
            and native_entry.is_relative_to(evidence.workspace) and native_entry.name == guest_entry.name
            and read_bounded(native_entry, 1_048_576)[0] == read_bounded(guest_entry, 1_048_576)[0]
            and receipt["compiler_sha256"] == build["compiler"]["sha256"]
            and receipt["runtime_source_sha256"] == build["runtime_source_sha256"]
            and receipt["workspace_lock_sha256"] == build["workspace_lock_sha256"], "native/Wasm source/runtime/profile identity")
    evidence.file({"path": receipt["executable"], "sha256": receipt["executable_sha256"], "bytes": str(receipt["executable_bytes"])}, "native oracle executable")
    folder = Path(record["path"]).resolve(strict=True).parent
    generated = read_bounded(folder / "build/src/main.rs", 32 * 1_048_576)[0]
    emission = json_bytes(read_bounded(folder / "emission.json", 96 * 1_048_576)[0])
    require(emission["schema_version"] == "origin.native/0.2" and emission["runtime_abi"] == "origin.native-runtime/2"
            and generated == emission["rust_source"].encode("utf-8")
            and hashlib.sha256(generated).hexdigest() == receipt["generated_source_sha256"], "native generated source hash")
    require(receipt["command"] == ["cargo", "build", "--offline", "--locked", "--manifest-path", str(folder / "build/Cargo.toml"),
                                    "--target-dir", str(evidence.workspace / "target/native"), "--message-format=json"], "native debug oracle build command")
    require(query["schema_version"] in ("origin.execution/0.17", "origin.diagnostics/0.17")
            and query["native"]["runtime_abi"] == "origin.native-runtime/2", "native query lineage/ABI")
    return receipt


def mutation_bytes(parent, recipe):
    """Reconstruct only the three fixed adversarial probes, without a producer."""
    inventory = validate_guest(parent)
    reader, changed = Reader(parent), False
    reader.take(8)
    output = [parent[:8]]
    def unsigned(number):
        result = bytearray()
        while True:
            byte, number = number & 127, number >> 7
            result.append(byte | (128 if number else 0))
            if not number:
                return bytes(result)
    while reader.remaining():
        section_start = reader.at
        identity, length = reader.byte(), reader.unsigned()
        base = reader.at
        section = Reader(reader.take(length))
        replacement = None
        if identity == 2 and recipe == "foreign_clock_import_v1":
            require(section.unsigned() == 1 and section.unsigned() == 11
                    and bytes(section.take(11)) == b"origin_host", "fixed foreign import mutation target")
            replacement = bytearray(parent[section_start:reader.at])
            start = base + section.at - 11 - section_start
            replacement[start:start + 11] = b"denied_host"
            changed = True
        if identity == 10 and recipe in ("run_unreachable_v1", "run_memory_ceiling_then_unreachable_v1"):
            target = next(item["index"] for item in inventory["exports"] if item["name"] == "origin_wasm_run") - len(inventory["imports"])
            count = section.unsigned()
            bodies = [unsigned(count)]
            for index in range(count):
                body_start = section.at
                size = section.unsigned()
                section.take(size)
                if index == target:
                    code = bytearray([0])
                    if recipe == "run_memory_ceiling_then_unreachable_v1":
                        # i32.const8192 is signed LEB80c000. Probe growth, size,
                        # failed extra page and one real imported clock before trap.
                        code += bytes([0x41, 0x80, 0xc0, 0, 0x3f, 0, 0x6b, 0x40, 0, 0x1a,
                                       0x3f, 0, 0x41, 0x80, 0xc0, 0, 0x47, 4, 0x40, 0, 0x0b,
                                       0x41, 1, 0x40, 0, 0x41, 0x7f, 0x47, 4, 0x40, 0, 0x0b, 0x10, 0, 0x1a])
                    code.append(0)
                    final_size = max(size, len(code) + 1)
                    bodies.append(unsigned(final_size) + code + b"\x01" * (final_size - len(code) - 1) + b"\x0b")
                    changed = True
                else:
                    bodies.append(bytes(section.data[body_start:section.at]))
            payload = b"".join(bodies)
            replacement = b"\x0a" + unsigned(len(payload)) + payload
        output.append(bytes(replacement) if replacement is not None else parent[section_start:reader.at])
    require(changed, "known adversarial recipe/target")
    return b"".join(output)


def mutation_evidence(evidence, record, name, observation):
    value = evidence.json(record, "adversarial mutation receipt", 1_048_576)
    object_fields(value, ["report_version", "classification", "recipe", "parent", "mutant"], "adversarial mutation")
    require(value["report_version"] == "origin.wasm-adversarial-mutation/1" and value["classification"] == "adversarial_binary_probe"
            and value["recipe"] == name, "explicit noncompiler adversarial classification")
    parent = evidence.read(value["parent"], "mutation parent")
    require(any(receipt[0]["wasm"]["sha256"] == value["parent"]["sha256"] for receipt in evidence.builds.values()), "probe derives from actual built guest")
    mutant = evidence.read(value["mutant"], "mutation binary")
    require(mutant == mutation_bytes(parent, name) and value["mutant"]["sha256"] == observation["wasm"]["sha256"],
            "exact independent adversarial binary reconstruction")
    if name == "run_memory_ceiling_then_unreachable_v1":
        require(observation["memory"]["peak_bytes"] == str(MAX_MEMORY_BYTES) and observation["clock"]["calls"] == "1"
                and observation["guest_status"] is None and observation["raw_result"] is None, "actual memory-ceiling checkpoint and trap")


def check_oracle(query, name):
    if name in ERRORS:
        require(query["schema_version"] == "origin.diagnostics/0.17" and len(query["diagnostics"]) == 1
                and query["diagnostics"][0]["code"] == ERRORS[name], "independent runtime error oracle: " + name)
    else:
        require(query["schema_version"] == "origin.execution/0.17" and query["output"] == ORACLES[name],
                "independent complete output oracle: " + name)


def coverage_query(query):
    require(query["schema_version"] == "origin.ir/0.2" and type(query["nodes"]) is list, "actual IR coverage query")
    operations, intrinsics = set(), set()
    for node in query["nodes"]:
        operation = node["operation"]
        operations.add(operation["kind"])
        if operation["kind"] == "call" and operation["target"]["kind"] == "intrinsic":
            intrinsics.add(operation["target"]["intrinsic"])
    require(operations <= OPERATIONS and intrinsics <= INTRINSICS, "closed current IR/intrinsic vocabulary")
    return operations, intrinsics


def browser_evidence(evidence, report, native_queries):
    bounded_tree(report)
    object_fields(report, ["report_version", "status", "source_manifest_sha256", "host_assets", "cases", "environment", "final",
                           "served_headers", "browser_binary", "launch_arguments", "loopback_origin"], "browser report")
    require(report["report_version"] == "origin.wasm-browser-observations/1" and report["status"] == "captured"
            and report["source_manifest_sha256"] == manifest_sha(evidence.source[0]), "actual current-source browser capture")
    assets = ("browser.html", "browser.css", "browser-main.mjs", "browser-worker.mjs", "browser-supervisor.mjs", "host.mjs", "binary.mjs")
    object_fields(report["host_assets"], assets, "browser host assets")
    for name in assets:
        retained = evidence.file(report["host_assets"][name], "served browser asset", maximum=2 * 1_048_576)
        require(read_bounded(retained, 2 * 1_048_576)[0] == read_bounded(evidence.workspace / "tools/wasm" / name, 2 * 1_048_576)[0],
                "browser served current host bytes")
    require(re.fullmatch(r"http://127\.0\.0\.1:[0-9]{1,5}", report["loopback_origin"]) is not None, "browser loopback origin")
    environment = report["environment"]
    object_fields(environment, ["user_agent", "platform", "language", "cross_origin_isolated", "secure_context", "origin", "clock_kind",
                                "wasm_supported", "worker_supported"], "actual browser environment")
    require(all(type(environment[key]) is str and environment[key] for key in ("user_agent", "platform", "language", "clock_kind"))
            and environment["origin"] == report["loopback_origin"] and environment["wasm_supported"] is True
            and environment["worker_supported"] is True and type(environment["cross_origin_isolated"]) is bool
            and type(environment["secure_context"]) is bool, "observed browser metadata/support")
    require(report["browser_binary"] == {"path": None, "sha256": None, "unavailable_reason": "browser control does not expose executable provenance"}
            and report["launch_arguments"] == {"value": None, "unavailable_reason": "browser control does not expose launch arguments"},
            "unavailable browser provenance disclosed")
    object_fields(report["served_headers"], ["content_security_policy", "cache_control"], "served headers")
    require(report["served_headers"] == {"content_security_policy": "default-src 'none'; script-src 'self' 'wasm-unsafe-eval'; worker-src 'self'; connect-src 'self'; style-src 'self'; img-src 'none'; object-src 'none'; base-uri 'none'; frame-ancestors 'none'; form-action 'none'", "cache_control": "no-store"},
            "declared confined browser CSP/cache policy")
    require(type(report["cases"]) is list and 1 <= len(report["cases"]) <= 256, "bounded actual browser cases")
    names, generations, available, unavailable = set(), set(), 0, 0
    for index, case in enumerate(report["cases"]):
        object_fields(case, ["name", "profile", "test_hooks", "clock_mode", "action", "timeout_ms", "wasm_url", "wasm_sha256",
                            "request_url", "request_sha256", "wasm", "request", "wasm_receipt", "response", "observation"], "browser case")
        require(type(case["name"]) is str and case["name"] not in names and type(case["test_hooks"]) is bool, "unique browser case")
        names.add(case["name"])
        receipt, inventory = build_evidence(evidence, case["wasm_receipt"])
        require(case["profile"] == receipt["profile"] and case["test_hooks"] == (receipt["classification"] == "instrumented")
                and case["wasm_sha256"] == receipt["wasm"]["sha256"] == case["wasm"]["sha256"]
                and case["request_sha256"] == case["request"]["sha256"], "browser exact build/request binding")
        evidence.file(case["wasm"], "browser Wasm")
        evidence.file(case["request"], "browser request", maximum=REQUEST_BYTES)
        require(case["wasm_url"] == f"case/{index}/program.wasm" and case["request_url"] == f"case/{index}/request.bin",
                "browser route inventory")
        require(case["clock_mode"] in ("monotonic", "above-safe-integer", "above-signed-integer", "wrong-number", "overflow", "backwards")
                and case["action"] in ("run", "throw-at-checkpoint", "terminate-at-checkpoint", "wait-at-checkpoint")
                and type(case["timeout_ms"]) is int and 50 <= case["timeout_ms"] <= 60000, "browser clock/action/deadline")
        observed = case["observation"]
        require(type(observed) is dict and observed.get("name") == case["name"] and observed.get("profile") == case["profile"], "actual browser observation")
        generation = decimal(observed["generation"], "browser generation", minimum=1)
        require(generation not in generations, "unique browser run ownership")
        generations.add(generation)
        require(observed["guest_status"] is None or observed["guest_status"] in ("0", "1", "2", "3"), "browser guest status")
        if observed.get("memory") is not None:
            memory_observation(observed["memory"], inventory)
        normalized = None
        if case["response"] is not None:
            raw = evidence.json(case["response"], "retained browser response", RESPONSE_BYTES)
            normalized = normalize_result(raw, evidence.workspace)
            require(observed["raw_sha256"] == case["response"]["sha256"] and observed["raw_bytes"] == case["response"]["bytes"]
                    and str(["ok", "program_error", "configuration_error", "transport_error"].index(raw["status"])) == observed["guest_status"],
                    "browser exact raw bytes/status")
        else:
            require(observed["raw_sha256"] is None and observed["raw_bytes"] is None, "no invented browser response")
        if observed["terminal"] == "completed":
            require(case["response"] is not None and observed["guest_status"] in ("0", "1", "2")
                    and observed["reason"] is None and observed["final_observation"] == ("not_started" if observed["guest_status"] == "2" else "available"),
                    "completed browser final-observation relationship")
            if normalized is not None:
                key = case["wasm_sha256"], case["request_sha256"]
                if key not in native_queries:
                    key = str(Path(receipt["entry"]).resolve(strict=True)), case["request_sha256"]
                require(key in native_queries and exact(semantic_query(normalized), semantic_query(native_queries[key])), "browser/native exact nonelapsed semantics")
                available += 1
                if case["clock_mode"] == "above-safe-integer":
                    require(observed["clock"]["first_ns"] == str(2**53 + 1), "browser exact clock above Number safe range")
                if case["clock_mode"] == "above-signed-integer":
                    require(observed["clock"]["first_ns"] == str(2**63 + 1), "browser exact unsigned clock bit pattern")
        else:
            require(observed["terminal"] in ("unavailable", "rejected", "host_failure", "terminated", "timeout", "cancelled")
                    and observed["final_observation"] == "unavailable" and type(observed["reason"]) is str and observed["reason"],
                    "browser unavailable terminal disclosure")
            normalized = None
            unavailable += 1
            if case["action"] == "terminate-at-checkpoint":
                require(observed["terminal"] == "terminated" and observed.get("checkpoint_observed") is True
                        and case["test_hooks"] and case["response"] is None, "actual checkpoint termination without fake cleanup")
            if case["action"] == "wait-at-checkpoint":
                require(observed["terminal"] == "cancelled" and observed.get("checkpoint_observed") is True
                        and case["test_hooks"] and case["response"] is None, "actual checkpoint parent cancellation without fake cleanup")
        if case["clock_mode"] in ("wrong-number", "overflow", "backwards") or case["action"] != "run":
            require(observed["final_observation"] == "unavailable" and case["response"] is None, "hostile browser clock/checkpoint unavailable")
        if observed["clock"] is not None:
            clock_observation(observed["clock"], normalized, observed["terminal"] == "completed")
        require(type(observed["ui_preview_truncated"]) is bool and observed["ui_preview_truncated"] ==
                (case["response"] is not None and decimal(case["response"]["bytes"], "browser response size") > 16384), "honest preview truncation")
    final = report["final"]
    object_fields(final, ["completed", "cases", "violations", "ui", "status"], "browser final capture")
    require(type(final["completed"]) is int and type(final["cases"]) is int and final["completed"] == final["cases"] == len(report["cases"])
            and final["status"] == "captured" and final["ui"] == {"preview_uses_text_content": True, "preview_bytes_limit": 16384,
                "workers_disposed_after_terminal": True} and type(final["violations"]) is list and len(final["violations"]) <= 32,
            "bounded completed browser report")
    for violation in final["violations"]:
        require(type(violation) is dict and {"directive", "blocked_uri"} <= set(violation)
                <= {"directive", "blocked_uri", "source_file", "line", "column", "disposition", "status_code", "sample"},
                "actual CSP violation fields")
        require(all(type(item) is (int if key in ("line", "column", "status_code") else str) for key, item in violation.items()),
                "actual CSP violation values")
    return {"attempts": len(names), "available": available, "unavailable": unavailable,
            "ui_evidence_scope": "retained host bytes and browser metadata; interactive DOM/control evidence is separate"}


def browser_control_evidence(evidence, value, report):
    object_fields(value, ["report_version", "browser_id", "browser_type", "tab_id", "url", "title", "screenshot", "dom", "capture_source",
                          "execution_trigger", "screenshot_mime"], "actual browser tool capture")
    require(value["report_version"] == "origin.browser-control-capture/1" and value["browser_type"] == "iab"
            and value["capture_source"] == "actual cua_repl browser APIs"
            and value["execution_trigger"] == "Run all cases button clicked through documented locator"
            and value["screenshot_mime"] == "image/jpeg", "actual tool capture lineage")
    require(type(value["browser_id"]) is str and value["browser_id"] and type(value["tab_id"]) is str and value["tab_id"]
            and re.fullmatch(re.escape(report["loopback_origin"]) + r"/s/[0-9a-f]{48}/", value["url"])
            and type(value["title"]) is str and value["title"], "observed browser tab/origin")
    screenshot = evidence.read(value["screenshot"], "actual browser screenshot", 10 * 1_048_576)
    require(screenshot[:3] == b"\xff\xd8\xff", "retained JPEG screenshot bytes")
    dom = evidence.read(value["dom"], "actual browser DOM capture", 2 * 1_048_576).decode("utf-8")
    require("Captured " + str(len(report["cases"])) + "/" + str(len(report["cases"])) in dom and "Run all cases" in dom,
            "actual completed browser DOM observation")
    return {"screenshot_sha256": value["screenshot"]["sha256"], "dom_sha256": value["dom"]["sha256"],
            "scope": "actual run button, completed DOM and screenshot; no keyboard/hostile-markup/cancel/stale interactive proof"}


def _audit_document(report, workspace=ROOT, artifact_root=None, browser_report=None, browser_control=None):
    bounded_tree(report)
    object_fields(report, ["report_version", "scope", "runtime_source_sha256", "source_manifest_sha256", "smoke_only", "native_oracle_profile", "public_samples", "instrumented_receipts",
                          "cases", "negative_cases", "coverage", "retained_files"], "Wasm client report")
    require(report["report_version"] == "origin.wasm-client/1" and report["scope"] ==
            "Actual offline compiled Wasm, one-shot Node Workers and bounded virtual storage; separately identified binary probes are not compiler-built programs; no disk durability or universal performance claim"
            and report["smoke_only"] is False and report["native_oracle_profile"] == "debug", "Wasm full-client version/scope/oracle policy")
    evidence = Evidence(workspace, artifact_root)
    evidence.source = source_manifest(evidence.workspace), runtime_manifest(evidence.workspace)
    require(report["runtime_source_sha256"] == manifest_sha(evidence.source[1])
            and report["source_manifest_sha256"] == manifest_sha(evidence.source[0]), "actual current runtime/source")
    inventory = json_bytes(read_bounded(evidence.workspace / "experiments/wasm/cases.json", 2 * 1_048_576)[0])
    require(type(inventory) is list and [item["name"] for item in inventory] == NAMES, "closed35-case inventory")
    require(type(report["cases"]) is list and len(report["cases"]) == 2 * len(NAMES), "both profiles for full current corpus")
    by_name = {item["name"]: item for item in inventory}
    seen, native_queries, operations, intrinsics = set(), {}, set(), set()
    for case in report["cases"]:
        object_fields(case, ["name", "profile", "classification", "receipt", "request", "observation", "native_query", "native_receipt",
                            "ir_query", "expected_output", "error", "expected_snapshot"], "Wasm conformance case")
        key = case["name"], case["profile"]
        require(key not in seen and case["name"] in by_name and case["profile"] in ("debug", "release")
                and case["classification"] == "production", "unique full-profile production case")
        seen.add(key)
        item = by_name[case["name"]]
        require(case["expected_output"] == item["expected_output"] == ORACLES.get(case["name"])
                and case["error"] == item["error"] == ERRORS.get(case["name"])
                and case["expected_snapshot"] == item["expected_snapshot"], "source inventory independent output/error oracles")
        build = build_evidence(evidence, case["receipt"])
        receipt, _ = build
        require(receipt["profile"] == case["profile"] and receipt["classification"] == "production"
                and Path(receipt["entry"]).resolve(strict=True) == (evidence.workspace / item["source"]).resolve(strict=True),
                "case source/profile artifact binding")
        request = evidence.json(case["request"], "case request", REQUEST_BYTES)
        require(exact(request, item["request"]), "actual case request exact fixture")
        if case["name"] == "smoke-large-snapshot":
            expected_file = {"path": "large.bin", "bytes_hex": (bytes(range(256)) * 128).hex()}
            require(request == {"schema_version": "origin.virtual-io/0.1", "directories": [], "files": [expected_file],
                               "read_root": None, "create_root": None, "policy": "explicit_authority"}
                    and item["expected_snapshot"] == {"schema_version": "origin.virtual-io-result/0.1", "boundary": "virtual_directories",
                          "durability": "memory_only", "directories": [], "files": [expected_file]}, "independent large raw snapshot oracle")
        observed, normalized, _ = observation_evidence(evidence, case["observation"], build)
        require(observed["terminal"] == "completed" and normalized is not None
                and observed["process"]["termination"] == "normal" and observed["process"]["worker_exit_code"] == "0"
                and observed["clock"]["kind"] == "node_hrtime_bigint" and observed["request"]["sha256"] == case["request"]["sha256"],
                "actual normal Node guest execution")
        check_oracle(normalized, case["name"])
        require(exact(normalized["virtual_io"], item["expected_snapshot"]), "complete acknowledged-byte snapshot oracle")
        native = evidence.json(case["native_query"], "native oracle query", RESPONSE_BYTES)
        native_evidence(evidence, case["native_receipt"], receipt, native)
        require(exact(semantic_query(normalized), semantic_query(native)), "native/Wasm exact output/error/IO/cost/frame equivalence")
        native_queries[(receipt["wasm"]["sha256"], case["request"]["sha256"])] = native
        native_queries[(str(Path(receipt["entry"]).resolve(strict=True)), case["request"]["sha256"])] = native
        ir = evidence.json(case["ir_query"], "case IR query")
        require(exact(ir, evidence.json(receipt["source_graph"], "build source graph")), "coverage query is built checked graph")
        used_operations, used_intrinsics = coverage_query(ir)
        operations |= used_operations
        intrinsics |= used_intrinsics
    require(seen == {(name, profile) for name in NAMES for profile in ("debug", "release")}, "complete case/profile inventory")
    coverage = report["coverage"]
    object_fields(coverage, ["operations", "intrinsics", "queries"], "IR coverage")
    require(operations == OPERATIONS and intrinsics == INTRINSICS and coverage["operations"] == sorted(operations)
            and coverage["intrinsics"] == sorted(intrinsics), "full28-operation/27-intrinsic corpus coverage")
    require(type(coverage["queries"]) is list and len(coverage["queries"]) == len(NAMES), "one IR graph per case")
    for query in coverage["queries"]:
        coverage_query(evidence.json(query, "coverage graph"))
    require(type(report["instrumented_receipts"]) is list and len(report["instrumented_receipts"]) == 1, "one separately built checkpoint guest")
    instrumented = build_evidence(evidence, report["instrumented_receipts"][0])
    require(instrumented[0]["classification"] == "instrumented" and instrumented[0]["profile"] == "debug"
            and Path(instrumented[0]["entry"]).resolve(strict=True) == evidence.workspace / "experiments/wasm/checkpoint.origin",
            "instrumented artifact identity")
    negative_expected = {name: ("completed", "2") for name in
                         ("empty-request", "invalid-utf8", "malformed", "data-injection", "duplicate", "future-version", "hex-newline", "numeric-root", "parent-traversal")}
    negative_expected.update({"oversized-request": ("rejected", None), "lifecycle": ("completed", "0"),
                              "clock-above_safe_integer": ("completed", "0"), "clock-above_signed_integer": ("completed", "0"),
                              "instrumented-completed": ("completed", "0"), "worker-timeout": ("unavailable", None)})
    negative_expected.update({"clock-" + name: ("unavailable", None) for name in ("number", "negative", "overflow", "throw", "backwards", "reenter")})
    negative_expected.update({name: ("unavailable", None) for name in ("throw_at_checkpoint", "terminate_at_checkpoint",
                              "run_unreachable_v1", "run_memory_ceiling_then_unreachable_v1", "foreign_clock_import_v1")})
    require(type(report["negative_cases"]) is list and len(report["negative_cases"]) == len(negative_expected), "closed adversarial observation inventory")
    negatives = set()
    for case in report["negative_cases"]:
        fields = ["name", "observation", "expected_terminal", "expected_status"]
        if case.get("name", "").endswith("_v1"):
            fields.append("mutation")
        object_fields(case, fields, "adversarial case")
        require(type(case["name"]) is str and case["name"] not in negatives and case["name"] in negative_expected, "unique adversarial case")
        negatives.add(case["name"])
        envelope = evidence.json(case["observation"], "adversarial observation")
        matching_build = next((build for build in evidence.builds.values() if build[0]["wasm"]["sha256"] == envelope["wasm"]["sha256"]), None)
        require(matching_build is not None or "mutation" in case, "negative observation bound to built artifact or explicit probe")
        observed, normalized, _ = observation_evidence(evidence, case["observation"], matching_build)
        require((case["expected_terminal"], case["expected_status"]) == negative_expected[case["name"]]
                and observed["terminal"] == case["expected_terminal"] and observed["guest_status"] == case["expected_status"],
                "actual adversarial terminal/status")
        if case["expected_status"] == "2":
            require(observed["clock"]["calls"] == "0", "configuration rejected before execution clock/effects")
        if case["name"].startswith("clock-above_"):
            check_oracle(normalized, "smoke")
            bound = 2**53 if "safe" in case["name"] else 2**63
            require(observed["clock"]["first_ns"] == str(bound + 1) and observed["clock"]["last_ns"] == str(bound + 2), "exact high unsigned BigInt clock")
        if case["name"] == "lifecycle":
            require(observed["probes"], "actual lifecycle probes required")
        if case["name"] in ("throw_at_checkpoint", "terminate_at_checkpoint"):
            require(observed["classification"] == "instrumented" and observed["checkpoint"]["observed"] is True
                    and observed["raw_result"] is None and observed["process"]["termination"] ==
                    ("checkpoint" if case["name"] == "terminate_at_checkpoint" else "normal"), "observed hard-stop checkpoint/no fake ledger")
        if "mutation" in case:
            mutation_evidence(evidence, case["mutation"], case["name"], observed)
        if case["name"] == "instrumented-completed":
            require(observed["classification"] == "instrumented" and observed["checkpoint"]["observed"] is True, "instrumented normal finish actually observed")
            check_oracle(normalized, "checkpoint")
            native_key = str(Path(instrumented[0]["entry"]).resolve(strict=True)), observed["request"]["sha256"]
            require(native_key in native_queries and exact(semantic_query(normalized), semantic_query(native_queries[native_key])),
                    "instrumented completed IO/cost/frame/snapshot/native equivalence")
        if case["name"] == "worker-timeout":
            require(observed["process"]["termination"] == "timeout" and observed["raw_result"] is None, "actual parent deadline/no fake ledger")
    require(negatives == set(negative_expected), "all required adversarial cases")
    require(type(report["retained_files"]) is list and len(report["retained_files"]) <= 4096, "bounded retained file index")
    for record in report["retained_files"]:
        evidence.file(record, "retained Wasm evidence")
    public_paths = [evidence.file(record, "public compiler sample") for record in report["public_samples"]]
    require(public_paths == sorted(set(public_paths)) == sorted((evidence.root / "wasm-demo/contracts").glob("*.json")),
            "exact complete public-only schema sample inventory")
    for record in report["public_samples"]:
        sample = evidence.json(record, "public sample")
        require(sample.get("schema_version") in ("origin.wasm/0.1", "origin.wasm-result/0.1", "origin.virtual-io/0.1",
                "origin.execution/0.17", "origin.diagnostics/0.17", "origin.native/0.2", "origin.ir/0.2"), "public sample family")
    browser = browser_evidence(evidence, browser_report, native_queries) if browser_report is not None else None
    if browser_report is not None:
        require(browser_control is not None, "actual browser control capture required with browser report")
        browser["control_capture"] = browser_control_evidence(evidence, browser_control, browser_report)
    evidence.unchanged()
    require(source_manifest(evidence.workspace) == evidence.source[0], "source changed during independent audit")
    return {"cases": len(seen), "negative_cases": len(negatives), "build_receipts": len(evidence.builds), "operations": len(operations),
            "intrinsics": len(intrinsics), "retained_files": len(evidence.files), "browser": browser}


def audit_document(report, workspace=ROOT, artifact_root=None, browser_report=None, browser_control=None):
    try:
        return _audit_document(report, workspace, artifact_root, browser_report, browser_control)
    except AuditError:
        raise
    except (KeyError, IndexError, TypeError, ValueError, AttributeError, OSError, UnicodeError, RecursionError, BinaryError) as error:
        raise AuditError("malformed or unavailable Wasm evidence: " + str(error)) from error


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("report", type=Path, nargs="?")
    parser.add_argument("--artifact-root", type=Path)
    parser.add_argument("--browser-report", type=Path)
    parser.add_argument("--browser-control", type=Path)
    args = parser.parse_args()
    configured = os.environ.get("ORIGIN_ARTIFACT_DIR")
    root = args.artifact_root or (Path(configured) if configured else None) or (args.report.resolve().parent.parent if args.report else ROOT / "artifacts")
    report = args.report or root / "wasm-demo/provenance.json"
    document = json_bytes(read_bounded(report, 96 * 1_048_576)[0])
    browser = json_bytes(read_bounded(args.browser_report, 96 * 1_048_576)[0]) if args.browser_report else None
    require(args.browser_report is not None or args.browser_control is None, "browser control requires browser report")
    control_path = args.browser_control or (args.browser_report.parent / "browser-control.json" if args.browser_report else None)
    control = json_bytes(read_bounded(control_path, 2 * 1_048_576)[0]) if control_path else None
    print("Wasm evidence:", json.dumps(audit_document(document, ROOT, root, browser, control), sort_keys=True))


if __name__ == "__main__":
    main()
