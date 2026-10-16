"""Independent ordinary-source oracle for the first inventory component.

The checked manifest is descriptive input to this TEST CLIENT, never executable
runtime authority. Only the fixed inventory declarations/roles are admitted.
An appended source wrapper prints a closed, type-directed transcript; Python
decodes it without implementing any inventory transition or view business logic.
Wrapper construction/printing counters are separate from direct component calls.
"""
import hashlib
import json
from pathlib import Path
import re

from demo_support import ROOT
from process_measure import run

FIXTURE = ROOT / "experiments/component/inventory.origin"
TRANSCRIPT = "origin.component-oracle/2"
PREFIX = "__origin_component_oracle_"
REQUEST_BYTES = 18 * 1_048_576
SOURCE_BYTES = 32 * 1_048_576
TEXT_BYTES = 1_048_576
NODE_LIMIT = 262_144
LIST_LIMIT = 65_536
ROLES = {"init": ("Props",), "update": ("Props", "State", "Event"),
         "view": ("Props", "State")}

# These are declarations, not the inventory's business rules. Names and field
# shapes must match the compiler's checked concrete graph before source emission.
RECORDS = {
    "Item": {"id": "Int", "title": "Text", "price_cents": "Int",
             "initial_stock": "Int", "low_threshold": "Int"},
    "Props": {"title": "Text", "currency": "Text", "items": "List<Item>"},
    "State": {"revision": "Int", "stocks": "List<Int>", "query": "Text",
              "low_only": "Bool", "sort": "Sort", "theme": "Theme",
              "selected_id": "Int", "changed_id": "Int"},
    "RowView": {"key": "Text", "title": "Text", "price_text": "Text",
                "stock_text": "Text", "value_text": "Text", "low": "Bool",
                "selected": "Bool", "can_decrease": "Bool", "can_increase": "Bool"},
    "View": {"title": "Text", "currency": "Text", "revision": "Text", "query": "Text",
             "low_only": "Bool", "sort": "Sort", "theme": "Theme", "rows": "List<RowView>",
             "shown_text": "Text", "units_text": "Text", "total_text": "Text",
             "low_text": "Text", "changed_key": "Text", "summary": "Text"},
}
ENUMS = {
    "Sort": {"Sku": {}, "Stock": {}, "Value": {}},
    "Theme": {"System": {}, "Light": {}, "Dark": {}},
    "Event": {"Adjust": {"id": "Int", "delta": "Int"}, "Filter": {"query": "Text"},
              "LowOnly": {"enabled": "Bool"}, "SortBy": {"order": "Sort"},
              "Select": {"id": "Int"}, "SetTheme": {"theme": "Theme"}, "Reset": {}},
    "UiError": {"Invalid": {"field": "Text", "message": "Text"}},
}


class OracleError(ValueError):
    pass


def require(condition, message):
    if not condition:
        raise OracleError(message)


def integer(value):
    require(isinstance(value, str) and re.fullmatch(r"0|-?[1-9][0-9]{0,18}", value) is not None,
            "oracle Int must be a canonical signed decimal string")
    number = int(value)
    require(-(1 << 63) <= number < 1 << 63, "oracle Int is outside Int64")
    return number


def text_literal(value):
    require(isinstance(value, str), "oracle Text must be a string")
    try:
        encoded = value.encode("utf-8")
    except UnicodeEncodeError as error:
        raise OracleError("oracle Text contains an unpaired surrogate") from error
    require(len(encoded) <= TEXT_BYTES, "oracle Text exceeds 1 MiB")
    # lexer.rs and parser.rs decode Text with serde_json. ensure_ascii also keeps
    # newlines, controls, quotes, slashes and non-BMP code points inside one token.
    return json.dumps(value, ensure_ascii=True)


def int_literal(value):
    number = integer(value)
    # The source parser checks the positive token before applying unary minus.
    return "(-9223372036854775807 - 1)" if number == -(1 << 63) else value


class Model:
    def __init__(self, manifest, source=None):
        require(isinstance(manifest, dict)
                and manifest.get("schema_version") == "origin.component-manifest/0.1"
                and manifest.get("host_abi") == "origin.component-host/1"
                and manifest.get("runtime_abi") == "origin.native-runtime/2"
                and manifest.get("context") == "project"
                and manifest.get("entry") == "inventory.origin", "unsupported inventory manifest")
        self.manifest = manifest
        original = FIXTURE.read_bytes()
        if source is not None:
            supplied = source.encode("utf-8") if isinstance(source, str) else source
            require(supplied == original, "oracle source must be the actual inventory fixture")
        self.source = original.decode("utf-8")
        require(PREFIX not in self.source, "oracle helper prefix collides with source")
        sources = manifest.get("sources")
        require(isinstance(sources, list), "missing checked source graph")
        local = [item for item in sources if not item.get("read_only")]
        require(local == [{"path": "inventory.origin", "text": self.source, "read_only": False}],
                "oracle source graph differs from the actual inventory source")
        require(any(item.get("path") == "std:result" and item.get("read_only") is True
                    for item in sources), "missing checked standard Result source")
        rows = manifest.get("types")
        require(isinstance(rows, list) and 0 < len(rows) <= 4096, "invalid oracle type graph")
        self.types = {}
        for index, row in enumerate(rows):
            require(isinstance(row, dict) and row.get("id") == str(index), "noncanonical type IDs")
            self.types[str(index)] = row
        self.names = {}
        for type_id in self.types:
            self.name(type_id, set())
        for type_id, row in self.types.items():
            name = self.names[type_id]
            kind = row["kind"]
            if kind == "record":
                require(name in RECORDS and not row.get("arguments"), "unknown inventory record")
                require(self.fields(row["fields"]) == RECORDS[name], "inventory record graph changed")
            elif kind == "enum" and name != "result.Result":
                require(name in ENUMS and not row.get("arguments"), "unknown inventory enum")
                variants = row["variants"]
                require(isinstance(variants, list) and len({v["name"] for v in variants}) == len(variants),
                        "duplicate inventory variants")
                require({v["name"]: self.fields(v["fields"]) for v in variants} == ENUMS[name],
                        "inventory enum graph changed")
        models = manifest.get("models")
        require(isinstance(models, dict) and set(models) == {"props", "state", "event", "view", "error"},
                "invalid inventory models")
        for key, expected in zip(("props", "state", "event", "view", "error"),
                                 ("Props", "State", "Event", "View", "UiError")):
            require(self.names.get(models[key]) == expected, "inventory nominal model mismatch")
        self.exports = {}
        exports = manifest.get("exports")
        require(isinstance(exports, list) and [e.get("role") for e in exports] == list(ROLES),
                "oracle roles must be init/update/view")
        for export in exports:
            role = export["role"]
            require(export.get("path") == "inventory.origin" and export.get("transitive_effects") == [],
                    "oracle role must be checked and pure in the inventory entry")
            require(isinstance(export.get("parameters"), list)
                    and tuple(self.names.get(i) for i in export["parameters"]) == ROLES[role],
                    "inventory role parameter mismatch")
            outer = self.types.get(export.get("result"))
            expected = models["view" if role == "view" else "state"]
            require(outer is not None and self.names[outer["id"]] == "result.Result"
                    and outer.get("arguments") == [expected, models["error"]],
                    "inventory canonical Result arguments mismatch")
            require(self.fields(outer["variants"][0]["fields"]) == {"value": self.names[expected]}
                    and self.fields(outer["variants"][1]["fields"]) == {"error": "UiError"}
                    and [v["name"] for v in outer["variants"]] == ["Ok", "Err"],
                    "inventory canonical Result shape mismatch")
            self.exports[role] = export

    def name(self, type_id, visiting):
        if type_id in self.names:
            return self.names[type_id]
        require(type_id in self.types and type_id not in visiting, "invalid/recursive inventory type graph")
        row = self.types[type_id]
        kind = row.get("kind")
        if kind in ("int", "bool", "text"):
            name = {"int": "Int", "bool": "Bool", "text": "Text"}[kind]
        elif kind == "list":
            name = "List<" + self.name(row.get("element"), visiting | {type_id}) + ">"
        elif kind in ("record", "enum"):
            runtime_name = row.get("runtime_name")
            require(isinstance(runtime_name, str), "missing inventory nominal identity")
            if runtime_name == "std:result#Result" and kind == "enum":
                name = "result.Result"
            else:
                require(runtime_name.startswith("inventory.origin#"), "foreign inventory nominal type")
                name = runtime_name[len("inventory.origin#"):]
                require(name in RECORDS if kind == "record" else name in ENUMS,
                        "unknown inventory declaration name")
        else:
            raise OracleError("first inventory oracle accepts only its checked data types")
        self.names[type_id] = name
        return name

    def fields(self, fields):
        require(isinstance(fields, list), "invalid inventory fields")
        result = {}
        for field in fields:
            require(isinstance(field, dict) and set(field) == {"name", "type_id"}
                    and isinstance(field["name"], str) and field["name"] not in result
                    and field["type_id"] in self.names, "invalid/duplicate inventory field")
            result[field["name"]] = self.names[field["type_id"]]
        return result

    def request(self, request):
        require(isinstance(request, dict) and set(request) == {"schema_version", "role", "arguments"}
                and request["schema_version"] == "origin.component-invoke/0.1"
                and isinstance(request["role"], str) and request["role"] in ROLES,
                "oracle request must select a fixed role only")
        try:
            raw = json.dumps(request, ensure_ascii=True, allow_nan=False).encode("utf-8")
        except (TypeError, ValueError) as error:
            raise OracleError("invalid oracle request data") from error
        require(len(raw) <= REQUEST_BYTES, "oracle request exceeds 18 MiB")
        export = self.exports[request["role"]]
        arguments = request["arguments"]
        require(isinstance(arguments, list) and len(arguments) == len(export["parameters"]),
                "oracle role argument mismatch")
        nodes = [0]
        literals = [self.literal(type_id, value, nodes, 0)
                    for type_id, value in zip(export["parameters"], arguments)]
        return export, literals

    def literal(self, type_id, value, nodes, depth):
        nodes[0] += 1
        require(nodes[0] <= NODE_LIMIT and depth <= 64, "oracle data node/depth capacity exceeded")
        row = self.types[type_id]
        kind = row["kind"]
        if kind == "int":
            return int_literal(value)
        if kind == "bool":
            require(type(value) is bool, "oracle Bool must be boolean")
            return "true" if value else "false"
        if kind == "text":
            return text_literal(value)
        if kind == "list":
            require(isinstance(value, list) and len(value) <= LIST_LIMIT, "oracle List capacity/type mismatch")
            return "[" + ",".join(self.literal(row["element"], v, nodes, depth + 1) for v in value) + "]"
        if kind == "record":
            return self.names[type_id] + "(" + self.field_literals(row["fields"], value, nodes, depth) + ")"
        require(kind == "enum" and isinstance(value, dict) and set(value) == {"variant", "fields"}
                and isinstance(value["variant"], str), "oracle enum shape mismatch")
        variants = [v for v in row["variants"] if v["name"] == value["variant"]]
        require(len(variants) == 1, "unknown oracle enum variant")
        return (self.names[type_id] + "::" + variants[0]["name"] + "("
                + self.field_literals(variants[0]["fields"], value["fields"], nodes, depth) + ")")

    def field_literals(self, fields, values, nodes, depth):
        require(isinstance(values, dict) and set(values) == {f["name"] for f in fields},
                "oracle nominal fields mismatch")
        return ",".join(f["name"] + ":" + self.literal(f["type_id"], values[f["name"]], nodes, depth + 1)
                        for f in fields)

    def emitter(self, type_id):
        row, name = self.types[type_id], self.names[type_id]
        function = PREFIX + "emit_" + type_id
        kind = row["kind"]
        if name == "result.Result":
            return ""
        # Shape and field order come from the closed checked graph. Emit only
        # leaf values, lengths and variant tags; redundant markers/helper calls
        # would spend the source engine's 10,000-step budget after view returns.
        lines = [f"fn {function}(value: {name}) {{"]
        if kind in ("int", "bool", "text"):
            lines.append("print(value);")
        elif kind == "list":
            lines += ["print(len(value));", "for element in value {",
                      self.emit_value(row["element"], "element"), "}"]
        elif kind == "record":
            for field in row["fields"]:
                lines.append(self.emit_value(field["type_id"], "value." + field["name"]))
        else:
            lines.append("match value {")
            for variant in row["variants"]:
                fields = variant["fields"]
                bindings = ",".join(field["name"] + ":" + PREFIX + "field_" + str(index)
                                    for index, field in enumerate(fields))
                pattern = name + "::" + variant["name"] + ("{" + bindings + "}" if fields else "")
                lines += [pattern + " => {", "print(" + text_literal(variant["name"]) + ");"]
                for index, field in enumerate(fields):
                    lines.append(self.emit_value(field["type_id"], PREFIX + "field_" + str(index)))
                lines.append("}")
            lines.append("}")
        return "\n".join(lines + ["}", ""])

    def emit_value(self, type_id, expression):
        if self.types[type_id]["kind"] in ("int", "bool", "text"):
            return "print(" + expression + ");"
        return PREFIX + "emit_" + type_id + "(" + expression + ");"


def prepare_oracle(manifest, request, *, source=None):
    model = Model(manifest, source)
    export, literals = model.request(request)
    inner = manifest["models"]["view" if request["role"] == "view" else "state"]
    error = manifest["models"]["error"]
    wrapper = ["", "// Independent TEST oracle only; transcript is not a component protocol."]
    wrapper += [model.emitter(type_id) for type_id in model.types]
    wrapper += ["print(" + text_literal(TRANSCRIPT) + ");",
                "match " + request["role"] + "(" + ",".join(literals) + ") {",
                "result.Result::Ok {value:" + PREFIX + "returned} => {",
                'print("ok");', PREFIX + "emit_" + inner + "(" + PREFIX + "returned);", "}",
                "result.Result::Err {error:" + PREFIX + "error} => {",
                'print("component_error");', PREFIX + "emit_" + error + "(" + PREFIX + "error);", "}",
                "}", 'print("end");', ""]
    combined = model.source + "\n".join(wrapper)
    require(len(combined.encode("utf-8")) <= SOURCE_BYTES, "oracle source exceeds 32 MiB")
    return combined


def decode_transcript(manifest, role, tokens):
    model = Model(manifest)
    require(role in ROLES and isinstance(tokens, list) and all(isinstance(t, str) for t in tokens),
            "invalid oracle transcript")
    cursor, nodes = [0], [0]

    def take(expected=None):
        require(cursor[0] < len(tokens), "truncated oracle transcript")
        value = tokens[cursor[0]]
        cursor[0] += 1
        require(expected is None or value == expected, "unexpected oracle transcript token")
        return value

    def read(type_id, depth=0):
        nodes[0] += 1
        require(nodes[0] <= NODE_LIMIT and depth <= 64, "oracle transcript node/depth capacity exceeded")
        row = model.types[type_id]
        kind = row["kind"]
        if kind == "int":
            value = take()
            integer(value)
            return value
        if kind == "bool":
            value = take()
            require(value in ("true", "false"), "invalid oracle Bool token")
            return value == "true"
        if kind == "text":
            value = take()
            text_literal(value)
            return value
        if kind == "list":
            size = take()
            require(re.fullmatch(r"0|[1-9][0-9]{0,4}", size) is not None and int(size) <= LIST_LIMIT,
                    "invalid oracle List length token")
            return [read(row["element"], depth + 1) for _ in range(int(size))]
        if kind == "record":
            fields = row["fields"]
        else:
            variant = take()
            variants = [v for v in row["variants"] if v["name"] == variant]
            require(len(variants) == 1, "unknown oracle enum transcript variant")
            fields = variants[0]["fields"]
        values = {}
        for field in fields:
            values[field["name"]] = read(field["type_id"], depth + 1)
        return values if kind == "record" else {"variant": variant, "fields": values}

    take(TRANSCRIPT)
    status = take()
    require(status in ("ok", "component_error"), "invalid oracle Result branch")
    model_name = "error" if status == "component_error" else "view" if role == "view" else "state"
    value = read(manifest["models"][model_name])
    take("end")
    require(cursor[0] == len(tokens), "trailing oracle transcript tokens")
    return {"status": status, "value": value if status == "ok" else None,
            "user_error": value if status == "component_error" else None}


def comparable(report):
    value = json.loads(json.dumps(report))
    value.pop("vm", None)
    value["metrics"].pop("elapsed_ns")
    return value


def execute_source(source, entry, compiler):
    entry = Path(entry).resolve()
    require(entry.is_relative_to(ROOT) and entry != ROOT, "oracle output escaped workspace")
    entry.parent.mkdir(parents=True, exist_ok=True)
    require(not entry.exists(), "oracle entry already exists; retain each attempt separately")
    raw = source.encode("utf-8")
    entry.write_bytes(raw)
    reports, files, commands = {}, {}, {}
    compiler = Path(compiler).absolute()
    before_compiler = hashlib.sha256(compiler.read_bytes()).hexdigest()
    for engine, flags in (("ast", []), ("reference", ["--ir-reference"]), ("vm", ["--ir-vm"])):
        command = [str(compiler), "project-run", str(entry), *flags, "--explicit-io", "--metrics", "--json"]
        measured = run(command, cwd=ROOT, timeout=90, output_limit=16 * 1_048_576)
        destination = entry.parent / (engine + ".json")
        destination.write_bytes(measured.stdout)
        (entry.parent / (engine + ".stderr.log")).write_bytes(measured.stderr)
        require(measured.returncode == 0 and measured.stderr == b"",
                f"ordinary source oracle {engine} failed: {measured.returncode}; see {destination}")
        report = json.loads(measured.stdout)
        require(report.get("schema_version") == "origin.execution/0.17", "unexpected oracle execution contract")
        reports[engine], files[engine], commands[engine] = report, destination, command
    require(comparable(reports["ast"]) == comparable(reports["reference"]) == comparable(reports["vm"]),
            "AST/reference/VM ordinary source oracle observations disagree")
    require(entry.read_bytes() == raw and hashlib.sha256(compiler.read_bytes()).hexdigest() == before_compiler,
            "oracle source/compiler changed during execution")
    return reports, files, commands


def run_oracle(manifest, request, directory, compiler, *, source=None):
    entry = Path(directory) / "inventory.origin"
    combined = prepare_oracle(manifest, request, source=source)
    reports, files, commands = execute_source(combined, entry, compiler)
    values = [decode_transcript(manifest, request["role"], report["output"]) for report in reports.values()]
    require(values[0] == values[1] == values[2], "decoded ordinary source oracle outcomes disagree")
    return {**values[0], "entry": entry.resolve(), "reports": reports, "files": files, "commands": commands,
            "source_sha256": hashlib.sha256(combined.encode("utf-8")).hexdigest()}


ROUNDTRIP_TEXT = ["", "plain", 'quote" slash\\ newline\nreturn\rtab\t',
                  "\0\b\f\x1f\x7f", "বাংলা 😀 𐐀", "\u2028\u2029", "end", "list",
                  '"); print("injected"); //', "</script><img src=x onerror=alert(1)>"]
ROUNDTRIP_INTS = [str(-(1 << 63)), str((1 << 63) - 1), "9007199254740993", "0", "-1"]


def run_literal_roundtrips(compiler, directory):
    """Actual lexer/parser/executor roundtrips, called only in coordinated stages."""
    source = "\n".join("print(" + text_literal(t) + ");" for t in ROUNDTRIP_TEXT) + "\n"
    source += "\n".join("print(" + int_literal(n) + ");" for n in ROUNDTRIP_INTS) + "\n"
    entry = Path(directory) / "oracle-literals.origin"
    reports, files, commands = execute_source(source, entry, compiler)
    for report in reports.values():
        require(report["output"] == ROUNDTRIP_TEXT + ROUNDTRIP_INTS,
                "actual ORIGIN lexer/parser literal roundtrip failed")
    return {"entry": entry.resolve(), "reports": reports, "files": files, "commands": commands}
