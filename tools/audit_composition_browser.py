"""Independent current-Source composition browser, Native replay and DOM audit.

No server, driver, producer, guest, browser or recorded command is executed.
Raw-role observations, page self-observations, independently parsed captured
HTML and external driver DOM-property observations retain separate scopes.
"""
import argparse
import hashlib
import json
import math
import os
from pathlib import Path
import re
import stat
from html.parser import HTMLParser
from posixpath import normpath, dirname, join

import audit_component as g
import audit_composition as business
from demo_support import ARTIFACT_ROOT

ROOT = Path(__file__).resolve().parents[1]
MAXIMUM = 64 * 1_048_576
TERMINALS = ("completed", "unavailable", "cancelled", "terminated", "timeout", "rejected", "host_failure")

class Helpers:
    file_record = staticmethod(business.file_record)
    PROCESS_FIELDS = business.PROCESS_FIELDS

    @staticmethod
    def canonical(value):
        return json.dumps(value, ensure_ascii=False, sort_keys=True, separators=(",", ":"))

previous = Helpers()
STEP_NAMES = ("mount", "select-large", "details-increase", "filter-bengali", "close-hidden-selection", "clear-filter",
    "queued-unicode-latest", "clear-after-queue", "cancel", "invalid-filter", "correct-filter", "synthetic-composition-draft",
    "synthetic-composition-end", "clear-after-composition", "checks-lock", "checks-complete", "narrow-scroll", "narrow-select",
    "narrow-close", "reduce-motion", "reduced-increase", "restore-viewport", "save-owned-empty")
CONTROL_IDS = ("open-inventory", "run-checks", "save-session", "cancel-update", "low-only", "inventory-sort", "appearance", "reduce-motion", "reset-inventory")
RETENTION = {"attempts": "256", "request_bytes": "18874368", "response_bytes": "67108864", "aggregate_bytes": "134217728", "ui_bytes": "16777216"}
CSP = "default-src 'none'; script-src 'self' 'wasm-unsafe-eval'; worker-src 'self'; connect-src 'self'; style-src 'self'; img-src 'none'; object-src 'none'; base-uri 'none'; frame-ancestors 'none'; form-action 'none'"


def finite(g, value, label):
    g.require(type(value) in (int, float) and math.isfinite(value) and value >= 0, label)


def tree_snapshot(g, value, depth=0, budget=None):
    budget = [0] if budget is None else budget
    budget[0] += 1
    g.require(budget[0] <= 8192 and depth <= 24, "bounded page self-DOM tree")
    g.object_fields(value, ["tag", "text", "disabled", "value", "checked", "children"], "closed page DOM node self-observation")
    g.require(type(value["tag"]) is str and re.fullmatch(r"[A-Z][A-Z0-9]*", value["tag"]), "bounded DOM tag self-fact")
    for key in ("text", "value"):
        g.require(value[key] is None or type(value[key]) is str and len(g.text(value[key], key)) <= 16384, "bounded DOM text/property self-fact")
    for key in ("disabled", "checked"):
        g.require(value[key] is None or type(value[key]) is bool, "DOM Bool self-property")
    g.require(type(value["children"]) is list, "DOM child list self-fact")
    for child in value["children"]:
        tree_snapshot(g, child, depth + 1, budget)


class CapturedDom(HTMLParser):
    """Parse actual retained page.content without executing HTML or scripts."""
    VOID = {"area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "param", "source", "track", "wbr"}
    def __init__(self, g, raw):
        super().__init__(convert_charrefs=True)
        self.g, self.root, self.stack, self.ids, self.nodes = g, {"tag": "document", "attrs": {}, "parts": [], "children": []}, [], {}, 0
        self.stack = [self.root]
        self.feed(raw); self.close()
    def handle_starttag(self, tag, attrs):
        self.nodes += 1
        self.g.require(self.nodes <= 16384 and len(self.stack) <= 64, "bounded captured HTML tree")
        self.g.require(len(attrs) == len({key for key, _ in attrs}), "unique actual HTML attributes")
        node = {"tag": tag, "attrs": dict(attrs), "parts": [], "children": []}
        self.stack[-1]["children"].append(node)
        identity = node["attrs"].get("id")
        if identity:
            self.g.require(identity not in self.ids, "unique actual HTML ID")
            self.ids[identity] = node
        if tag not in self.VOID:
            self.stack.append(node)
    def handle_startendtag(self, tag, attrs):
        self.handle_starttag(tag, attrs)
        if tag not in self.VOID:
            self.handle_endtag(tag)
    def handle_endtag(self, tag):
        matches = [index for index, node in enumerate(self.stack) if node["tag"] == tag]
        if matches:
            del self.stack[matches[-1]:]
            if not self.stack:
                self.stack = [self.root]
    def handle_data(self, data):
        for node in self.stack:
            node["parts"].append(data)
    def text(self, node):
        return "".join(node["parts"])
    def walk(self, node):
        yield node
        for child in node["children"]:
            yield from self.walk(child)
    def cls(self, node, name):
        return name in node["attrs"].get("class", "").split()
    def one(self, node, predicate):
        found = [child for child in self.walk(node) if predicate(child)]
        self.g.require(len(found) == 1, "unique captured HTML semantic element")
        return found[0]
    def facts(self):
        g = self.g
        g.require({"inventory-root", "details-root", "composed-workspace", "inventory-status", "session-status", "update-status", "inventory-search", *CONTROL_IDS} <= set(self.ids), "all fixed actual workspace/control IDs")
        table, details, workspace = (self.ids[name] for name in ("inventory-root", "details-root", "composed-workspace"))
        rows = []
        body = self.one(table, lambda node: node["tag"] == "tbody")
        for node in body["children"]:
            g.require(node["tag"] == "tr", "actual inventory body only has rows")
            select = self.one(node, lambda item: self.cls(item, "item-select"))
            sku = self.text(self.one(node, lambda item: self.cls(item, "sku")))
            actions = self.one(node, lambda item: self.cls(item, "row-actions"))
            buttons = [item for item in self.walk(actions) if item["tag"] == "button"]
            g.require(sku.startswith("SKU ") and len(buttons) == 2, "actual closed SKU/row controls")
            rows.append({"sku": sku[4:], "title": self.text(select), "stock": self.text(self.one(node, lambda item: self.cls(item, "stock-badge"))),
                "selected": select["attrs"].get("aria-pressed") == "true", "select_disabled": "disabled" in select["attrs"],
                "decrease_disabled": "disabled" in buttons[0]["attrs"], "increase_disabled": "disabled" in buttons[1]["attrs"]})
        stats = [self.text(node) for node in self.walk(table) if self.cls(node, "stat-value")]
        g.require(len(stats) == 3, "three actual inventory totals")
        g.require(not any(node["tag"] in ("script", "img", "iframe", "object", "embed", "a") for root in (table, details) for node in self.walk(root)), "actual panes contain no injected markup elements")
        return {"rows": rows, "totals": dict(zip(("units", "total", "low"), stats)),
            "details": {"texts": [self.text(node) for node in self.walk(details) if self.cls(node, "origin-tree-text")],
                "buttons": [{"label": self.text(node), "disabled": "disabled" in node["attrs"]} for node in self.walk(details) if node["tag"] == "button"]},
            "statuses": {key: self.text(self.ids[name]) for key, name in (("session", "session-status"), ("update", "update-status"), ("inventory", "inventory-status"))},
            "workspace": {key: workspace["attrs"].get("data-" + key) for key in ("pending", "checks", "mounted", "capture")},
            "search_disabled": "disabled" in self.ids["inventory-search"]["attrs"],
            "host_controls": [{"id": name, "disabled": "disabled" in self.ids[name]["attrs"]} for name in CONTROL_IDS]}


def actual_facts(g, value):
    g.object_fields(value, ["rows", "totals", "search", "details", "statuses", "workspace", "active", "viewport", "motion", "host_controls"], "closed actual driver DOM properties")
    g.require(type(value["rows"]) is list and len(value["rows"]) <= 16, "actual bounded displayed rows")
    skus = set()
    for row in value["rows"]:
        g.object_fields(row, ["sku", "title", "stock", "selected", "select_disabled", "decrease_disabled", "increase_disabled"], "actual driver row facts")
        g.decimal(row["sku"], "actual exact SKU", 2**63 - 1, 1); g.decimal(row["stock"], "actual bounded stock", 1_000_000)
        g.require(row["sku"] not in skus and type(row["title"]) is str and len(g.text(row["title"], "actual title")) <= 1024, "unique actual displayed item")
        skus.add(row["sku"])
        g.require(all(type(row[key]) is bool for key in ("selected", "select_disabled", "decrease_disabled", "increase_disabled")), "actual row Bool properties")
    for key, fields in (("totals", ("units", "total", "low")), ("search", ("value", "disabled", "validity")), ("details", ("texts", "buttons")),
        ("statuses", ("session", "update", "inventory")), ("workspace", ("pending", "checks", "mounted", "capture")),
        ("active", ("tag", "id", "text", "intersects_viewport")), ("viewport", ("width", "height", "document_width", "table_width", "table_scroll_width", "table_scroll_left")), ("motion", ("override", "system", "active_animations"))):
        g.object_fields(value[key], fields, "actual driver " + key)
    for text in [*value["totals"].values(), value["search"]["value"], value["search"]["validity"], *value["statuses"].values(), *value["details"]["texts"]]:
        g.require(type(text) is str and len(g.text(text, "actual bounded displayed text")) <= 8192, "bounded actual DOM text")
    g.require(type(value["search"]["disabled"]) is bool and type(value["active"]["intersects_viewport"]) is bool, "actual input/focus Bool properties")
    for key in ("tag", "id", "text"):
        g.require(value["active"][key] is None or type(value["active"][key]) is str, "actual focus DOM properties")
    g.require(all(value["workspace"][key] in ("true", "false") for key in ("pending", "checks", "mounted")) and value["workspace"]["capture"] in ("open", "capturing", "captured", "failed"), "actual workspace phase DOM attributes")
    for number in value["viewport"].values():
        finite(g, number, "finite actual geometry")
    g.require(type(value["motion"]["override"]) is bool and type(value["motion"]["system"]) is bool
        and type(value["motion"]["active_animations"]) is int and 0 <= value["motion"]["active_animations"] <= 16, "actual bounded animation API observation")
    g.require(type(value["host_controls"]) is list and [item["id"] for item in value["host_controls"]] == list(CONTROL_IDS), "closed actual fixed control inventory")
    for item in [*value["host_controls"], *value["details"]["buttons"]]:
        g.require(type(item["disabled"]) is bool, "actual native control disabled property")


def parsed_capture(g, evidence, record, facts, *, asynchronous=False):
    parsed = CapturedDom(g, evidence.read(record, "actual retained driver HTML", 4 * 1_048_576).decode("utf-8", errors="strict")).facts()
    g.require(parsed["rows"] == facts["rows"] and parsed["totals"] == facts["totals"] and parsed["details"] == facts["details"]
        and parsed["workspace"] == facts["workspace"] and parsed["search_disabled"] == facts["search"]["disabled"] and parsed["host_controls"] == facts["host_controls"], "independently parsed HTML data/control/phase facts vs external DOM properties")
    for key, text in parsed["statuses"].items():
        if asynchronous and key == "session":
            g.require(text.startswith("Checking inventory…") and facts["statuses"][key].startswith("Checking inventory…"), "asynchronous checks progress remains same status family")
        else:
            g.require(text == facts["statuses"][key], "actual independently parsed status text")
    return parsed


def all_disabled(facts):
    return facts["search"]["disabled"] and all(item["disabled"] for item in facts["host_controls"]) and all(item[key] for item in facts["rows"] for key in ("select_disabled", "decrease_disabled", "increase_disabled")) and all(item["disabled"] for item in facts["details"]["buttons"])


def visible_business(g, business, props, facts, stock, selected, query, *, locked=False):
    state = business.initial_state(props["table"])
    state["stocks"][0], state["selected_id"], state["query"] = str(stock), selected, query
    table = business.table_behavior("view", props["table"], state)["value"]
    details = business.details_tree(props["table"], state)["root"]["fields"]["children"]
    expected_rows = [{"sku": row["key"], "title": row["title"], "stock": row["stock_text"], "selected": row["selected"]} for row in table["rows"]]
    g.require([{key: row[key] for key in expected_rows[0]} for row in facts["rows"]] == expected_rows if expected_rows else facts["rows"] == [], "independent actual displayed table business rows")
    g.require(facts["totals"] == {"units": table["units_text"], "total": table["currency"] + " " + table["total_text"], "low": table["low_text"]}
        and facts["details"]["texts"] == [node["fields"]["value"] for node in details if node["variant"] == "Text"], "independent exact totals and selected detail text")
    expected_buttons = [{"label": node["fields"]["label"], "disabled": locked or not node["fields"]["enabled"]} for node in details if node["variant"] == "Button"]
    g.require(facts["details"]["buttons"] == expected_buttons, "independent selected detail native controls")


def scenario_assertions(name, before, after, during):
    row = lambda facts: next((item for item in facts["rows"] if item["sku"] == "9007199254740993"), {})
    stock = lambda facts: next((item for item in facts["details"]["texts"] if re.fullmatch(r"Stock: [0-9]+", item)), None)
    focused = lambda facts: facts["active"]["tag"] == "INPUT" and facts["active"]["id"] == "inventory-search"
    plain = lambda facts: {"rows": [{key: value for key, value in item.items() if not key.endswith("_disabled")} for item in facts["rows"]], "totals": facts["totals"], "details": facts["details"]["texts"]}
    same = plain(before) == plain(after)
    trace = lambda index: during[index]["facts"] if len(during) > index else None
    one_bengali = len(after["rows"]) == 1 and after["rows"][0]["sku"] == "105"
    full = len(after["rows"]) == 16
    no_selected = not any(item["selected"] for item in after["rows"])
    empty_details = not after["details"]["buttons"]
    empty_text = "Select an item to review stock." in after["details"]["texts"]
    totals_same = before["totals"] == after["totals"]
    if name == "mount":
        return {"full_sixteen_rows": full, "exact_high_sku": row(after).get("stock") == "18", "initial_totals": after["totals"]["units"] == "215" and after["totals"]["total"] == "USD 4257.85", "no_selection_panel": empty_text and empty_details, "focus_search": focused(after)}
    if name == "select-large":
        return {"full_sixteen_rows": full, "selected_exact_sku": row(after).get("selected") is True, "details_exact_sku": "SKU 9007199254740993" in after["details"]["texts"], "details_stock": stock(after) == "Stock: 18", "three_details_controls": len(after["details"]["buttons"]) == 3}
    if name == "details-increase":
        return {"same_selected_sku": row(after).get("selected") is True, "table_stock_increased": row(before).get("stock") == "18" and row(after).get("stock") == "19", "detail_table_coherent": stock(after) == "Stock: " + row(after).get("stock", ""), "exact_totals": after["totals"]["units"] == "216" and after["totals"]["total"] == "USD 4270.84", "normal_motion_animation_observed": after["motion"] == {"override": False, "system": False, "active_animations": 1}}
    if name == "filter-bengali":
        return {"one_bengali_row": one_bengali, "selected_row_hidden": not row(after), "hidden_selected_details_preserved": "SKU 9007199254740993" in after["details"]["texts"] and stock(after) == "Stock: 19", "totals_preserved": totals_same, "query_visible": after["search"]["value"] == "বাংলা"}
    if name == "close-hidden-selection":
        return {"one_filtered_row": one_bengali, "no_details_controls": empty_details, "no_selection_text": empty_text, "focus_search": focused(after), "focused_search_visible": after["active"]["intersects_viewport"], "totals_preserved": totals_same}
    if name == "clear-filter":
        return {"full_sixteen_rows": full, "query_empty": after["search"]["value"] == "", "stock_preserved": row(after).get("stock") == "19", "no_selected_row": no_selected}
    if name == "queued-unicode-latest":
        return {"pending_update_witnessed": trace(0) is not None and trace(0)["workspace"]["pending"] == "true", "unicode_queued_while_pending": trace(1) is not None and trace(1)["workspace"]["pending"] == "true" and trace(1)["search"]["value"] == "🧪", "latest_query_visible": after["search"]["value"] == "বাংলা", "latest_one_row": one_bengali, "exact_updated_totals": after["totals"]["units"] == "217" and after["totals"]["total"] == "USD 4283.83", "no_selection_preserved": empty_details}
    if name == "clear-after-queue":
        return {"full_sixteen_rows": full, "high_sku_stock_twenty": row(after).get("stock") == "20", "query_empty": after["search"]["value"] == ""}
    if name == "cancel":
        return {"pending_witnessed": trace(0) is not None and trace(0)["workspace"]["pending"] == "true", "old_inventory_retained": same, "high_sku_stock_twenty": row(after).get("stock") == "20", "cancellation_announced": "Update cancelled." in after["statuses"]["update"], "focus_search": focused(after)}
    if name == "invalid-filter":
        return {"sixty_five_scalars_observed": len(after["search"]["value"]) == 65, "validity_rejection": after["search"]["validity"] != "", "old_inventory_retained": same, "correction_announced": "Correct it before saving." in after["statuses"]["update"], "correction_remains_possible": after["workspace"]["capture"] == "open" and not after["search"]["disabled"]}
    if name == "correct-filter":
        return {"query_empty": after["search"]["value"] == "", "valid_input": after["search"]["validity"] == "", "full_sixteen_rows": full, "healthy_open_session": after["workspace"]["capture"] == "open" and not after["search"]["disabled"]}
    if name == "synthetic-composition-draft":
        return {"composition_draft_visible": after["search"]["value"] == "বাংলা", "old_inventory_retained": same, "correction_announced": after["statuses"]["update"] == "Finish composing search text before saving.", "remains_correctable": after["workspace"]["capture"] == "open" and not after["search"]["disabled"]}
    if name == "synthetic-composition-end":
        return {"query_bengali": after["search"]["value"] == "বাংলা", "one_bengali_row": one_bengali, "totals_preserved": totals_same}
    if name == "clear-after-composition":
        return {"query_empty": after["search"]["value"] == "", "full_sixteen_rows": full, "high_sku_stock_twenty": row(after).get("stock") == "20"}
    if name == "checks-lock":
        return {"checks_active": after["workspace"]["checks"] == "true", "all_controls_locked": all_disabled(after), "old_inventory_retained": same, "checks_announced": after["statuses"]["session"].startswith("Checking inventory…")}
    if name == "checks-complete":
        return {"all_checks_announced": after["statuses"]["session"] == "All checks passed. Your inventory is unchanged.", "old_inventory_retained": same, "full_sixteen_rows": full, "source_controls_restored": not after["search"]["disabled"] and all(not item["select_disabled"] for item in after["rows"]), "focus_checks": after["active"]["tag"] == "BUTTON" and after["active"]["id"] == "run-checks"}
    if name == "narrow-scroll":
        return {"narrow_viewport": after["viewport"]["width"] == 320, "no_page_horizontal_overflow": after["viewport"]["document_width"] <= 321, "labelled_region_scrolls": trace(0) is not None and after["viewport"]["table_scroll_left"] > trace(0)["viewport"]["table_scroll_left"], "inventory_retained": same, "full_sixteen_rows": full}
    if name == "narrow-select":
        return {"narrow_viewport": after["viewport"]["width"] == 320, "full_sixteen_rows": full, "selected_exact_sku": row(after).get("selected") is True, "details_exact_sku": "SKU 9007199254740993" in after["details"]["texts"], "stock_coherent": stock(after) == "Stock: 20" and row(after).get("stock") == "20"}
    if name == "narrow-close":
        return {"narrow_viewport": after["viewport"]["width"] == 320, "no_selected_row": no_selected, "no_details_controls": empty_details, "focus_search": focused(after), "focused_search_visible": after["active"]["intersects_viewport"], "totals_preserved": totals_same}
    if name == "reduce-motion":
        return {"motion_override_checked": after["motion"]["override"] is True, "no_active_stock_animations": after["motion"]["active_animations"] == 0, "inventory_retained": same}
    if name == "reduced-increase":
        return {"stock_increased_once": row(before).get("stock") == "20" and row(after).get("stock") == "21", "exact_totals": after["totals"]["units"] == "218" and after["totals"]["total"] == "USD 4296.82", "motion_override_retained": after["motion"]["override"] is True, "no_active_stock_animations": after["motion"]["active_animations"] == 0}
    if name == "restore-viewport":
        return {"desktop_viewport": after["viewport"]["width"] == 1280, "inventory_retained": same, "full_sixteen_rows": full}
    return {"pending_desk_witnessed": trace(0) is not None and trace(0)["workspace"]["pending"] == "true" and trace(0)["search"]["value"] == "Desk", "pending_return_to_current_owned_empty": trace(1) is not None and trace(1)["workspace"]["pending"] == "true" and trace(1)["search"]["value"] == "", "final_query_empty": after["search"]["value"] == "", "final_sixteen_rows": full, "exact_final_stock_totals": row(after).get("stock") == "21" and after["totals"]["units"] == "218" and after["totals"]["total"] == "USD 4296.82", "capture_closed": after["workspace"]["capture"] == "captured", "all_controls_frozen": all_disabled(after), "final_status": after["statuses"]["session"] == "Session saved. Open a fresh page to begin again.", "no_page_errors": True}


def interactions(g, evidence, previous, record, control, business, props, ui):
    value = g.component_json(evidence, record, "actual driver keyboard/DOM interaction evidence", 16 * 1_048_576)
    g.object_fields(value, ["report_version", "capture_source", "url", "steps", "summary"], "closed actual driver interaction report")
    g.require(value["report_version"] == "origin.composition-browser-playwright-interactions/1" and value["capture_source"] == "actual Playwright browser APIs" and value["url"] == control["url"]
        and type(value["steps"]) is list and tuple(row["name"] for row in value["steps"]) == STEP_NAMES, "exact reviewed23-step controlled scenario")
    selected = {"select-large", "details-increase", "filter-bengali", "narrow-select"}
    bengali = {"filter-bengali", "close-hidden-selection", "queued-unicode-latest", "synthetic-composition-end"}
    rows, captures = [], 0
    prior = None
    for index, step in enumerate(value["steps"]):
        g.object_fields(step, ["name", "action", "before", "after", "assertions", "capture", "during"], "actual controlled interaction step")
        name, before, after = step["name"], step["before"], step["after"]
        g.require(type(step["action"]) is str and step["action"] and type(step["during"]) is list and len(step["during"]) <= 4, "bounded actual action and during witnesses")
        actual_facts(g, before); actual_facts(g, after)
        if prior is not None:
            g.require(before["rows"] == prior["rows"] and before["totals"] == prior["totals"] and before["details"] == prior["details"], "ordered actual before/after checkpoint display")
        prior = after
        for trace in step["during"]:
            g.object_fields(trace, ["name", "facts", "capture"], "actual in-flight DOM witness")
            actual_facts(g, trace["facts"])
            parsed_capture(g, evidence, trace["capture"], trace["facts"], asynchronous=name == "checks-lock")
            captures += 1
        expected_stock = 18 if index <= 1 else 19 if index <= 5 else 20 if index <= 19 else 21
        locked = name in ("checks-lock", "save-owned-empty")
        visible_business(g, business, props, after, expected_stock, business.LARGE_ID if name in selected else "0", "বাংলা" if name in bengali else "", locked=locked)
        derived = scenario_assertions(name, before, after, step["during"])
        g.require(all(type(item) is bool and item for item in derived.values()) and g.exact(step["assertions"], derived), "independently derived exact driver assertion map")
        parsed = parsed_capture(g, evidence, step["capture"], after, asynchronous=name == "checks-lock")
        captures += 1
        retained_step = previous.file_record(Path(record["path"]).parent / ("step-" + name + ".json"), 2 * 1_048_576)
        g.require(g.exact(g.component_json(evidence, retained_step, "actual retained step record", 2 * 1_048_576), step), "inline and separately retained actual step identity")
        rows.append({"name": name, "parsed_html": parsed, "derived_assertions": derived, "during_captures": len(step["during"])})
    expected_summary = dict.fromkeys(("full_sixteen_rows", "exact_high_sku", "detail_table_coherence", "hidden_selected_details", "close_focus_fallback", "queued_unicode_latest_filter", "invalid_filter_correction", "synthetic_composition_lifecycle_only", "cancel_retains_checkpoint", "checks_lock_nonadoption", "narrow_keyboard_scroll", "narrow_close_focus_visible", "normal_motion_dom_animation", "reduced_motion_dom_facts", "pending_owned_empty_save_drain", "final_controls_frozen", "no_page_errors"), True)
    g.require(value["summary"] == expected_summary and ui["state"]["table"]["stocks"][0] == "21" and ui["state"]["table"]["selected_id"] == "0" and ui["state"]["table"]["query"] == "", "derived scenario finalState and closed summary")
    return value["steps"][-1]["after"], {"record": record, "steps": 23, "html_captures": captures, "summary": expected_summary, "independently_parsed_steps": rows,
        "scope": "HTML independently establishes rows/totals/details/status/control/phase facts. Input.value/validity, activeElement/viewport intersection, checkbox/media-query, scroll geometry and WebAnimations API are explicit external driver DOM-property observations checked against the reviewed scenario, not HTML-derived or paint/OSIME/manual/a11y attestation. no_page_errors is the pinned driver's event-ledger assertion."}


def page_ledger(g, evidence, previous, business, manifest, props, report):
    g.require(type(report["ui"]) is list and len(report["ui"]) == 1, "one final page self-observation")
    ui = report["ui"][0]
    g.object_fields(ui, ["probe_version", "scope", "events", "roles", "samples", "controller", "renderer", "state", "view", "before_capture_dom", "dom", "viewport", "visibility_state", "has_focus", "violations", "timing_scope"], "closed page self-observation scope")
    g.require(ui["probe_version"] == "origin.composition-browser-ui/1" and "self-observations" in ui["scope"] and "not paint" in ui["timing_scope"], "explicit self-observation versus external capture/timing scope")
    g.typed_data(manifest, manifest["models"]["state"], ui["state"])
    g.typed_data(manifest, manifest["models"]["view"], ui["view"])
    g.require(business.parent_behavior(business.packet(props, "view", ui["state"])) == {"status": "ok", "value": ui["view"], "user_error": None}, "independent final full parent State/table/detail View")
    settled = [{key: item["observation"][key] for key in ("name", "role", "generation", "terminal", "final_observation", "guest_status")} for item in report["attempts"]]
    g.require(ui["roles"] == settled and type(ui["samples"]) is list and len(ui["samples"]) == len(settled), "self-ledger binds all actual retained role observations")
    for sample, role in zip(ui["samples"], settled):
        g.object_fields(sample, ["name", "role", "total_ms", "includes_retention_network", "terminal"], "actual inclusive role timing bookkeeping")
        g.require(all(sample[key] == role[key] for key in ("name", "role", "terminal")) and sample["includes_retention_network"] is True, "actual samples bind role lifecycle without benchmark claim")
        finite(g, sample["total_ms"], "finite inclusive interval")
    controller = ui["controller"]
    g.object_fields(controller, ["epoch", "pending", "disposed", "attempts", "commits", "stale_results_ignored", "has_checkpoint", "fatal_visible_state"], "closed controller self-ledger")
    for key in ("epoch", "attempts", "commits", "stale_results_ignored"):
        g.decimal(controller[key], "controller " + key)
    g.require(controller["pending"] is False and controller["disposed"] is True and controller["has_checkpoint"] is True and controller["fatal_visible_state"] is False, "settled nonfatal disposed parent controller")
    renderer = ui["renderer"]
    g.object_fields(renderer, ["applications", "restorations", "has_checkpoint", "pending", "locked", "frozen", "disposed", "fatal_visible_state", "table", "details"], "closed atomic two-pane renderer self-ledger")
    g.require(renderer["has_checkpoint"] is True and renderer["pending"] is False and renderer["locked"] is False and renderer["frozen"] is True and renderer["disposed"] is True and renderer["fatal_visible_state"] is False, "both-pane settled checkpoint lifecycle")
    g.object_fields(renderer["table"], ["view_revision", "pending", "composing", "frozen", "filter_draft", "rendered_rows", "animation_starts", "system_reduced_motion", "override_reduced_motion", "reduced_motion", "preview_uses_text_content"], "closed table renderer self-ledger")
    g.require(renderer["table"]["view_revision"] == ui["view"]["table"]["revision"] and renderer["table"]["rendered_rows"] == str(len(ui["view"]["table"]["rows"]))
        and renderer["table"]["pending"] is False and renderer["table"]["composing"] is False and renderer["table"]["frozen"] is True and renderer["table"]["filter_draft"] is None and renderer["table"]["reduced_motion"] is True, "final table self-facts bound to typed view and captured input lifecycle")
    g.object_fields(renderer["details"], ["prepared_renderer", "applications", "nodes", "controls", "text_bytes", "event_nodes", "pending", "locked", "frozen", "disposed", "fatal_visible_state"], "closed Details tree renderer self-ledger")
    g.require(renderer["details"]["prepared_renderer"] is True and renderer["details"]["pending"] is False and renderer["details"]["locked"] is False and renderer["details"]["frozen"] is True and renderer["details"]["disposed"] is True and renderer["details"]["fatal_visible_state"] is False, "final nonfatal disposed semantic Details pane")
    for key in ("before_capture_dom", "dom"):
        snapshot = ui[key]
        g.object_fields(snapshot, ["scope", "table_root", "details_root", "table_busy", "details_busy", "active_element", "inventory_row_count", "details_button_count", "markup_elements"], "page-reported DOM self-facts")
        tree_snapshot(g, snapshot["table_root"]); tree_snapshot(g, snapshot["details_root"])
        g.require(snapshot["table_busy"] in ("true", "false") and snapshot["details_busy"] in ("true", "false") and snapshot["markup_elements"] == 0
            and 0 <= snapshot["inventory_row_count"] <= 16 and 0 <= snapshot["details_button_count"] <= 3, "bounded page DOM self-observations")
    g.require(ui["dom"]["table_busy"] == ui["dom"]["details_busy"] == "false" and ui["dom"]["inventory_row_count"] == 16 and ui["dom"]["details_button_count"] == 0, "final two-pane full sixteen-row empty-selection self-view")
    g.require(type(ui["events"]) is list and len(ui["events"]) <= 256, "bounded complete host event self-ledger")
    committed, event_counts = [], {}
    fields = {"mount": ["accepted"], "event": ["event", "accepted"], "commit": ["candidate_state", "revision", "selected_id", "shown"], "restore": ["revision"], "cancel": ["accepted"], "checks-owned-filter": ["event", "accepted"], "capture-owned-filter": ["event", "accepted"], "checks": ["passed", "count"], "rejected": ["message"], "notice": ["controller_notice"], "focus-fallback": ["reason", "target_id"], "correction": ["action", "message"]}
    for event in ui["events"]:
        g.require(type(event) is dict and event.get("kind") in fields, "closed host self-event kind")
        kind = event["kind"]
        g.object_fields(event, ["kind", "at_ms", *fields[kind]], "closed host self-event")
        finite(g, event["at_ms"], "finite host event time")
        event_counts[kind] = event_counts.get(kind, 0) + 1
        if kind == "commit":
            g.typed_data(manifest, manifest["models"]["state"], event["candidate_state"])
            expected_view = business.parent_behavior(business.packet(props, "view", event["candidate_state"]))["value"]
            g.require(expected_view is not None and event["revision"] == expected_view["table"]["revision"] and event["selected_id"] == event["candidate_state"]["table"]["selected_id"] and event["shown"] == expected_view["table"]["shown_text"], "complete candidate self-State independently derives displayed commit summaries")
            committed.append(event["candidate_state"])
        elif kind in ("event", "checks-owned-filter", "capture-owned-filter"):
            g.typed_data(manifest, manifest["models"]["event"], event["event"])
            g.require(type(event["accepted"]) is bool, "actual controller acceptance Bool self-fact")
            if kind == "capture-owned-filter":
                g.require(event["accepted"] is True and event["event"] == {"variant": "Table", "fields": {"event": {"variant": "Filter", "fields": {"query": ""}}}}, "exact owned empty wrapped Filter adopted for capture drain")
        elif kind == "checks":
            g.require(event["passed"] is True and event["count"] == 79, "all79 fixed checks complete without checkpoint adoption")
        elif kind == "cancel":
            g.require(event["accepted"] is True, "actual parent cancel acceptance")
    g.require(committed and committed[-1] == ui["state"] and int(controller["commits"]) == len(committed)
        and renderer["applications"] == str(len(committed)) and event_counts.get("checks") == event_counts.get("cancel") == event_counts.get("capture-owned-filter") == 1, "final shared checkpoint and complete host adoption/check/cancel event counts")
    actual = []
    checks = {}
    for index, attempt in enumerate(report["attempts"]):
        request = g.component_json(evidence, attempt["request"], "actual role request for checkpoint join", business.REQUEST_BYTES, wire=True)
        name = attempt["request_metadata"]["name"]
        if name.startswith("check-"):
            g.require(name not in checks and attempt["observation"]["terminal"] == "completed", "unique actual completed fixed check")
            checks[name] = request
        elif attempt["observation"]["terminal"] == "completed":
            response = g.component_json(evidence, attempt["response"], "actual completed candidate/View role", business.RESPONSE_BYTES, wire=True)
            actual.append((index, request, response))
    g.require(int(controller["attempts"]) == sum(not item["request_metadata"]["name"].startswith("check-") for item in report["attempts"]), "controller attempts exclude independent check calls")
    cursor, old_state, joins = -1, None, []
    for candidate in committed:
        found = None
        for at, request, response in actual:
            if at <= cursor or request["role"] not in ("init", "update") or response["status"] != "ok" or response["value"] != candidate or request["arguments"][0] != props:
                continue
            if old_state is None and request["role"] != "init" or old_state is not None and (request["role"] != "update" or request["arguments"][1] != old_state):
                continue
            for view_at, view_request, view_response in actual:
                if view_at > at and view_request == business.packet(props, "view", candidate) and view_response["status"] == "ok" and view_response["value"] == business.parent_behavior(view_request)["value"]:
                    found = at, view_at
                    break
            if found:
                break
        g.require(found is not None, "ordered parent checkpoint has actual successful candidate and separately validated View using prior shared State")
        joins.append({"candidate_attempt": str(found[0]), "view_attempt": str(found[1]), "state_sha256": hashlib.sha256(previous.canonical(candidate).encode()).hexdigest()})
        cursor, old_state = found[1], candidate
    return ui, checks, {"commits": len(committed), "candidate_view_joins": joins, "event_counts_self_observed": event_counts,
        "scope": "Page-reported adoption sequence is independently joined to actual successful candidate+View role bytes and prior typed shared State. External captured DOM proves its separate scenario checkpoints. Pre-capture DOM is an in-flight self-snapshot, not falsely relabelled the final View."}


def native_replay_evidence(evidence, replay_record, browser_record, browser, compiled_record, compiled, composition_audit, manifest, native, wasm, source):
    replay_path = evidence.file(replay_record, "actual fresh Native replay report", maximum=32 * 1_048_576)
    browser_path = Path(browser_record["path"]).resolve(strict=True)
    g.require(replay_path.is_relative_to(evidence.root) and replay_path.name == "report.json" and replay_path.parent != browser_path.parent, "distinct gate-owned actual Native replay report")
    report = g.component_json(evidence, replay_record, "complete actual Native replay", 32 * 1_048_576)
    g.object_fields(report, ["report_version", "status", "source_manifest", "source_manifest_sha256", "browser_report", "native_receipt", "producer", "attempts", "scope", "attempt_count", "completed_native_joins", "unavailable_without_replay", "file_inventory_scope", "known_request_native_joins", "dynamic_completed_native_joins", "file_hashes", "composition_report", "composition_audit", "package_version"], "closed current Native replay evidence")
    g.require(report["report_version"] == "origin.composition-browser-native-replay/1" and report["status"] == "passed"
              and report["source_manifest"] == source and report["source_manifest_sha256"] == g.manifest_sha(source)
              and report["package_version"] == g.package_version(ROOT) and report["browser_report"] == browser_record
              and report["composition_report"] == compiled_record and report["composition_audit"] == composition_audit
              and report["native_receipt"] == browser["native_receipt"], "complete current browser/composition/product/replay lineage")
    producer = evidence.file(report["producer"], "actual replay producer provenance, never imported", maximum=1_048_576)
    g.require(producer == ROOT / "tools/replay_composition_browser.py" and report["producer"]["sha256"] == source["tools/replay_composition_browser.py"]
              and type(report["scope"]) is str and report["scope"], "current Source replay producer identity/scope")


    known = {}
    for row in compiled["cases"]:
        request = g.component_json(evidence, row["request"], "actual known typed request", business.REQUEST_BYTES, wire=True)
        g.audit_invoke(manifest, request)
        release = next(profile for profile in row["profiles"] if profile["profile"] == "release")
        raw = g.component_json(evidence, release["native_result"], "actual known release-native DTO", MAXIMUM, wire=True)
        g.audit_result(manifest, request, raw, workspace=ROOT)
        g.require(g.exact(g.semantic(raw), business.parent_behavior(request)), "independent actual-input known business result")
        key = previous.canonical(request)
        if key not in known:
            known[key] = {"case_names": [], "native_result": release["native_result"], "actual": raw}
        g.require(g.exact(g.deterministic(raw), g.deterministic(known[key]["actual"])), "same known typed request has identical deterministic observations")
        known[key]["case_names"].append(row["name"])
    g.require(type(report["attempts"]) is list and len(report["attempts"]) == len(browser["attempts"]), "one exact replay record per actual browser attempt")
    counts = {"completed": 0, "unavailable": 0, "known": 0, "dynamic": 0}
    workers, generations, names, summaries = set(), set(), set(), []
    for index, (attempt, row) in enumerate(zip(browser["attempts"], report["attempts"])):
        g.object_fields(attempt, ["index", "request", "request_metadata", "response", "observation"], "actual settled browser attempt")
        g.object_fields(row, ["index", "browser_name", "browser_request", "browser_response", "browser_terminal", "native_process", "native_result", "request_copy", "deterministic_native_browser_match", "known_request_native_join"], "actual replay attempt")
        g.require(attempt["index"] == row["index"] == str(index) and row["browser_request"] == attempt["request"] and row["browser_response"] == attempt["response"], "actual browser/replay raw identities")
        metadata, observed = attempt["request_metadata"], attempt["observation"]
        g.object_fields(metadata, ["name", "role", "generation", "worker_identity", "request_sha256", "request_bytes"], "actual admitted browser metadata")
        g.object_fields(observed, ["name", "role", "generation", "worker_identity", "terminal", "reason", "phase", "guest_status", "final_observation", "memory", "clock", "raw_sha256", "raw_bytes"], "actual settled browser role observations")
        generation = g.decimal(metadata["generation"], "actual role generation", minimum=1)
        g.require(generation not in generations and (not generations or generation > max(generations))
            and metadata["worker_identity"] not in workers and type(metadata["worker_identity"]) is str and metadata["worker_identity"]
            and metadata["name"] not in names and row["browser_name"] == metadata["name"]
            and all(observed[key] == metadata[key] for key in ("name", "role", "generation", "worker_identity"))
            and observed["terminal"] in TERMINALS and row["browser_terminal"] == observed["terminal"], "fresh ordered role ownership and settled replay identity")
        generations.add(generation); workers.add(metadata["worker_identity"]); names.add(metadata["name"])
        request_raw = evidence.read(attempt["request"], "actual retained-before-Worker request", business.REQUEST_BYTES)
        g.require(Path(attempt["request"]["path"]).resolve() == browser_path.parent / "attempts" / f"{index:03d}" / "request.bin"
            and metadata["request_sha256"] == attempt["request"]["sha256"] and metadata["request_bytes"] == str(len(request_raw)), "actual request sequence/hash/byte placement")
        request = g.json_bytes(request_raw, wire=True)
        g.audit_invoke(manifest, request)
        g.require(request["role"] == metadata["role"], "actual fixed role metadata")
        if observed["memory"] is not None:
            g.memory_observation(observed["memory"], wasm["inventory"])
        response_raw = None
        if attempt["response"] is not None:
            response_raw = evidence.read(attempt["response"], "actual browser response bytes", MAXIMUM)
            g.require(Path(attempt["response"]["path"]).resolve() == browser_path.parent / "attempts" / f"{index:03d}" / "response.bin"
                and observed["raw_sha256"] == attempt["response"]["sha256"] and observed["raw_bytes"] == str(len(response_raw)), "actual browser response placement/hash/size")
        else:
            g.require(observed["raw_sha256"] is None and observed["raw_bytes"] is None, "no invented raw response")
        if observed["terminal"] != "completed":
            g.require(observed["final_observation"] == "unavailable" and type(observed["reason"]) is str and observed["reason"]
                and all(row[key] is None for key in ("native_process", "native_result", "request_copy", "deterministic_native_browser_match", "known_request_native_join")), "unavailable attempt has no fabricated Native/final ledger")
            if observed["clock"] is not None:
                g.clock_observation(observed["clock"])
            if observed["terminal"] == "cancelled":
                g.require(response_raw is None and all(observed[key] is None for key in ("guest_status", "memory", "clock")), "true cancellation has no fabricated guest observations")
            counts["unavailable"] += 1
            summaries.append({"index": str(index), "name": metadata["name"], "terminal": observed["terminal"], "native_join": None})
            continue
        g.require(response_raw is not None and observed["reason"] is None and observed["phase"] == "done" and observed["memory"] is not None, "complete actual browser response and memory")
        response = g.json_bytes(response_raw, wire=True)
        normalized = g.audit_result(manifest, request, response, observed["guest_status"], ROOT)
        g.require(observed["final_observation"] == g.final_observation(normalized), "actual complete DTO determines final-ledger class")
        g.clock_observation(observed["clock"], normalized if normalized["metrics"] is not None else None, completed=True)
        g.require(observed["clock"]["kind"] == "browser_performance_now_coarsened_bigint", "actual browser clock adapter")
        expected = business.parent_behavior(request)
        g.require(g.exact(g.semantic(response), expected) and response["stage"] == "result_encoding", "independent actual user-state/request full browser business result")
        folder = replay_path.parent / f"{index:03d}"
        copy_path = evidence.file(row["request_copy"], "actual Native copied request", maximum=business.REQUEST_BYTES)
        g.require(copy_path == folder / "request.bin" and evidence.read(row["request_copy"], "Native actual copied input bytes", business.REQUEST_BYTES) == request_raw, "exact browser request bytes invoked in fresh Native process")
        process = row["native_process"]
        g.object_fields(process, previous.PROCESS_FIELDS, "actual fresh Native replay process")
        code = 0 if expected["status"] == "ok" else 1
        command = [native["receipt"]["product"]["path"], "--invoke", str(copy_path)]
        g.require(process["command"] == command and type(process["returncode"]) is int and process["returncode"] == code and process["capture_failure"] is None
            and process["scope"] == "Fresh Native replay capture bookkeeping, not a performance comparison.", "fixed true Native process command/terminal")
        g.decimal(process["wall_ns"], "Native replay capture interval")
        for key, filename in (("stdout", "stdout.bin"), ("stderr", "stderr.log")):
            g.require(Path(process[key]["path"]).resolve() == folder / filename, "fixed actual Native stream placement")
        g.require(evidence.read(process["stderr"], "actual Native stderr", 1_048_576) == b"" and row["native_result"] == process["stdout"], "actual Native empty stderr/raw DTO stream")
        native_result = g.component_json(evidence, row["native_result"], "actual fresh Native raw DTO", MAXIMUM, wire=True)
        g.audit_result(manifest, request, native_result, str(code), ROOT)
        g.require(g.exact(g.semantic(native_result), expected) and g.exact(g.deterministic(native_result), g.deterministic(response))
            and row["deterministic_native_browser_match"] is True, "independent full business and actual Native/browser DTO/Core/frame/bridge/IO parity except elapsed_ns")
        process_record = previous.file_record(folder / "process.json", 1_048_576)
        g.require(g.exact(g.component_json(evidence, process_record, "retained actual Native process", 1_048_576), process), "inline and retained process exact identity")
        fixed = known.get(previous.canonical(request))
        if fixed is None:
            g.require(row["known_request_native_join"] is None, "new user-state request is explicitly dynamic")
            category = "dynamic"
        else:
            g.require(row["known_request_native_join"] == {"case_names": fixed["case_names"], "native_result": fixed["native_result"], "request_match": "exact_typed_data_after_strict_admission"}
                and g.exact(g.deterministic(fixed["actual"]), g.deterministic(response)), "separate exact known79 typed-request/full native-counter join")
            category = "known"
        counts[category] += 1; counts["completed"] += 1
        summaries.append({"index": str(index), "name": metadata["name"], "role": request["role"], "status": expected["status"], "native_join": category,
            "request": attempt["request"], "browser_result": attempt["response"], "native_result": row["native_result"], "native_process": process_record,
            "semantic_sha256": hashlib.sha256(previous.canonical(expected).encode()).hexdigest()})
    for key, value in (("attempt_count", len(browser["attempts"])), ("completed_native_joins", counts["completed"]), ("unavailable_without_replay", counts["unavailable"]), ("known_request_native_joins", counts["known"]), ("dynamic_completed_native_joins", counts["dynamic"])):
        g.require(type(report[key]) is int and report[key] == value, "actual replay count derived from retained role observations")
    g.require(report["file_inventory_scope"] == "All producer input and generated files, excluding this self-referential report." and type(report["file_hashes"]) is list and len(report["file_hashes"]) <= 16384, "bounded actual replay file inventory")
    seen = set()
    for record in report["file_hashes"]:
        path = Path(record["path"]).resolve(strict=True)
        external = not path.is_relative_to(ROOT)
        g.require(path not in seen and path != replay_path and (not external or path in evidence.files), "unique previously admitted input/tool identities")
        seen.add(path)
        evidence.file(record, "actual replay input/generated file hash", external=external)
    generated = {path.resolve(strict=True) for path in replay_path.parent.rglob("*") if path.is_file() and path.resolve(strict=True) != replay_path}
    g.require(generated <= seen, "all actual generated replay evidence inventoried")
    return {"report": replay_record, "attempts": len(browser["attempts"]), "completed_native_joins": counts["completed"],
            "known_request_native_joins": counts["known"], "dynamic_completed_native_joins": counts["dynamic"],
            "unavailable_without_native_or_final_ledger": counts["unavailable"], "fresh_worker_identities": len(workers), "role_joins": summaries}


SERVED_FILES = ("composition-browser.html", "composition-browser-main.mjs", "composition-browser.css", "browser-worker.mjs", "browser-supervisor.mjs", "controller.mjs", "renderer.mjs", "inventory.css", "host.mjs", "codec.mjs", "binary.mjs", "atomic-renderer.mjs", "composed-renderer.mjs", "tree-renderer.mjs", "pending-event-policy.mjs")
PROTOCOL_FILES = ("tools/browser_composition.py", "tools/browser_component.py", "tools/browser_wasm.py", "tools/verify.py", "tools/audit_composition.py", "tools/audit_component.py", "tools/demo_support.py")
UNUSED_FILES = tuple("component/" + name for name in ("browser.html", "browser-main.mjs", "browser-worker.mjs", "browser-supervisor.mjs", "controller.mjs", "renderer.mjs", "inventory.css", "host.mjs", "codec.mjs", "binary.mjs", "baseline.mjs", "benchmark-main.mjs", "benchmark.html")) + ("wasm/binary.mjs",)


def host_identity(evidence, report, source, folder, compiled, composition_record, audit_record):
    g.object_fields(report["retained_composition_proofs"], ["report", "audit"], "closed current retained proof pair")
    for key, original, relative in (("report", composition_record, "source-inputs/composition-provenance.json"), ("audit", audit_record, "source-inputs/composition-audit.json")):
        retained = report["retained_composition_proofs"][key]
        g.require(evidence.file(retained, "actual retained current proof", maximum=32 * 1_048_576) == folder / relative
                  and evidence.read(retained, "retained complete proof bytes", 32 * 1_048_576) == evidence.read(original, "actual original current proof bytes", 32 * 1_048_576), "true original/retained current proof byte identity")
    expected = {"tools/component/" + name: ("current_served_host", "" if name == "composition-browser.html" else "assets/component/" + name) for name in SERVED_FILES}
    expected["tools/wasm/binary.mjs"] = "current_served_host", "assets/wasm/binary.mjs"
    expected.update({name: ("current_server_or_admission", None) for name in PROTOCOL_FILES})
    g.require(type(report["source_host_records"]) is list and len(report["source_host_records"]) == len(expected) == 23, "closed current Source host/admission inventory")
    seen, served, routes, route_bytes = set(), {}, {}, {}
    for item in report["source_host_records"]:
        g.object_fields(item, ["role", "source", "retained", "served_route"], "current Source host retention and route")
        path = evidence.file(item["source"], "actual current host Source", maximum=2 * 1_048_576)
        relative = path.relative_to(ROOT).as_posix()
        g.require(relative in expected and relative not in seen, "unique fixed current host Source path")
        seen.add(relative)
        role, route = expected[relative]
        retained = evidence.file(item["retained"], "retained current host bytes", maximum=2 * 1_048_576)
        g.require(item["role"] == role and item["served_route"] == route and retained == folder / "source-host" / relative
                  and item["source"]["sha256"] == source[relative]
                  and evidence.read(item["source"], "complete original host bytes", 2 * 1_048_576) == evidence.read(item["retained"], "complete retained host bytes", 2 * 1_048_576), "exact current Source class/retained bytes/relative route")
        if route is not None:
            mime = "text/html; charset=utf-8" if relative.endswith(".html") else "text/css; charset=utf-8" if relative.endswith(".css") else "text/javascript; charset=utf-8"
            served[relative] = item["retained"]
            routes[route] = {"mime": mime, "asset": item["retained"]}
            route_bytes[route] = evidence.read(item["retained"], "served current fixed graph", 2 * 1_048_576).decode("utf-8")
    g.require(report["host_assets"] == served and len(served) == 16, "only sixteen exact current served host assets")
    g.object_fields(report["unused_component_asset_copies"], UNUSED_FILES, "disclosed unserved base handler copies")
    for relative, record in report["unused_component_asset_copies"].items():
        g.require(record["sha256"] == source["tools/" + relative]
                  and evidence.file(record, "disclosed unserved current base copy", maximum=2 * 1_048_576).is_relative_to(folder), "truthful unserved current Source copy identity")
    reached, pending = set(), [""]
    while pending:
        route = pending.pop()
        if route in reached:
            continue
        g.require(route in route_bytes, "fixed current relative import graph confinement")
        reached.add(route)
        text = route_bytes[route]
        specs = re.findall(r"<(?:script|link)\b[^>]*(?:src|href)=[\"']([^\"']+)", text) if route == "" else re.findall(r"\bimport\b[^;]*?\bfrom\s*[\"']([^\"']+)[\"']", text)
        if route.endswith(".mjs"):
            specs += re.findall(r"new URL\(\s*[\"']([^\"']+)[\"']\s*,\s*import\.meta\.url", text)
        for spec in specs:
            g.require(not re.match(r"(?:[A-Za-z][A-Za-z0-9+.-]*:|/)", spec), "no external/root escaping current asset import")
            resolved = normpath(join(dirname(route), spec))
            g.require(not resolved.startswith("../"), "current import graph remains in fixed routes")
            pending.append(resolved)
    g.require(reached == set(route_bytes), "every served host asset belongs to current actual import graph")
    # Close every original identity the server admitted during preparation,
    # including unserved base copies, without converting it to GET authority.
    inputs = {}
    def include(record):
        actual = business.file_record(record["path"], 128 * 1_048_576)
        g.require(actual["sha256"] == record["sha256"], "independently measured admitted input identity")
        inputs[actual["path"]] = actual
    for record in (composition_record, audit_record, *compiled["source_contract"]["files"].values(), compiled["source_contract"]["shared_table"], compiled["props"], business.file_record(ROOT / "experiments/component/props.json", 1_048_576)):
        include(record)
    for record in compiled["builds"]:
        include(record)
        receipt = g.component_json(evidence, record, "current admitted receipt", 8 * 1_048_576)
        for nested in (receipt["product"], receipt["component_manifest"], *receipt["entry_sources"]):
            include(nested)
    for row in compiled["cases"]:
        release = next(profile for profile in row["profiles"] if profile["profile"] == "release")
        for record in (row["request"], row["expected"], release["native_result"], release["wasm_result"]):
            include(record)
    for relative in (*expected, *("tools/" + name for name in UNUSED_FILES)):
        include(business.file_record(ROOT / relative, 2 * 1_048_576))
    g.require(report["admitted_inputs"] == [inputs[key] for key in sorted(inputs)], "exact closed original identities admitted by current server")
    for record in report["admitted_inputs"]:
        evidence.file(record, "actual current server admitted input")
    return routes


def automation(evidence, value, report, ui, driver, node, browser_binary, playwright_package):
    g.object_fields(value, ["driver", "package", "browser_binary", "node_binary", "browser_version", "headless", "viewport", "launch_arguments", "scope"], "actual current automation provenance")
    specified = {"driver": Path(driver).resolve(strict=True), "package": Path(playwright_package).resolve(strict=True), "browser_binary": Path(browser_binary).resolve(strict=True), "node_binary": Path(node).resolve(strict=True)}
    for key, path in specified.items():
        g.require(evidence.file(value[key], "actual explicit automation " + key, external=key != "driver", maximum=128 * 1_048_576) == path, "explicit current actual automation identity")
    g.require(specified["driver"].is_relative_to(ROOT / "artifacts"), "prepared driver remains in workspace artifacts")
    package = g.json_bytes(evidence.read(value["package"], "actual current Playwright package", 1_048_576, external=True))
    g.require(package["name"] == "playwright" and re.fullmatch(r"[0-9]+\.[0-9]+\.[0-9]+", package["version"])
              and value["headless"] is True and re.fullmatch(r"[0-9]+\.[0-9]+\.[0-9]+\.[0-9]+", value["browser_version"]), "actual controlled Playwright/headless version observations")
    arguments = value["launch_arguments"]
    g.require(type(arguments) is list and 2 <= len(arguments) < 256
              and all(type(arg) is str and len(g.text(arg, "actual spawn argument")) <= 16384 for arg in arguments)
              and Path(arguments[0]).resolve(strict=True) == specified["browser_binary"]
              and any(arg in ("--headless", "--headless=new") for arg in arguments) and "--remote-debugging-pipe" in arguments, "actual public BrowserServer executable/spawnargs")
    major = value["browser_version"].split(".")[0]
    g.require(value["viewport"] == {"width": 1280, "height": 900} and ui["viewport"] == value["viewport"]
              and report["environment"]["viewport"] == value["viewport"]
              and "HeadlessChrome/" + major + "." in report["environment"]["user_agent"], "actual controlled viewport and observed browser environment")
    g.require(type(value["scope"]) is str and "synthetic" in value["scope"] and "not an OS IME" in value["scope"], "truthful synthetic composition scope")
    return value


BROWSER_FIELDS = ("report_version", "status", "source_manifest_sha256", "host_assets", "environment", "final", "served_headers", "browser_binary", "launch_arguments", "attempts", "ui", "benchmark", "retention", "bundle", "bundle_profile", "loopback_origin", "scope", "package_version", "source_host_records", "unused_component_asset_copies", "composition_report", "composition_audit", "retained_composition_proofs", "oracle_joins", "public_bundle", "allowlisted_routes", "admitted_inputs", "native_receipt")


def strict_receipt_bytes(evidence, record, expected_path, label):
    """Pin a bounded regular FD at one exact original or retained path.

    The retained browser receipt is a real byte copy with its own path, never
    relabelled as the original receipt. Check ancestors before resolving so a
    symlink/reparse alias cannot acquire either identity.
    """
    g.object_fields(record, ["path", "sha256", "bytes"], label + " full identity")
    path, expected_path = Path(record["path"]), Path(expected_path)
    g.require(path.is_absolute() and path == expected_path and path.is_relative_to(ROOT), label + " exact allowed absolute path")
    limit = 8 * 1_048_576
    declared = g.decimal(record["bytes"], label + " declared bytes", limit)
    g.require(type(record["sha256"]) is str and re.fullmatch(r"[0-9a-f]{64}", record["sha256"]), label + " digest")
    ancestor_identity = lambda info: (info.st_dev, info.st_ino, info.st_mode)
    ancestors = {}
    for ancestor in (path, *path.parents):
        info = ancestor.lstat()
        g.require(not ancestor.is_symlink() and not getattr(info, "st_file_attributes", 0) & 0x400, label + " regular non-reparse path")
        ancestors[ancestor] = ancestor_identity(info)
    initial = path.lstat()
    g.require(stat.S_ISREG(initial.st_mode) and initial.st_size == declared <= limit, label + " bounded regular file")
    signature = lambda info: (info.st_size, info.st_mtime_ns, info.st_ino, info.st_dev)
    fd = os.open(path, os.O_RDONLY | getattr(os, "O_BINARY", 0) | getattr(os, "O_NONBLOCK", 0) | getattr(os, "O_NOFOLLOW", 0))
    chunks, count, digest = [], 0, hashlib.sha256()
    with os.fdopen(fd, "rb") as stream:
        before = os.fstat(stream.fileno())
        g.require(stat.S_ISREG(before.st_mode) and signature(before) == signature(initial), label + " opened file identity")
        while chunk := stream.read(min(1_048_576, limit - count + 1)):
            count += len(chunk)
            g.require(count <= limit, label + " read capacity")
            chunks.append(chunk)
            digest.update(chunk)
        after = os.fstat(stream.fileno())
    g.require(count == declared and digest.hexdigest() == record["sha256"]
              and signature(before) == signature(after) == signature(path.lstat()), label + " actual complete bytes/hash/stable FD")
    g.require(evidence.file(record, label, maximum=limit) == expected_path.resolve(strict=True), label + " independently retained evidence identity")
    for ancestor, initial_identity in ancestors.items():
        info = ancestor.lstat()
        g.require(not ancestor.is_symlink() and not getattr(info, "st_file_attributes", 0) & 0x400
                  and ancestor_identity(info) == initial_identity, label + " stable non-reparse ancestor identity after read")
    return b"".join(chunks)


def retained_receipt_join(evidence, retained, original, folder, composition_path, source_sha):
    original_path = Path(composition_path).parent / "builds/release-wasm/receipt.json"
    retained_path = Path(folder) / "inputs/receipt.json"
    original_raw = strict_receipt_bytes(evidence, original, original_path, "original audited release-Wasm receipt")
    retained_raw = strict_receipt_bytes(evidence, retained, retained_path, "actual retained browser release-Wasm receipt")
    g.require(original_path != retained_path and original_raw == retained_raw
              and original["sha256"] == retained["sha256"] and original["bytes"] == retained["bytes"], "distinct genuine receipt paths preserve exact hash/size/full content")
    receipt = g.json_bytes(original_raw)
    g.require(receipt["receipt_version"] == "origin.component-build/1" and receipt["classification"] == "production"
              and receipt["profile"] == "release" and receipt["target"] == "wasm32-unknown-unknown"
              and receipt["source_manifest_sha256"] == source_sha, "receipt copy retains original current Source/profile/product authority")
    return {"original": original, "retained": retained, "source_manifest_sha256": source_sha,
            "scope": "Distinct original and browser-retained regular files are byte-identical; original audited receipt remains product authority."}


def audit(args):
    evidence = g.Evidence(ROOT, args.artifact_root or ROOT / "artifacts")
    source = g.source_manifest(ROOT)
    evidence.source = source, g.runtime_manifest(ROOT)
    source_sha = g.manifest_sha(source)
    report_record = business.file_record(args.report, 32 * 1_048_576)
    report_path = evidence.file(report_record, "actual final composition browser report", maximum=32 * 1_048_576)
    folder = report_path.parent
    g.require(report_path.is_relative_to(evidence.root) and report_path.name == "observations.json", "gate-owned actual browser report")
    report = g.component_json(evidence, report_record, "complete actual current composition browser", 32 * 1_048_576)
    g.object_fields(report, BROWSER_FIELDS, "closed current composition browser family")
    g.require(report["report_version"] == "origin.composition-browser-observations/1" and report["status"] == "captured"
              and report["source_manifest_sha256"] == source_sha and report["package_version"] == g.package_version(ROOT)
              and report["bundle_profile"] == "release" and report["benchmark"] is None and type(report["scope"]) is str and report["scope"]
              and report["retention"] == RETENTION and report["served_headers"] == {"content_security_policy": CSP, "cache_control": "no-store"}
              and re.fullmatch(r"http://127\.0\.0\.1:[0-9]{1,5}", report["loopback_origin"]), "captured current release/Source and strict fixed transport/retention")
    g.require(report["browser_binary"] == {"path": None, "sha256": None, "unavailable_reason": "server does not observe the browser executable; external driver records actual provenance separately"}
              and report["launch_arguments"] == {"value": None, "unavailable_reason": "server does not observe browser launch arguments; external driver records them separately"}, "truthful server provenance limits separate from external actual driver")
    environment = report["environment"]
    g.object_fields(environment, ["probe_version", "user_agent", "platform", "language", "cross_origin_isolated", "secure_context", "origin", "viewport", "visibility_state", "has_focus", "system_reduced_motion", "clock_kind"], "actual current observed browser environment")
    g.require(environment["probe_version"] == "origin.composition-browser-ui/1" and environment["origin"] == report["loopback_origin"]
              and environment["visibility_state"] in ("visible", "hidden")
              and all(type(environment[key]) is bool for key in ("cross_origin_isolated", "secure_context", "has_focus", "system_reduced_motion")), "actual current browser environment identity")
    composition_record = business.file_record(args.composition_report, 16 * 1_048_576)
    audit_record = business.file_record(args.composition_audit, 8 * 1_048_576)
    g.require(report["composition_report"] == composition_record and report["composition_audit"] == audit_record, "actual browser prerequisites equal explicit current report/proof")
    compiled = g.component_json(evidence, composition_record, "actual current Source composition provenance", 16 * 1_048_576)
    proof = g.component_json(evidence, audit_record, "actual passed independent current composition audit", 8 * 1_048_576)
    independent = business._audit_document(evidence, compiled, Path(composition_record["path"]))
    g.object_fields(proof, [*independent, "report"], "complete independent composition prerequisite proof")
    g.require(proof["report"] == composition_record and all(g.exact(proof[key], independent[key]) for key in independent if key != "retained_files")
              and type(proof["retained_files"]) is int and proof["retained_files"] > 0, "independently reproduced complete current proof conclusions")
    expected_routes = host_identity(evidence, report, source, folder, compiled, composition_record, audit_record)
    g.object_fields(report["bundle"], ["wasm", "receipt", "manifest", "props", "cases"], "closed fixed current browser bundle")
    receipt_copy = retained_receipt_join(evidence, report["bundle"]["receipt"], compiled["builds"][3], folder, composition_record["path"], source_sha)
    wasm = g.build_evidence(evidence, compiled["builds"][3])
    native = g.build_evidence(evidence, report["native_receipt"])
    manifest = wasm["manifest"]
    g.require(report["native_receipt"] == compiled["builds"][2]
              and wasm["receipt"]["profile"] == native["receipt"]["profile"] == "release"
              and wasm["receipt"]["target"] == "wasm32-unknown-unknown" and native["receipt"]["target"] == "native"
              and g.exact(manifest, native["manifest"]), "fixed current release Native/Wasm product/descriptor joins")
    for key, original in (("wasm", wasm["receipt"]["product"]), ("manifest", wasm["receipt"]["component_manifest"])):
        g.require(report["bundle"][key]["sha256"] == original["sha256"]
                  and evidence.file(report["bundle"][key], "retained actual current guest/manifest", maximum=128 * 1_048_576).is_relative_to(folder)
                  and evidence.read(report["bundle"][key], "retained guest/manifest complete bytes", 128 * 1_048_576) == evidence.read(original, "actual receipt guest/manifest complete bytes", 128 * 1_048_576), "exact retained current guest/manifest build bytes")
    props = g.component_json(evidence, report["bundle"]["props"], "actual full browser Props", business.REQUEST_BYTES, wire=True)
    g.typed_data(manifest, manifest["models"]["props"], props)
    g.require(props == g.component_json(evidence, compiled["props"], "current original full Props", 1_048_576, wire=True)
              and len(props["table"]["items"]) == 16, "all unchanged current sixteen items")
    replay_record = business.file_record(args.native_replay, 32 * 1_048_576)
    native_proof = native_replay_evidence(evidence, replay_record, report_record, report, composition_record, compiled, audit_record, manifest, native, wasm, source)
    ui, checks, checkpoint_summary = page_ledger(g, evidence, previous, business, manifest, props, report)
    g.require(type(report["bundle"]["cases"]) is list and [row["name"] for row in report["bundle"]["cases"]] == list(business.CASE_NAMES)
              and type(report["oracle_joins"]) is list and len(report["oracle_joins"]) == 79, "all fixed79 browser requests and direct/Source oracle joins")
    public = g.component_json(evidence, report["public_bundle"], "actual served fixed current bundle", 8 * 1_048_576)
    g.object_fields(public, ["report_version", "timeout_ms", "profile", "cases", "retention", "wasm_url", "wasm_sha256", "manifest_url", "manifest_sha256", "props_url", "props_sha256", "probe_scope"], "closed served current data bundle")
    g.require(public["report_version"] == "origin.composition-browser-bundle/1" and public["profile"] == "release" and public["retention"] == RETENTION
              and type(public["timeout_ms"]) is int and 50 <= public["timeout_ms"] <= 60000 and len(public["cases"]) == 79
              and public["probe_scope"] == report["scope"], "current complete fixed public bundle/limits")
    expected_routes["bundle.json"] = {"mime": "application/json; charset=utf-8", "asset": report["public_bundle"]}
    for key, route, mime in (("wasm", "program.wasm", "application/wasm"), ("manifest", "manifest.json", "application/json; charset=utf-8"), ("props", "props.json", "application/json; charset=utf-8")):
        g.require(public[key + "_url"] == route and public[key + "_sha256"] == report["bundle"][key]["sha256"], "fixed current guest/data URLs and hashes")
        expected_routes[route] = {"mime": mime, "asset": report["bundle"][key]}
    for index, (case, joined, original, served) in enumerate(zip(report["bundle"]["cases"], report["oracle_joins"], compiled["cases"], public["cases"])):
        g.object_fields(case, ["name", "request", "expected_status", "expected_value", "expected_user_error"], "fixed closed actual browser check")
        g.object_fields(joined, ["name", "label", "prepared_expected", "native_result", "wasm_result"], "current actual checked oracle reference")
        g.object_fields(served, ["name", "expected_status", "expected_value", "expected_user_error", "request_url", "request_sha256", "label"], "served closed current check")
        request = g.component_json(evidence, case["request"], "actual retained fixed current check request", business.REQUEST_BYTES, wire=True)
        expected = business.parent_behavior(request)
        g.require(case["name"] == original["name"] == joined["name"] == served["name"] and case["request"]["sha256"] == original["request"]["sha256"]
                  and expected == {"status": case["expected_status"], "value": case["expected_value"], "user_error": case["expected_user_error"]}
                  and checks.get("check-" + case["name"]) == request, "all fixed checks actually completed with independent full semantics")
        release = original["profiles"][1]
        g.require(joined["prepared_expected"] == original["expected"] and joined["native_result"] == release["native_result"] and joined["wasm_result"] == release["wasm_result"], "actual matching-profile direct/Source proof identities")
        g.require(served["request_url"] == "case/" + str(index) + "/request.json" and served["request_sha256"] == case["request"]["sha256"]
                  and all(served[key] == case[key] for key in ("expected_status", "expected_value", "expected_user_error"))
                  and served["label"] == joined["label"] == case["name"].replace("-", " "), "served exact check request/data/human label")
        expected_routes[served["request_url"]] = {"mime": "application/json; charset=utf-8", "asset": case["request"]}
    g.require(len(checks) == 79 and report["allowlisted_routes"] == expected_routes and len(expected_routes) == 99, "exact99 current routes; no benchmark or dynamic code route")
    final = report["final"]
    g.object_fields(final, ["status", "attempts", "ui_records", "violations", "ui"], "actual final current settlement")
    g.require(final["status"] == "captured" and type(final["attempts"]) is int and final["attempts"] == len(report["attempts"])
              and final["ui_records"] == 1
              and final["ui"] == {"probe_version": "origin.composition-browser-ui/1", "uses_text_content": True, "workers_disposed_after_terminal": True}
              and final["violations"] == ui["violations"], "all admitted raw roles settle before final capture")
    g.require(type(ui["violations"]) is list and len(ui["violations"]) <= 32, "bounded actual CSP observations")
    for item in ui["violations"]:
        g.object_fields(item, ["directive", "blocked_uri", "source_file", "line", "column", "disposition"], "actual retained CSP violation")
        g.require(all(type(value) is (int if key in ("line", "column") else str) for key, value in item.items()), "actual CSP violation types")
    control_record = business.file_record(args.control, 8 * 1_048_576)
    g.require(Path(control_record["path"]) == folder / "browser-control.json", "actual driver control record placement")
    control = g.component_json(evidence, control_record, "actual external driver final capture", 8 * 1_048_576)
    g.object_fields(control, ["report_version", "browser_id", "browser_type", "tab_id", "url", "title", "screenshot", "dom", "capture_source", "execution_trigger", "screenshot_mime", "automation"], "closed current actual driver capture")
    g.require(control["report_version"] == "origin.composition-browser-control-playwright/1" and control["browser_type"] == "chromium"
              and control["capture_source"] == "actual Playwright browser APIs" and control["title"] == "Inventory workspace · ORIGIN"
              and control["screenshot_mime"] == "image/jpeg" and re.fullmatch(re.escape(report["loopback_origin"]) + r"/s/[0-9a-f]{48}/", control["url"]), "actual external controlled browser and fixed private session URL")
    actual_automation = automation(evidence, control["automation"], report, ui, args.driver, native["receipt"]["node"]["path"], args.browser_binary, args.playwright_package)
    jpeg = evidence.read(control["screenshot"], "actual final JPEG", 10 * 1_048_576)
    g.require(jpeg.startswith(b"\xff\xd8\xff"), "actual retained JPEG bytes")
    interactions_record = business.file_record(args.interactions, 16 * 1_048_576)
    g.require(Path(interactions_record["path"]) == folder / "actual-interactions.json", "actual23-step interaction placement")
    last, interaction_summary = interactions(g, evidence, previous, interactions_record, control, business, props, ui)
    actual_final = parsed_capture(g, evidence, control["dom"], last)
    g.require(last["motion"]["override"] is True and last["motion"]["active_animations"] == 0 and all_disabled(last), "actual final reduced-motion/frozen controls")
    g.require(g.source_manifest(ROOT) == source, "current Source unchanged after independent full browser audit")
    evidence.unchanged()
    return {"report_version": "origin.composition-browser-audit/1", "status": "passed", "report": report_record, "source_manifest_sha256": source_sha,
            "release_wasm_receipt_copy": receipt_copy,
            "package_version": report["package_version"], "composition_report": composition_record, "composition_audit": audit_record,
            "native_replay": native_proof, "actual_attempts": len(report["attempts"]), "fixed_checks": 79, "host_source_records": 23,
            "served_host_assets": 16, "fixed_routes": 99, "checkpoint_self_ledger": checkpoint_summary,
            "actual_control": control_record, "actual_automation": actual_automation, "actual_final_dom": actual_final,
            "actual_interactions": interaction_summary, "csp_violations_observed": ui["violations"], "retained_files": len(evidence.files),
            "scope": "Current Source composition with unchanged guest/Core/transport quotas. Every completed actual role independently joins fresh same-profile Native DTO/counters and full business semantics, preserving unavailable observations. Ordered page self-checkpoints join actual candidate+View bytes. Actual23-step headless HTML independently proves displayed rows/totals/details/controls; property/focus/geometry/animation observations and synthetic composition retain their explicit external driver scope. No command execution, historical proof authority, benchmark/paint/OSIME/manual/full-accessibility or final-language acceptance claim."}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("report", "control", "interactions", "native-replay", "composition-report", "composition-audit", "driver", "browser-binary", "playwright-package"):
        parser.add_argument("--" + name, type=Path, required=True)
    parser.add_argument("--artifact-root", type=Path)
    print(json.dumps(audit(parser.parse_args()), ensure_ascii=False, indent=2))


if __name__ == "__main__":
    main()
