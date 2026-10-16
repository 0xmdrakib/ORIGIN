"""Independent audit of provisional typed component contracts and retained evidence.

Never import the builder/JS host, execute receipt commands, or deserialize a
sidecar into executable authority. Typed IR and effects are compiler queries;
their source-bound consistency is checked here, not a new type/effect proof.
"""
import argparse
import copy
import hashlib
import json
import math
import os
from pathlib import Path
import re
import statistics
import tomllib

from audit_performance import AuditError, object_fields, require
from audit_value_representation import manifest_sha, package_version, runtime_manifest, source_manifest
from audit_wasm import (Evidence, clock_observation, decimal, exact, js_inventory,
                       memory_observation, read_bounded, schema_value)
from wasm_binary import validate_component_guest

ROOT = Path(__file__).resolve().parents[1]
ROLES = ("init", "update", "view")
MODELS = ("props", "state", "event", "view", "error")
REQUEST_BYTES, RESPONSE_BYTES = 18 * 1_048_576, 64 * 1_048_576
WORK_LIMIT, WEIGHT_LIMIT = 64 * 1_048_576, 4 * 1_048_576
NODE_LIMIT, WIRE_NODES, WIRE_DEPTH = 262_144, 786_448, 196
BRIDGE = ("admitted_nodes", "materialized_nodes", "encoded_nodes", "invocations", "input_value_work")
FIXED_LIMITS = {"request_bytes": str(REQUEST_BYTES), "response_bytes": str(RESPONSE_BYTES),
                "stack_bytes": "16777216", "max_memory_bytes": "536870912", "value_depth": "64", "value_nodes": str(NODE_LIMIT)}
RUSTFLAGS = "-C link-arg=--stack-first -C link-arg=-z -C link-arg=stack-size=16777216 -C link-arg=--max-memory=536870912"
EFFECTS = ("buffered_output", "file_read", "file_create", "authority_read", "authority_create", "authority_narrow", "resource_close", "resource_finish")
INTRINSIC_EFFECT = {"print": "buffered_output", **dict.fromkeys(("io_read", "fs_read_text", "fs_open_read", "fs_read_line"), "file_read"),
                    **dict.fromkeys(("io_write_new", "fs_write_text_new", "fs_open_write", "fs_write_text"), "file_create"),
                    "fs_read_root": "authority_read", "fs_create_root": "authority_create", "fs_read_scope": "authority_narrow",
                    "fs_create_scope": "authority_narrow", "fs_finish_write": "resource_finish"}


def text(value, label):
    require(type(value) is str, label + " string")
    try:
        return value.encode("utf-8", errors="strict")
    except UnicodeError as error:
        raise AuditError(label + " Unicode scalar encoding") from error


def json_bytes(raw, *, wire=False):
    """Strict duplicate/nonfinite/Unicode and finite tree checks after bounded read.

    The runtime bounds during decoding. This independent Python audit uses a
    bounded byte input plus a post-parse tree guard; it is not a process sandbox.
    """
    def pairs(items):
        result = {}
        for key, value in items:
            require(key not in result, "duplicate component JSON field")
            result[key] = value
        return result
    def invalid(value):
        raise AuditError("nonfinite component JSON: " + value)
    try:
        value = json.loads(raw, object_pairs_hook=pairs, parse_constant=invalid)
    except (ValueError, UnicodeError, RecursionError) as error:
        raise AuditError("invalid bounded component JSON") from error
    pending, nodes = [(value, 0)], 0
    while pending:
        item, depth = pending.pop()
        nodes += 1
        require(nodes <= (WIRE_NODES if wire else 2_097_152) and depth <= (WIRE_DEPTH if wire else 220), "component JSON tree capacity")
        if type(item) is str:
            encoded = text(item, "JSON text")
            if wire:
                require(len(encoded) <= 1_048_576, "wire Text byte capacity")
        elif type(item) is list:
            if wire:
                require(len(item) <= 65_536, "wire array capacity")
            pending.extend((child, depth + 1) for child in item)
        elif type(item) is dict:
            for key, child in item.items():
                encoded = text(key, "JSON field")
                require(not wire or len(encoded) <= 256, "wire field byte capacity")
                pending.append((child, depth + 1))
        elif item is not None and type(item) is not bool:
            require(not wire and type(item) in (int, float), "component Data forbids JSON numbers")
            require(type(item) is not float or math.isfinite(item), "component evidence finite numbers")
    return value


def descriptor_id(value, rows, label):
    return decimal(value, label, len(rows) - 1)


def manifest_shape(manifest):
    object_fields(manifest, ["schema_version", "host_abi", "runtime_abi", "context", "entry", "sources", "models", "types", "exports", "limits"], "component manifest")
    require(manifest["schema_version"] == "origin.component-manifest/0.1" and manifest["host_abi"] == "origin.component-host/1"
            and manifest["runtime_abi"] == "origin.native-runtime/2" and manifest["context"] == "project", "component manifest lineage")
    text(manifest["entry"], "manifest entry")
    limits = manifest["limits"]
    object_fields(limits, ["descriptor_nodes", "descriptor_work", "source_bytes", *FIXED_LIMITS], "component limits")
    for key, maximum in (("descriptor_nodes", 4096), ("descriptor_work", 65_536), ("source_bytes", 33_554_432)):
        decimal(limits[key], key, maximum)
    require({key: limits[key] for key in FIXED_LIMITS} == FIXED_LIMITS, "fixed component ceilings")
    require(type(manifest["sources"]) is list and 1 <= len(manifest["sources"]) <= 64, "component source inventory capacity")
    paths = set()
    for source in manifest["sources"]:
        object_fields(source, ["path", "text", "read_only"], "component source snapshot")
        text(source["path"], "source path")
        require(source["path"] not in paths and type(source["read_only"]) is bool, "unique component source paths")
        paths.add(source["path"])
        text(source["text"], "source text")
    require(manifest["entry"] in paths, "component entry source")
    rows = manifest["types"]
    require(type(rows) is list and 1 <= len(rows) <= int(limits["descriptor_nodes"]), "bounded descriptor rows")
    for index, row in enumerate(rows):
        require(type(row) is dict and row.get("id") == str(index), "sequential descriptor identity")
        kind = row.get("kind")
        names = ["id", "kind"]
        if kind == "list":
            names += ["element"]
            descriptor_id(row.get("element"), rows, "list element")
        elif kind in ("record", "enum"):
            names += ["declaration", "arguments", "runtime_name", "fields" if kind == "record" else "variants"]
            decimal(row.get("declaration"), "nominal declaration", 262_143)
            text(row.get("runtime_name"), "runtime name")
            require(type(row.get("arguments")) is list and len(row["arguments"]) <= 4096, "concrete generic arguments")
            for argument in row["arguments"]:
                descriptor_id(argument, rows, "concrete generic argument")
            groups = [row.get("fields")] if kind == "record" else []
            if kind == "enum":
                require(type(row.get("variants")) is list, "enum variants")
                variants = set()
                for variant in row["variants"]:
                    object_fields(variant, ["name", "fields"], "enum variant")
                    text(variant["name"], "variant name")
                    require(variant["name"] not in variants, "unique enum variants")
                    variants.add(variant["name"])
                    groups.append(variant["fields"])
            for fields in groups:
                require(type(fields) is list, "nominal fields")
                seen = set()
                for field in fields:
                    object_fields(field, ["name", "type_id"], "data field")
                    require(len(text(field["name"], "field name")) <= 256 and re.fullmatch(r"[A-Za-z_][A-Za-z0-9_]*", field["name"]), "checked source field identifier")
                    require(field["name"] not in seen, "unique nominal fields")
                    seen.add(field["name"])
                    descriptor_id(field["type_id"], rows, "field type")
        else:
            require(kind in ("int", "bool", "text", "unit"), "data-only descriptor kind")
        object_fields(row, names, "component descriptor")
    object_fields(manifest["models"], MODELS, "component models")
    for name, kind in zip(MODELS, ("record", "record", "enum", "record", "enum")):
        require(rows[descriptor_id(manifest["models"][name], rows, name)]["kind"] == kind, "nominal component model kind")
    require(type(manifest["exports"]) is list and len(manifest["exports"]) == 3, "three fixed role exports")
    for role, export, arity in zip(ROLES, manifest["exports"], (1, 3, 2)):
        object_fields(export, ["role", "function", "symbol", "path", "span", "parameters", "result", "transitive_effects"], "component export")
        require(export["role"] == role and export["transitive_effects"] == [], "fixed ordered effect-free roles")
        for name in ("symbol", "path"):
            text(export[name], "export " + name)
        decimal(export["function"], "role function", 524_287)
        object_fields(export["span"], ["start", "end"], "role span")
        start = decimal(export["span"]["start"], "role span start")
        decimal(export["span"]["end"], "role span end", minimum=start)
        require(type(export["parameters"]) is list and len(export["parameters"]) == arity, "fixed role arity")
        for reference in [*export["parameters"], export["result"]]:
            descriptor_id(reference, rows, "role type")
    return rows


class TypeKeys:
    """Intern identities so nested generic diamonds are not expanded as trees."""
    def __init__(self, ir):
        self.ir, self.keys, self.interned, self.work = ir, [], {}, 0

    def intern(self, key):
        self.work += 1
        require(self.work <= 1_048_576 and len(self.keys) <= 65_536, "independent type derivation capacity")
        if key not in self.interned:
            self.interned[key] = len(self.keys)
            self.keys.append(key)
        return self.interned[key]

    def resolve(self, index, env=None, depth=0):
        require(type(index) is int and 0 <= index < len(self.ir["types"]) and depth <= 64, "IR concrete type reference/depth")
        self.work += 1
        require(self.work <= 1_048_576, "independent type resolution work capacity")
        row = self.ir["types"][index]
        kind = row["kind"]
        if kind in ("int", "bool", "text", "unit"):
            return self.intern((kind,))
        if kind == "parameter":
            require(row["parameter"] in (env or {}), "no unbound component parameter")
            return env[row["parameter"]]
        if kind == "list":
            return self.intern((kind, self.resolve(row["element"], env, depth + 1)))
        require(kind == "nominal", "component excludes Fn/unknown types")
        index = row["declaration"]
        require(type(index) is int and 0 <= index < len(self.ir["declarations"]), "IR nominal declaration")
        declaration = self.ir["declarations"][index]
        require(declaration["kind"] in ("record", "enum"), "component excludes opaque/resource types")
        require(len(row["arguments"]) == len(declaration["parameters"]), "IR concrete generic arity")
        return self.intern((kind, index, tuple(self.resolve(arg, env, depth + 1) for arg in row["arguments"])))


def audit_effects(ir, effects, exports):
    require(effects.get("schema_version") == "origin.effects/0.8" and effects.get("context") == "project", "effect query lineage")
    require(effects["sources"] == {s["path"]: s["text"] for s in ir["sources"]}
            and effects["effect_universe"] == list(EFFECTS), "effect query exact snapshots/universe")
    nodes = {node["id"]: node for node in effects["nodes"]}
    require(len(nodes) == len(effects["nodes"]) and len(nodes) <= 524_288, "unique bounded effect nodes")
    targets = set(effects["function_value_targets"])
    require(targets <= nodes.keys(), "effect function value targets")
    ir_targets = {f["symbol"] for f in ir["functions"] if f["kind"] == "closure"}
    for node in ir["nodes"]:
        operation = node["operation"]
        if operation["kind"] == "function_reference":
            ir_targets.add(ir["functions"][operation["function"]]["symbol"])
    require(ir_targets == targets, "IR-derived complete address-taken/closure target union")
    hub = object()
    edges, direct = {hub: targets}, {hub: set()}
    for symbol, node in nodes.items():
        require(set(node["direct"]) <= set(EFFECTS) and set(node["transitive"]) <= set(EFFECTS), "closed effect vocabulary")
        sites = {site["effect"] for site in node["sites"]}
        require(sites == set(node["direct"]), "effect sites/direct agreement")
        called = {call["target"] for call in node["calls"]}
        require(called <= nodes.keys(), "resolved effect calls")
        edges[symbol] = called | ({hub} if node["indirect_calls"] else set())
        direct[symbol] = sites
    # Recompute closure from exposed edges; query construction remains shared
    # compiler analysis. A reverse worklist bounds cycles and indirect calls.
    callers = {symbol: set() for symbol in edges}
    for symbol, callees in edges.items():
        for callee in callees:
            callers[callee].add(symbol)
    masks, pending = {symbol: set(value) for symbol, value in direct.items()}, list(edges)
    queued = set(pending)
    while pending:
        symbol = pending.pop()
        queued.discard(symbol)
        for caller in callers[symbol]:
            changed = masks[symbol] - masks[caller]
            if changed:
                masks[caller].update(changed)
                if caller not in queued:
                    pending.append(caller)
                    queued.add(caller)
    for symbol, node in nodes.items():
        require(set(node["transitive"]) == masks[symbol], "recomputed transitive host effects")
    for function in ir["functions"]:
        symbol = function["symbol"]
        if function["kind"] != "script":
            require(symbol in nodes, "IR function has source-bound effect node")
        elif symbol not in nodes:
            continue
        for raw in ir["nodes"][function["nodes"]["start"]:function["nodes"]["end"]]:
            op = raw["operation"]
            if op["kind"] == "call":
                target = op["target"]
                if target["kind"] == "function":
                    require(ir["functions"][target["function"]]["symbol"] in edges[symbol], "IR direct call represented in effects")
                elif target["kind"] == "intrinsic" and target["intrinsic"] in INTRINSIC_EFFECT:
                    require(INTRINSIC_EFFECT[target["intrinsic"]] in direct[symbol], "IR host intrinsic represented in effects")
                elif target["kind"] == "intrinsic" and target["intrinsic"] in ("list_map", "list_filter", "list_fold"):
                    require(nodes[symbol]["indirect_calls"], "IR native callback represented in conservative effects")
                elif target["kind"] == "slot":
                    require(nodes[symbol]["indirect_calls"], "IR value call represented in effects")
            elif op["kind"] == "using":
                require("resource_close" in direct[symbol], "IR resource cleanup represented in effects")
    for export in exports:
        require(export["symbol"] in masks and not masks[export["symbol"]], "component role reaches no supported host effect")


def audit_manifest(manifest, ir, effects=None):
    rows = manifest_shape(manifest)
    require(ir.get("schema_version") == "origin.ir/0.2" and ir.get("context") == "project", "typed component IR lineage")
    require(manifest["sources"] == ir["sources"] and manifest["entry"] == ir["sources"][ir["entry"]]["path"], "manifest exact checked IR snapshots")
    require(ir["nodes"][ir["functions"][ir["script"]]["body"]]["operation"].get("statements") == [], "declarations-only component script")
    keys, ids, visiting = TypeKeys(ir), {}, set()
    def identity(index, depth=0):
        require(depth <= 64, "descriptor argument identity depth")
        if index in ids:
            return ids[index]
        require(index not in visiting, "acyclic descriptor type arguments/list identity")
        visiting.add(index)
        row, kind = rows[index], rows[index]["kind"]
        if kind in ("int", "bool", "text", "unit"):
            key = (kind,)
        elif kind == "list":
            key = (kind, identity(int(row["element"]), depth + 1))
        else:
            declaration = decimal(row["declaration"], "descriptor declaration", len(ir["declarations"]) - 1)
            require(ir["declarations"][declaration]["kind"] == kind, "descriptor declaration kind")
            key = ("nominal", declaration, tuple(identity(int(arg), depth + 1) for arg in row["arguments"]))
        visiting.remove(index)
        ids[index] = keys.intern(key)
        return ids[index]
    for index in range(len(rows)):
        identity(index)
    require(len(set(ids.values())) == len(rows), "unique canonical concrete descriptor identities")
    for index, row in enumerate(rows):
        if row["kind"] not in ("record", "enum"):
            continue
        declaration = ir["declarations"][int(row["declaration"])]
        require(row["runtime_name"] == declaration["runtime_name"] and len(row["arguments"]) == len(declaration["parameters"]), "exact nominal runtime identity/arity")
        env = dict(zip(declaration["parameters"], [ids[int(arg)] for arg in row["arguments"]]))
        def fields(indices):
            expected = []
            for field_index in indices:
                field = ir["fields"][field_index]
                expected.append((field["name"], keys.resolve(field["ty"], env)))
            return expected
        def actual(fields_):
            return [(field["name"], ids[int(field["type_id"])]) for field in fields_]
        if row["kind"] == "record":
            require(actual(row["fields"]) == fields(declaration["fields"]), "IR-derived concrete record fields")
        else:
            expected = [(ir["variants"][v]["name"], fields(ir["variants"][v]["fields"])) for v in declaration["variants"]]
            require([(v["name"], actual(v["fields"])) for v in row["variants"]] == expected, "IR-derived all concrete enum variants")
    result_source = next((s for s in ir["sources"] if s["path"] == "std:result"), None)
    require(result_source is not None and result_source["read_only"] is True, "sealed canonical Result source")
    name_match = re.search(rb"\benum\s+(Result)\s*<", text(result_source["text"], "Result source"))
    require(name_match is not None, "canonical Result declaration token")
    canonical = "std:result#s" + str(name_match.start(1))
    model = {name: ids[int(manifest["models"][name])] for name in MODELS}
    expected_parameters = ([model["props"]], [model["props"], model["state"], model["event"]], [model["props"], model["state"]])
    for export, role, params in zip(manifest["exports"], ROLES, expected_parameters):
        selected = [(i, f) for i, f in enumerate(ir["functions"]) if f["kind"] == "named" and f["location"]["source"] == ir["entry"] and f["name"] == role]
        require(len(selected) == 1, "exact ordinary root role selection")
        index, function = selected[0]
        require(not function["generic_parameters"] and not function["captures"] and not function["entry_only"] and not function["resource_finalizer"], "ordinary monomorphic component role")
        location = function["location"]
        require(export["function"] == str(index) and export["symbol"] == function["symbol"]
                and export["path"] == ir["sources"][location["source"]]["path"]
                and export["span"] == {key: str(value) for key, value in location["span"].items()}, "exact role source identity")
        signature = ir["types"][function["signature"]]
        require(signature["kind"] == "function", "role function signature")
        require([keys.resolve(p) for p in signature["parameters"]] == params == [ids[int(p)] for p in export["parameters"]], "role concrete parameter identity")
        result_id = ids[int(export["result"])]
        require(keys.resolve(signature["result"]) == result_id, "role concrete Result identity")
        outer = keys.keys[result_id]
        require(outer[0] == "nominal" and ir["declarations"][outer[1]]["symbol"] == canonical and len(outer[2]) == 2, "canonical standard Result by declaration identity")
        require(outer[2] == (model["view" if role == "view" else "state"], model["error"]), "role Result model consistency")
    # All rows must be justified by a role/model, including generic phantom args.
    reached, pending = set(), [int(v) for v in manifest["models"].values()]
    pending += [int(v) for e in manifest["exports"] for v in [*e["parameters"], e["result"]]]
    while pending:
        index = pending.pop()
        if index in reached:
            continue
        reached.add(index)
        row = rows[index]
        pending += [int(v) for v in row.get("arguments", [])]
        if row["kind"] == "list":
            pending.append(int(row["element"]))
        groups = [row["fields"]] if row["kind"] == "record" else [v["fields"] for v in row.get("variants", [])]
        pending += [int(f["type_id"]) for fields_ in groups for f in fields_]
    require(len(reached) == len(rows), "no unexplained descriptor rows")
    if effects is not None:
        audit_effects(ir, effects, manifest["exports"])
    return manifest


def typed_data(manifest, type_id, value, *, budget=None, depth=0, _constructors=None):
    """Return exact logical node/weight/construction work in canonical field order.

    The postorder constructor list also permits prefix simulation of the shared
    Core's finite work limit. These are logical observations, not physical bytes.
    """
    rows = manifest["types"]
    own_constructors = _constructors is None
    if own_constructors:
        _constructors = []
    if budget is None:
        budget = [0]
    budget[0] += 1
    require(budget[0] <= NODE_LIMIT and depth <= 64, "typed value node/depth capacity")
    row = rows[descriptor_id(type_id, rows, "expected data type")]
    kind = row["kind"]
    require(depth < 64 or kind in ("int", "bool", "text", "unit"), "typed composite nesting capacity")
    children, weight = [], 32
    if kind == "int":
        decimal(value, "Int64 data", 2**63 - 1, -(2**63))
    elif kind == "bool":
        require(type(value) is bool, "Bool data")
    elif kind == "unit":
        require(value is None, "Unit data")
    elif kind == "text":
        encoded = text(value, "Text data")
        require(len(encoded) <= 1_048_576, "Text byte capacity")
        weight += len(encoded)
    elif kind == "list":
        require(type(value) is list and len(value) <= 65_536, "List data/capacity")
        children = [typed_data(manifest, row["element"], v, budget=budget, depth=depth + 1, _constructors=_constructors) for v in value]
        weight += sum(child["weight"] for child in children)
    else:
        fields, values = row.get("fields"), value
        weight += len(text(row["runtime_name"], "nominal runtime name"))
        if kind == "enum":
            object_fields(value, ["variant", "fields"], "Enum data")
            name = value["variant"]
            text(name, "enum variant")
            variant = next((v for v in row["variants"] if v["name"] == name), None)
            require(variant is not None, "known data variant")
            fields, values = variant["fields"], value["fields"]
            weight += len(name.encode("utf-8"))
        object_fields(values, [f["name"] for f in fields], "exact nominal fields")
        for field in sorted(fields, key=lambda f: f["name"]):
            child = typed_data(manifest, field["type_id"], values[field["name"]], budget=budget, depth=depth + 1, _constructors=_constructors)
            children.append(child)
            weight += len(field["name"].encode("utf-8")) + child["weight"]
    require(weight <= WEIGHT_LIMIT, "typed value logical weight capacity")
    cost = 0 if kind == "unit" else weight
    _constructors.append(cost)
    return {"nodes": 1 + sum(c["nodes"] for c in children), "weight": weight,
            "work": cost + sum(c["work"] for c in children), "constructors": _constructors if own_constructors else []}


def audit_invoke(manifest, request):
    manifest_shape(manifest)
    object_fields(request, ["schema_version", "role", "arguments"], "component invoke")
    require(request["schema_version"] == "origin.component-invoke/0.1" and request["role"] in ROLES, "fixed component invoke role/version")
    export = manifest["exports"][ROLES.index(request["role"])]
    require(type(request["arguments"]) is list and len(request["arguments"]) == len(export["parameters"]), "typed invoke arity")
    budget = [0]
    values = [typed_data(manifest, p, value, budget=budget) for p, value in zip(export["parameters"], request["arguments"])]
    constructors = [cost for value in values for cost in value["constructors"]]
    consumed, materialized = 0, 0
    for cost in constructors:
        if consumed + cost > WORK_LIMIT:
            break
        consumed += cost
        materialized += 1
    return {"role": request["role"], "admitted_nodes": budget[0], "materialized_nodes": materialized,
            "input_value_work": consumed, "materialization_complete": materialized == len(constructors)}


def all_integer_strings(value):
    pending = [value]
    while pending:
        item = pending.pop()
        if type(item) is dict:
            pending.extend(item.values())
        elif type(item) is list:
            pending.extend(item)
        else:
            require(item is None or type(item) in (str, bool), "component observations forbid JSON numbers")
            if type(item) is str:
                text(item, "component observation text")


def audit_result(manifest, request, result, guest_status=None, workspace=ROOT):
    object_fields(result, ["schema_version", "runtime_abi", "host_abi", "integer_encoding", "source_schema_version", "role", "status", "stage",
                           "value", "user_error", "path", "diagnostics", "error", "metrics", "frames", "io", "bridge"], "component result")
    require(result["schema_version"] == "origin.component-result/0.1" and result["runtime_abi"] == "origin.native-runtime/2"
            and result["host_abi"] == "origin.component-host/1" and result["integer_encoding"] == "canonical_decimal_strings", "component result lineage")
    all_integer_strings(result)
    object_fields(result["bridge"], BRIDGE, "entry bridge")
    bridge = {key: decimal(result["bridge"][key], key, 1 if key == "invocations" else WORK_LIMIT if key == "input_value_work" else NODE_LIMIT) for key in BRIDGE}
    status, stage = result["status"], result["stage"]
    require(status in ("ok", "component_error", "invalid_request", "program_error", "backend_error")
            and stage in ("admission", "input_materialization", "invocation", "result_encoding"), "component status/stage")
    if guest_status is not None:
        require(str(guest_status) == {"ok": "0", "component_error": "1", "invalid_request": "2", "program_error": "1", "backend_error": "3"}[status], "component guest status pairing")
    empty = (result["value"] is None and result["user_error"] is None and result["path"] is None and result["diagnostics"] == [] and result["source_schema_version"] is None)
    if status in ("invalid_request", "backend_error"):
        object_fields(result["error"], ["kind", "message"], "component boundary error")
        require(len(text(result["error"]["message"], "error message").decode("utf-8")) <= 512, "bounded boundary error message")
        require(result["error"]["kind"] in (("admission",) if status == "invalid_request" else ("backend_invariant", "result_capacity", "runtime_stack")), "closed component boundary error kind")
        require(empty, "boundary error has no invented source value/diagnostic")
    else:
        require(result["error"] is None, "no protocol error for typed/source result")
    if stage == "admission":
        require(status in ("invalid_request", "backend_error") and result["role"] is None
                and result["metrics"] is None and result["frames"] is None and result["io"] is None and not any(bridge.values()), "no fabricated pre-Core observations")
        if status == "backend_error":
            require(result["error"]["kind"] in ("runtime_stack", "backend_invariant"), "pre-Core backend vocabulary")
        elif request is not None:
            rejected = False
            try:
                audit_invoke(manifest, request)
            except AuditError:
                rejected = True
            require(rejected, "valid typed request must not be reported as admission failure")
        return copy.deepcopy(result)
    require(status != "invalid_request" and result["role"] in ROLES, "actual entered role")
    admitted = audit_invoke(manifest, request)
    require(result["role"] == admitted["role"] and bridge["admitted_nodes"] == admitted["admitted_nodes"]
            and bridge["materialized_nodes"] == admitted["materialized_nodes"] and bridge["input_value_work"] == admitted["input_value_work"], "independent accepted-node/materialization/work observations")
    if not admitted["materialization_complete"]:
        require(stage == "input_materialization" and status == "program_error", "finite materialization failure status")
    else:
        require(stage in ("invocation", "result_encoding"), "complete materialization precedes named invocation")
    folder = Path(workspace) / "docs/schemas"
    execution = json_bytes(read_bounded(folder / "execution.schema.json", 1_048_576)[0])
    diagnostics = json_bytes(read_bounded(folder / "diagnostics.schema.json", 1_048_576)[0])
    schemas = {execution["$id"]: execution, diagnostics["$id"]: diagnostics}
    metrics = schema_value(result["metrics"], execution["$defs"]["metrics"], execution, schemas)
    frames = schema_value(result["frames"], execution["$defs"]["vm_stats"], execution, schemas)
    io = schema_value(result["io"], execution["$defs"]["io_report"], execution, schemas)
    require(metrics["steps"] <= 10_000 and bridge["input_value_work"] <= metrics["value_work"] <= WORK_LIMIT
            and metrics["peak_depth"] <= 96 and bridge["invocations"] == int(metrics["named_calls"] > 0), "actual Core/bridge limits")
    require(frames["live_slot_limit"] == 65_536 and frames["peak_slots"] <= 65_536, "actual frame limits")
    require(io["scoped_boundary"] == "virtual_directories" and io["policy"] == "explicit_authority", "fresh deny-all memory host")
    def no_effects(value):
        if type(value) is dict:
            for key, child in value.items():
                if key not in ("policy", "scoped_boundary"):
                    no_effects(child)
        elif type(value) is list:
            require(value == [], "no component host effect events")
        else:
            require(value is None or value is False or type(value) is int and value == 0, "no component host authority/resource effect")
    no_effects(io)
    if status == "program_error":
        require(stage in ("input_materialization", "invocation") and result["value"] is None and result["user_error"] is None
                and bridge["encoded_nodes"] == 0 and result["source_schema_version"] == "origin.diagnostics/0.17", "source diagnostic lineage/stage")
        require(type(result["path"]) is str and type(result["diagnostics"]) is list and len(result["diagnostics"]) == 1, "single actual source diagnostic")
        diagnostic = schema_value(result["diagnostics"][0], diagnostics["properties"]["diagnostics"]["items"], diagnostics, schemas)
        require(diagnostic["code"] != "E0399", "internal invariant is backend error")
        source = next((s["text"] for s in manifest["sources"] if s["path"] == result["path"]), None)
        require(source is not None, "diagnostic actual checked source path")
        raw_source = text(source, "diagnostic source")
        start, end = diagnostic["span"]["start"], diagnostic["span"]["end"]
        require(0 <= start <= end <= len(raw_source), "diagnostic source byte span")
        prefix = raw_source[:start].decode("utf-8")
        require(diagnostic["line"] == prefix.count("\n") + 1 and diagnostic["column"] == len(prefix.rsplit("\n", 1)[-1]) + 1, "diagnostic Unicode line/column")
        if stage == "input_materialization":
            require(diagnostic["code"] == "E0313" and metrics["value_work"] == bridge["input_value_work"]
                    and metrics["steps"] == metrics["named_calls"] == frames["peak_slots"] == bridge["invocations"] == 0, "actual failed input construction ledger")
    elif status in ("ok", "component_error"):
        require(stage == "result_encoding" and bridge["invocations"] == 1 and result["path"] is None
                and result["diagnostics"] == [] and result["source_schema_version"] is None, "typed normal return observations")
        type_id = manifest["models"]["error" if status == "component_error" else "view" if result["role"] == "view" else "state"]
        inner = result["user_error" if status == "component_error" else "value"]
        require(result["value" if status == "component_error" else "user_error"] is None, "exclusive Ok/Err data")
        typed = typed_data(manifest, type_id, inner, depth=1)
        require(typed["nodes"] < NODE_LIMIT and bridge["encoded_nodes"] == typed["nodes"], "encoded inner nodes exclude validated outer Result")
    else:
        require(status == "backend_error" and result["error"]["kind"] in ("backend_invariant", "result_capacity"), "entered backend failure vocabulary")
    normalized = copy.deepcopy(result)
    normalized.update(metrics=metrics, frames=frames, io=io)
    return normalized


def artifact(value):
    object_fields(value, ["schema_version", "host_abi", "runtime_abi", "target", "test_hooks", "rust_source", "manifest"], "component source artifact")
    require(value["schema_version"] == "origin.component/0.1" and value["host_abi"] == "origin.component-host/1"
            and value["runtime_abi"] == "origin.native-runtime/2" and value["target"] in ("native", "wasm32-unknown-unknown")
            and value["test_hooks"] is False, "component source target/ABI/classification")
    manifest_shape(value["manifest"])
    require(len(text(value["rust_source"], "generated component source")) <= int(value["manifest"]["limits"]["source_bytes"]), "component generated source byte capacity")
    return value


def component_json(evidence, record, label, maximum=96 * 1_048_576, wire=False):
    return json_bytes(evidence.read(record, label, maximum), wire=wire)


def build_evidence(evidence, record):
    """Audit actual retained products/tools/logs without running a recorded command."""
    evidence.file(record, "component build receipt", maximum=8 * 1_048_576)
    if record["sha256"] in evidence.builds:
        return evidence.builds[record["sha256"]]
    value = component_json(evidence, record, "component build receipt", 8 * 1_048_576)
    object_fields(value, ["receipt_version", "entry", "entry_sources", "target", "profile", "classification", "compiler",
                         "source_manifest", "source_manifest_sha256", "runtime_manifest", "runtime_source_sha256", "workspace_lock_sha256",
                         "emission", "component_manifest", "source_graph", "effects", "generated_source", "cargo_manifest", "cargo_lock", "cargo_stdout", "cargo_stderr",
                         "node", "lock_preparation", "toolchain", "command", "environment", "build_wall_ns", "product", "inventory"], "component build receipt")
    require(value["receipt_version"] == "origin.component-build/1" and value["target"] in ("native", "wasm32-unknown-unknown")
            and value["profile"] in ("debug", "release") and value["classification"] == "production", "component build classification")
    if evidence.source is None:
        evidence.source = source_manifest(evidence.workspace), runtime_manifest(evidence.workspace)
    source, runtime = evidence.source
    require(value["source_manifest"] == source and value["source_manifest_sha256"] == manifest_sha(source)
            and value["runtime_manifest"] == runtime and value["runtime_source_sha256"] == manifest_sha(runtime)
            and value["workspace_lock_sha256"] == source["Cargo.lock"], "component exact current source/runtime/lock binding")
    object_fields(value["compiler"], ["path", "sha256", "version"], "component emitting compiler")
    evidence.file({key: value["compiler"][key] for key in ("path", "sha256")}, "component compiler")
    version = package_version(evidence.workspace)
    require(version in ("0.31.0", "0.32.0") and value["compiler"]["version"] == "ORIGIN " + version + " (experimental)", "source-bound component compiler version")
    emitted = artifact(component_json(evidence, value["emission"], "component emission"))
    manifest = component_json(evidence, value["component_manifest"], "component manifest")
    require(emitted["target"] == value["target"] and exact(emitted["manifest"], manifest), "artifact/sidecar/target equality")
    require(evidence.read(value["generated_source"], "component generated Rust", 33_554_432) == emitted["rust_source"].encode("utf-8"), "exact checked generated source bytes")
    ir = component_json(evidence, value["source_graph"], "component typed IR")
    effects = component_json(evidence, value["effects"], "component effects")
    audit_manifest(manifest, ir, effects)
    entry = Path(value["entry"]).resolve(strict=True)
    require(entry.is_relative_to(evidence.workspace), "component entry path confinement")
    expected = {}
    for item in manifest["sources"]:
        raw = item["text"].encode("utf-8")
        if item["path"].startswith("std:"):
            name = item["path"].removeprefix("std:")
            require(name in ("io", "fs", "result", "list") and item["read_only"] is True, "known sealed component standard source")
            require(read_bounded(evidence.workspace / "compiler/stdlib" / (name + ".origin"), 1_048_576)[0] == raw, "actual sealed standard source bytes")
        else:
            path = (entry.parent / item["path"]).resolve(strict=True)
            require(path.is_relative_to(evidence.workspace) and item["read_only"] is False, "component source graph confinement/readability")
            expected[str(path)] = hashlib.sha256(raw).hexdigest()
    require(str(entry) in expected and type(value["entry_sources"]) is list and len(value["entry_sources"]) <= 64, "component entry graph capacity")
    actual = {}
    for item in value["entry_sources"]:
        path = evidence.file(item, "component entry source", maximum=1_048_576)
        require(str(path) not in actual, "unique component entry source")
        actual[str(path)] = item["sha256"]
    require(actual == expected, "complete exact component source graph bytes")
    cargo_path = evidence.file(value["cargo_manifest"], "component Cargo manifest", maximum=1_048_576)
    cargo = tomllib.loads(evidence.read(value["cargo_manifest"], "component Cargo manifest", 1_048_576).decode("utf-8"))
    wasm = value["target"] == "wasm32-unknown-unknown"
    expected_cargo = {"package": {"name": "origin-component", "version": "0.0.0", "edition": "2024", "publish": False},
                      "dependencies": {"origin-lang": {"path": str(evidence.workspace), **({"default-features": False} if wasm else {})}}, "workspace": {}}
    if wasm:
        expected_cargo.update(lib={"crate-type": ["cdylib"]}, profile={"dev": {"panic": "abort"}, "release": {"panic": "abort"}})
    require(cargo == expected_cargo, "exact native/Wasm component Cargo profile")
    selected = tomllib.loads(evidence.read(value["cargo_lock"], "component Cargo lock", 2 * 1_048_576).decode("utf-8"))["package"]
    known = {(p["name"], p["version"], p.get("source")): p for p in tomllib.loads(read_bounded(evidence.workspace / "Cargo.lock", 2 * 1_048_576)[0].decode("utf-8"))["package"]}
    identities = set()
    for item in selected:
        identity = item["name"], item["version"], item.get("source")
        require(identity not in identities, "unique component locked package")
        identities.add(identity)
        if identity == ("origin-component", "0.0.0", None):
            require(item == {"name": "origin-component", "version": "0.0.0", "dependencies": ["origin-lang"]}, "component lock root")
        else:
            require(identity in known and item.get("checksum") == known[identity].get("checksum"), "offline component pinned package/checksum")
    require(("origin-component", "0.0.0", None) in identities and ("origin-lang", version, None) in identities, "locked component and current runtime")
    toolchain = value["toolchain"]
    object_fields(toolchain, ["rustc", "cargo", "rust_lld", "rustc_version_verbose", "sysroot", "target_libdir", "target_files"], "component toolchain")
    sysroot = Path(toolchain["sysroot"]).resolve(strict=True)
    hosts = [line[6:] for line in toolchain["rustc_version_verbose"].splitlines() if line.startswith("host: ")]
    require(len(hosts) == 1 and re.fullmatch(r"[A-Za-z0-9_-]+", hosts[0]), "reported rustc host identity")
    triple = value["target"] if wasm else hosts[0]
    target = Path(toolchain["target_libdir"]).resolve(strict=True)
    require(target == sysroot / "lib/rustlib" / triple / "lib", "component explicit target library")
    suffix = ".exe" if (sysroot / "bin/rustc.exe").is_file() else ""
    for name, expected_path in [("rustc", sysroot / "bin" / ("rustc" + suffix)), ("cargo", sysroot / "bin" / ("cargo" + suffix)),
                                ("rust_lld", sysroot / "lib/rustlib" / hosts[0] / "bin" / ("rust-lld" + suffix))]:
        require(evidence.file(toolchain[name], name, external=True) == expected_path, "component explicit sysroot tool")
    require(type(toolchain["target_files"]) is list and 1 <= len(toolchain["target_files"]) <= 1024, "component target inventory capacity")
    target_paths = [evidence.file(item, "component target library", external=True) for item in toolchain["target_files"]]
    require(target_paths == sorted(set(target_paths)) == sorted(p.resolve(strict=True) for p in target.rglob("*") if p.is_file()), "complete component target library inventory")
    object_fields(value["node"], ["path", "sha256", "version"], "component Node tool")
    evidence.file({key: value["node"][key] for key in ("path", "sha256")}, "component Node tool", external=True)
    require(re.fullmatch(r"v[0-9]+\.[0-9]+\.[0-9]+", value["node"]["version"]), "component retained Node version")
    require(value["environment"] == {"RUSTC": toolchain["rustc"]["path"], "RUSTFLAGS": RUSTFLAGS if wasm else "", "CARGO_INCREMENTAL": "0",
                                     "RUSTC_WRAPPER": "", "RUSTC_WORKSPACE_WRAPPER": "", "RUSTC_BOOTSTRAP": ""}, "exact component build flags/wrappers")
    command = [toolchain["cargo"]["path"], "build", "--offline", "--locked", "--manifest-path", str(cargo_path), "--target", triple,
               "--target-dir", str(evidence.workspace / "target" / ("component-wasm" if wasm else "component-native")), "--message-format=json"]
    if value["profile"] == "release":
        command.append("--release")
    require(value["command"] == command, "exact recorded component build command")
    prep = value["lock_preparation"]
    object_fields(prep, ["command", "stdout", "stderr"], "component offline preparation")
    require(prep["command"] == [toolchain["cargo"]["path"], "generate-lockfile", "--offline", "--manifest-path", str(cargo_path)], "component offline lock preparation command")
    for item in (prep["stdout"], prep["stderr"], value["cargo_stderr"]):
        evidence.file(item, "component retained build log", maximum=32 * 1_048_576)
    messages = [json_bytes(line) for line in evidence.read(value["cargo_stdout"], "component Cargo JSON log", 32 * 1_048_576).splitlines() if line.startswith(b"{")]
    require(messages and messages[-1] == {"reason": "build-finished", "success": True}, "actual component Cargo terminal success")
    matches = [m for m in messages if m.get("reason") == "compiler-artifact" and m.get("target", {}).get("name") == ("origin_component" if wasm else "origin-component")]
    require(len(matches) == 1 and Path(matches[0]["manifest_path"]).resolve(strict=True) == cargo_path, "component Cargo artifact/manifest correspondence")
    if wasm:
        require(matches[0]["target"]["crate_types"] == ["cdylib"] and any(p.endswith(".wasm") for p in matches[0]["filenames"]), "actual component cdylib artifact")
    else:
        require(matches[0]["executable"] in matches[0]["filenames"] and matches[0]["target"]["crate_types"] == ["bin"], "actual component executable artifact")
    decimal(value["build_wall_ns"], "component build elapsed")
    product = evidence.read(value["product"], "actual component product")
    inventory = validate_component_guest(product) if wasm else None
    require(exact(js_inventory(inventory), value["inventory"]) if wasm else value["inventory"] is None, "component independent binary inventory/target")
    result = {"receipt": value, "manifest": manifest, "ir": ir, "effects": effects, "inventory": inventory}
    evidence.builds[record["sha256"]] = result
    return result


def benchmark_build_evidence(evidence, record):
    value = component_json(evidence, record, "pinned framework comparison receipt", 8 * 1_048_576)
    object_fields(value, ["receipt_version", "source_manifest_sha256", "scope", "versions", "node", "sources", "dependencies", "compiler_options", "bundler_options",
                         "generated", "assets", "build_wall_ms", "bundler_execution"], "framework comparison receipt")
    require(value["receipt_version"] == "origin.component-benchmark-build/1" and value["source_manifest_sha256"] == manifest_sha(evidence.source[0])
            and value["versions"] == {"svelte": "5.57.2", "esbuild": "0.28.2"}, "actual pinned comparison source/versions")
    require(type(value["scope"]) is str and "no adoption or universal ranking" in value["scope"]
            and value["bundler_execution"] == "esbuild JavaScript API; installed platform binary retained in dependency inventory; no separate child-process memory claim", "comparison scope/process-memory disclosure")
    object_fields(value["node"], ["path", "sha256", "bytes", "version"], "framework Node executable")
    evidence.file({key: value["node"][key] for key in ("path", "sha256", "bytes")}, "framework Node executable", external=True)
    require(re.fullmatch(r"v[0-9]+\.[0-9]+\.[0-9]+", value["node"]["version"]), "framework retained Node version")
    names = ("experiments/component/Inventory.svelte", "tools/component/baseline.mjs", "tools/component/build-benchmark.mjs", "tools/component/benchmark-main.mjs",
             "tools/component/benchmark.html", "tools/component/renderer.mjs", "tools/component/inventory.css")
    require(type(value["sources"]) is list and len(value["sources"]) == len(names), "comparison source inventory")
    paths = [evidence.file(item, "comparison current source", maximum=2 * 1_048_576) for item in value["sources"]]
    require(paths == [evidence.workspace / name for name in names], "complete comparison template/renderer/reducer inputs")
    dependencies = value["dependencies"]
    object_fields(dependencies, ["package", "lock", "preparation", "files", "inventory_scope"], "pinned installed comparison dependencies")
    require(dependencies["inventory_scope"] == "All installed regular package files; unused node_modules/.bin CLI shims excluded.", "explicit installed-file inventory scope")
    configuration = {}
    for key, name in (("package", "package.json"), ("lock", "package-lock.json")):
        raw = evidence.read(dependencies[key], "installed comparison " + key, 2 * 1_048_576)
        require(raw == read_bounded(evidence.workspace / "tools/component/dependencies" / name, 2 * 1_048_576)[0], "exact source-pinned npm configuration/lock")
        configuration[key] = json_bytes(raw)
    require(configuration["package"]["dependencies"] == {"svelte": "5.57.2", "esbuild": "0.28.2"}, "exact comparison package pins")
    dependency_root = Path(dependencies["package"]["path"]).parent.resolve(strict=True)
    require(Path(dependencies["lock"]["path"]).parent.resolve(strict=True) == dependency_root and dependency_root.is_relative_to(evidence.workspace / "artifacts"), "explicit workspace comparison dependency directory")
    module_root = dependency_root / "node_modules"
    require(type(dependencies["files"]) is list and 1 <= len(dependencies["files"]) <= 20_000, "finite comparison installed inventory")
    installed = {}
    for item in dependencies["files"]:
        path = evidence.file(item, "installed comparison package file", maximum=64 * 1_048_576)
        require(path.is_relative_to(module_root) and ".bin" not in path.relative_to(module_root).parts and str(path) not in installed, "installed dependency confinement/uniqueness")
        installed[str(path)] = item["sha256"]
    found = set()
    for path in module_root.rglob("*"):
        if ".bin" in path.relative_to(module_root).parts:
            continue
        require(not path.is_symlink(), "no dependency alias outside unused CLI shims")
        if path.is_file():
            found.add(str(path.resolve(strict=True)))
    require(set(installed) == found, "complete actual installed dependency inventory")
    require(sum(Path(path).stat().st_size for path in installed) <= 256 * 1_048_576, "comparison installed inventory aggregate capacity")
    lock_packages = configuration["lock"]["packages"]
    for package, expected in lock_packages.items():
        if not package:
            continue
        path = dependency_root / package / "package.json"
        if path.is_file():
            require(str(path.resolve()) in installed, "installed package identity retained")
            actual = json_bytes(read_bounded(path, 2 * 1_048_576)[0])
            require(actual["version"] == expected["version"], "installed package version matches pinned lock")
    for name in ("svelte", "esbuild"):
        path = module_root / name / "package.json"
        require(str(path.resolve(strict=True)) in installed, "actual comparison compiler package exists")
    preparation = component_json(evidence, dependencies["preparation"], "comparison dependency preparation", 8 * 1_048_576)
    object_fields(preparation, ["report_version", "status", "scope", "source_config", "configuration", "npm", "command", "returncode", "stdout", "stderr", "inventory_scope", "installed_files"], "comparison dependency preparation")
    require(preparation["report_version"] == "origin.component-dependency-preparation/1" and preparation["status"] == "passed" and type(preparation["returncode"]) is int
            and preparation["returncode"] == 0 and preparation["inventory_scope"] == dependencies["inventory_scope"], "actual successful script-disabled dependency preparation")
    for group, expected in (("source_config", [evidence.workspace / "tools/component/dependencies" / name for name in ("package.json", "package-lock.json")]),
                            ("configuration", [Path(dependencies[key]["path"]) for key in ("package", "lock")])):
        require(type(preparation[group]) is list and [evidence.file(r, "prepared dependency config", maximum=2 * 1_048_576) for r in preparation[group]] == expected, "prepared dependency config correspondence")
    npm = evidence.file(preparation["npm"], "retained npm tool", external=True)
    command = [str(npm), "ci", "--ignore-scripts", "--no-audit", "--no-fund", "--registry=https://registry.npmjs.org", "--cache", str(dependency_root / "npm-cache")]
    require(preparation["command"] in (command, command + ["--offline"]), "exact pinned preparation command/disabled install scripts")
    for key in ("stdout", "stderr"):
        evidence.file(preparation[key], "actual npm preparation log", maximum=16 * 1_048_576)
    prepared = {str(evidence.file(r, "prepared package file", maximum=64 * 1_048_576)): r["sha256"] for r in preparation["installed_files"]}
    require(len(prepared) == len(preparation["installed_files"]) and prepared == installed, "prepared and compiled package inventory identity")
    require(value["compiler_options"] == {"generate": "client", "dev": False, "css": "external"}
            and value["bundler_options"] == {"bundle": True, "format": "esm", "platform": "browser", "target": "es2022", "minify": True, "sourcemap": False}, "exact Svelte/esbuild comparison options")
    object_fields(value["generated"], ["compiled", "entry", "metafile"], "actual comparison generated files")
    object_fields(value["assets"], ["svelte.mjs"], "actual compiled framework browser asset")
    generated = {key: evidence.file(item, "retained compiled comparison", maximum=16 * 1_048_576) for key, item in value["generated"].items()}
    asset = evidence.file(value["assets"]["svelte.mjs"], "actual bundled Svelte", maximum=8 * 1_048_576)
    wrapper = "import {mount,tick,unmount} from 'svelte';\nimport Inventory from './Inventory.compiled.mjs';\nexport async function createSvelte(root,props){const component=mount(Inventory,{target:root,props:{props}});await tick();return{dispatch:async event=>{component.dispatch(event);await tick();},showView:async view=>{component.showView(view);await tick();},getView:()=>component.getView(),dispose:()=>unmount(component)};}\n"
    require(read_bounded(generated["entry"], 1_048_576)[0] == wrapper.encode("utf-8"), "fixed compiled-template lifecycle wrapper")
    metadata = component_json(evidence, value["generated"]["metafile"], "esbuild graph", 16 * 1_048_576)
    object_fields(metadata, ["inputs", "outputs"], "actual esbuild graph")
    known_files = set(installed) | {str(path) for path in paths} | {str(path) for path in generated.values()}
    for name, item in metadata["inputs"].items():
        path = (evidence.workspace / name).resolve(strict=True)
        require(str(path) in known_files and type(item["bytes"]) is int and item["bytes"] == path.stat().st_size, "esbuild input graph retained identity/byte count")
    require(len(metadata["outputs"]) == 1, "single self-contained comparison bundle")
    for name, item in metadata["outputs"].items():
        require((evidence.workspace / name).resolve(strict=True) == asset and item["imports"] == [] and item["exports"] == ["createSvelte"]
                and (evidence.workspace / item["entryPoint"]).resolve(strict=True) == generated["entry"] and item["bytes"] == asset.stat().st_size, "actual bundled template output graph")
    require(type(value["build_wall_ms"]) in (int, float) and math.isfinite(value["build_wall_ms"]) and value["build_wall_ms"] >= 0, "observed inclusive framework build interval")
    return value


def scheduling_state(value):
    object_fields(value, ["visibility_state", "has_focus"], "actual comparison page scheduling state")
    require(value["visibility_state"] == "visible" and type(value["has_focus"]) is bool, "visible page timing boundary/actual focus observation")


def benchmark_measurements(value, attempts):
    object_fields(value, ["report_version", "status", "scope", "configuration", "framework_receipt_sha256", "local_uncompressed_asset_payloads", "repetitions", "violations", "role_attempts", "page_start", "page_end"], "actual browser comparison")
    require(value["report_version"] == "origin.component-browser-benchmark/1" and value["status"] == "passed"
            and type(value["scope"]) is str and all(phrase in value["scope"] for phrase in ("four fresh Workers", "evidence-retention HTTP", "not paint or INP", "Caches are uncontrolled", "no universal ranking")), "actual comparison scope/limits")
    require(value["configuration"] == {"warmups": 2, "samples": 9, "canonical_order": ["origin", "plain_js", "svelte"], "rotation": "left by repetition modulo three", "comparison_motion_disabled": True}, "fixed serial rotating comparison protocol")
    require(type(value["repetitions"]) is list and len(value["repetitions"]) == 11 and type(value["role_attempts"]) is int and value["role_attempts"] == attempts == 44, "actual four-role repetitions/count")
    scheduling_state(value["page_start"])
    scheduling_state(value["page_end"])
    metrics = ("mount_commit_ms", "mount_next_frame_ms", "event_commit_ms", "event_next_frame_ms", "render_commit_ms", "render_next_frame_ms")
    samples = {engine: {metric: [] for metric in metrics} for engine in ("origin", "plain_js", "svelte")}
    canonical = ["origin", "plain_js", "svelte"]
    for index, repetition in enumerate(value["repetitions"]):
        object_fields(repetition, ["index", "warmup", "order", "engines", "page_start", "page_end"], "comparison raw repetition")
        scheduling_state(repetition["page_start"])
        scheduling_state(repetition["page_end"])
        order = canonical[index % 3:] + canonical[:index % 3]
        require(type(repetition["index"]) is int and repetition["index"] == index and type(repetition["warmup"]) is bool
                and repetition["warmup"] == (index < 2) and repetition["order"] == order, "actual repeated order/warmup classification")
        require(type(repetition["engines"]) is list and [m["engine"] for m in repetition["engines"]] == order, "one serial sample per engine")
        for measurement in repetition["engines"]:
            object_fields(measurement, ["engine", "render_backend", *metrics, "typed_view_equal", "rendered_rows", "page_start", "page_end"], "comparison raw engine sample")
            scheduling_state(measurement["page_start"])
            scheduling_state(measurement["page_end"])
            engine = measurement["engine"]
            require(measurement["render_backend"] == ("svelte_compiled_keyed_template" if engine == "svelte" else "shared_typed_dom_renderer")
                    and measurement["typed_view_equal"] is True and measurement["rendered_rows"] == "16", "equal typed input/output/DOM fixture and declared renderer")
            for metric in metrics:
                number = measurement[metric]
                require(type(number) in (int, float) and math.isfinite(number) and number >= 0, "finite nonnegative raw timing")
                if index >= 2:
                    samples[engine][metric].append(number)
            for prefix in ("mount", "event", "render"):
                require(measurement[prefix + "_next_frame_ms"] >= measurement[prefix + "_commit_ms"], "next-frame callback follows commit")
    result = {}
    for engine, fields in samples.items():
        result[engine] = {}
        for metric, numbers in fields.items():
            median = statistics.median(numbers)
            result[engine][metric] = {"samples": len(numbers), "median_ms": median, "mad_ms": statistics.median(abs(number - median) for number in numbers), "min_ms": min(numbers), "max_ms": max(numbers)}
    return {"raw_repetitions": 11, "measured_samples_per_engine": 9, "stats": result,
            "scope": "inclusive parent commit/next-frame callback intervals; not paint/INP, no cache control, no timing-ratio pass threshold"}


def semantic(value):
    return {key: value[key] for key in ("status", "value", "user_error")}


def deterministic(value):
    value = copy.deepcopy(value)
    if value["metrics"] is not None:
        value["metrics"].pop("elapsed_ns")
    return value


def final_observation(validated_result):
    """Call only after complete DTO validation; status3 alone says no ledger."""
    if validated_result is None:
        return "unavailable"
    observations = [validated_result[key] is not None for key in ("metrics", "frames", "io")]
    if validated_result["stage"] == "admission":
        require(not any(observations), "admission cannot claim Core observations")
        return "not_started"
    require(all(observations), "entered Core needs actual complete observations")
    return "available"


def lifecycle_probes(value):
    require(type(value) is list and len(value) == 2, "component lifecycle probe batches")
    expected = [(("abi", [], "1"), ("request_ptr", [], "0"), ("response_ptr", [], "0"), ("response_len", [], "0"),
                 ("run", [], "3"), ("request_begin", ["18874369"], "3"), ("request_ptr", [], "0")),
                (("request_begin", ["0"], "3"), ("run", [], "3"), ("request_ptr", [], "0"))]
    for phase, batch, calls in zip(("before", "after"), value, expected):
        require(batch["type"] == "probes" and batch["generation"] == "1" and batch["phase"] == phase, "component probe ownership/phase")
        require(batch["values"] == [{"name": name, "arguments": args, "result": result} for name, args, result in calls], "actual component wrong-state/capacity probes")
    require("once-terminal" in value[1]["second_run"], "component adapter rejects repeated invocation")


def observation_evidence(evidence, record, build, request_record, parsed_request=None):
    value = component_json(evidence, record, "component Node observation", 2 * 1_048_576)
    object_fields(value, ["report_version", "generation", "worker_identity", "terminal", "reason", "phase", "guest_status", "final_observation",
                         "raw_result", "memory", "clock", "process", "wasm", "manifest", "request", "probes"], "component Node observation")
    require(value["report_version"] == "origin.component-host-observation/1" and value["generation"] == "1"
            and re.fullmatch(r"[0-9a-f]{8}(?:-[0-9a-f]{4}){3}-[0-9a-f]{12}", value["worker_identity"]), "component observation protocol/owner")
    require(value["terminal"] in ("completed", "unavailable", "rejected") and value["phase"] in ("instantiate", "request", "run", "response", "done"), "component terminal phase")
    require(value["guest_status"] is None or value["guest_status"] in ("0", "1", "2", "3"), "component guest status")
    for actual, expected, label, maximum in ((value["wasm"], build["receipt"]["product"], "observed component binary", 128 * 1_048_576),
                                             (value["manifest"], build["receipt"]["component_manifest"], "observed sidecar", 33_554_432),
                                             (value["request"], request_record, "observed role request", REQUEST_BYTES + 1)):
        evidence.file(actual, label, maximum=maximum)
        require(actual["path"] == expected["path"] and actual["sha256"] == expected["sha256"], "component observation exact admitted inputs")
    if value["memory"] is not None:
        memory_observation(value["memory"], build["inventory"])
    process = value["process"]
    object_fields(process, ["timeout_ms", "stdout_bytes", "stderr_bytes", "termination", "worker_exit_code"], "component Node process")
    decimal(process["timeout_ms"], "component deadline", 120000, 1)
    require(decimal(process["stdout_bytes"], "component stdout") + decimal(process["stderr_bytes"], "component stderr") <= 131072, "component bounded worker stdio")
    require(process["termination"] in ("normal", "cancelled", "timeout", "worker_error", "worker_constructor", "output_capacity", "shutdown_timeout", "shutdown_output_capacity"), "component process termination")
    if process["worker_exit_code"] is not None:
        decimal(process["worker_exit_code"], "component worker exit", 2**31 - 1, -(2**31))
    normalized = None
    if value["raw_result"] is not None:
        raw = component_json(evidence, value["raw_result"], "actual component raw response", RESPONSE_BYTES)
        normalized = audit_result(build["manifest"], parsed_request, raw, value["guest_status"], evidence.workspace)
    if value["terminal"] == "completed":
        require(normalized is not None and value["reason"] is None and value["phase"] == "done", "complete actual component response")
        require(value["final_observation"] == final_observation(normalized), "component final observation is stage-specific")
        clock_observation(value["clock"], normalized if normalized["metrics"] is not None else None, completed=True)
        if normalized["stage"] == "admission":
            require(value["clock"]["calls"] == "0", "invalid data never starts clock/Core")
    else:
        require(value["final_observation"] == "unavailable" and value["reason"] is not None, "truthful component unavailable outcome")
        clock_observation(value["clock"])
    if value["probes"]:
        lifecycle_probes(value["probes"])
        require(all(batch["identity"] == value["worker_identity"] for batch in value["probes"]), "actual component probe worker identity")
    return value, normalized


def process_evidence(evidence, value, label, expected_command=None, allowed=(0,)):
    object_fields(value, ["command", "returncode", "stdout", "stderr", "wall_ns"], label)
    require(type(value["command"]) is list and all(type(arg) is str for arg in value["command"]), label + " command data")
    if expected_command is not None:
        require(value["command"] == expected_command, label + " exact recorded command")
    require(type(value["returncode"]) is int and value["returncode"] in allowed, label + " terminal status")
    stdout = evidence.read(value["stdout"], label + " stdout", RESPONSE_BYTES)
    require(evidence.read(value["stderr"], label + " stderr", 1_048_576) == b"", label + " empty stderr")
    decimal(value["wall_ns"], label + " observed wall")
    return stdout


def oracle_literal(manifest, type_id, value):
    row = manifest["types"][int(type_id)]
    kind = row["kind"]
    if kind == "int":
        return "(-9223372036854775807 - 1)" if value == str(-(2**63)) else value
    if kind == "bool":
        return "true" if value else "false"
    if kind == "text":
        return json.dumps(value, ensure_ascii=True)
    if kind == "list":
        return "[" + ",".join(oracle_literal(manifest, row["element"], child) for child in value) + "]"
    name = row["runtime_name"].removeprefix("inventory.origin#")
    if kind == "enum":
        name += "::" + value["variant"]
        fields = next(v["fields"] for v in row["variants"] if v["name"] == value["variant"])
        value = value["fields"]
    else:
        fields = row["fields"]
    return name + "(" + ",".join(f["name"] + ":" + oracle_literal(manifest, f["type_id"], value[f["name"]]) for f in fields) + ")"


def oracle_source(manifest, request):
    """Reconstruct the closed TEST transcript wrapper; do not import its producer."""
    prefix = "__origin_component_oracle_"
    sources = [s for s in manifest["sources"] if not s["read_only"]]
    require(len(sources) == 1 and sources[0]["path"] == "inventory.origin" and prefix not in sources[0]["text"], "fixed inventory oracle source")
    rows = manifest["types"]
    def name(index):
        row = rows[int(index)]
        if row["kind"] in ("int", "bool", "text"):
            return row["kind"].title()
        if row["kind"] == "list":
            return "List<" + name(row["element"]) + ">"
        return row["runtime_name"].removeprefix("inventory.origin#")
    def emit(index, expression):
        return ("print(" + expression + ");" if rows[int(index)]["kind"] in ("int", "bool", "text")
                else prefix + "emit_" + index + "(" + expression + ");")
    helpers = []
    for row in rows:
        index, kind = row["id"], row["kind"]
        if row.get("runtime_name") == "std:result#Result":
            helpers.append("")
            continue
        lines = ["fn " + prefix + "emit_" + index + "(value: " + name(index) + ") {"]
        if kind in ("int", "bool", "text"):
            lines.append("print(value);")
        elif kind == "list":
            lines += ["print(len(value));", "for element in value {", emit(row["element"], "element"), "}"]
        elif kind == "record":
            lines += [emit(f["type_id"], "value." + f["name"]) for f in row["fields"]]
        else:
            lines.append("match value {")
            for variant in row["variants"]:
                fields = variant["fields"]
                bindings = ",".join(f["name"] + ":" + prefix + "field_" + str(i) for i, f in enumerate(fields))
                pattern = name(index) + "::" + variant["name"] + ("{" + bindings + "}" if fields else "")
                lines += [pattern + " => {", "print(" + json.dumps(variant["name"], ensure_ascii=True) + ");"]
                lines += [emit(f["type_id"], prefix + "field_" + str(i)) for i, f in enumerate(fields)]
                lines.append("}")
            lines.append("}")
        helpers.append("\n".join(lines + ["}", ""]))
    export = manifest["exports"][ROLES.index(request["role"])]
    call = request["role"] + "(" + ",".join(oracle_literal(manifest, p, arg) for p, arg in zip(export["parameters"], request["arguments"])) + ")"
    inner = manifest["models"]["view" if request["role"] == "view" else "state"]
    suffix = ["", "// Independent TEST oracle only; transcript is not a component protocol.", *helpers,
              'print("origin.component-oracle/2");', "match " + call + " {", "result.Result::Ok {value:" + prefix + "returned} => {",
              'print("ok");', prefix + "emit_" + inner + "(" + prefix + "returned);", "}",
              "result.Result::Err {error:" + prefix + "error} => {", 'print("component_error");',
              prefix + "emit_" + manifest["models"]["error"] + "(" + prefix + "error);", "}", "}", 'print("end");', ""]
    return sources[0]["text"] + "\n".join(suffix)


def decode_transcript(manifest, role, tokens):
    require(type(tokens) is list and all(type(token) is str for token in tokens), "ordinary source oracle transcript")
    iterator = iter(tokens)
    def take():
        try:
            return next(iterator)
        except StopIteration as error:
            raise AuditError("truncated ordinary source oracle") from error
    require(take() == "origin.component-oracle/2", "oracle transcript version")
    status = take()
    require(status in ("ok", "component_error"), "oracle canonical Result branch")
    count = [0]
    def data(index, depth=0):
        count[0] += 1
        require(count[0] <= NODE_LIMIT and depth <= 64, "oracle typed tree capacity")
        row = manifest["types"][int(index)]
        kind = row["kind"]
        if kind in ("int", "text"):
            return take()
        if kind == "bool":
            token = take()
            require(token in ("true", "false"), "oracle Bool token")
            return token == "true"
        if kind == "list":
            length = decimal(take(), "oracle List length", 65_536)
            return [data(row["element"], depth + 1) for _ in range(length)]
        if kind == "record":
            return {f["name"]: data(f["type_id"], depth + 1) for f in row["fields"]}
        require(kind == "enum", "fixed oracle data kind")
        variant = take()
        fields = next((v["fields"] for v in row["variants"] if v["name"] == variant), None)
        require(fields is not None, "oracle known enum variant")
        return {"variant": variant, "fields": {f["name"]: data(f["type_id"], depth + 1) for f in fields}}
    type_id = manifest["models"]["error" if status == "component_error" else "view" if role == "view" else "state"]
    value = data(type_id)
    typed_data(manifest, type_id, value)
    require(take() == "end" and next(iterator, None) is None, "complete oracle transcript")
    return {"status": status, "value": value if status == "ok" else None, "user_error": value if status == "component_error" else None}


def oracle_evidence(evidence, value, manifest, request, compiler):
    object_fields(value, ["entry", "source_sha256", "files", "commands"], "ordinary source role oracle")
    source = evidence.read(value["entry"], "actual oracle wrapper source", 33_554_432)
    require(source == oracle_source(manifest, request).encode("utf-8") and value["source_sha256"] == hashlib.sha256(source).hexdigest(), "exact independently reconstructed source wrapper")
    object_fields(value["files"], ["ast", "reference", "vm"], "oracle control engines")
    object_fields(value["commands"], ["ast", "reference", "vm"], "oracle recorded commands")
    reports = {}
    for engine, flags in (("ast", []), ("reference", ["--ir-reference"]), ("vm", ["--ir-vm"])):
        require(value["commands"][engine] == [compiler["path"], "project-run", value["entry"]["path"], *flags, "--explicit-io", "--metrics", "--json"], "exact ordinary source oracle command")
        report = component_json(evidence, value["files"][engine], "ordinary source " + engine + " result", 16 * 1_048_576)
        require(report["schema_version"] == "origin.execution/0.17" and report["metrics"]["steps"] <= 10_000
                and report["metrics"]["value_work"] <= WORK_LIMIT, "ordinary source result lineage/bounds")
        require(report["io"]["events"] == report["io"]["authority"]["events"] == report["io"]["resources"]["events"] == [], "oracle wrapper has no IO effects")
        compare = copy.deepcopy(report)
        compare.pop("vm", None)
        compare["metrics"].pop("elapsed_ns")
        reports[engine] = compare
    require(reports["ast"] == reports["reference"] == reports["vm"], "actual AST/reference/VM ordinary source equivalence")
    return decode_transcript(manifest, request["role"], reports["ast"]["output"])


TRANSITIONS = ("adjust-large-id", "filter-bengali", "clear-filter", "low-stock", "all-stock", "sort-stock", "sort-value", "select-large-id",
               "dark-theme", "light-theme", "system-theme", "empty-filter-result", "reset", "reject-unknown-item", "reject-step-size", "reject-negative-stock", "reject-long-filter")
CASE_NAMES = ["initial-init", "initial-view"] + [name for index, transition in enumerate(TRANSITIONS) for name in ([transition, transition + "-view"] if index < 13 else [transition])]
CASE_NAMES += ["invalid-props", "invalid-state", "revision-exhausted", "stock-maximum", "large-value-init", "large-value-view", "hostile-text-init", "hostile-text-view", "unicode-filter"]
NEGATIVE_NAMES = ["duplicate-field", "duplicate-nested-field", "unknown-field", "numeric-int", "noncanonical-int", "overflow-int", "newline-int", "wrong-role", "wrong-arity", "future-schema", "unknown-record-field", "oversize-text", "wrong-enum", "wire-depth", "invalid-utf8", "oversize-request", "lifecycle-valid", "cancel-before-start"]
NEGATIVE_NAMES += ["clock-" + mode for mode in ("number", "negative", "overflow", "throw", "backwards", "reenter", "above_safe_integer", "above_signed_integer")]
ROUNDTRIP_TEXT = ["", "plain", 'quote" slash\\ newline\nreturn\rtab\t', "\0\b\f\x1f\x7f", "বাংলা 😀 𐐀", "\u2028\u2029", "end", "list", '"); print("injected"); //', '</script><img src=x onerror=alert(1)>']
ROUNDTRIP_INTS = [str(-(2**63)), str(2**63 - 1), "9007199254740993", "0", "-1"]


def literal_evidence(evidence, value, compiler):
    object_fields(value, ["entry", "files", "commands"], "ordinary literal roundtrips")
    expected_source = "\n".join("print(" + json.dumps(t, ensure_ascii=True) + ");" for t in ROUNDTRIP_TEXT) + "\n"
    expected_source += "\n".join("print(" + ("(-9223372036854775807 - 1)" if n == str(-(2**63)) else n) + ");" for n in ROUNDTRIP_INTS) + "\n"
    require(evidence.read(value["entry"], "actual literal roundtrip source", 1_048_576) == expected_source.encode("utf-8"), "literal source cannot inject statements")
    object_fields(value["files"], ["ast", "reference", "vm"], "literal engines")
    object_fields(value["commands"], ["ast", "reference", "vm"], "literal commands")
    for engine, flags in (("ast", []), ("reference", ["--ir-reference"]), ("vm", ["--ir-vm"])):
        require(value["commands"][engine] == [compiler["path"], "project-run", value["entry"]["path"], *flags, "--explicit-io", "--metrics", "--json"], "literal roundtrip command")
        report = component_json(evidence, value["files"][engine], "actual literal engine result", 16 * 1_048_576)
        require(report["schema_version"] == "origin.execution/0.17" and report["output"] == ROUNDTRIP_TEXT + ROUNDTRIP_INTS, "actual parser/executor literal roundtrips")


def audit_corpus_requests(cases, props, specification, smoke_only):
    require([case["name"] for case in cases] == (CASE_NAMES[:2] if smoke_only else CASE_NAMES), "closed ordered component corpus")
    require(specification["fixture_version"] == "origin.inventory-fixtures/1" and specification["source"] == "inventory.origin"
            and specification["props"] == "props.json" and [t["name"] for t in specification["transitions"]] == list(TRANSITIONS), "closed transition fixture identity")
    require(len(props["items"]) == 16 and props["items"][0]["id"] == "9007199254740993" and props["items"][4]["title"] == "বাংলা খাতা"
            and props["items"][5]["title"].startswith("🧪"), "fixed multilingual/Int64 fixture coverage")
    table = {case["name"]: case for case in cases}
    require(table["initial-init"]["request"] == {"schema_version": "origin.component-invoke/0.1", "role": "init", "arguments": [props]}, "actual initial typed Props request")
    initial = {"revision": "0", "stocks": [item["initial_stock"] for item in props["items"]], "query": "", "low_only": False,
               "sort": {"variant": "Sku", "fields": {}}, "theme": {"variant": "System", "fields": {}}, "selected_id": "0", "changed_id": "0"}
    require(table["initial-init"]["expected"] == {"status": "ok", "value": initial, "user_error": None}, "independent initial-state oracle")
    require(table["initial-view"]["request"]["arguments"] == [props, initial], "fresh view observes initial candidate")
    if smoke_only:
        return
    state = initial
    for index, transition in enumerate(specification["transitions"]):
        case = table[transition["name"]]
        require(case["request"] == {"schema_version": "origin.component-invoke/0.1", "role": "update", "arguments": [props, state, transition["event"]]}, "ordered exact transition input/committed-state chain")
        require(case["expected"]["status"] == ("ok" if index < 13 else "component_error"), "fixed success/rejection transition coverage")
        if index < 13:
            candidate = case["expected"]["value"]
            require(candidate["revision"] == str(int(state["revision"]) + 1), "monotonic exact State revision")
            require(table[transition["name"] + "-view"]["request"]["arguments"] == [props, candidate], "separate fresh view candidate check")
            state = candidate
    errors = {"reject-unknown-item": "id", "reject-step-size": "delta", "reject-negative-stock": "stock", "reject-long-filter": "query",
              "invalid-props": "props", "invalid-state": "state", "revision-exhausted": "revision", "stock-maximum": "stock"}
    for name, field in errors.items():
        expected = table[name]["expected"]
        require(expected["status"] == "component_error" and expected["value"] is None
                and expected["user_error"]["variant"] == "Invalid" and expected["user_error"]["fields"]["field"] == field, "fixed typed domain rejection oracle")
    large = table["large-value-view"]["expected"]["value"]
    require(large["total_text"] == "160000000000000.00" and large["units_text"] == "16000000", "exact above-JS-safe-integer derived money oracle")
    hostile = table["hostile-text-view"]["expected"]["value"]
    require(hostile["title"] == "<img src=x onerror=alert(1)>" and any(r["title"] == "<script>alert(2)</script>" for r in hostile["rows"]), "literal hostile markup retained as Text")
    unicode = table["unicode-filter"]["expected"]["value"]
    require(len(unicode["rows"]) == 1 and unicode["rows"][0]["key"] == props["items"][5]["id"], "Unicode filter oracle")


def inventory_semantics(request):
    """Independent bounded application oracle, never a general ORIGIN evaluator."""
    role, args = request["role"], request["arguments"]
    props = args[0]
    def ok(value):
        return {"status": "ok", "value": value, "user_error": None}
    def err(field, message):
        return {"status": "component_error", "value": None, "user_error": {"variant": "Invalid", "fields": {"field": field, "message": message}}}
    items = props["items"]
    valid = (0 < len(props["title"]) <= 80 and len(props["currency"]) == 3 and 0 < len(items) <= 16
             and len({item["id"] for item in items}) == len(items)
             and all(int(item["id"]) > 0 and 0 < len(item["title"]) <= 128 and 0 <= int(item["price_cents"]) <= 1_000_000_000
                     and 0 <= int(item["initial_stock"]) <= 1_000_000 and 0 <= int(item["low_threshold"]) <= 1_000_000 for item in items))
    if not valid:
        return err("props", "Use 1–16 unique items with bounded prices and stock." if role == "init" else "Inventory properties are invalid.")
    initial = {"revision": "0", "stocks": [i["initial_stock"] for i in items], "query": "", "low_only": False,
               "sort": {"variant": "Sku", "fields": {}}, "theme": {"variant": "System", "fields": {}}, "selected_id": "0", "changed_id": "0"}
    if role == "init":
        return ok(initial)
    state = args[1]
    identifiers = {item["id"] for item in items}
    if (int(state["revision"]) < 0 or len(state["stocks"]) != len(items) or len(state["query"]) > 64
            or any(not 0 <= int(stock) <= 1_000_000 for stock in state["stocks"])
            or any(state[field] != "0" and state[field] not in identifiers for field in ("selected_id", "changed_id"))):
        return err("state", "Inventory state is invalid.")
    if role == "update":
        if state["revision"] == str(2**63 - 1):
            return err("revision", "The session revision is exhausted.")
        next_state = copy.deepcopy(state)
        next_state["changed_id"] = "0"
        event, fields = args[2]["variant"], args[2]["fields"]
        if event == "Adjust":
            delta = int(fields["delta"])
            if abs(delta) != 1:
                return err("delta", "Change stock by exactly one unit.")
            selected = next((index for index, item in enumerate(items) if item["id"] == fields["id"]), None)
            if selected is None:
                return err("id", "That item is not in this inventory.")
            stock = int(state["stocks"][selected]) + delta
            if stock < 0 or stock > 1_000_000:
                return err("stock", "Stock must stay between zero and one million.")
            next_state["stocks"][selected], next_state["changed_id"] = str(stock), fields["id"]
        elif event == "Filter":
            if len(fields["query"]) > 64:
                return err("query", "Search is limited to 64 characters.")
            next_state["query"] = fields["query"]
        elif event == "Select":
            if fields["id"] != "0" and fields["id"] not in identifiers:
                return err("id", "That item is not in this inventory.")
            next_state["selected_id"] = fields["id"]
        elif event == "Reset":
            next_state = initial
        else:
            key, field = {"LowOnly": ("low_only", "enabled"), "SortBy": ("sort", "order"), "SetTheme": ("theme", "theme")}[event]
            next_state[key] = copy.deepcopy(fields[field])
        next_state["revision"] = str(int(state["revision"]) + 1)
        return ok(next_state)
    require(role == "view", "inventory oracle fixed role")
    stocks = list(map(int, state["stocks"]))
    values = [int(item["price_cents"]) * stock for item, stock in zip(items, stocks)]
    indices = sorted(range(len(items)), key=lambda index: int(items[index]["id"]) if state["sort"]["variant"] == "Sku" else stocks[index] if state["sort"]["variant"] == "Stock" else -values[index])
    def money(value):
        whole, fraction = divmod(value, 100)
        return str(whole) + "." + str(fraction).zfill(2)
    rows = []
    for index in indices:
        item, stock = items[index], stocks[index]
        low = stock <= int(item["low_threshold"])
        if state["query"] not in item["title"] or state["low_only"] and not low:
            continue
        rows.append({"key": item["id"], "title": item["title"], "price_text": money(int(item["price_cents"])), "stock_text": str(stock), "value_text": money(values[index]),
                     "low": low, "selected": item["id"] == state["selected_id"], "can_decrease": stock > 0, "can_increase": stock < 1_000_000})
    shown = str(len(rows)) + " of " + str(len(items))
    low_count = sum(stock <= int(item["low_threshold"]) for item, stock in zip(items, stocks))
    return ok({"title": props["title"], "currency": props["currency"], "revision": state["revision"], "query": state["query"], "low_only": state["low_only"],
               "sort": state["sort"], "theme": state["theme"], "rows": rows, "shown_text": shown, "units_text": str(sum(stocks)), "total_text": money(sum(values)),
               "low_text": str(low_count), "changed_key": "" if state["changed_id"] == "0" else state["changed_id"], "summary": shown + " items shown. " + str(low_count) + " items at low stock."})


def _audit_document(evidence, value):
    object_fields(value, ["report_version", "scope", "smoke_only", "status", "source_manifest", "source_manifest_sha256", "compiler", "native_oracle_profiles",
                         "fixtures", "builds", "cases", "negative_cases", "public_samples", "oracle_literals", "baseline", "benchmark"], "component conformance report")
    require(value["report_version"] == "origin.component-conformance/1" and value["status"] == "passed" and type(value["smoke_only"]) is bool
            and type(value["scope"]) is str and value["scope"], "component conformance status/scope")
    current = source_manifest(evidence.workspace)
    require(value["source_manifest"] == current and value["source_manifest_sha256"] == manifest_sha(current), "component client current full-source binding")
    compiler_path = evidence.file(value["compiler"], "component client compiler")
    require(value["native_oracle_profiles"] == ["debug", "release"] and type(value["builds"]) is list and len(value["builds"]) == 4, "matching-profile native oracle policy")
    products = [build_evidence(evidence, record) for record in value["builds"]]
    require([(p["receipt"]["profile"], p["receipt"]["target"]) for p in products] == [(profile, target) for profile in ("debug", "release") for target in ("native", "wasm32-unknown-unknown")], "four exact profile/target builds")
    manifest = products[0]["manifest"]
    if value["benchmark"] is not None:
        object_fields(value["benchmark"], ["receipt", "process"], "component framework build evidence")
        framework = benchmark_build_evidence(evidence, value["benchmark"]["receipt"])
        build_output = process_evidence(evidence, value["benchmark"]["process"], "pinned framework build", [products[0]["receipt"]["node"]["path"],
            str(evidence.workspace / "tools/component/build-benchmark.mjs"), str(evidence.workspace / "artifacts/component-dependencies"),
            str(Path(value["benchmark"]["receipt"]["path"]).parent), value["source_manifest_sha256"]])
        require(json_bytes(build_output) == {"receipt": value["benchmark"]["receipt"]["path"], "versions": framework["versions"], "bytes": framework["assets"]["svelte.mjs"]["bytes"]}, "actual framework build terminal output")
    else:
        require(value["smoke_only"], "full component client requires actual pinned comparison build")
    require(all(p["manifest"] == manifest and p["receipt"]["compiler"]["path"] == str(compiler_path)
                and p["receipt"]["compiler"]["sha256"] == value["compiler"]["sha256"] for p in products), "shared checked component/compiler across targets")
    require(type(value["fixtures"]) is list and len(value["fixtures"]) == 3, "component fixture inventory")
    fixture_paths = [evidence.file(r, "component fixture", maximum=1_048_576) for r in value["fixtures"]]
    require(fixture_paths == [evidence.workspace / "experiments/component" / name for name in ("inventory.origin", "props.json", "cases.json")], "fixed current fixture files")
    props = component_json(evidence, value["fixtures"][1], "inventory Props fixture", 1_048_576, wire=True)
    specification = component_json(evidence, value["fixtures"][2], "inventory event fixtures", 1_048_576)
    # Parse every request now so corpus chaining never trusts report labels alone.
    parsed_cases = []
    for case in value["cases"]:
        object_fields(case, ["name", "role", "request", "expected", "oracle", "profiles"], "component corpus case")
        request = component_json(evidence, case["request"], "actual typed role request", REQUEST_BYTES, wire=True)
        audit_invoke(manifest, request)
        parsed_cases.append({**case, "request": request})
    audit_corpus_requests(parsed_cases, props, specification, value["smoke_only"])
    baseline = value["baseline"]
    object_fields(baseline, ["requests", "outcomes", "process"], "independent JS baseline")
    require(component_json(evidence, baseline["requests"], "baseline input batch", 18 * 1_048_576) == [{"name": c["name"], "request": c["request"]} for c in parsed_cases], "JS baseline exact typed inputs")
    require(component_json(evidence, baseline["outcomes"], "baseline outcomes", 32 * 1_048_576) == [{"name": c["name"], **c["expected"]} for c in parsed_cases], "actual JS BigInt baseline and declared oracles")
    process_evidence(evidence, baseline["process"], "JS baseline process", [products[0]["receipt"]["node"]["path"], str(evidence.workspace / "tools/component/baseline-run.mjs"), baseline["requests"]["path"], baseline["outcomes"]["path"]])
    compiler = products[0]["receipt"]["compiler"]
    literal_evidence(evidence, value["oracle_literals"], compiler)
    observations, semantics, canonical_semantics = 0, {}, {}
    for case, parsed in zip(value["cases"], parsed_cases):
        request = parsed["request"]
        require(case["role"] == request["role"] and inventory_semantics(request) == oracle_evidence(evidence, case["oracle"], manifest, request, compiler) == case["expected"], "independent application/actual ordinary-source role oracles")
        require(type(case["profiles"]) is list and [p["profile"] for p in case["profiles"]] == ["debug", "release"], "two real component profiles")
        for index, profile in enumerate(case["profiles"]):
            object_fields(profile, ["profile", "native_receipt", "native_query", "wasm_receipt", "observation", "result", "process"], "component profile evidence")
            native, wasm = products[index * 2:index * 2 + 2]
            require(profile["native_receipt"] == value["builds"][index * 2] and profile["wasm_receipt"] == value["builds"][index * 2 + 1], "case exact matching-profile receipts")
            raw_native = process_evidence(evidence, profile["native_query"], "native typed role", [native["receipt"]["product"]["path"], "--invoke", case["request"]["path"]], (0, 1))
            native_result = json_bytes(raw_native)
            audit_result(manifest, request, native_result, profile["native_query"]["returncode"], evidence.workspace)
            host, guest_result = observation_evidence(evidence, profile["observation"], wasm, case["request"], request)
            require(host["terminal"] == "completed" and host["final_observation"] == "available" and host["raw_result"] is not None
                    and host["raw_result"]["path"] == profile["result"]["path"] and host["raw_result"]["sha256"] == profile["result"]["sha256"], "actual completed profile result binding")
            raw_guest = component_json(evidence, profile["result"], "retained component profile response", RESPONSE_BYTES)
            require(deterministic(raw_guest) == deterministic(native_result) and semantic(raw_guest) == case["expected"], "exact native/Wasm role data/counters/frames/IO parity")
            process_evidence(evidence, profile["process"], "component Node supervisor process")
            semantics[(wasm["receipt"]["product"]["sha256"], case["request"]["sha256"])] = native_result
            canonical_semantics[(wasm["receipt"]["product"]["sha256"], json.dumps(request, ensure_ascii=False, sort_keys=True, separators=(",", ":")))] = native_result
            observations += 1
    require([case["name"] for case in value["negative_cases"]] == NEGATIVE_NAMES, "closed malformed/clock/lifecycle/cancel corpus")
    wasm = products[3]
    for case in value["negative_cases"]:
        object_fields(case, ["name", "expected", "clock_mode", "action", "request", "observation", "result", "native_query", "process"], "component adversarial case")
        raw = evidence.read(case["request"], "actual adversarial request", REQUEST_BYTES + 1)
        name = case["name"]
        expected_clock = name.removeprefix("clock-") if name.startswith("clock-") else "real"
        expected_action = "lifecycle" if name in ("duplicate-field", "lifecycle-valid") else "cancel_before_start" if name == "cancel-before-start" else "run"
        require(case["clock_mode"] == expected_clock and case["action"] == expected_action, "fixed hostile-clock/lifecycle modes")
        packet = copy.deepcopy(parsed_cases[0]["request"])
        encoded = lambda data: json.dumps(data, ensure_ascii=False, separators=(",", ":")).encode("utf-8")
        if name == "unknown-field":
            packet["callback"] = "print"
        elif name in ("numeric-int", "noncanonical-int", "overflow-int", "newline-int"):
            packet["arguments"][0]["items"][0]["id"] = {"numeric-int": 42, "noncanonical-int": "01", "overflow-int": str(2**63), "newline-int": "1\n"}[name]
        elif name == "wrong-role":
            packet["role"] = "constructor"
        elif name == "wrong-arity":
            packet["arguments"] = []
        elif name == "future-schema":
            packet["schema_version"] = "origin.component-invoke/future"
        elif name == "unknown-record-field":
            packet["arguments"][0]["unchecked"] = True
        elif name == "oversize-text":
            packet["arguments"][0]["title"] = "x" * (1_048_576 + 1)
        elif name == "wrong-enum":
            packet = {"schema_version": "origin.component-invoke/0.1", "role": "update", "arguments": [packet["arguments"][0], parsed_cases[0]["expected"]["value"], {"variant": "constructor", "fields": {}}]}
        expected_raw = encoded(packet)
        if name == "duplicate-field":
            expected_raw = expected_raw.replace(b'"role":"init"', b'"role":"init","role":"view"')
        elif name == "duplicate-nested-field":
            expected_raw = expected_raw.replace(b'"id":"9007199254740993"', b'"id":"9007199254740993","id":"102"', 1)
        elif name == "wire-depth":
            expected_raw = b"[" * 198 + b"null" + b"]" * 198
        elif name == "invalid-utf8":
            expected_raw = b"\xff"
        elif name == "oversize-request":
            expected_raw = b" " * (REQUEST_BYTES + 1)
        require(raw == expected_raw, "actual independently reconstructed adversarial input")
        parsed = None
        try:
            parsed = json_bytes(raw, wire=True)
        except AuditError:
            pass
        host, result = observation_evidence(evidence, case["observation"], wasm, case["request"], parsed)
        expected = "invalid_request" if case["name"] in NEGATIVE_NAMES[:15] else "rejected" if case["name"] == "oversize-request" else "ok" if case["name"] in ("lifecycle-valid", "clock-above_safe_integer", "clock-above_signed_integer") else "unavailable"
        require(case["expected"] == expected, "adversarial expected outcome is independently fixed")
        if expected in ("ok", "invalid_request"):
            require(host["terminal"] == "completed" and result["status"] == expected, "actual adversarial completed result")
            require(case["result"] is not None and case["result"]["sha256"] == host["raw_result"]["sha256"], "adversarial raw result identity")
            if expected == "ok":
                require(semantic(result) == parsed_cases[0]["expected"], "valid lifecycle/high-clock semantic oracle")
                require(case["native_query"] is None, "no invented negative native process")
            else:
                native = process_evidence(evidence, case["native_query"], "native component admission", [products[2]["receipt"]["product"]["path"], "--invoke", case["request"]["path"]], (2,))
                native_result = json_bytes(native)
                audit_result(manifest, parsed, native_result, 2, evidence.workspace)
                require(native_result == component_json(evidence, case["result"], "Wasm admission raw DTO", RESPONSE_BYTES), "exact native/Wasm admission parity")
        else:
            require(host["terminal"] == expected and host["final_observation"] == "unavailable" and case["result"] is None, "unavailable guest has no fabricated complete result")
            require(case["native_query"] is None, "no invented unavailable native process")
        if case["name"].startswith("clock-above_"):
            base = 2**53 if case["clock_mode"] == "above_safe_integer" else 2**63
            require(host["clock"]["first_ns"] == str(base + 1) and host["clock"]["last_ns"] == str(base + 2), "exact high BigInt clock observations")
        if case["action"] == "lifecycle":
            lifecycle_probes(host["probes"])
        process_evidence(evidence, case["process"], "component adversarial supervisor process")
    require(type(value["public_samples"]) is list, "component public contract captures")
    samples = [evidence.file(r, "component public sample", maximum=96 * 1_048_576) for r in value["public_samples"]]
    require(len(samples) == len(set(samples)) == 7 + len(parsed_cases) * 5 + 33, "complete unique component public sample inventory")
    folder = samples[0].parent
    require(all(p.parent == folder for p in samples) and set(samples) == {p.resolve(strict=True) for p in folder.glob("*.json")}, "no missing/unlisted component public capture")
    names = {profile + "-" + target + "-source.json" for profile in ("debug", "release") for target in ("native", "wasm")}
    names.update(("manifest.json", "source_graph.json", "effects.json"))
    names.update(case["name"] + "-invoke.json" for case in parsed_cases)
    names.update(case["name"] + "-" + profile + "-" + target + ".json" for case in parsed_cases for profile in ("debug", "release") for target in ("native", "wasm"))
    names.update(name + "-negative-native.json" for name in NEGATIVE_NAMES[:15])
    names.update(name + "-negative-result.json" for name in [*NEGATIVE_NAMES[:15], "lifecycle-valid", "clock-above_safe_integer", "clock-above_signed_integer"])
    require({path.name for path in samples} == names, "exact closed component public sample filenames")
    evidence.component_semantics = semantics
    evidence.component_canonical_semantics = canonical_semantics
    evidence.component_manifest = manifest
    evidence.component_builds = products
    evidence.unchanged()
    return {"report_version": "origin.component-audit/1", "status": "passed", "build_receipts": len(products), "cases": len(parsed_cases),
            "profile_observations": observations, "negative_cases": len(value["negative_cases"]), "public_samples": len(samples), "retained_files": len(evidence.files)}


def browser_evidence(evidence, report):
    object_fields(report, ["report_version", "status", "source_manifest_sha256", "host_assets", "environment", "final", "served_headers", "browser_binary", "launch_arguments",
                           "loopback_origin", "attempts", "ui", "retention", "bundle", "bundle_profile", "benchmark"], "component browser report")
    require(report["report_version"] == "origin.component-browser-observations/1" and report["status"] == "captured"
            and report["source_manifest_sha256"] == manifest_sha(evidence.source[0]), "actual component browser current-source binding")
    assets = ["component/" + name for name in ("browser.html", "browser-main.mjs", "browser-worker.mjs", "browser-supervisor.mjs", "controller.mjs", "renderer.mjs", "inventory.css", "host.mjs", "codec.mjs", "binary.mjs", "baseline.mjs", "benchmark-main.mjs", "benchmark.html")] + ["wasm/binary.mjs"]
    object_fields(report["host_assets"], assets, "component browser assets")
    for name in assets:
        raw = evidence.read(report["host_assets"][name], "served component asset", 2 * 1_048_576)
        require(raw == read_bounded(evidence.workspace / "tools" / name, 2 * 1_048_576)[0], "browser uses current audited host bytes")
    require(re.fullmatch(r"http://127\.0\.0\.1:[0-9]{1,5}", report["loopback_origin"]), "component loopback origin")
    environment = report["environment"]
    is_benchmark = report["benchmark"] is not None
    object_fields(environment, ["user_agent", "platform", "language", "cross_origin_isolated", "secure_context", "origin", "clock_kind", "viewport", *(["scheduling_state_start"] if is_benchmark else ["reduced_motion"])], "observed component browser environment")
    require(all(type(environment[k]) is str and environment[k] for k in ("user_agent", "platform", "language", "clock_kind"))
            and environment["origin"] == report["loopback_origin"] and all(type(environment[k]) is bool for k in ("cross_origin_isolated", "secure_context", *([] if is_benchmark else ["reduced_motion"]))), "actual component browser metadata")
    object_fields(environment["viewport"], ["width", "height"], "browser viewport")
    require(all(type(v) is int and 1 <= v <= 16384 for v in environment["viewport"].values()), "bounded actual viewport")
    if is_benchmark:
        scheduling_state(environment["scheduling_state_start"])
    require(report["browser_binary"] == {"path": None, "sha256": None, "unavailable_reason": "browser control does not expose executable provenance"}
            and report["launch_arguments"] == {"value": None, "unavailable_reason": "browser control does not expose launch arguments"}, "unavailable browser tool provenance is disclosed")
    require(report["served_headers"] == {"content_security_policy": "default-src 'none'; script-src 'self' 'wasm-unsafe-eval'; worker-src 'self'; connect-src 'self'; style-src 'self'; img-src 'none'; object-src 'none'; base-uri 'none'; frame-ancestors 'none'; form-action 'none'", "cache_control": "no-store"}, "confined component browser CSP/cache")
    require(report["retention"] == {"attempts": "256", "request_bytes": str(REQUEST_BYTES), "response_bytes": str(RESPONSE_BYTES), "aggregate_bytes": "134217728", "ui_bytes": "16777216"}, "bounded browser retention policy")
    bundle = report["bundle"]
    require(set(bundle) in ({"wasm", "receipt", "manifest", "props", "cases"}, {"wasm", "receipt", "manifest", "props", "cases", "benchmark"}), "fixed component browser bundle")
    build = build_evidence(evidence, bundle["receipt"])
    require(build["receipt"]["target"] == "wasm32-unknown-unknown" and build["receipt"]["profile"] == report["bundle_profile"], "browser actual production component/profile")
    for key, expected in (("wasm", build["receipt"]["product"]), ("manifest", build["receipt"]["component_manifest"])):
        evidence.file(bundle[key], "retained browser " + key)
        require(bundle[key]["sha256"] == expected["sha256"], "browser exact admitted guest/sidecar bytes")
    props = component_json(evidence, bundle["props"], "browser Props", REQUEST_BYTES, wire=True)
    typed_data(build["manifest"], build["manifest"]["models"]["props"], props)
    if "benchmark" in bundle:
        object_fields(bundle["benchmark"], ["receipt", "asset"], "retained comparison bundle")
        framework = benchmark_build_evidence(evidence, bundle["benchmark"]["receipt"])
        evidence.file(bundle["benchmark"]["asset"], "served actual Svelte bundle", maximum=8 * 1_048_576)
        require(bundle["benchmark"]["asset"]["sha256"] == framework["assets"]["svelte.mjs"]["sha256"], "browser actual compiled framework bytes")
    require(not is_benchmark or "benchmark" in bundle, "actual comparison requires a compiled framework receipt")
    require(type(bundle["cases"]) is list and 1 <= len(bundle["cases"]) <= 256, "browser conformance request inventory")
    known = {}
    for case in bundle["cases"]:
        object_fields(case, ["name", "request", "expected_status", "expected_value", "expected_user_error"], "browser closed role case")
        require(case["name"] not in known, "unique browser role case name")
        request = component_json(evidence, case["request"], "browser fixture role request", REQUEST_BYTES, wire=True)
        audit_invoke(build["manifest"], request)
        expected = inventory_semantics(request)
        require(expected == {"status": case["expected_status"], "value": case["expected_value"], "user_error": case["expected_user_error"]}, "browser case independent application oracle")
        known[case["name"]] = request
    require(type(report["attempts"]) is list and 1 <= len(report["attempts"]) <= 256, "actual bounded browser attempts")
    generations, owners, available, not_started, unavailable, native_joins, retained = set(), set(), 0, 0, 0, 0, 0
    settled = []
    for index, attempt in enumerate(report["attempts"]):
        object_fields(attempt, ["index", "request", "request_metadata", "response", "observation"], "actual browser role attempt")
        require(attempt["index"] == str(index), "admitted browser attempt ordering")
        metadata = attempt["request_metadata"]
        object_fields(metadata, ["name", "role", "generation", "worker_identity", "request_sha256", "request_bytes"], "admitted browser role metadata")
        generation = decimal(metadata["generation"], "browser generation", minimum=1)
        require(generation not in generations and (not generations or generation > max(generations)) and metadata["worker_identity"] not in owners, "fresh ordered Worker generation/identity")
        generations.add(generation)
        owners.add(metadata["worker_identity"])
        require(re.fullmatch(r"[0-9a-f]{8}(?:-[0-9a-f]{4}){3}-[0-9a-f]{12}", metadata["worker_identity"]), "actual browser Worker identity")
        raw_request = evidence.read(attempt["request"], "actual admitted browser request", REQUEST_BYTES)
        retained += len(raw_request)
        require(metadata["request_sha256"] == attempt["request"]["sha256"] and metadata["request_bytes"] == str(len(raw_request)), "request retained before Worker effect")
        request = json_bytes(raw_request, wire=True)
        audit_invoke(build["manifest"], request)
        require(request["role"] == metadata["role"], "browser requested fixed role")
        if metadata["name"] in known:
            require(request == known[metadata["name"]], "browser named case exact request data")
        observed = attempt["observation"]
        object_fields(observed, ["name", "role", "generation", "worker_identity", "terminal", "reason", "phase", "guest_status", "final_observation", "memory", "clock", "raw_sha256", "raw_bytes"], "settled browser role observation")
        require(all(observed[k] == metadata[k] for k in ("name", "role", "generation", "worker_identity")), "no foreign/stale result adoption into retained attempt")
        require(observed["terminal"] in ("completed", "unavailable", "cancelled", "terminated", "timeout", "rejected", "host_failure")
                and observed["guest_status"] in (None, "0", "1", "2", "3")
                and observed["phase"] in ("starting", "instantiate", "request", "run", "response", "done"), "browser role terminal vocabulary")
        if observed["memory"] is not None:
            memory_observation(observed["memory"], build["inventory"])
        raw, normalized = None, None
        if attempt["response"] is not None:
            raw = evidence.read(attempt["response"], "actual browser role response", RESPONSE_BYTES)
            retained += len(raw)
            require(observed["raw_sha256"] == attempt["response"]["sha256"] and observed["raw_bytes"] == str(len(raw)), "complete browser raw byte retention")
            if observed["terminal"] == "completed":
                normalized = audit_result(build["manifest"], request, json_bytes(raw), observed["guest_status"], evidence.workspace)
        else:
            require(observed["raw_sha256"] is None and observed["raw_bytes"] is None, "no invented browser response")
        if observed["terminal"] == "completed":
            require(normalized is not None and observed["reason"] is None
                    and observed["final_observation"] == final_observation(normalized), "stage/actual facts determine complete browser observation")
            clock_observation(observed["clock"], normalized if normalized["metrics"] is not None else None, completed=True)
            if normalized["stage"] == "admission":
                not_started += 1
            else:
                available += 1
                if normalized["status"] in ("ok", "component_error"):
                    require(semantic(normalized) == inventory_semantics(request), "independent interactive inventory semantic oracle")
                semantic_key = build["receipt"]["product"]["sha256"], attempt["request"]["sha256"]
                native = evidence.component_semantics.get(semantic_key)
                if native is None:
                    # Canonical JSON key order may differ, but only the exact
                    # same typed request/source/profile receives a native join.
                    native = evidence.component_canonical_semantics.get((semantic_key[0], json.dumps(request, ensure_ascii=False, sort_keys=True, separators=(",", ":"))))
                if native is not None:
                    require(deterministic(native) == deterministic(json_bytes(raw)), "browser/native exact nonelapsed entry observations")
                    native_joins += 1
        else:
            require(observed["final_observation"] == "unavailable" and type(observed["reason"]) is str and observed["reason"], "browser failure cannot invent final ledger")
            if observed["clock"] is not None:
                clock_observation(observed["clock"])
            unavailable += 1
        settled.append({"name": metadata["name"], "role": metadata["role"], "generation": metadata["generation"], "terminal": observed["terminal"],
                        "final_observation": observed["final_observation"], "guest_status": observed["guest_status"]})
    require(retained <= 128 * 1_048_576, "browser aggregate retained request/response capacity")
    require(type(report["ui"]) is list and (len(report["ui"]) == 0 if is_benchmark else 1 <= len(report["ui"]) <= 256), "bounded browser UI records")
    require(sum(len(json.dumps(ui, ensure_ascii=False).encode("utf-8")) for ui in report["ui"]) <= 16 * 1_048_576, "UI evidence aggregate capacity")
    for ui in report["ui"]:
        object_fields(ui, ["events", "roles", "samples", "controller", "renderer", "view", "active_element", "viewport", "violations", "uses_text_content", "timing_scope"], "component UI observations")
        require(ui["roles"] == settled and ui["uses_text_content"] is True and type(ui["events"]) is list and len(ui["events"]) <= 256, "UI observations bind actual settled roles")
        if ui["view"] is not None:
            typed_data(build["manifest"], build["manifest"]["models"]["view"], ui["view"])
        require(type(ui["timing_scope"]) is str and "not paint or INP" in ui["timing_scope"], "inclusive role timing scope disclosed")
    final = report["final"]
    object_fields(final, ["status", "attempts", "ui_records", "violations", "ui"], "component browser final record")
    require(final["status"] == "captured" and type(final["attempts"]) is int and final["attempts"] == len(report["attempts"])
            and type(final["ui_records"]) is int and final["ui_records"] == len(report["ui"])
            and final["ui"] == {"uses_text_content": True, "workers_disposed_after_terminal": True, **({"benchmark": True} if is_benchmark else {})}, "all browser attempts settled before final capture")
    require(type(final["violations"]) is list and len(final["violations"]) <= 32, "actual bounded CSP observations")
    for violation in final["violations"]:
        object_fields(violation, ["directive", "blocked_uri", "source_file", "line", "column", "disposition"], "component CSP violation")
        require(all(type(v) is (int if k in ("line", "column") else str) for k, v in violation.items()), "actual CSP violation types")
    comparison = None
    if is_benchmark:
        comparison = benchmark_measurements(report["benchmark"], len(report["attempts"]))
        require(report["benchmark"]["framework_receipt_sha256"] == bundle["benchmark"]["receipt"]["sha256"]
                and report["benchmark"]["violations"] == final["violations"], "comparison receipt/CSP capture identity")
        adjust_index = next(index for index, case in enumerate(bundle["cases"]) if case["name"] == "adjust-large-id")
        payloads = [("program.wasm", bundle["wasm"]), ("manifest.json", bundle["manifest"]), ("props.json", bundle["props"]),
                    ("case/" + str(adjust_index) + "/request.json", bundle["cases"][adjust_index]["request"]), ("benchmark/svelte.mjs", bundle["benchmark"]["asset"])]
        require(report["benchmark"]["local_uncompressed_asset_payloads"] == [{"url": url, "sha256": record["sha256"], "bytes": record["bytes"]} for url, record in payloads], "actual selected uncompressed fetched payload inventory")
        require(all(attempt["observation"]["terminal"] == "completed" and attempt["observation"]["guest_status"] == "0" for attempt in report["attempts"]), "comparison roles all genuinely return Ok")
        require([attempt["request_metadata"]["role"] for attempt in report["attempts"]] == ["init", "view", "update", "view"] * 11, "four fresh roles per actual repetition")
    return {"attempts": len(report["attempts"]), "available": available, "not_started": not_started, "unavailable": unavailable,
            "native_counter_joins": native_joins, "semantic_scope": "bounded fixed inventory oracle for all typed normal outcomes; actual matching-profile native joins only where retained",
            "ui_scope": "retained host self-observations; actual DOM/keyboard tool evidence is separate", "benchmark": comparison}


def browser_control_url(report, url):
    suffix = "benchmark.html" if report["benchmark"] is not None else ""
    return re.fullmatch(re.escape(report["loopback_origin"]) + r"/s/[0-9a-f]{48}/" + re.escape(suffix), url) is not None


def browser_control_evidence(evidence, value, report):
    object_fields(value, ["report_version", "browser_id", "browser_type", "tab_id", "url", "title", "screenshot", "dom", "capture_source", "execution_trigger", "screenshot_mime"], "actual component browser control capture")
    require(value["report_version"] == "origin.browser-control-capture/1" and value["browser_type"] == "iab" and value["capture_source"] == "actual cua_repl browser APIs"
            and value["screenshot_mime"] == "image/jpeg" and type(value["execution_trigger"]) is str and value["execution_trigger"], "actual browser control provenance")
    require(browser_control_url(report, value["url"]) and type(value["title"]) is str, "actual browser control tab/origin/profile")
    screenshot = evidence.read(value["screenshot"], "actual component browser screenshot", 10 * 1_048_576)
    require(screenshot[:3] == b"\xff\xd8\xff", "retained actual JPEG screenshot")
    dom = evidence.read(value["dom"], "actual component DOM snapshot", 2 * 1_048_576).decode("utf-8")
    require(("Local comparison retained: 2 warmups and 9 samples." in dom if report["benchmark"] is not None else "Session record saved." in dom and "Inventory" in dom), "actual saved workbench/comparison DOM")
    return {"dom_sha256": value["dom"]["sha256"], "screenshot_sha256": value["screenshot"]["sha256"],
            "scope": "actual final workbench DOM/screenshot; specific keyboard/cancel/stale actions require their own actual tool captures"}


def audit(report, workspace=ROOT, artifact_root=None, browser_report=None, browser_control=None):
    evidence = Evidence(workspace, artifact_root)
    path = Path(report).resolve(strict=True)
    raw, _, digest = read_bounded(path, 32 * 1_048_576)
    evidence.file({"path": str(path), "sha256": digest}, "component report", maximum=32 * 1_048_576)
    result = _audit_document(evidence, json_bytes(raw))
    if browser_report is not None:
        raw, _, digest = read_bounded(browser_report, 32 * 1_048_576)
        evidence.file({"path": str(Path(browser_report).resolve()), "sha256": digest}, "component browser report", maximum=32 * 1_048_576)
        browser = json_bytes(raw)
        result["browser"] = browser_evidence(evidence, browser)
        if browser_control is not None:
            raw, _, digest = read_bounded(browser_control, 4 * 1_048_576)
            evidence.file({"path": str(Path(browser_control).resolve()), "sha256": digest}, "component browser control", maximum=4 * 1_048_576)
            result["browser_control"] = browser_control_evidence(evidence, json_bytes(raw), browser)
    else:
        require(browser_control is None, "browser control requires matching browser report")
    evidence.unchanged()
    result["retained_files"] = len(evidence.files)
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--report", type=Path, default=Path(os.environ.get("ORIGIN_ARTIFACT_DIR", ROOT / "artifacts")) / "component-demo/provenance.json")
    parser.add_argument("--artifact-root", type=Path)
    parser.add_argument("--browser-report", type=Path)
    parser.add_argument("--browser-control", type=Path)
    args = parser.parse_args()
    print(json.dumps(audit(args.report, artifact_root=args.artifact_root, browser_report=args.browser_report, browser_control=args.browser_control), indent=2))


if __name__ == "__main__":
    main()
