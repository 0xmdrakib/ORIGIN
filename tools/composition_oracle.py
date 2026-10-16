"""Closed ordinary-source transcript caller for current inventory composition.

The typed model constructs literals and decodes print tokens without computing
business expectations. The runner requests fresh fixed compiler invocations;
recorded commands and compiler manifests never provide execution authority.
"""
import hashlib
import json
from pathlib import Path
import re
import copy

from component_oracle import require, integer as parsed_integer, text_literal
from build_component import record


def decode_execution(raw):
    def unique(pairs):
        value = {}
        for key, child in pairs:
            require(key not in value, "duplicate Source execution JSON field")
            value[key] = child
        return value
    return json.loads(raw, object_pairs_hook=unique,
                      parse_constant=lambda value: require(False, "nonfinite Source execution JSON"))


def integer(value):
    parsed_integer(value)
    return value


PREFIX = "__origin_inventory_composition_oracle_"
TRANSCRIPT = "origin.inventory-composition-source-transcript/1"
ROLES = {"init": ("Props",), "update": ("Props", "State", "Event"), "view": ("Props", "State")}
RECORDS = {
    "Props": {"table": "table.Props"},
    "State": {"table": "table.State"},
    "View": {"table": "table.View", "details": "details.View"},
    "table.Item": {"id": "Int", "title": "Text", "price_cents": "Int", "initial_stock": "Int", "low_threshold": "Int"},
    "table.Props": {"title": "Text", "currency": "Text", "items": "List<table.Item>"},
    "table.State": {"revision": "Int", "stocks": "List<Int>", "query": "Text", "low_only": "Bool", "sort": "table.Sort",
                    "theme": "table.Theme", "selected_id": "Int", "changed_id": "Int"},
    "table.RowView": {"key": "Text", "title": "Text", "price_text": "Text", "stock_text": "Text", "value_text": "Text",
                      "low": "Bool", "selected": "Bool", "can_decrease": "Bool", "can_increase": "Bool"},
    "table.View": {"title": "Text", "currency": "Text", "revision": "Text", "query": "Text", "low_only": "Bool",
                   "sort": "table.Sort", "theme": "table.Theme", "rows": "List<table.RowView>", "shown_text": "Text",
                   "units_text": "Text", "total_text": "Text", "low_text": "Text", "changed_key": "Text", "summary": "Text"},
    "details.View": {"root": "ui.Node<details.Event>"},
}
ENUMS = {
    "Event": {"Table": {"event": "table.Event"}, "Details": {"event": "details.Event"}},
    "table.Event": {"Adjust": {"id": "Int", "delta": "Int"}, "Filter": {"query": "Text"}, "LowOnly": {"enabled": "Bool"},
                    "SortBy": {"order": "table.Sort"}, "Select": {"id": "Int"}, "SetTheme": {"theme": "table.Theme"}, "Reset": {}},
    "table.Sort": {"Sku": {}, "Stock": {}, "Value": {}},
    "table.Theme": {"System": {}, "Light": {}, "Dark": {}},
    "table.UiError": {"Invalid": {"field": "Text", "message": "Text"}},
    "details.Event": {"Close": {}, "Increase": {}, "Decrease": {}},
    "ui.Node<details.Event>": {"Text": {"key": "Text", "value": "Text"},
                              "Button": {"key": "Text", "label": "Text", "enabled": "Bool", "event": "details.Event"},
                              "Group": {"key": "Text", "children": "List<ui.Node<details.Event>>"}},
}
NOMINAL = {
    "app.origin#Props": "Props", "app.origin#State": "State", "app.origin#Event": "Event", "app.origin#View": "View",
    **{"table.origin#" + name: "table." + name for name in ("Item", "Props", "State", "RowView", "View", "Event", "Sort", "Theme", "UiError")},
    "details.origin#Event": "details.Event", "details.origin#View": "details.View",
    "ui.origin#Node": "ui.Node", "std:result#Result": "result.Result",
}
LOCAL_FILES = ("app.origin", "details.origin", "table.origin", "ui.origin")


class SourceModel:
    def __init__(self, manifest, prototype):
        require(manifest["schema_version"] == "origin.component-manifest/0.1" and manifest["host_abi"] == "origin.component-host/1"
                and manifest["runtime_abi"] == "origin.native-runtime/2" and manifest["context"] == "project"
                and manifest["entry"] == "app.origin", "checked composition B descriptor required")
        self.manifest = manifest
        self.types = {row["id"]: row for row in manifest["types"]}
        require(len(self.types) == len(manifest["types"]) == 25
                and list(self.types) == [str(i) for i in range(len(self.types))], "fixed closed B descriptor inventory")
        self.names = {}
        for type_id in self.types:
            self.name(type_id)
        for type_id, row in self.types.items():
            name = self.names[type_id]
            if row["kind"] == "record":
                require(name in RECORDS and not row["arguments"] and self.fields(row["fields"]) == RECORDS[name], "fixed B source record shape")
            elif row["kind"] == "enum" and not name.startswith("result.Result<"):
                require(name in ENUMS and {variant["name"]: self.fields(variant["fields"]) for variant in row["variants"]} == ENUMS[name]
                        and len({variant["name"] for variant in row["variants"]}) == len(row["variants"]), "fixed B source enum shape")
        expected_models = {"props": "Props", "state": "State", "event": "Event", "view": "View", "error": "table.UiError"}
        require(set(manifest["models"]) == set(expected_models)
                and all(self.names[manifest["models"][key]] == name for key, name in expected_models.items()), "exact B source nominal models")
        self.exports = {export["role"]: export for export in manifest["exports"]}
        require(list(self.exports) == list(ROLES) and len(manifest["exports"]) == 3, "fixed checked source roles")
        for role, export in self.exports.items():
            require(export["path"] == "app.origin" and export["transitive_effects"] == []
                    and tuple(self.names[type_id] for type_id in export["parameters"]) == ROLES[role], "checked pure B source role signature")
            outer = self.types[export["result"]]
            inner = manifest["models"]["view" if role == "view" else "state"]
            error = manifest["models"]["error"]
            require(outer["kind"] == "enum" and outer["runtime_name"] == "std:result#Result" and outer["arguments"] == [inner, error]
                    and [(variant["name"], self.fields(variant["fields"])) for variant in outer["variants"]]
                    == [("Ok", {"value": self.names[inner]}), ("Err", {"error": "table.UiError"})], "canonical B Result descriptor")
        local = [source for source in manifest["sources"] if not source["read_only"]]
        require({source["path"] for source in local} == set(LOCAL_FILES) and len(local) == 4, "complete exact B local graph")
        self.sources = {}
        for source in local:
            raw = (prototype / source["path"]).read_bytes()
            require(raw.decode("utf-8") == source["text"] and PREFIX.encode() not in raw, "B source identity/helper namespace")
            self.sources[source["path"]] = raw
        require(any(source["path"] == "std:result" and source["read_only"] is True for source in manifest["sources"]), "real standard Result import")

    def name(self, type_id, depth=0):
        if type_id in self.names:
            return self.names[type_id]
        require(depth <= 64 and type_id in self.types, "bounded B descriptor type name")
        row = self.types[type_id]
        if row["kind"] in ("int", "bool", "text"):
            name = {"int": "Int", "bool": "Bool", "text": "Text"}[row["kind"]]
        elif row["kind"] == "list":
            name = "List<" + self.name(row["element"], depth + 1) + ">"
        else:
            require(row["kind"] in ("record", "enum") and row["runtime_name"] in NOMINAL, "known source data nominal only")
            name = NOMINAL[row["runtime_name"]]
            if row["arguments"]:
                name += "<" + ",".join(self.name(item, depth + 1) for item in row["arguments"]) + ">"
        self.names[type_id] = name
        return name

    def fields(self, rows):
        require(isinstance(rows, list) and all(set(row) == {"name", "type_id"} for row in rows)
                and len({row["name"] for row in rows}) == len(rows), "closed unique descriptor fields")
        return {row["name"]: self.names[row["type_id"]] for row in rows}

    def literal(self, type_id, value, count, depth=0):
        count[0] += 1
        require(depth <= 64 and count[0] <= 262144, "source literal depth/node capacity")
        row, name = self.types[type_id], self.names[type_id]
        kind = row["kind"]
        if kind == "int":
            integer(value)
            return "(-9223372036854775807 - 1)" if value == "-9223372036854775808" else value
        if kind == "bool":
            require(type(value) is bool, "Bool literal required")
            return "true" if value else "false"
        if kind == "text":
            return text_literal(value)
        if kind == "list":
            require(isinstance(value, list) and len(value) <= 65536, "bounded List literal required")
            return "[" + ",".join(self.literal(row["element"], item, count, depth + 1) for item in value) + "]"
        fields = row["fields"] if kind == "record" else None
        constructor = name
        if kind == "enum":
            require(isinstance(value, dict) and set(value) == {"variant", "fields"}, "typed Enum literal required")
            variants = [variant for variant in row["variants"] if variant["name"] == value["variant"]]
            require(len(variants) == 1, "known Enum variant required")
            fields = variants[0]["fields"]
            constructor = name.replace("<", "::<", 1) + "::" + variants[0]["name"]
            value = value["fields"]
        require(isinstance(value, dict) and set(value) == {field["name"] for field in fields}, "exact nominal literal fields")
        return constructor + "(" + ",".join(field["name"] + ":" + self.literal(field["type_id"], value[field["name"]], count, depth + 1) for field in fields) + ")"

    def emit_value(self, type_id, expression):
        if self.types[type_id]["kind"] in ("int", "bool", "text"):
            return "print(" + expression + ");"
        return PREFIX + "emit_" + type_id + "(" + expression + ");"

    def emitter(self, type_id):
        row, name = self.types[type_id], self.names[type_id]
        if name.startswith("result.Result<") or row["kind"] in ("int", "bool", "text"):
            return ""
        lines = ["fn " + PREFIX + "emit_" + type_id + "(value: " + name + ") {"]
        if row["kind"] == "record":
            lines += [self.emit_value(field["type_id"], "value." + field["name"]) for field in row["fields"]]
        elif row["kind"] == "list":
            lines += ["print(len(value));", "for element in value {", self.emit_value(row["element"], "element"), "}"]
        else:
            lines.append("match value {")
            base = NOMINAL[row["runtime_name"]]
            for variant in row["variants"]:
                fields = variant["fields"]
                bindings = ",".join(field["name"] + ":" + PREFIX + "field_" + str(index) for index, field in enumerate(fields))
                lines += [base + "::" + variant["name"] + ("{" + bindings + "}" if fields else "") + " => {", "print(" + text_literal(variant["name"]) + ");"]
                lines += [self.emit_value(field["type_id"], PREFIX + "field_" + str(index)) for index, field in enumerate(fields)]
                lines.append("}")
            lines.append("}")
        return "\n".join(lines + ["}", ""])

    def wrapper(self, request):
        require(isinstance(request, dict) and set(request) == {"schema_version", "role", "arguments"}
                and request["schema_version"] == "origin.component-invoke/0.1" and request["role"] in self.exports, "source-constructible fixed-role request")
        export = self.exports[request["role"]]
        require(isinstance(request["arguments"], list) and len(request["arguments"]) == len(export["parameters"]), "source role arity")
        count = [0]
        literals = [self.literal(type_id, value, count) for type_id, value in zip(export["parameters"], request["arguments"])]
        inner = self.manifest["models"]["view" if request["role"] == "view" else "state"]
        error = self.manifest["models"]["error"]
        # The original app imports Table and Details; the TEST printer also
        # names Ui.Node directly. Module imports are declaration-level and may
        # follow the preserved original functions (parser::program).
        source = ["", "// Ordinary-source TEST transcript; no component host invocation or serialized call IDs.",
                  'import "ui.origin" as ui;']
        source.extend(self.emitter(type_id) for type_id in self.types)
        source += ["print(" + text_literal(TRANSCRIPT) + ");", "match " + request["role"] + "(" + ",".join(literals) + ") {",
                   "result.Result::Ok {value:" + PREFIX + "value} => {", 'print("ok");', self.emit_value(inner, PREFIX + "value"), "}",
                   "result.Result::Err {error:" + PREFIX + "error} => {", 'print("component_error");', self.emit_value(error, PREFIX + "error"), "}",
                   "}", 'print("end");', ""]
        raw = self.sources["app.origin"] + "\n".join(source).encode("utf-8")
        require(len(raw) <= 32 * 1_048_576, "source wrapper capacity")
        return raw

    def transcript(self, role, tokens):
        require(isinstance(tokens, list) and all(isinstance(value, str) for value in tokens), "actual print token transcript required")
        cursor, count = [0], [0]

        def take():
            require(cursor[0] < len(tokens), "truncated B source transcript")
            value = tokens[cursor[0]]
            cursor[0] += 1
            return value

        def read(type_id, depth=0):
            count[0] += 1
            require(depth <= 64 and count[0] <= 262144, "bounded recursive transcript data")
            row = self.types[type_id]
            if row["kind"] == "int":
                return integer(take())
            if row["kind"] == "bool":
                value = take()
                require(value in ("true", "false"), "Bool transcript token")
                return value == "true"
            if row["kind"] == "text":
                value = take()
                text_literal(value)
                return value
            if row["kind"] == "list":
                length = take()
                require(re.fullmatch(r"0|[1-9][0-9]{0,4}", length) and int(length) <= 65536, "bounded List transcript length")
                return [read(row["element"], depth + 1) for _ in range(int(length))]
            fields = row["fields"] if row["kind"] == "record" else None
            if fields is None:
                variant = take()
                variants = [item for item in row["variants"] if item["name"] == variant]
                require(len(variants) == 1, "closed Enum transcript variant")
                fields = variants[0]["fields"]
            values = {field["name"]: read(field["type_id"], depth + 1) for field in fields}
            return values if row["kind"] == "record" else {"variant": variant, "fields": values}

        require(take() == TRANSCRIPT, "B source transcript version")
        status = take()
        require(status in ("ok", "component_error"), "actual Result branch transcript")
        model = "error" if status == "component_error" else "view" if role == "view" else "state"
        value = read(self.manifest["models"][model])
        require(take() == "end" and cursor[0] == len(tokens), "closed B source transcript")
        return {"status": status, "value": value if status == "ok" else None, "user_error": value if status == "component_error" else None}

    def prefix_record(self):
        raw = self.sources["app.origin"]
        return {"bytes": str(len(raw)), "sha256": hashlib.sha256(raw).hexdigest()}


def comparable_execution(value):
    result = copy.deepcopy(value)
    result.pop("vm", None)
    del result["metrics"]["elapsed_ns"]
    return result


def run_oracle(model, request, expected, folder, compiler, execute):
    """Fresh three-engine Source runs, separate from direct role Core costs."""
    folder = Path(folder)
    folder.mkdir(parents=True, exist_ok=False)
    entry = folder / "app.origin"
    entry.write_bytes(model.wrapper(request))
    prefix = model.sources["app.origin"]
    require(entry.read_bytes()[:len(prefix)] == prefix, "exact original app prefix")
    copies = []
    for name in ("details.origin", "table.origin", "ui.origin"):
        target = folder / name
        target.write_bytes(model.sources[name])
        require(hashlib.sha256(target.read_bytes()).hexdigest() == hashlib.sha256(model.sources[name]).hexdigest(), "byte-identical local Source module")
        copies.append(record(target))
    result = {"entry": record(entry), "local_module_copies": copies, "original_app_prefix": model.prefix_record(), "engines": {}, "semantic": None}
    observations, executions = [], []
    for engine, flags in (("ast", []), ("reference", ["--ir-reference"]), ("vm", ["--ir-vm"])):
        command = [str(compiler), "project-run", str(entry), *flags, "--explicit-io", "--metrics", "--json"]
        code, stdout, process = execute(command, folder / engine, allowed=(0,), limit=16 * 1_048_576)
        result["engines"][engine] = process
        executed = decode_execution(stdout)
        require(set(executed) == ({"schema_version", "output", "io", "metrics", "vm"} if engine == "vm"
                                  else {"schema_version", "output", "io", "metrics"})
                and executed["schema_version"] == "origin.execution/0.17", "closed successful Source execution")
        metrics = executed["metrics"]
        require(type(metrics) is dict and set(metrics) == {"steps", "value_work", "peak_depth", "named_calls", "closure_calls", "native_callbacks", "elapsed_ns"}
                and all(type(value) is int and value >= 0 for value in metrics.values())
                and metrics["steps"] <= 10000 and metrics["value_work"] <= 67108864 and metrics["peak_depth"] <= 96
                and metrics["named_calls"] > 0 and metrics["closure_calls"] == metrics["native_callbacks"] == 0,
                "unchanged Source wrapper Core limits")
        observed = model.transcript(request["role"], executed["output"])
        require(observed == {key: expected[key] for key in ("status", "value", "user_error")}, "actual Source/model semantics")
        observations.append(observed)
        executions.append(comparable_execution(executed))
    require(all(value == observations[0] for value in observations)
            and all(value == executions[0] for value in executions), "three source engines differ in semantics/nonelapsed wrapper observations")
    result.update(semantic=observations[0], all_source_engines_match=True,
                  wrapper_metrics_scope="Includes argument construction and print transcript; compares only among Source engines, never direct component Core/bridge counters.")
    return result
