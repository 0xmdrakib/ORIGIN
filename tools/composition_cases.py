"""Pure producer model for the current useful ordinary-source composition.

No compiler/process/filesystem calls. Actual seed outputs never supply expected
values. An independent auditor must rederive semantics without importing this.
"""
import copy

MAX_I64 = (1 << 63) - 1
LARGE_ID = "9007199254740993"
BASELINE_NAMES = (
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
ADDITIONAL_NAMES = (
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
CASE_NAMES = tuple("seed-" + name for name in SEED_NAMES) + tuple("table-" + name for name in BASELINE_NAMES) + ADDITIONAL_NAMES


def result(value=None, field=None, message=None):
    return {"status": "ok" if field is None else "component_error", "value": value,
            "user_error": None if field is None else {"variant": "Invalid", "fields": {"field": field, "message": message}}}


def valid_props(props):
    if not 1 <= len(props["title"]) <= 80 or len(props["currency"]) != 3 or not 1 <= len(props["items"]) <= 16:
        return False
    ids = set()
    for item in props["items"]:
        if (int(item["id"]) <= 0 or item["id"] in ids or not 1 <= len(item["title"]) <= 128
                or not 0 <= int(item["price_cents"]) <= 1_000_000_000
                or not 0 <= int(item["initial_stock"]) <= 1_000_000
                or not 0 <= int(item["low_threshold"]) <= 1_000_000):
            return False
        ids.add(item["id"])
    return True


def valid_state(props, state):
    ids = {item["id"] for item in props["items"]}
    return (int(state["revision"]) >= 0 and len(state["stocks"]) == len(props["items"])
            and len(state["query"]) <= 64 and all(0 <= int(value) <= 1_000_000 for value in state["stocks"])
            and state["selected_id"] in ids | {"0"} and state["changed_id"] in ids | {"0"})


def table_init(props):
    if not valid_props(props):
        return result(field="props", message="Use 1–16 unique items with bounded prices and stock.")
    return result({"revision": "0", "stocks": [item["initial_stock"] for item in props["items"]],
                   "query": "", "low_only": False, "sort": {"variant": "Sku", "fields": {}},
                   "theme": {"variant": "System", "fields": {}}, "selected_id": "0", "changed_id": "0"})


def table_update(props, state, event):
    if not valid_props(props):
        return result(field="props", message="Inventory properties are invalid.")
    if not valid_state(props, state):
        return result(field="state", message="Inventory state is invalid.")
    if state["revision"] == str(MAX_I64):
        return result(field="revision", message="The session revision is exhausted.")
    candidate = copy.deepcopy(state)
    candidate["changed_id"] = "0"
    kind, fields = event["variant"], event["fields"]
    ids = [item["id"] for item in props["items"]]
    if kind == "Adjust":
        delta = int(fields["delta"])
        if delta not in (-1, 1):
            return result(field="delta", message="Change stock by exactly one unit.")
        if fields["id"] not in ids:
            return result(field="id", message="That item is not in this inventory.")
        index = ids.index(fields["id"])
        changed = int(candidate["stocks"][index]) + delta
        if not 0 <= changed <= 1_000_000:
            return result(field="stock", message="Stock must stay between zero and one million.")
        candidate["stocks"][index] = str(changed)
        candidate["changed_id"] = fields["id"]
    elif kind == "Filter":
        if len(fields["query"]) > 64:
            return result(field="query", message="Search is limited to 64 characters.")
        candidate["query"] = fields["query"]
    elif kind == "LowOnly":
        candidate["low_only"] = fields["enabled"]
    elif kind == "SortBy":
        candidate["sort"] = copy.deepcopy(fields["order"])
    elif kind == "Select":
        if fields["id"] != "0" and fields["id"] not in ids:
            return result(field="id", message="That item is not in this inventory.")
        candidate["selected_id"] = fields["id"]
    elif kind == "SetTheme":
        candidate["theme"] = copy.deepcopy(fields["theme"])
    elif kind == "Reset":
        candidate = table_init(props)["value"]
    else:
        raise ValueError("model accepts only already typed table Events")
    candidate["revision"] = str(int(state["revision"]) + 1)
    return result(candidate)


def money(cents):
    return f"{cents // 100}.{cents % 100:02d}"


def table_view(props, state):
    if not valid_props(props):
        return result(field="props", message="Inventory properties are invalid.")
    if not valid_state(props, state):
        return result(field="state", message="Inventory state is invalid.")
    pairs = list(zip(props["items"], map(int, state["stocks"])))
    kind = state["sort"]["variant"]
    ordered = sorted(pairs, key=lambda pair: int(pair[0]["id"]) if kind == "Sku" else pair[1] if kind == "Stock" else -int(pair[0]["price_cents"]) * pair[1])
    rows = [{"key": item["id"], "title": item["title"], "price_text": money(int(item["price_cents"])),
             "stock_text": str(stock), "value_text": money(int(item["price_cents"]) * stock),
             "low": stock <= int(item["low_threshold"]), "selected": item["id"] == state["selected_id"],
             "can_decrease": stock > 0, "can_increase": stock < 1_000_000}
            for item, stock in ordered if state["query"] in item["title"] and (not state["low_only"] or stock <= int(item["low_threshold"]))]
    low = sum(stock <= int(item["low_threshold"]) for item, stock in pairs)
    shown = f"{len(rows)} of {len(pairs)}"
    return result({"title": props["title"], "currency": props["currency"], "revision": state["revision"],
                   "query": state["query"], "low_only": state["low_only"], "sort": copy.deepcopy(state["sort"]),
                   "theme": copy.deepcopy(state["theme"]), "rows": rows, "shown_text": shown,
                   "units_text": str(sum(stock for _, stock in pairs)), "total_text": money(sum(int(item["price_cents"]) * stock for item, stock in pairs)),
                   "low_text": str(low), "changed_key": "" if state["changed_id"] == "0" else state["changed_id"],
                   "summary": f"{shown} items shown. {low} items at low stock."})


def details_projection(props, state):
    def text(key, value):
        return {"variant": "Text", "fields": {"key": key, "value": value}}
    def button(key, label, enabled, event):
        return {"variant": "Button", "fields": {"key": key, "label": label, "enabled": enabled, "event": {"variant": event, "fields": {}}}}
    if state["selected_id"] == "0":
        children = [text("selection-empty", "Select an item to review stock.")]
    else:
        index = next(index for index, item in enumerate(props["items"]) if item["id"] == state["selected_id"])
        item, stock = props["items"][index], int(state["stocks"][index])
        children = [text("selection-title", "Selected: " + item["title"]), text("selection-sku", "SKU " + item["id"]), text("selection-stock", "Stock: " + str(stock)),
                    button("selection-decrease", "Decrease stock", stock > 0, "Decrease"), button("selection-increase", "Increase stock", stock < 1_000_000, "Increase"),
                    button("selection-close", "Close details", True, "Close")]
    return {"root": {"variant": "Group", "fields": {"key": "selection-panel", "children": children}}}


def model(request):
    role, arguments = request["role"], request["arguments"]
    props = arguments[0]["table"]
    if role == "init":
        child = table_init(props)
    else:
        state = arguments[1]["table"]
        if role == "view":
            child = table_view(props, state)
            return result({"table": child["value"], "details": details_projection(props, state)}) if child["status"] == "ok" else child
        if role != "update":
            raise ValueError("fixed typed role required")
        event = arguments[2]
        if event["variant"] == "Table":
            child_event = event["fields"]["event"]
        elif event["variant"] == "Details":
            kind = event["fields"]["event"]["variant"]
            if kind == "Close":
                child_event = {"variant": "Select", "fields": {"id": "0"}}
            elif kind in ("Increase", "Decrease"):
                child_event = {"variant": "Adjust", "fields": {"id": state["selected_id"], "delta": "1" if kind == "Increase" else "-1"}}
            else:
                raise ValueError("typed details Event required")
        else:
            raise ValueError("typed parent Event required")
        child = table_update(props, state, child_event)
    return result({"table": child["value"]}) if child["status"] == "ok" else child


def corpus(props, baseline_cases, seed_cases):
    if [row["name"] for row in baseline_cases] != list(BASELINE_NAMES) or [row["name"] for row in seed_cases] != list(SEED_NAMES):
        raise ValueError("closed baseline/seed inventory changed")
    rows = []
    def add(name, request, origin, reference=None):
        rows.append({"name": name, "origin": origin, "request": copy.deepcopy(request), "expected": model(request), "reference": reference})
    for row in seed_cases:
        add("seed-" + row["name"], row["request"], "actual_seed", row["name"])
    for row in baseline_cases:
        packet = row["request"]
        child = table_init(packet["arguments"][0]) if packet["role"] == "init" else table_view(*packet["arguments"][:2]) if packet["role"] == "view" else table_update(*packet["arguments"])
        if child != row["expected"]:
            raise ValueError("pure table model disagrees with checked baseline " + row["name"])
        arguments = [{"table": packet["arguments"][0]}]
        if packet["role"] != "init":
            arguments.append({"table": packet["arguments"][1]})
        if packet["role"] == "update":
            arguments.append({"variant": "Table", "fields": {"event": packet["arguments"][2]}})
        add("table-" + row["name"], {"schema_version": "origin.component-invoke/0.1", "role": packet["role"], "arguments": arguments}, "baseline_table", row["name"])
    base = {"table": table_init(props["table"])["value"]}
    selected = copy.deepcopy(base); selected["table"]["selected_id"] = LARGE_ID
    def packet(role, state=None, event=None, supplied=None):
        arguments = [copy.deepcopy(supplied if supplied is not None else props)]
        if state is not None: arguments.append(copy.deepcopy(state))
        if event is not None: arguments.append(copy.deepcopy(event))
        return {"schema_version": "origin.component-invoke/0.1", "role": role, "arguments": arguments}
    def detail(kind): return {"variant": "Details", "fields": {"event": {"variant": kind, "fields": {}}}}
    def extra(name, role, state, event=None, supplied=None): add(name, packet(role, state, event, supplied), "additional")
    decrease = packet("update", selected, detail("Decrease"))
    add("details-decrease", decrease, "additional")
    extra("view-after-decrease", "view", model(decrease)["value"])
    close = packet("update", selected, detail("Close"))
    add("details-close", close, "additional")
    extra("view-after-close", "view", model(close)["value"])
    zero = copy.deepcopy(base); zero["table"]["selected_id"] = "109"
    maximum = copy.deepcopy(selected); maximum["table"]["stocks"][0] = "1000000"
    extra("details-decrease-zero", "update", zero, detail("Decrease"))
    extra("details-increase-max", "update", maximum, detail("Increase"))
    extra("view-selected-zero", "view", zero)
    extra("view-selected-max", "view", maximum)
    extra("no-selection-decrease", "update", base, detail("Decrease"))
    extra("details-close-none", "update", base, detail("Close"))
    for name, field, value in (("view-selected-filtered-out", "query", "বাংলা"), ("view-selected-low-only-hidden", "low_only", True), ("view-selected-empty-table", "query", "not-in-this-catalog")):
        state = copy.deepcopy(selected); state["table"][field] = value; extra(name, "view", state)
    hostile = copy.deepcopy(props); hostile["table"]["title"] = "<img src=x onerror=alert(1)>"; hostile["table"]["items"][0]["title"] = "<script>alert(2)</script>"
    extra("view-selected-hostile-text", "view", selected, supplied=hostile)
    empty = copy.deepcopy(props); empty["table"]["items"] = []
    duplicate = copy.deepcopy(props); duplicate["table"]["items"][1]["id"] = LARGE_ID
    title = copy.deepcopy(props); title["table"]["title"] = ""
    for name, supplied in (("invalid-props-view-empty", empty), ("invalid-props-view-duplicate", duplicate), ("invalid-props-view-title", title)):
        extra(name, "view", selected, supplied=supplied)
    malformed = (
        ("invalid-state-view-length", "stocks", []), ("invalid-state-view-selected", "selected_id", str(MAX_I64)),
        ("invalid-state-view-changed", "changed_id", str(MAX_I64)), ("invalid-state-view-query", "query", "x" * 65),
        ("invalid-state-view-negative-stock", "stocks", ["-1", *base["table"]["stocks"][1:]]),
        ("invalid-state-view-overflow-stock", "stocks", ["1000001", *base["table"]["stocks"][1:]]),
        ("invalid-state-view-negative-revision", "revision", "-1"),
    )
    for name, field, value in malformed:
        state = copy.deepcopy(selected); state["table"][field] = value; extra(name, "view", state)
    invalid_state = copy.deepcopy(base); invalid_state["table"]["stocks"] = []
    extra("details-invalid-state-before-adjust", "update", invalid_state, detail("Decrease"))
    extra("details-invalid-props-before-close", "update", selected, detail("Close"), empty)
    exhausted = copy.deepcopy(selected); exhausted["table"]["revision"] = str(MAX_I64)
    extra("details-revision-exhausted", "update", exhausted, detail("Increase"))
    if tuple(row["name"] for row in rows) != CASE_NAMES or len(rows) != 79:
        raise ValueError("closed79-case inventory changed")
    return rows


def current_corpus(props, specification):
    """Reconstruct current requests; no retained report supplies an input value."""
    from component_demo import corpus as table_corpus
    if (set(props) != {"table"} or set(specification) != {"fixture_version", "source", "props", "transitions", "additional_cases"}
            or specification["fixture_version"] != "origin.inventory-fixtures/1"
            or specification["source"] != "inventory.origin" or specification["props"] != "props.json"
            or specification["additional_cases"] != ["invalid-props", "invalid-state", "revision-exhausted", "stock-maximum", "large-value", "hostile-text", "unicode-filter"]):
        raise ValueError("current declared inventory specification required")
    baseline = table_corpus(copy.deepcopy(props["table"]), copy.deepcopy(specification))
    seeds = []
    def add(name, role, state=None, event=None):
        arguments = [copy.deepcopy(props)]
        if state is not None:
            arguments.append(copy.deepcopy(state))
        if event is not None:
            arguments.append(copy.deepcopy(event))
        request = {"schema_version": "origin.component-invoke/0.1", "role": role, "arguments": arguments}
        seeds.append({"name": name, "request": request})
        return model(request)
    def table(variant, fields):
        return {"variant": "Table", "fields": {"event": {"variant": variant, "fields": fields}}}
    def details(variant):
        return {"variant": "Details", "fields": {"event": {"variant": variant, "fields": {}}}}
    state = add("init", "init")["value"]
    add("view-initial", "view", state)
    add("no-selection-increase", "update", state, details("Increase"))
    state = add("select-large-id", "update", state, table("Select", {"id": LARGE_ID}))["value"]
    add("view-selected", "view", state)
    state = add("details-increase", "update", state, details("Increase"))["value"]
    add("view-increased", "view", state)
    state = add("filter-bengali", "update", state, table("Filter", {"query": "বাংলা"}))["value"]
    add("view-filtered-selected", "view", state)
    state = add("close-details", "update", state, details("Close"))["value"]
    add("view-closed", "view", state)
    cases = corpus(copy.deepcopy(props), baseline, seeds)
    for case in cases:
        case["origin"] = {"actual_seed": "current_seed", "baseline_table": "current_table", "additional": "additional"}[case["origin"]]
    return cases
