"""Provisional typed component contracts; static descriptors are never authority input.

JSON Schema checks shape only. Compiler/runtime and the independent auditor
enforce nominal identity, exact source, resolved types, effects and byte/work
bounds. Untagged Data is interpreted only against a compiled expected type.
"""
import copy
import json
from pathlib import Path

from wasm_schema import strings

ROOT = Path(__file__).resolve().parents[1]
UNSIGNED = r"^(?:0|[1-9][0-9]{0,19})(?![\s\S])"
ROLES = ["init", "update", "view"]
BRIDGE = ["admitted_nodes", "materialized_nodes", "encoded_nodes", "invocations", "input_value_work"]


def obj(properties):
    return {"type": "object", "required": list(properties), "additionalProperties": False, "properties": properties}


def uint():
    return {"type": "string", "pattern": UNSIGNED,
            "description": "Canonical unsigned decimal; exact range and relationships are compiler/runtime/auditor checks."}


def ref(name):
    return {"$ref": "#/$defs/" + name}


def nullable(value):
    return {"anyOf": [value, {"type": "null"}]}


def array(item, minimum=0, maximum=None):
    result = {"type": "array", "items": item, "minItems": minimum}
    if maximum is not None:
        result["maxItems"] = maximum
    return result


def document(name, body):
    return {"$schema": "https://json-schema.org/draft/2020-12/schema", "$id": "urn:origin:" + name + ":0.1",
            "title": "ORIGIN provisional " + name + " 0.1", **body}


def documents():
    text = {"type": "string"}
    fields = array(obj({"name": text, "type_id": uint()}))
    nominal = {"id": uint(), "declaration": uint(), "arguments": array(uint()), "runtime_name": text}
    types = [obj({"id": uint(), "kind": {"const": kind}}) for kind in ("int", "bool", "text", "unit")]
    types += [obj({"id": uint(), "kind": {"const": "list"}, "element": uint()}),
              obj({**nominal, "kind": {"const": "record"}, "fields": fields}),
              obj({**nominal, "kind": {"const": "enum"}, "variants": array(obj({"name": text, "fields": fields}))})]
    limits = obj({"descriptor_nodes": uint(), "descriptor_work": uint(), "source_bytes": uint(),
                  "request_bytes": {"const": "18874368"}, "response_bytes": {"const": "67108864"},
                  "stack_bytes": {"const": "16777216"}, "max_memory_bytes": {"const": "536870912"},
                  "value_depth": {"const": "64"}, "value_nodes": {"const": "262144"}})
    export = obj({"role": {"enum": ROLES}, "function": uint(), "symbol": text, "path": text,
                  "span": obj({"start": uint(), "end": uint()}), "parameters": array(uint(), 1, 3), "result": uint(),
                  "transitive_effects": {"type": "array", "items": {"type": "string"}, "maxItems": 0}})
    manifest = document("component-manifest", obj({
        "schema_version": {"const": "origin.component-manifest/0.1"},
        "host_abi": {"const": "origin.component-host/1"}, "runtime_abi": {"const": "origin.native-runtime/2"},
        "context": {"const": "project"}, "entry": text,
        "sources": array(obj({"path": text, "text": text, "read_only": {"type": "boolean"}}), 1),
        "models": obj({name: uint() for name in ("props", "state", "event", "view", "error")}),
        "types": array({"oneOf": types}, 1, 4096), "exports": array(export, 3, 3), "limits": limits,
    }))
    artifact = document("component", obj({
        "schema_version": {"const": "origin.component/0.1"}, "host_abi": {"const": "origin.component-host/1"},
        "runtime_abi": {"const": "origin.native-runtime/2"}, "target": {"enum": ["native", "wasm32-unknown-unknown"]},
        "test_hooks": {"const": False}, "rust_source": {"type": "string", "maxLength": 33_554_432},
        "manifest": {"$ref": "urn:origin:component-manifest:0.1"},
    }))
    # No JSON number occurs in Data. An Int and numeric-looking Text are
    # distinguished by the compiler-created descriptor, never by guessing.
    data = {"anyOf": [{"type": "null"}, {"type": "boolean"}, {"type": "string"},
                      {"type": "array", "items": ref("data")},
                      {"type": "object", "additionalProperties": ref("data")}],
            "description": "Expected-type Data only: Int decimal string/Bool/Text/Unit/List/record fields/enum{variant,fields}; no credentials or executable IDs."}
    invoke = document("component-invoke", {"type": "object", "properties": {
        "schema_version": {"const": "origin.component-invoke/0.1"}}, "oneOf": [obj({
            "schema_version": {"const": "origin.component-invoke/0.1"}, "role": {"const": role},
            "arguments": array(ref("data"), count, count),
        }) for role, count in zip(ROLES, (1, 3, 2))], "$defs": {"data": data}})
    execution = json.loads((ROOT / "docs/schemas/execution.schema.json").read_text(encoding="utf-8"))
    diagnostics = json.loads((ROOT / "docs/schemas/diagnostics.schema.json").read_text(encoding="utf-8"))
    if execution["$id"] != "urn:origin:execution:0.17" or diagnostics["$id"] != "urn:origin:diagnostics:0.17":
        raise ValueError("component shared contracts require an explicit migration")
    definitions = strings(execution["$defs"])
    definitions["diagnostic"] = strings(diagnostics["properties"]["diagnostics"]["items"])
    definitions["diagnostic"]["properties"]["code"]["pattern"] = r"^E[0-9]{4}(?![\s\S])"
    definitions.update(data=data, bridge=obj({name: uint() for name in BRIDGE}))
    definitions["bridge"]["properties"]["invocations"] = {"enum": ["0", "1"]}
    definitions["io_report"]["properties"]["scoped_boundary"] = {"const": "virtual_directories"}
    definitions["io_report"]["properties"]["policy"] = {"const": "explicit_authority"}
    zero_bridge = obj({name: {"const": "0"} for name in BRIDGE})
    empty = {"type": "null"}
    protocol_error = lambda kinds: obj({"kind": {"enum": kinds}, "message": {"type": "string", "maxLength": 512}})
    base = {
        "schema_version": {"const": "origin.component-result/0.1"},
        "runtime_abi": {"const": "origin.native-runtime/2"}, "host_abi": {"const": "origin.component-host/1"},
        "integer_encoding": {"const": "canonical_decimal_strings"}, "source_schema_version": empty,
        "role": {"enum": ROLES}, "status": {}, "stage": {}, "value": empty, "user_error": empty, "path": empty,
        "diagnostics": array(ref("diagnostic"), 0, 0), "error": empty,
        "metrics": ref("metrics"), "frames": ref("vm_stats"), "io": ref("io_report"), "bridge": ref("bridge"),
    }
    def branch(status, stage, **properties):
        result = copy.deepcopy(base)
        result.update(status={"const": status}, stage={"enum": stage} if isinstance(stage, list) else {"const": stage}, **properties)
        return obj(result)
    branches = [
        branch("ok", "result_encoding", value={"type": "object", "additionalProperties": ref("data")}),
        branch("component_error", "result_encoding", user_error=obj({"variant": text, "fields": {"type": "object", "additionalProperties": ref("data")}})),
        branch("invalid_request", "admission", role=empty, metrics=empty, frames=empty, io=empty, bridge=zero_bridge,
               error=protocol_error(["admission"])),
        branch("program_error", ["input_materialization", "invocation"], path=text,
               source_schema_version={"const": "origin.diagnostics/0.17"}, diagnostics=array(ref("diagnostic"), 1, 1)),
        branch("backend_error", "admission", role=empty, metrics=empty, frames=empty, io=empty, bridge=zero_bridge,
               error=protocol_error(["backend_invariant", "runtime_stack"])),
        branch("backend_error", ["input_materialization", "invocation", "result_encoding"],
               error=protocol_error(["backend_invariant", "result_capacity"])),
    ]
    result = document("component-result", {"type": "object", "properties": {
        "schema_version": {"const": "origin.component-result/0.1"}}, "oneOf": branches, "$defs": definitions,
        "description": "Complete observed role result only. Report publication failure/hard trap/clock failure/termination has no fabricated final ledger or component DTO; supervisor marks unavailable."})
    return {name + ".schema.json": value for name, value in [
        ("component", artifact), ("component-manifest", manifest), ("component-invoke", invoke), ("component-result", result)]}


if __name__ == "__main__":
    for name, value in documents().items():
        (ROOT / "docs/schemas" / name).write_text(json.dumps(value, indent=2) + "\n", encoding="utf-8", newline="\n")
