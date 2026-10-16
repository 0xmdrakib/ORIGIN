"""Independent current-Source useful composition evidence consumer.

Never import a producer/business model, execute a receipt command, or derive
expected outcomes from recorded output. Current manifests/IR/effects/builds,
typed inputs, recursive result costs and ordinary Source transcripts are joined
independently; this is a fixed application oracle, not a general interpreter.
"""
import argparse
import copy
import hashlib
import json
from pathlib import Path
import re

import audit_component as g
from demo_support import ARTIFACT_ROOT

ROOT = Path(__file__).resolve().parents[1]
LOCAL_FILES = ("app.origin", "details.origin", "table.origin", "ui.origin")
PREFIX = "__origin_inventory_composition_oracle_"
TRANSCRIPT = "origin.inventory-composition-source-transcript/1"
PROCESS_FIELDS = ("command", "returncode", "stdout", "stderr", "wall_ns", "capture_failure", "scope")
TABLE_NAMES = (
    "initial-init", "initial-view", "adjust-large-id", "adjust-large-id-view",
    "filter-bengali", "filter-bengali-view", "clear-filter", "clear-filter-view",
    "low-stock", "low-stock-view", "all-stock", "all-stock-view", "sort-stock",
    "sort-stock-view", "sort-value", "sort-value-view", "select-large-id",
    "select-large-id-view", "dark-theme", "dark-theme-view", "light-theme",
    "light-theme-view", "system-theme", "system-theme-view", "empty-filter-result",
    "empty-filter-result-view", "reset", "reset-view", "reject-unknown-item",
    "reject-step-size", "reject-negative-stock", "reject-long-filter", "invalid-props",
    "invalid-state", "revision-exhausted", "stock-maximum", "large-value-init",
    "large-value-view", "hostile-text-init", "hostile-text-view", "unicode-filter",
)
SEED_NAMES = ("init", "view-initial", "no-selection-increase", "select-large-id",
              "view-selected", "details-increase", "view-increased", "filter-bengali",
              "view-filtered-selected", "close-details", "view-closed")
EXTRA_NAMES = (
    "details-decrease", "view-after-decrease", "details-close", "view-after-close",
    "details-decrease-zero", "details-increase-max", "view-selected-zero",
    "view-selected-max", "no-selection-decrease", "details-close-none",
    "view-selected-filtered-out", "view-selected-low-only-hidden", "view-selected-empty-table",
    "view-selected-hostile-text", "invalid-props-view-empty", "invalid-props-view-duplicate",
    "invalid-props-view-title", "invalid-state-view-length", "invalid-state-view-selected",
    "invalid-state-view-changed", "invalid-state-view-query", "invalid-state-view-negative-stock",
    "invalid-state-view-overflow-stock", "invalid-state-view-negative-revision",
    "details-invalid-state-before-adjust", "details-invalid-props-before-close",
    "details-revision-exhausted",
)
CASE_NAMES = tuple("seed-" + name for name in SEED_NAMES) + tuple("table-" + name for name in TABLE_NAMES) + EXTRA_NAMES
REQUEST_BYTES, RESPONSE_BYTES = 18 * 1_048_576, 64 * 1_048_576
MAX_I64, LARGE_ID = 9223372036854775807, "9007199254740993"


def outcome(value=None, field=None, message=None):
    return {"status": "ok" if field is None else "component_error", "value": value,
            "user_error": None if field is None else {"variant": "Invalid", "fields": {"field": field, "message": message}}}


def enum(name, **fields):
    return {"variant": name, "fields": fields}


def initial_state(props):
    return {"revision": "0", "stocks": [item["initial_stock"] for item in props["items"]],
            "query": "", "low_only": False, "sort": enum("Sku"), "theme": enum("System"),
            "selected_id": "0", "changed_id": "0"}


def properties_valid(props):
    if len(props["title"]) not in range(1, 81) or len(props["currency"]) != 3 or len(props["items"]) not in range(1, 17):
        return False
    for index, item in enumerate(props["items"]):
        if int(item["id"]) <= 0 or len(item["title"]) not in range(1, 129):
            return False
        if int(item["price_cents"]) not in range(0, 1_000_000_001):
            return False
        if int(item["initial_stock"]) not in range(0, 1_000_001) or int(item["low_threshold"]) not in range(0, 1_000_001):
            return False
        if any(item["id"] == earlier["id"] for earlier in props["items"][:index]):
            return False
    return True


def item_index(props, identity):
    for index, item in enumerate(props["items"]):
        if item["id"] == identity:
            return index
    return -1


def state_valid(props, state):
    if int(state["revision"]) < 0 or len(state["stocks"]) != len(props["items"]) or len(state["query"]) > 64:
        return False
    if any(int(stock) not in range(0, 1_000_001) for stock in state["stocks"]):
        return False
    return all(identity == "0" or item_index(props, identity) >= 0 for identity in (state["selected_id"], state["changed_id"]))


def table_behavior(role, props, state=None, event=None):
    """Independent ordinary Source semantics after checked typed admission.

    Follow Source validation order and stable insertion ordering explicitly.
    Bounds make all arithmetic here fit signed Int64, including sixteen values
    at one billion cents times one million units (1.6e16 total cents).
    """
    if not properties_valid(props):
        message = "Use 1–16 unique items with bounded prices and stock." if role == "init" else "Inventory properties are invalid."
        return outcome(field="props", message=message)
    if role == "init":
        return outcome(initial_state(props))
    if not state_valid(props, state):
        return outcome(field="state", message="Inventory state is invalid.")
    if role == "update":
        if int(state["revision"]) == MAX_I64:
            return outcome(field="revision", message="The session revision is exhausted.")
        candidate = copy.deepcopy(state)
        candidate["changed_id"] = "0"
        kind, fields = event["variant"], event["fields"]
        if kind == "Adjust":
            if fields["delta"] not in ("-1", "1"):
                return outcome(field="delta", message="Change stock by exactly one unit.")
            index = item_index(props, fields["id"])
            if index < 0:
                return outcome(field="id", message="That item is not in this inventory.")
            stock = int(state["stocks"][index]) + int(fields["delta"])
            if stock not in range(0, 1_000_001):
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
            if fields["id"] != "0" and item_index(props, fields["id"]) < 0:
                return outcome(field="id", message="That item is not in this inventory.")
            candidate["selected_id"] = fields["id"]
        elif kind == "SetTheme":
            candidate["theme"] = copy.deepcopy(fields["theme"])
        elif kind == "Reset":
            candidate = initial_state(props)
        else:
            raise ValueError("unrecognized checked table Event")
        candidate["revision"] = str(int(state["revision"]) + 1)
        return outcome(candidate)
    if role != "view":
        raise ValueError("fixed admitted role required")
    units = total = low_count = 0
    keys = []
    for item, stock_text in zip(props["items"], state["stocks"]):
        stock = int(stock_text)
        value = int(item["price_cents"]) * stock
        units += stock
        total += value
        low_count += int(stock <= int(item["low_threshold"]))
        keys.append({"Sku": int(item["id"]), "Stock": stock, "Value": -value}[state["sort"]["variant"]])
    order = list(range(len(keys)))
    for index in range(1, len(order)):
        cursor = index
        while cursor > 0 and keys[order[cursor]] < keys[order[cursor - 1]]:
            order[cursor - 1], order[cursor] = order[cursor], order[cursor - 1]
            cursor -= 1
    def money(cents):
        whole, fraction = divmod(cents, 100)
        return str(whole) + "." + str(fraction).rjust(2, "0")
    rows = []
    for index in order:
        item, stock = props["items"][index], int(state["stocks"][index])
        low = stock <= int(item["low_threshold"])
        matches = not state["query"] or len(item["title"].split(state["query"])) > 1
        if matches and (not state["low_only"] or low):
            rows.append({"key": item["id"], "title": item["title"], "price_text": money(int(item["price_cents"])),
                         "stock_text": str(stock), "value_text": money(int(item["price_cents"]) * stock),
                         "low": low, "selected": item["id"] == state["selected_id"],
                         "can_decrease": stock > 0, "can_increase": stock < 1_000_000})
    shown = str(len(rows)) + " of " + str(len(props["items"]))
    return outcome({"title": props["title"], "currency": props["currency"], "revision": state["revision"],
                    "query": state["query"], "low_only": state["low_only"], "sort": copy.deepcopy(state["sort"]),
                    "theme": copy.deepcopy(state["theme"]), "rows": rows, "shown_text": shown,
                    "units_text": str(units), "total_text": money(total), "low_text": str(low_count),
                    "changed_key": "" if state["changed_id"] == "0" else state["changed_id"],
                    "summary": shown + " items shown. " + str(low_count) + " items at low stock."})


def details_tree(props, state):
    """Called only after successful table validation on these same values."""
    def text(key, value):
        return enum("Text", key=key, value=value)
    def button(key, label, enabled, name):
        return enum("Button", key=key, label=label, enabled=enabled, event=enum(name))
    if state["selected_id"] == "0":
        children = [text("selection-empty", "Select an item to review stock.")]
    else:
        index = item_index(props, state["selected_id"])
        if index < 0:
            raise ValueError("projection cannot follow failed validation")
        item, stock = props["items"][index], state["stocks"][index]
        children = [text("selection-title", "Selected: " + item["title"]),
                    text("selection-sku", "SKU " + item["id"]), text("selection-stock", "Stock: " + stock),
                    button("selection-decrease", "Decrease stock", int(stock) > 0, "Decrease"),
                    button("selection-increase", "Increase stock", int(stock) < 1_000_000, "Increase"),
                    button("selection-close", "Close details", True, "Close")]
    return {"root": enum("Group", key="selection-panel", children=children)}


def parent_behavior(request):
    args, role = request["arguments"], request["role"]
    props = args[0]["table"]
    if role == "init":
        child = table_behavior(role, props)
    else:
        state = args[1]["table"]
        if role == "view":
            table = table_behavior(role, props, state)
            return outcome({"table": table["value"], "details": details_tree(props, state)}) if table["status"] == "ok" else table
        event = args[2]
        if event["variant"] == "Table":
            mapped = event["fields"]["event"]
        else:
            detail = event["fields"]["event"]["variant"]
            mapped = enum("Select", id="0") if detail == "Close" else enum("Adjust", id=state["selected_id"], delta="1" if detail == "Increase" else "-1")
        child = table_behavior(role, props, state, mapped)
    return outcome({"table": child["value"]}) if child["status"] == "ok" else child


def packet(props, role, state=None, event=None):
    arguments = [copy.deepcopy(props)]
    if state is not None:
        arguments.append(copy.deepcopy(state))
    if event is not None:
        arguments.append(copy.deepcopy(event))
    return {"schema_version": "origin.component-invoke/0.1", "role": role, "arguments": arguments}


def detail(name):
    return enum("Details", event=enum(name))


def independent_seed_requests(props):
    base = {"table": initial_state(props["table"])}
    selected_request = packet(props, "update", base, enum("Table", event=enum("Select", id=LARGE_ID)))
    selected = parent_behavior(selected_request)["value"]
    increased_request = packet(props, "update", selected, detail("Increase"))
    increased = parent_behavior(increased_request)["value"]
    filter_request = packet(props, "update", increased, enum("Table", event=enum("Filter", query="বাংলা")))
    filtered = parent_behavior(filter_request)["value"]
    close_request = packet(props, "update", filtered, detail("Close"))
    closed = parent_behavior(close_request)["value"]
    return dict(zip(SEED_NAMES, [packet(props, "init"), packet(props, "view", base),
        packet(props, "update", base, detail("Increase")), selected_request, packet(props, "view", selected),
        increased_request, packet(props, "view", increased), filter_request, packet(props, "view", filtered),
        close_request, packet(props, "view", closed)]))


def independent_extra_requests(props):
    base = {"table": initial_state(props["table"])}
    selected = copy.deepcopy(base)
    selected["table"]["selected_id"] = LARGE_ID
    rows = {}
    def add(name, role, state, event=None, supplied=None):
        rows[name] = packet(props if supplied is None else supplied, role, state, event)
    decrease = packet(props, "update", selected, detail("Decrease"))
    rows["details-decrease"] = decrease
    add("view-after-decrease", "view", parent_behavior(decrease)["value"])
    close = packet(props, "update", selected, detail("Close"))
    rows["details-close"] = close
    add("view-after-close", "view", parent_behavior(close)["value"])
    zero = copy.deepcopy(base)
    zero["table"]["selected_id"] = "109"
    maximum = copy.deepcopy(selected)
    maximum["table"]["stocks"][0] = "1000000"
    add("details-decrease-zero", "update", zero, detail("Decrease"))
    add("details-increase-max", "update", maximum, detail("Increase"))
    add("view-selected-zero", "view", zero)
    add("view-selected-max", "view", maximum)
    add("no-selection-decrease", "update", base, detail("Decrease"))
    add("details-close-none", "update", base, detail("Close"))
    for name, field, value in (("view-selected-filtered-out", "query", "বাংলা"),
        ("view-selected-low-only-hidden", "low_only", True), ("view-selected-empty-table", "query", "not-in-this-catalog")):
        state = copy.deepcopy(selected)
        state["table"][field] = value
        add(name, "view", state)
    hostile = copy.deepcopy(props)
    hostile["table"]["title"] = "<img src=x onerror=alert(1)>"
    hostile["table"]["items"][0]["title"] = "<script>alert(2)</script>"
    add("view-selected-hostile-text", "view", selected, supplied=hostile)
    invalid_props = []
    for name in ("empty", "duplicate", "title"):
        supplied = copy.deepcopy(props)
        if name == "empty":
            supplied["table"]["items"] = []
        elif name == "duplicate":
            supplied["table"]["items"][1]["id"] = LARGE_ID
        else:
            supplied["table"]["title"] = ""
        invalid_props.append(supplied)
        add("invalid-props-view-" + name, "view", selected, supplied=supplied)
    for name, field, value in (("length", "stocks", []), ("selected", "selected_id", str(MAX_I64)),
        ("changed", "changed_id", str(MAX_I64)), ("query", "query", "x" * 65),
        ("negative-stock", "stocks", ["-1", *base["table"]["stocks"][1:]]),
        ("overflow-stock", "stocks", ["1000001", *base["table"]["stocks"][1:]]),
        ("negative-revision", "revision", "-1")):
        state = copy.deepcopy(selected)
        state["table"][field] = value
        add("invalid-state-view-" + name, "view", state)
    invalid_state = copy.deepcopy(base)
    invalid_state["table"]["stocks"] = []
    add("details-invalid-state-before-adjust", "update", invalid_state, detail("Decrease"))
    add("details-invalid-props-before-close", "update", selected, detail("Close"), invalid_props[0])
    exhausted = copy.deepcopy(selected)
    exhausted["table"]["revision"] = str(MAX_I64)
    add("details-revision-exhausted", "update", exhausted, detail("Increase"))
    if tuple(rows) != EXTRA_NAMES:
        raise ValueError("independent27-case inventory construction")
    return rows


def normalized_source_tokens(source):
    """Compare actual program tokens, retaining literal contents and all code.

    Only whitespace and // comments are ignored. This is a comparison grammar
    for this fixed generated suffix, not a replacement ORIGIN parser/typechecker.
    """
    result, cursor = [], 0
    decoder = json.JSONDecoder()
    while cursor < len(source):
        if source[cursor].isspace():
            cursor += 1
            continue
        if source.startswith("//", cursor):
            end = source.find("\n", cursor)
            cursor = len(source) if end < 0 else end + 1
            continue
        if source[cursor] == '"':
            value, count = decoder.raw_decode(source[cursor:])
            if type(value) is not str:
                raise ValueError("source literal token")
            value.encode("utf-8", errors="strict")
            result.append(("text", value))
            cursor += count
            continue
        matched = re.match(r"[A-Za-z_][A-Za-z0-9_]*|[0-9]+|::|->|=>|[{}()\[\].:,;<>+\-]", source[cursor:])
        if matched is None:
            raise ValueError("unexpected appended source token at " + str(cursor))
        result.append(("token", matched[0]))
        cursor += len(matched[0])
        if len(result) > 262_144:
            raise ValueError("bounded appended source token inventory")
    return result


def type_name(manifest, type_id, cache=None):
    cache = {} if cache is None else cache
    if type_id in cache:
        return cache[type_id]
    row = manifest["types"][int(type_id)]
    kind = row["kind"]
    if kind in ("int", "bool", "text"):
        name = {"int": "Int", "bool": "Bool", "text": "Text"}[kind]
    elif kind == "list":
        name = "List<" + type_name(manifest, row["element"], cache) + ">"
    else:
        module, nominal = row["runtime_name"].split("#")
        alias = {"app.origin": "", "table.origin": "table.", "details.origin": "details.", "ui.origin": "ui.", "std:result": "result."}[module]
        name = alias + nominal
        if row["arguments"]:
            name += "<" + ",".join(type_name(manifest, child, cache) for child in row["arguments"]) + ">"
    cache[type_id] = name
    return name


def literal(manifest, type_id, value):
    row = manifest["types"][int(type_id)]
    kind = row["kind"]
    if kind == "int":
        return "(-9223372036854775807 - 1)" if value == "-9223372036854775808" else value
    if kind == "bool":
        return "true" if value else "false"
    if kind == "text":
        return json.dumps(value, ensure_ascii=True)
    if kind == "list":
        return "[" + ",".join(literal(manifest, row["element"], child) for child in value) + "]"
    constructor = type_name(manifest, type_id)
    if kind == "record":
        fields = row["fields"]
    else:
        variant = next(item for item in row["variants"] if item["name"] == value["variant"])
        constructor = constructor.replace("<", "::<", 1) + "::" + variant["name"]
        fields, value = variant["fields"], value["fields"]
    return constructor + "(" + ",".join(field["name"] + ":" + literal(manifest, field["type_id"], value[field["name"]]) for field in fields) + ")"


def emit(manifest, type_id, expression):
    if manifest["types"][int(type_id)]["kind"] in ("int", "bool", "text"):
        return "print(" + expression + ");"
    return PREFIX + "emit_" + type_id + "(" + expression + ");"


def expected_suffix(manifest, request):
    """Complete independently reconstructed printer and actual typed role call.

    Exact tokens preclude a producer merely printing private expected constants.
    Whitespace/comments may differ; actual code and literal contents may not.
    """
    parts = ['import "ui.origin" as ui;']
    for row in manifest["types"]:
        kind, type_id = row["kind"], row["id"]
        if kind in ("int", "bool", "text") or row.get("runtime_name") == "std:result#Result":
            continue
        parts.append("fn " + PREFIX + "emit_" + type_id + "(value:" + type_name(manifest, type_id) + "){")
        if kind == "record":
            parts += [emit(manifest, field["type_id"], "value." + field["name"]) for field in row["fields"]]
        elif kind == "list":
            parts += ["print(len(value));for element in value{", emit(manifest, row["element"], "element"), "}"]
        else:
            parts.append("match value{")
            base = type_name(manifest, type_id).split("<", 1)[0]
            for variant in row["variants"]:
                bindings = ",".join(field["name"] + ":" + PREFIX + "field_" + str(index) for index, field in enumerate(variant["fields"]))
                parts.append(base + "::" + variant["name"] + ("{" + bindings + "}" if bindings else "") + "=>{")
                parts.append("print(" + json.dumps(variant["name"]) + ");")
                parts += [emit(manifest, field["type_id"], PREFIX + "field_" + str(index)) for index, field in enumerate(variant["fields"])]
                parts.append("}")
            parts.append("}")
        parts.append("}")
    export = next(item for item in manifest["exports"] if item["role"] == request["role"])
    arguments = ",".join(literal(manifest, kind, value) for kind, value in zip(export["parameters"], request["arguments"]))
    value_type = manifest["models"]["view" if request["role"] == "view" else "state"]
    parts += ["print(" + json.dumps(TRANSCRIPT) + ");", "match " + request["role"] + "(" + arguments + "){",
        "result.Result::Ok{value:" + PREFIX + "value}=>{print(\"ok\");", emit(manifest, value_type, PREFIX + "value"), "}",
        "result.Result::Err{error:" + PREFIX + "error}=>{print(\"component_error\");", emit(manifest, manifest["models"]["error"], PREFIX + "error"), "}", "}", 'print("end");']
    return "\n".join(parts)


def decode_preorder(g, manifest, role, tokens):
    g.require(type(tokens) is list and len(tokens) <= 262_144 and all(type(item) is str for item in tokens), "bounded actual Source transcript")
    cursor, nodes = 0, 0
    def take():
        nonlocal cursor
        g.require(cursor < len(tokens), "complete actual recursive transcript")
        item = tokens[cursor]
        cursor += 1
        return item
    def read(type_id, depth=0):
        nonlocal nodes
        nodes += 1
        g.require(nodes <= 262_144 and depth <= 64, "finite typed Source transcript")
        row = manifest["types"][int(type_id)]
        kind = row["kind"]
        if kind == "int":
            item = take()
            g.decimal(item, "actual Source Int64 leaf", 2**63 - 1, -(2**63))
            return item
        if kind == "bool":
            item = take()
            g.require(item in ("true", "false"), "actual Source Bool leaf")
            return item == "true"
        if kind == "text":
            item = take()
            g.require(len(g.text(item, "actual Source Text leaf")) <= 1_048_576, "bounded valid Unicode Source Text")
            return item
        if kind == "list":
            length = g.decimal(take(), "actual Source List length", 65_536)
            return [read(row["element"], depth + 1) for _ in range(length)]
        if kind == "record":
            return {field["name"]: read(field["type_id"], depth + 1) for field in row["fields"]}
        name = take()
        variant = next((item for item in row["variants"] if item["name"] == name), None)
        g.require(variant is not None, "closed actual Source Enum variant")
        return {"variant": name, "fields": {field["name"]: read(field["type_id"], depth + 1) for field in variant["fields"]}}
    g.require(take() == TRANSCRIPT, "actual B Source transcript version")
    status = take()
    g.require(status in ("ok", "component_error"), "actual Source Result branch")
    model = "error" if status == "component_error" else "view" if role == "view" else "state"
    value = read(manifest["models"][model])
    g.typed_data(manifest, manifest["models"][model], value)
    g.require(take() == "end" and cursor == len(tokens), "complete transcript has no trailing tokens")
    return {"status": status, "value": value if status == "ok" else None, "user_error": value if status == "component_error" else None}


def independent_table_requests(props, specification):
    """Regenerate all 41 current table inputs without a producer/oracle import."""
    g.object_fields(specification, ["fixture_version", "source", "props", "transitions", "additional_cases"], "current table case specification")
    g.require(specification["fixture_version"] == "origin.inventory-fixtures/1"
              and specification["source"] == "inventory.origin" and specification["props"] == "props.json"
              and [item["name"] for item in specification["transitions"]] == list(g.TRANSITIONS)
              and specification["additional_cases"] == ["invalid-props", "invalid-state", "revision-exhausted", "stock-maximum", "large-value", "hostile-text", "unicode-filter"],
              "closed current table specification")
    rows = {}
    def add(name, role, supplied, state=None, event=None):
        arguments = [{"table": copy.deepcopy(supplied)}]
        if state is not None:
            arguments.append({"table": copy.deepcopy(state)})
        if event is not None:
            arguments.append(enum("Table", event=copy.deepcopy(event)))
        rows[name] = {"schema_version": "origin.component-invoke/0.1", "role": role, "arguments": arguments}
    def mount(name, supplied):
        state = initial_state(supplied)
        add(name + "-init", "init", supplied)
        add(name + "-view", "view", supplied, state)
        return state
    state = mount("initial", props)
    for index, transition in enumerate(specification["transitions"]):
        g.object_fields(transition, ["name", "event"], "current transition")
        add(transition["name"], "update", props, state, transition["event"])
        result = table_behavior("update", props, state, transition["event"])
        g.require(result["status"] == ("ok" if index < 13 else "component_error"), "current transition success/rejection inventory")
        if result["status"] == "ok":
            state = result["value"]
            add(transition["name"] + "-view", "view", props, state)
    base = initial_state(props)
    invalid = copy.deepcopy(props)
    invalid["items"] = []
    add("invalid-props", "init", invalid)
    invalid_state = copy.deepcopy(base)
    invalid_state["stocks"] = []
    add("invalid-state", "update", props, invalid_state, enum("Reset"))
    exhausted = copy.deepcopy(base)
    exhausted["revision"] = str(MAX_I64)
    add("revision-exhausted", "update", props, exhausted, enum("Reset"))
    maximum = copy.deepcopy(base)
    maximum["stocks"][1] = "1000000"
    add("stock-maximum", "update", props, maximum, enum("Adjust", id="102", delta="1"))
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
    add("unicode-filter", "view", props, unicode_state)
    g.require(tuple(rows) == TABLE_NAMES, "all independently regenerated 41 table requests")
    return {"table-" + name: request for name, request in rows.items()}


def independent_requests(props, specification):
    g.require(set(props) == {"table"} and len(props["table"]["items"]) == 16
              and props["table"]["items"][0]["id"] == LARGE_ID
              and props["table"]["items"][4]["title"] == "বাংলা খাতা"
              and props["table"]["items"][5]["title"].startswith("🧪"), "full multilingual sixteen-row current fixture")
    requests = {"seed-" + name: request for name, request in independent_seed_requests(props).items()}
    requests.update(independent_table_requests(props["table"], specification))
    requests.update(independent_extra_requests(props))
    g.require(tuple(requests) == CASE_NAMES and len(requests) == 79, "complete independent current 79-request corpus")
    return requests


# Nominal contracts are read independently from the application modules, not
# obtained by importing the producer's SourceModel or business implementation.
RECORD_FIELDS = {
    "Props": {"table": "table.Props"}, "State": {"table": "table.State"},
    "View": {"table": "table.View", "details": "details.View"},
    "table.Item": {"id": "Int", "title": "Text", "price_cents": "Int", "initial_stock": "Int", "low_threshold": "Int"},
    "table.Props": {"title": "Text", "currency": "Text", "items": "List<table.Item>"},
    "table.State": {"revision": "Int", "stocks": "List<Int>", "query": "Text", "low_only": "Bool", "sort": "table.Sort", "theme": "table.Theme", "selected_id": "Int", "changed_id": "Int"},
    "table.RowView": {"key": "Text", "title": "Text", "price_text": "Text", "stock_text": "Text", "value_text": "Text", "low": "Bool", "selected": "Bool", "can_decrease": "Bool", "can_increase": "Bool"},
    "table.View": {"title": "Text", "currency": "Text", "revision": "Text", "query": "Text", "low_only": "Bool", "sort": "table.Sort", "theme": "table.Theme", "rows": "List<table.RowView>", "shown_text": "Text", "units_text": "Text", "total_text": "Text", "low_text": "Text", "changed_key": "Text", "summary": "Text"},
    "details.View": {"root": "ui.Node<details.Event>"},
}
ENUM_FIELDS = {
    "Event": {"Table": {"event": "table.Event"}, "Details": {"event": "details.Event"}},
    "table.Event": {"Adjust": {"id": "Int", "delta": "Int"}, "Filter": {"query": "Text"}, "LowOnly": {"enabled": "Bool"}, "SortBy": {"order": "table.Sort"}, "Select": {"id": "Int"}, "SetTheme": {"theme": "table.Theme"}, "Reset": {}},
    "table.Sort": {"Sku": {}, "Stock": {}, "Value": {}},
    "table.Theme": {"System": {}, "Light": {}, "Dark": {}},
    "table.UiError": {"Invalid": {"field": "Text", "message": "Text"}},
    "details.Event": {"Close": {}, "Increase": {}, "Decrease": {}},
    "ui.Node<details.Event>": {"Text": {"key": "Text", "value": "Text"}, "Button": {"key": "Text", "label": "Text", "enabled": "Bool", "event": "details.Event"}, "Group": {"key": "Text", "children": "List<ui.Node<details.Event>>"}},
}


def source_shape(manifest, originals):
    g.manifest_shape(manifest)
    g.require(manifest["entry"] == "app.origin" and len(manifest["types"]) == 25
              and [row["id"] for row in manifest["types"]] == [str(i) for i in range(25)], "closed current composition descriptors")
    g.require(len(manifest["sources"]) == 5 and {row["path"] for row in manifest["sources"]} == {*LOCAL_FILES, "std:result"}, "complete current four-module graph and standard Result")
    for row in manifest["sources"]:
        if row["path"] in originals:
            g.require(row["read_only"] is False and row["text"].encode("utf-8") == originals[row["path"]]
                      and PREFIX.encode() not in originals[row["path"]], "current source-bound original module/helper namespace")
        else:
            g.require(row["path"] == "std:result" and row["read_only"] is True, "sealed standard Result")
    names = {row["id"]: type_name(manifest, row["id"]) for row in manifest["types"]}
    def fields(rows):
        g.require(len({field["name"] for field in rows}) == len(rows), "unique nominal fields")
        return [(field["name"], names[field["type_id"]]) for field in rows]
    actual_records, actual_enums = {}, {}
    for row in manifest["types"]:
        name = names[row["id"]]
        if row["kind"] == "record":
            actual_records[name] = fields(row["fields"])
            g.require(not row["arguments"], "fixed non-generic records")
        elif row["kind"] == "enum" and row["runtime_name"] != "std:result#Result":
            actual_enums[name] = [(variant["name"], fields(variant["fields"])) for variant in row["variants"]]
    g.require(actual_records == {name: list(value.items()) for name, value in RECORD_FIELDS.items()}
              and actual_enums == {name: [(variant, list(value.items())) for variant, value in variants.items()] for name, variants in ENUM_FIELDS.items()}, "exact independent record/enum field order and recursive child Event identities")
    expected_models = {"props": "Props", "state": "State", "event": "Event", "view": "View", "error": "table.UiError"}
    g.require({key: names[value] for key, value in manifest["models"].items()} == expected_models, "exact current nominal composition models")
    for export, parameters in zip(manifest["exports"], (("Props",), ("Props", "State", "Event"), ("Props", "State"))):
        g.require(export["path"] == "app.origin" and export["transitive_effects"] == []
                  and tuple(names[item] for item in export["parameters"]) == parameters, "pure current composition role signatures")
        inner = manifest["models"]["view" if export["role"] == "view" else "state"]
        outer = manifest["types"][int(export["result"])]
        g.require(outer["runtime_name"] == "std:result#Result" and outer["arguments"] == [inner, manifest["models"]["error"]]
                  and [(variant["name"], fields(variant["fields"])) for variant in outer["variants"]]
                  == [("Ok", [("value", names[inner])]), ("Err", [("error", "table.UiError")])], "canonical source Result identity")
    g.require(manifest["limits"] == {"descriptor_nodes": "4096", "descriptor_work": "65536", "source_bytes": "33554432", **g.FIXED_LIMITS}, "unchanged component ceilings")


def file_record(path, maximum=128 * 1_048_576):
    path = Path(path).resolve(strict=True)
    _, signature, digest = g.read_bounded(path, maximum, collect=False)
    return {"path": str(path), "sha256": digest, "bytes": str(signature[0])}


def process_evidence(evidence, value, command, code, folder):
    g.object_fields(value, PROCESS_FIELDS, "actual current composition process")
    g.require(value["command"] == command and type(value["returncode"]) is int and value["returncode"] == code
              and value["capture_failure"] is None and value["scope"] == "bounded invocation bookkeeping, not a performance comparison", "exact actual process command and normal terminal")
    g.decimal(value["wall_ns"], "actual process interval")
    for key, filename in (("stdout", "stdout.bin"), ("stderr", "stderr.log")):
        g.require(evidence.file(value[key], "closed process stream", maximum=RESPONSE_BYTES) == folder / filename, "exact retained process stream placement")
    raw = evidence.read(value["stdout"], "actual bounded process output", RESPONSE_BYTES)
    g.require(evidence.read(value["stderr"], "actual empty process stderr", 1_048_576) == b"", "normal process empty stderr")
    retained = file_record(folder / "process.json", 1_048_576)
    g.require(g.exact(g.component_json(evidence, retained, "retained process bookkeeping", 1_048_576), value), "inline/retained process identity")
    return raw


def normal_worker(observed, code):
    """Retain actual post-result Worker0/1 race, never normalize its exit code."""
    g.object_fields(observed["process"], ["timeout_ms", "stdout_bytes", "stderr_bytes", "termination", "worker_exit_code"], "actual Worker settlement")
    g.require(observed["terminal"] == "completed" and observed["reason"] is None and observed["phase"] == "done"
              and observed["guest_status"] == str(code) and observed["generation"] == "1"
              and observed["final_observation"] == "available" and observed["probes"] == []
              and observed["clock"]["kind"] == "node_hrtime_bigint" and observed["clock"]["calls"] == "2"
              and {key: value for key, value in observed["process"].items() if key != "worker_exit_code"}
              == {"timeout_ms": "15000", "stdout_bytes": "0", "stderr_bytes": "0", "termination": "normal"}
              and observed["process"]["worker_exit_code"] in ("0", "1"), "complete DTO/two clocks/normal zero-stream settlement required before accepting literal post-result exit")
    return observed["process"]["worker_exit_code"]


def direct_result_join(manifest, request, native, guest, expected, code, workspace=ROOT, previous=None):
    """One complete profile join; the only removed direct field is elapsed_ns."""
    maximum = 0
    for actual in (native, guest):
        g.audit_result(manifest, request, actual, str(code), workspace)
        g.require(g.exact(g.semantic(actual), expected) and actual["stage"] == "result_encoding" and actual["error"] is None, "independent full State/table/detail semantics")
        maximum = max(maximum, g.decimal(actual["metrics"]["steps"], "actual fixed Core quota", 10_000))
    fixed = g.deterministic(native)
    g.require(g.exact(fixed, g.deterministic(guest)), "full Native/Wasm DTO/Core/frame/bridge/IO parity except elapsed_ns")
    g.require(previous is None or g.exact(previous, fixed), "full debug/release parity except elapsed_ns")
    return fixed, maximum


def integer_strings(value):
    if type(value) is int:
        return str(value)
    if type(value) is dict:
        return {key: integer_strings(child) for key, child in value.items()}
    if type(value) is list:
        return [integer_strings(child) for child in value]
    return value


def zero_io(value):
    if type(value) is dict:
        for key, child in value.items():
            if key not in ("scoped_boundary", "policy"):
                zero_io(child)
    elif type(value) is list:
        g.require(value == [], "no physical IO/authority/resource events")
    else:
        g.require(type(value) is int and value == 0, "no physical IO/authority/resource counters")


def source_oracle_evidence(evidence, value, manifest, request, expected, originals, compiler, folder, schema):
    g.object_fields(value, ["entry", "local_module_copies", "original_app_prefix", "engines", "semantic", "all_source_engines_match", "wrapper_metrics_scope", "direct_compiled_semantics_match"], "actual ordinary composition Source oracle")
    entry = evidence.file(value["entry"], "actual appended Source entry", maximum=4 * 1_048_576)
    g.require(entry == folder / "app.origin", "local Source entry placement")
    raw = evidence.read(value["entry"], "actual appended Source bytes", 4 * 1_048_576)
    prefix = originals["app.origin"]
    g.require(raw[:len(prefix)] == prefix and value["original_app_prefix"] == {"bytes": str(len(prefix)), "sha256": hashlib.sha256(prefix).hexdigest()}, "byte-identical complete original app prefix")
    g.require(normalized_source_tokens(raw[len(prefix):].decode("utf-8", errors="strict"))
              == normalized_source_tokens(expected_suffix(manifest, request)), "independently reconstructed actual typed call/import/complete recursive printer")
    g.require(type(value["local_module_copies"]) is list and len(value["local_module_copies"]) == 3, "complete copied imported Source graph")
    names = set()
    for record in value["local_module_copies"]:
        path = evidence.file(record, "copied local Source module", maximum=1_048_576)
        g.require(path.parent == folder and path.name in LOCAL_FILES[1:] and path.name not in names
                  and evidence.read(record, "copied module full byte identity", 1_048_576) == originals[path.name], "exact complete original imported modules")
        names.add(path.name)
    g.object_fields(value["engines"], ["ast", "reference", "vm"], "three actual ordinary Source engines")
    reports, max_steps = [], 0
    for engine, flags in (("ast", []), ("reference", ["--ir-reference"]), ("vm", ["--ir-vm"])):
        command = [str(compiler), "project-run", str(entry), *flags, "--explicit-io", "--metrics", "--json"]
        raw = process_evidence(evidence, value["engines"][engine], command, 0, folder / engine)
        executed = g.json_bytes(raw)
        g.object_fields(executed, ["schema_version", "output", "io", "metrics", *(["vm"] if engine == "vm" else [])], "numeric ordinary execution contract")
        g.require(executed["schema_version"] == "origin.execution/0.17"
                  and g.exact(g.schema_value(integer_strings(executed), schema, schema, {schema["$id"]: schema}), executed), "complete current execution schema; actual numeric observations retained")
        metrics = executed["metrics"]
        g.require(metrics["steps"] <= 10_000 and metrics["value_work"] <= 67_108_864 and metrics["peak_depth"] <= 96
                  and metrics["named_calls"] > 0 and metrics["closure_calls"] == metrics["native_callbacks"] == 0, "unchanged ordinary wrapper Core quotas")
        max_steps = max(max_steps, metrics["steps"])
        g.require(executed["io"]["scoped_boundary"] == "directory_handles" and executed["io"]["policy"] == "explicit_authority", "actual explicit physical IO boundary")
        zero_io(executed["io"])
        if engine == "vm":
            g.require(executed["vm"]["live_slot_limit"] == 65_536 and executed["vm"]["peak_slots"] <= 65_536, "retained VM frame limits")
        g.require(g.exact(decode_preorder(g, manifest, request["role"], executed["output"]), expected), "independently decoded Source transcript/full business outcome")
        comparable = copy.deepcopy(executed)
        comparable.pop("vm", None)
        comparable["metrics"].pop("elapsed_ns")
        reports.append(comparable)
    g.require(all(g.exact(item, reports[0]) for item in reports), "full Source triplet parity except elapsed and engine-specific VM frames")
    g.require(g.exact(value["semantic"], expected) and value["all_source_engines_match"] is True
              and value["direct_compiled_semantics_match"] is True
              and value["wrapper_metrics_scope"] == "Includes argument construction and print transcript; compares only among Source engines, never direct component Core/bridge counters.", "truthful Source/direct semantics-only comparison scope")
    return max_steps


REPORT_FIELDS = (
    "report_version", "status", "scope", "package_version", "source_manifest", "source_manifest_sha256", "compiler", "producer", "model", "oracle_model",
    "source_contract", "props", "table_specification", "builds", "cases", "public_samples", "inventory", "cases_passed", "profile_observations", "process_observations",
    "source_engine_observations", "direct_product_semantic_joins", "worker_identities_observed", "max_core_steps", "file_inventory_scope", "file_hashes",
)
HELPER_VALIDATION = "app.view validates Table first, then projects Details from the same immutable Props/State; standalone Details.view retains validation. Ordinary Source caller precondition, not package visibility authority."


def current_binding(evidence, value):
    current = g.source_manifest(evidence.workspace)
    g.require(type(value["scope"]) is str and value["scope"] and value["report_version"] == "origin.composition-conformance/1"
              and value["status"] == "passed" and value["source_manifest"] == current
              and value["source_manifest_sha256"] == g.manifest_sha(current)
              and value["package_version"] == g.package_version(evidence.workspace), "complete current Source/version/report binding")
    evidence.source = current, g.runtime_manifest(evidence.workspace)
    for field, filename in (("producer", "composition_demo.py"), ("model", "composition_cases.py"), ("oracle_model", "composition_oracle.py")):
        path = evidence.file(value[field], "current producer provenance only", maximum=4 * 1_048_576)
        g.require(path == evidence.workspace / "tools" / filename and value[field]["sha256"] == current["tools/" + filename], "current Source producer identities; no model import")
    return current


def audit_public_samples(evidence, records, expected, output):
    g.require(type(records) is list and len(records) == len(expected) == 639, "complete public composition contract inventory")
    seen = set()
    for record in records:
        path = evidence.file(record, "public composition capture", maximum=96 * 1_048_576)
        g.require(path.parent == output / "contracts" and path.name in expected and path.name not in seen, "closed unique public capture filenames")
        seen.add(path.name)
        source = expected[path.name]
        g.require(evidence.read(record, "public contract full bytes", 96 * 1_048_576)
                  == evidence.read(source, "independently joined original raw bytes", 96 * 1_048_576), "public capture exactly equals genuine retained source/result/request")
    g.require({path.name for path in (output / "contracts").iterdir()} == seen, "no missing/unlisted public contract files")


def _audit_document(evidence, value, report_path):
    g.object_fields(value, REPORT_FIELDS, "current useful composition conformance")
    current = current_binding(evidence, value)
    workspace, output = evidence.workspace, report_path.parent
    g.require(report_path.is_relative_to(evidence.root) and report_path.name == "provenance.json", "gate-owned current composition provenance")
    fixture = workspace / "experiments/component/composition"
    g.object_fields(value["source_contract"], ["files", "shared_table", "helper_validation"], "ordinary Source composition contract")
    g.object_fields(value["source_contract"]["files"], LOCAL_FILES, "complete current module records")
    originals = {}
    for name, record in value["source_contract"]["files"].items():
        path = evidence.file(record, "current original composition module", maximum=1_048_576)
        g.require(path == fixture / name and record["sha256"] == current["experiments/component/composition/" + name], "exact current Source module identity")
        originals[name] = evidence.read(record, "actual current original module bytes", 1_048_576)
    shared = value["source_contract"]["shared_table"]
    g.require(evidence.file(shared, "original full table module", maximum=1_048_576) == workspace / "experiments/component/inventory.origin"
              and evidence.read(shared, "shared table exact bytes", 1_048_576) == originals["table.origin"]
              and value["source_contract"]["helper_validation"] == HELPER_VALIDATION, "same full inventory module and explicit caller validation precondition")
    g.require(evidence.file(value["props"], "current full parent Props", maximum=1_048_576) == fixture / "props.json"
              and evidence.file(value["table_specification"], "current table cases", maximum=1_048_576) == workspace / "experiments/component/cases.json", "fixed current fixture placements")
    props = g.component_json(evidence, value["props"], "current sixteen-item Props", 1_048_576, wire=True)
    original_props = file_record(workspace / "experiments/component/props.json", 1_048_576)
    g.require(props == {"table": g.component_json(evidence, original_props, "original complete table Props", 1_048_576, wire=True)}, "all original sixteen items without dropping data")
    specification = g.component_json(evidence, value["table_specification"], "current transition specification", 1_048_576)
    required = independent_requests(props, specification)
    g.require(value["inventory"] == {"names": list(CASE_NAMES), "cases": 79, "origins": {"current_seed": 11, "current_table": 41, "additional": 27}}, "closed useful corpus inventory")
    compiler = evidence.file(value["compiler"], "actual current emitting compiler")
    g.require(type(value["builds"]) is list and len(value["builds"]) == 4, "four fresh current products")
    products = [g.build_evidence(evidence, record) for record in value["builds"]]
    g.require([(product["receipt"]["profile"], product["receipt"]["target"]) for product in products]
              == [(profile, target) for profile in ("debug", "release") for target in ("native", "wasm32-unknown-unknown")], "exact debug/release Native/Wasm builds")
    manifest = products[0]["manifest"]
    source_shape(manifest, originals)
    g.audit_invoke(manifest, packet(props, "init"))
    node = Path(products[0]["receipt"]["node"]["path"]).resolve(strict=True)
    public = {}
    for product, record in zip(products, value["builds"]):
        receipt = product["receipt"]
        label = "native" if receipt["target"] == "native" else "wasm"
        folder = output / "builds" / (receipt["profile"] + "-" + label)
        g.require(evidence.file(record, "current fixed product receipt", maximum=8 * 1_048_576) == folder / "receipt.json"
                  and Path(receipt["entry"]).resolve(strict=True) == fixture / "app.origin"
                  and g.exact(product["manifest"], manifest) and receipt["compiler"]["path"] == str(compiler)
                  and receipt["compiler"]["sha256"] == value["compiler"]["sha256"]
                  and Path(receipt["node"]["path"]).resolve(strict=True) == node
                  and receipt["node"]["sha256"] == products[0]["receipt"]["node"]["sha256"], "current shared Source/compiler/Node/product lineage")
        public[receipt["profile"] + "-" + label + "-source.json"] = receipt["emission"]
    for name in ("component_manifest", "source_graph", "effects"):
        public[("manifest" if name == "component_manifest" else name) + ".json"] = products[1]["receipt"][name]
    # The actual current supervisor terminates on a sealed Worker result; the
    # child closes its port after sending. Only the complete lifecycle below
    # permits the literal post-result exit0/1 race.
    for name, tokens in (("run.mjs", ("message.type === 'result'", "worker.terminate();", "worker.on('exit', resolveExit)")),
                         ("worker.mjs", ("send({type: 'result', observation});", "parentPort.close();"))):
        record = file_record(workspace / "tools/component" / name, 1_048_576)
        text = evidence.read(record, "current one-shot settlement Source", 1_048_576).decode("utf-8")
        g.require(record["sha256"] == current["tools/component/" + name] and all(token in text for token in tokens), "current result/terminate/close settlement identity")
    schema_record = file_record(workspace / "docs/schemas/execution.schema.json", 1_048_576)
    schema = g.component_json(evidence, schema_record, "current ordinary execution schema", 1_048_576)
    g.require(type(value["cases"]) is list and [row["name"] for row in value["cases"]] == list(CASE_NAMES), "all 79 actual cases in closed order")
    workers, exits, categories, summaries = set(), {"0": 0, "1": 0}, {"ok": 0, "component_error": 0}, []
    max_steps = max_wrapper = 0
    for row in value["cases"]:
        g.object_fields(row, ["name", "origin", "role", "request", "expected", "profiles", "source_oracle"], "actual current composition case")
        name, folder = row["name"], output / "cases" / row["name"]
        origin = "current_seed" if name.startswith("seed-") else "current_table" if name.startswith("table-") else "additional"
        request_path = evidence.file(row["request"], "actual typed composition request", maximum=REQUEST_BYTES)
        g.require(request_path == folder / "request.json" and row["origin"] == origin, "closed case placement and current corpus origin")
        request = g.component_json(evidence, row["request"], "actual admitted current request", REQUEST_BYTES, wire=True)
        g.require(g.exact(request, required[name]) and row["role"] == request["role"], "independent exact current input reconstruction")
        g.audit_invoke(manifest, request)
        expected = parent_behavior(request)
        categories[expected["status"]] += 1
        g.require(evidence.file(row["expected"], "prepared expectation cross-check only", maximum=4 * 1_048_576) == folder / "expected.json", "fixed private expectation placement")
        private = g.component_json(evidence, row["expected"], "producer expectation never oracle authority", 4 * 1_048_576)
        g.require(g.exact(private, {**expected, "expectation_kind": "pure_producer_model", "stage": "result_encoding", "error_kind": None, "core_observation": "actual_observations_required"}), "producer private expectation agrees with independent full business result")
        public[name + "-invoke.json"] = row["request"]
        g.require(type(row["profiles"]) is list and [profile["profile"] for profile in row["profiles"]] == ["debug", "release"], "both actual profiles in order")
        fixed = None
        code = 0 if expected["status"] == "ok" else 1
        for index, profile in enumerate(row["profiles"]):
            g.object_fields(profile, ["profile", "native_receipt", "native_process", "native_result", "wasm_receipt", "wasm_process", "wasm_observation", "wasm_result", "model_semantics_match", "deterministic_native_wasm_match"], "actual current profile")
            native, wasm = products[index * 2:index * 2 + 2]
            g.require(profile["native_receipt"] == value["builds"][index * 2] and profile["wasm_receipt"] == value["builds"][index * 2 + 1]
                      and profile["model_semantics_match"] is True and profile["deterministic_native_wasm_match"] is True, "exact independently checked profile joins")
            native_folder, wasm_folder = folder / profile["profile"] / "native", folder / profile["profile"] / "wasm"
            native_raw = process_evidence(evidence, profile["native_process"], [native["receipt"]["product"]["path"], "--invoke", str(request_path)], code, native_folder)
            g.require(profile["native_result"] == profile["native_process"]["stdout"], "actual native stream is raw result")
            native_result = g.json_bytes(native_raw, wire=True)
            raw_path, observation_path = wasm_folder / "result.json", wasm_folder / "observation.json"
            argv = profile["wasm_process"]["command"][0]
            g.require(type(argv) is str and Path(argv).is_absolute() and Path(argv).resolve(strict=True) == node, "actual Node tool identity")
            command = [argv, str(workspace / "tools/component/run.mjs"), "--wasm", wasm["receipt"]["product"]["path"], "--manifest", wasm["receipt"]["component_manifest"]["path"], "--request", str(request_path), "--role", request["role"], "--out", str(raw_path), "--observation", str(observation_path), "--timeout-ms", "15000"]
            host_raw = process_evidence(evidence, profile["wasm_process"], command, 0, wasm_folder / "process")
            g.require(evidence.file(profile["wasm_observation"], "actual Worker record", maximum=2 * 1_048_576) == observation_path
                      and evidence.file(profile["wasm_result"], "actual raw Wasm result", maximum=RESPONSE_BYTES) == raw_path, "fixed complete Worker/result placement")
            observed, normalized = g.observation_evidence(evidence, profile["wasm_observation"], wasm, row["request"], request)
            exits[normal_worker(observed, code)] += 1
            g.require(observed["worker_identity"] not in workers and observed["raw_result"] == profile["wasm_result"], "fresh one-shot Worker and exact raw record")
            workers.add(observed["worker_identity"])
            g.require(g.json_bytes(host_raw) == {"terminal": "completed", "guest_status": str(code), "final_observation": "available"}, "actual supervisor stdout settles complete result")
            guest = g.component_json(evidence, profile["wasm_result"], "actual full current Wasm DTO", RESPONSE_BYTES, wire=True)
            fixed, steps = direct_result_join(manifest, request, native_result, guest, expected, code, workspace, previous=fixed)
            max_steps = max(max_steps, steps)
            public[name + "-" + profile["profile"] + "-native.json"] = profile["native_result"]
            public[name + "-" + profile["profile"] + "-wasm.json"] = profile["wasm_result"]
        max_wrapper = max(max_wrapper, source_oracle_evidence(evidence, row["source_oracle"], manifest, request, expected, originals, compiler, folder / "source-oracle", schema))
        for engine in ("ast", "reference", "vm"):
            public[name + "-" + engine + ".json"] = row["source_oracle"]["engines"][engine]["stdout"]
        summaries.append({"name": name, "origin": origin, "role": row["role"], "status": expected["status"], "semantic_sha256": hashlib.sha256(json.dumps(expected, ensure_ascii=False, sort_keys=True, separators=(",", ":")).encode("utf-8")).hexdigest()})
    for key, expected in (("cases_passed", 79), ("profile_observations", 158), ("process_observations", 316), ("source_engine_observations", 237), ("direct_product_semantic_joins", 316), ("worker_identities_observed", 158), ("max_core_steps", max_steps)):
        g.require(type(value[key]) is int and value[key] == expected, "independently derived complete current case/process/counter totals")
    g.require(len(workers) == 158, "fresh Worker per current role/profile")
    audit_public_samples(evidence, value["public_samples"], public, output)
    g.require(value["file_inventory_scope"] == "All initial identities and generated retained files, excluding this self-referential provenance report."
              and type(value["file_hashes"]) is list and len(value["file_hashes"]) <= 16384, "bounded truthful full retained file inventory")
    seen = set()
    for record in value["file_hashes"]:
        path = Path(record["path"]).resolve(strict=True)
        external = not path.is_relative_to(workspace)
        g.require(path not in seen and path != report_path and (not external or path in evidence.files), "unique previously admitted input/tool identities")
        seen.add(path)
        evidence.file(record, "all actual input/generated files", external=external)
    generated = {path.resolve(strict=True) for path in output.rglob("*") if path.is_file() and path.resolve(strict=True) != report_path}
    g.require(generated <= seen, "every actual generated composition evidence file inventoried")
    g.require(g.source_manifest(workspace) == current, "current full Source unchanged after read-only audit")
    evidence.unchanged()
    return {"report_version": "origin.composition-audit/1", "status": "passed", "source_manifest_sha256": g.manifest_sha(current), "package_version": value["package_version"],
            "build_receipts": 4, "cases": 79, "profile_observations": 158, "process_observations": 316, "source_engine_observations": 237,
            "direct_product_semantic_joins": 316, "native_wasm_joins": 158, "cross_profile_joins": 79, "fresh_worker_identities": len(workers),
            "categories": categories, "max_core_steps": max_steps, "max_wrapper_core_steps": max_wrapper, "core_step_limit": 10_000,
            "full_original_items": 16, "public_samples": len(public), "literal_post_result_worker_exits": exits, "case_outcomes": summaries,
            "helper_validation": HELPER_VALIDATION, "retained_files": len(evidence.files),
            "scope": "Independent current-Source exact-input business/corpus and four build/IR/effects/raw DTO/typed-cost/process/clock/frame/bridge/deny-all IO joins. Full direct parity excludes only elapsed_ns; three ordinary Source wrappers compare their own nonelapsed counters and join direct products by semantics only. No producer/model imports, receipt command execution, historical baseline authority, browser/paint checkpoint, physical alias proof or universal performance/security ranking."}


def audit(report, workspace=ROOT, artifact_root=None):
    selected_root = artifact_root or (ARTIFACT_ROOT if Path(workspace).resolve() == ROOT else Path(workspace) / "artifacts")
    evidence = g.Evidence(workspace, selected_root)
    record = file_record(report, 16 * 1_048_576)
    path = evidence.file(record, "current composition provenance", maximum=16 * 1_048_576)
    value = g.component_json(evidence, record, "complete composition conformance report", 16 * 1_048_576)
    result = _audit_document(evidence, value, path)
    return {**result, "report": record}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("report", nargs="?", type=Path)
    parser.add_argument("--report", dest="named_report", type=Path)
    parser.add_argument("--artifact-root", type=Path)
    args = parser.parse_args()
    g.require(args.report is None or args.named_report is None, "choose one report path")
    selected_root = args.artifact_root or ARTIFACT_ROOT
    print(json.dumps(audit(args.named_report or args.report or selected_root / "composition-demo/provenance.json", artifact_root=selected_root), ensure_ascii=False, indent=2))


if __name__ == "__main__":
    main()
