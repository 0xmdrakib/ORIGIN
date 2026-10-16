"""Bounded independent structural reader for ORIGIN's provisional core-Wasm ABI.

This is not a complete Wasm instruction/type validator. The engine must also
validate the exact retained bytes. Unsupported binary features fail closed.
No producer module, subprocess, network service or recorded command is used.
"""
from hashlib import sha256

MAX_BYTES = 128 * 1_048_576
MAX_ITEMS = 1_048_576
STACK_BYTES = 16 * 1_048_576
MAX_MEMORY_BYTES = 512 * 1_048_576
PAGE_BYTES = 65_536
VALUE_TYPES = {0x7F: "i32", 0x7E: "i64", 0x7D: "f32", 0x7C: "f64",
               0x7B: "v128", 0x70: "funcref", 0x6F: "externref"}
EXPORTS = {
    "origin_wasm_abi": ([], ["i32"]),
    "origin_wasm_request_begin": (["i32"], ["i32"]),
    "origin_wasm_request_ptr": ([], ["i32"]),
    "origin_wasm_run": ([], ["i32"]),
    "origin_wasm_response_ptr": ([], ["i32"]),
    "origin_wasm_response_len": ([], ["i32"]),
}


class BinaryError(ValueError):
    pass


def require(condition, label):
    if not condition:
        raise BinaryError(label)


class Reader:
    def __init__(self, data):
        self.data = memoryview(data)
        self.at = 0

    def remaining(self):
        return len(self.data) - self.at

    def take(self, length):
        require(type(length) is int and 0 <= length <= self.remaining(), "truncated binary span")
        start = self.at
        self.at += length
        return self.data[start:self.at]

    def byte(self):
        return self.take(1)[0]

    def unsigned(self, bits=32):
        value = 0
        for index in range((bits + 6) // 7):
            byte = self.byte()
            value |= (byte & 127) << (index * 7)
            if not byte & 128:
                require(value < 1 << bits, "unsigned LEB overflow")
                return value
        raise BinaryError("unterminated unsigned LEB")

    def signed(self, bits):
        value = shift = 0
        for _ in range((bits + 6) // 7):
            byte = self.byte()
            value |= (byte & 127) << shift
            shift += 7
            if not byte & 128:
                if byte & 64:
                    value -= 1 << shift
                require(-(1 << (bits - 1)) <= value < 1 << (bits - 1), "signed LEB overflow")
                return value
        raise BinaryError("unterminated signed LEB")

    def count(self, maximum=MAX_ITEMS):
        count = self.unsigned()
        require(count <= maximum and count <= self.remaining(), "binary vector capacity")
        return count

    def name(self):
        length = self.unsigned()
        require(length <= 4096, "binary name capacity")
        try:
            return bytes(self.take(length)).decode("utf-8")
        except UnicodeError as error:
            raise BinaryError("invalid UTF-8 binary name") from error

    def finish(self):
        require(not self.remaining(), "unconsumed binary section bytes")


def value_type(reader):
    byte = reader.byte()
    require(byte in VALUE_TYPES, "unsupported value type")
    return VALUE_TYPES[byte]


def limits(reader):
    flags = reader.unsigned()
    require(flags in (0, 1), "shared/memory64/unsupported limits")
    initial = reader.unsigned()
    maximum = reader.unsigned() if flags else None
    require(maximum is None or initial <= maximum, "limits minimum exceeds maximum")
    return {"initial": initial, "maximum": maximum}


def table_type(reader):
    kind = value_type(reader)
    require(kind in ("funcref", "externref"), "invalid table element type")
    return {"element": kind, **limits(reader)}


def global_type(reader):
    kind, mutable = value_type(reader), reader.byte()
    require(mutable in (0, 1), "invalid global mutability")
    return {"type": kind, "mutable": bool(mutable)}


def constant(reader):
    opcode = reader.byte()
    if opcode in (0x41, 0x42):
        value = reader.signed(32 if opcode == 0x41 else 64)
    elif opcode in (0x43, 0x44):
        value = {"bits_hex": bytes(reader.take(4 if opcode == 0x43 else 8)).hex()}
    elif opcode in (0x23, 0xD2):
        value = {"global_get" if opcode == 0x23 else "ref_func": reader.unsigned()}
    elif opcode == 0xD0:
        value = {"ref_null": value_type(reader)}
    else:
        raise BinaryError("unsupported constant expression")
    require(reader.byte() == 0x0B, "constant expression terminator")
    return value


def inspect(data):
    require(type(data) is bytes and len(data) <= MAX_BYTES, "Wasm byte capacity/type")
    reader = Reader(data)
    require(bytes(reader.take(8)) == b"\0asm\x01\0\0\0", "core Wasm magic/version")
    types, imports, functions, tables, memories, globals_, exports = [], [], [], [], [], [], []
    sections, segments, global_names = [], [], {}
    has_start = False
    code_count = data_count = None
    seen, last_order = set(), 0
    order = {1: 1, 2: 2, 3: 3, 4: 4, 5: 5, 6: 6, 7: 7, 8: 8, 9: 9, 12: 10, 10: 11, 11: 12}
    while reader.remaining():
        require(len(sections) < 64, "section capacity")
        section_id, size = reader.byte(), reader.unsigned()
        section = Reader(reader.take(size))
        sections.append({"id": section_id, "bytes": size})
        if section_id:
            require(section_id in order and section_id not in seen, "unsupported/duplicate section")
            require(order[section_id] > last_order, "out-of-order section")
            last_order = order[section_id]
            seen.add(section_id)
        if section_id == 0:
            name = section.name()
            sections[-1]["custom_name"] = name
            if name == "name":
                while section.remaining():
                    sub_id = section.byte()
                    sub = Reader(section.take(section.unsigned()))
                    if sub_id == 7:
                        for _ in range(sub.count()):
                            index, name = sub.unsigned(), sub.name()
                            require(index not in global_names, "duplicate global name index")
                            global_names[index] = name
                        sub.finish()
            else:
                section.take(section.remaining())
        elif section_id == 1:
            for _ in range(section.count()):
                require(section.byte() == 0x60, "unsupported function/recursive type")
                parameters = [value_type(section) for _ in range(section.count(1024))]
                results = [value_type(section) for _ in range(section.count(16))]
                types.append({"parameters": parameters, "results": results})
        elif section_id == 2:
            for _ in range(section.count(1024)):
                module, name, kind = section.name(), section.name(), section.byte()
                entry = {"module": module, "name": name}
                if kind == 0:
                    entry.update(kind="function", type_index=section.unsigned())
                elif kind == 1:
                    entry.update(kind="table", table=table_type(section))
                    tables.append({**entry["table"], "imported": True})
                elif kind == 2:
                    entry.update(kind="memory", memory=limits(section))
                    memories.append({**entry["memory"], "imported": True})
                elif kind == 3:
                    entry.update(kind="global", global_type=global_type(section))
                    globals_.append({**entry["global_type"], "initial": None, "imported": True})
                else:
                    raise BinaryError("unsupported import kind")
                imports.append(entry)
        elif section_id == 3:
            functions = [section.unsigned() for _ in range(section.count())]
        elif section_id == 4:
            tables.extend({**table_type(section), "imported": False} for _ in range(section.count(16)))
        elif section_id == 5:
            memories.extend({**limits(section), "imported": False} for _ in range(section.count(16)))
        elif section_id == 6:
            for _ in range(section.count(1024)):
                item = global_type(section)
                globals_.append({**item, "initial": constant(section), "imported": False})
        elif section_id == 7:
            names = set()
            kinds = {0: "function", 1: "table", 2: "memory", 3: "global"}
            for _ in range(section.count(1024)):
                name, kind, index = section.name(), section.byte(), section.unsigned()
                require(name not in names and kind in kinds, "duplicate export/unsupported kind")
                names.add(name)
                exports.append({"name": name, "kind": kinds[kind], "index": index})
        elif section_id == 8:
            has_start = True
            section.unsigned()
        elif section_id == 9:
            section.take(section.remaining())  # Engine validates element expressions/indices.
        elif section_id == 12:
            data_count = section.unsigned()
            require(data_count <= MAX_ITEMS, "data segment capacity")
        elif section_id == 10:
            code_count = section.count()
            for _ in range(code_count):
                body = Reader(section.take(section.unsigned()))
                require(body.remaining() >= 2, "empty function body")
                local_count = 0
                for _ in range(body.count(65_536)):
                    local_count += body.unsigned()
                    require(local_count <= MAX_ITEMS, "function local capacity")
                    value_type(body)
                require(body.remaining() and body.data[-1] == 0x0B, "function body terminator")
                body.take(body.remaining())  # Full instruction validation belongs to the engine.
        elif section_id == 11:
            for _ in range(section.count()):
                flag = section.unsigned()
                require(flag in (0, 1, 2), "unsupported data segment kind")
                memory_index = section.unsigned() if flag == 2 else 0
                offset = constant(section) if flag != 1 else None
                length = section.unsigned()
                section.take(length)
                segments.append({"passive": flag == 1, "memory_index": memory_index,
                                 "offset": offset, "bytes": length})
        section.finish()
    require((code_count or 0) == len(functions), "function/code count mismatch")
    require(data_count is None or data_count == len(segments), "data count mismatch")
    imported_functions = [item for item in imports if item["kind"] == "function"]
    function_types = [item["type_index"] for item in imported_functions] + functions
    require(all(index < len(types) for index in function_types), "function type index")
    for entry in imported_functions:
        entry["signature"] = types[entry["type_index"]]
    for index, name in global_names.items():
        require(index < len(globals_), "global name index")
        globals_[index]["name"] = name
    spaces = {"function": function_types, "table": tables, "memory": memories, "global": globals_}
    for entry in exports:
        require(entry["index"] < len(spaces[entry["kind"]]), "export index")
        if entry["kind"] == "function":
            entry["signature"] = types[function_types[entry["index"]]]
    return {"sha256": sha256(data).hexdigest(), "bytes": len(data), "types": types,
            "imports": imports, "exports": exports, "tables": tables, "memories": memories,
            "globals": globals_, "sections": sections, "data_segments": segments,
            "defined_functions": len(functions), "has_start": has_start}


def _validate_profile(data, expected_exports, instrumented):
    require(type(instrumented) is bool, "instrumentation flag type")
    value = inspect(data)
    expected_imports = [("origin_host", "monotonic_ns", [], ["i64"])]
    if instrumented:
        expected_imports.append(("origin_test", "checkpoint", [], []))
    actual_imports = []
    for entry in value["imports"]:
        require(entry["kind"] == "function", "nonfunction guest import")
        actual_imports.append((entry["module"], entry["name"], entry["signature"]["parameters"], entry["signature"]["results"]))
    require(sorted(actual_imports) == sorted(expected_imports), "exact guest import inventory/types")
    exports = {entry["name"]: entry for entry in value["exports"]}
    require(set(exports) == set(expected_exports) | {"memory", "__data_end", "__heap_base"}, "exact guest export inventory")
    for name, (parameters, results) in expected_exports.items():
        require(exports[name]["kind"] == "function" and exports[name]["signature"] ==
                {"parameters": parameters, "results": results}, "guest export signature: " + name)
    require(not value["has_start"], "guest start function forbidden")
    require(len(value["memories"]) == 1 and exports["memory"]["kind"] == "memory"
            and exports["memory"]["index"] == 0, "one defined exported memory")
    memory = value["memories"][0]
    require(not memory["imported"] and memory["maximum"] == MAX_MEMORY_BYTES // PAGE_BYTES
            and 0 < memory["initial"] <= memory["maximum"], "guest memory ceiling")
    mutable = [item for item in value["globals"] if item["mutable"]]
    require(len(mutable) == 1 and mutable[0]["type"] == "i32"
            and mutable[0]["initial"] == STACK_BYTES, "stack-first initial pointer")
    bounds = {}
    for name in ("__data_end", "__heap_base"):
        entry = exports[name]
        require(entry["kind"] == "global", "metadata export kind")
        item = value["globals"][entry["index"]]
        require(not item["mutable"] and item["type"] == "i32"
                and type(item["initial"]) is int, "immutable i32 metadata")
        bounds[name] = item["initial"]
    require(STACK_BYTES <= bounds["__data_end"] <= bounds["__heap_base"]
            <= memory["initial"] * PAGE_BYTES, "stack/data/heap/initial bounds")
    for segment in value["data_segments"]:
        require(not segment["passive"] and segment["memory_index"] == 0
                and type(segment["offset"]) is int and STACK_BYTES <= segment["offset"]
                and segment["offset"] + segment["bytes"] <= bounds["__data_end"], "stack-first data segment")
    require(all(not item["imported"] and item["element"] == "funcref" for item in value["tables"]),
            "internal function tables only")
    return value


def validate_guest(data, instrumented=False):
    """The unchanged0.30 script surface, including explicit test classification."""
    return _validate_profile(data, EXPORTS, instrumented)


def validate_component_guest(data):
    """Fixed0.31 component surface; neither a manifest nor a caller selects it."""
    exports = {name.replace("origin_wasm_", "origin_component_", 1): signature for name, signature in EXPORTS.items()}
    return _validate_profile(data, exports, False)
