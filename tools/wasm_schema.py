"""Closed provisional Wasm source/result contracts; JSON structure is not authority."""
import copy
import json
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
UNSIGNED = r"^(?:0|[1-9][0-9]{0,19})(?![\s\S])"
SIGNED = r"^(?:0|-?[1-9][0-9]{0,18})(?![\s\S])"


def obj(properties):
    return {"type": "object", "required": list(properties), "additionalProperties": False,
            "properties": properties}


def decimal(signed=False):
    return {"type": "string", "pattern": SIGNED if signed else UNSIGNED,
            "description": "Canonical decimal; compiler/auditor also check exact signed/unsigned range and field bounds."}


def ref(name):
    return {"$ref": "#/$defs/" + name}


def strings(schema):
    result = copy.deepcopy(schema)
    if isinstance(result, dict):
        if result.get("type") == "integer":
            signed = result.get("minimum", -1) < 0
            lower, upper = result.pop("minimum", None), result.pop("maximum", None)
            result.update(decimal(signed))
            result["description"] += f" Source numeric bounds: {lower!r}..{upper!r}."
        for key, value in list(result.items()):
            if isinstance(value, (dict, list)):
                result[key] = strings(value)
    elif isinstance(result, list):
        result = [strings(value) for value in result]
    return result


def documents():
    artifact = obj({
        "schema_version": {"const": "origin.wasm/0.1"},
        "runtime_abi": {"const": "origin.native-runtime/2"},
        "host_abi": {"const": "origin.wasm-host/1"},
        "target": {"const": "wasm32-unknown-unknown"},
        "test_hooks": {"type": "boolean"},
        "rust_source": {"type": "string", "maxLength": 33_554_432},
        "limits": obj({"source_bytes": decimal(),
                       "request_bytes": {"const": "18874368"},
                       "response_bytes": {"const": "67108864"},
                       "stack_bytes": {"const": "16777216"},
                       "max_memory_bytes": {"const": "536870912"}}),
    })
    source = json.loads((ROOT / "docs/schemas/execution.schema.json").read_text(encoding="utf-8"))
    assert source["$id"] == "urn:origin:execution:0.17", "intentional source-contract migration required"
    definitions = strings(source["$defs"])
    definitions["io_report"]["properties"]["scoped_boundary"] = {"const": "virtual_directories"}
    diagnostic = obj({"severity": {"const": "error"}, "code": {"type": "string", "pattern": r"^E[0-9]{4}(?![\s\S])"},
                      "message": {"type": "string"}, "span": obj({"start": decimal(), "end": decimal()}),
                      "line": decimal(), "column": decimal(), "help": {"type": ["string", "null"]}})
    shared = {"io": ref("io_report"), "virtual_io": {"$ref": "urn:origin:virtual-io-result:0.1"},
              "metrics": ref("metrics")}
    success = obj({"output": {"type": "array", "items": {"type": "string"}}, **shared})
    failure = obj({"path": {"type": "string"}, "diagnostics": {"type": "array", "minItems": 1,
                   "maxItems": 1, "items": diagnostic}, **shared})
    frames = obj({"live_slot_limit": decimal(), "peak_slots": decimal()})
    common = {"schema_version": {"const": "origin.wasm-result/0.1"},
              "host_abi": {"const": "origin.wasm-host/1"},
              "runtime_abi": {"const": "origin.native-runtime/2"},
              "integer_encoding": {"const": "canonical_decimal_strings"}}
    branches = []
    for status, lineage, result in [("ok", "origin.execution/0.17", success),
                                    ("program_error", "origin.diagnostics/0.17", failure)]:
        branches.append(obj({**common, "status": {"const": status},
                             "source_schema_version": {"const": lineage}, "result": result,
                             "frames": frames, "error": {"type": "null"}}))
    for status, kind in [("configuration_error", "configuration"), ("transport_error", "response_capacity")]:
        branches.append(obj({**common, "status": {"const": status}, "source_schema_version": {"type": "null"},
                             "result": {"type": "null"}, "frames": {"type": "null"},
                             "error": obj({"kind": {"const": kind}, "message": {"type": "string", "maxLength": 512}})}))
    # Top-level properties retain the audit tool's explicit version lookup while
    # closed oneOf branches enforce all status/lineage/result combinations.
    result = {"type": "object", "properties": {"schema_version": common["schema_version"]},
              "oneOf": branches, "$defs": definitions}
    return {"wasm.schema.json": {"$schema": "https://json-schema.org/draft/2020-12/schema",
                                 "$id": "urn:origin:wasm:0.1", **artifact},
            "wasm-result.schema.json": {"$schema": "https://json-schema.org/draft/2020-12/schema",
                                        "$id": "urn:origin:wasm-result:0.1", **result}}


if __name__ == "__main__":
    for name, value in documents().items():
        (ROOT / "docs/schemas" / name).write_text(json.dumps(value, indent=2) + "\n", encoding="utf-8", newline="\n")
