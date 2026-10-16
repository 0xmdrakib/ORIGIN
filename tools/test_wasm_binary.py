"""Synthetic structural mutations, never compiled/executed or benchmark evidence."""
import unittest
from unittest.mock import patch

from wasm_binary import BinaryError, Reader, STACK_BYTES, inspect, validate_component_guest, validate_guest


def unsigned(value):
    result = bytearray()
    while True:
        byte, value = value & 127, value >> 7
        result.append(byte | (128 if value else 0))
        if not value:
            return bytes(result)


def signed(value):
    result = bytearray()
    while True:
        byte, rest = value & 127, value >> 7
        done = rest == 0 and not byte & 64 or rest == -1 and byte & 64
        result.append(byte | (0 if done else 128))
        if done:
            return bytes(result)
        value = rest


def name(value):
    value = value.encode("utf-8")
    return unsigned(len(value)) + value


def section(kind, payload):
    return bytes([kind]) + unsigned(len(payload)) + payload


def vector(values):
    return unsigned(len(values)) + b"".join(values)


def module(*, instrumented=False, clock_type=2, maximum=8192, stack=STACK_BYTES,
           data_offset=STACK_BYTES, extra_export=False, start=False):
    header = b"\0asm\x01\0\0\0"
    types = section(1, vector([b"\x60\0\x01\x7f", b"\x60\x01\x7f\x01\x7f",
                               b"\x60\0\x01\x7e", b"\x60\0\0"]))
    imports = [name("origin_host") + name("monotonic_ns") + b"\0" + unsigned(clock_type)]
    if instrumented:
        imports.append(name("origin_test") + name("checkpoint") + b"\0\x03")
    imported = len(imports)
    functions = section(3, vector([unsigned(n) for n in [0, 1, 0, 0, 0, 0]]))
    memory = section(5, vector([b"\x01" + unsigned(257) + unsigned(maximum)]))
    globals_ = section(6, vector([b"\x7f" + bytes([mutable]) + b"\x41" + signed(value) + b"\x0b"
                                  for mutable, value in [(1, stack), (0, STACK_BYTES + 16), (0, STACK_BYTES + 32)]]))
    export_names = ["origin_wasm_abi", "origin_wasm_request_begin", "origin_wasm_request_ptr",
                    "origin_wasm_run", "origin_wasm_response_ptr", "origin_wasm_response_len"]
    exports = [name(value) + b"\0" + unsigned(index + imported) for index, value in enumerate(export_names)]
    exports += [name("memory") + b"\x02\0", name("__data_end") + b"\x03\x01", name("__heap_base") + b"\x03\x02"]
    if extra_export:
        exports.append(name("unreviewed") + b"\0" + unsigned(imported))
    code = section(10, vector([unsigned(4) + b"\0\x41\0\x0b"] * 6))
    data = section(11, vector([b"\0\x41" + signed(data_offset) + b"\x0b" + unsigned(16) + b"\0" * 16]))
    return header + types + section(2, vector(imports)) + functions + memory + globals_ + section(7, vector(exports)) + (section(8, unsigned(imported)) if start else b"") + code + data


class WasmBinaryTests(unittest.TestCase):
    def test_component_profile_has_distinct_fixed_exports_and_no_test_import(self):
        # Synthetic section reconstruction changes names/lengths without ever
        # compiling or executing a guest, or consulting a producer's parser.
        def component(original):
            reader = Reader(original)
            result = bytes(reader.take(8))
            while reader.remaining():
                identity, length = reader.byte(), reader.unsigned()
                payload = bytes(reader.take(length))
                if identity == 7:
                    entries = Reader(payload)
                    values = []
                    for _ in range(entries.unsigned()):
                        label, kind, index = entries.name(), entries.byte(), entries.unsigned()
                        values.append(name(label.replace("origin_wasm_", "origin_component_", 1)) + bytes([kind]) + unsigned(index))
                    payload = vector(values)
                result += section(identity, payload)
            return result
        script, ordinary, instrumented = module(), component(module()), component(module(instrumented=True))
        self.assertEqual(validate_component_guest(ordinary)["defined_functions"], 6)
        for function, data in [(validate_component_guest, script), (validate_guest, ordinary), (validate_component_guest, instrumented)]:
            with self.subTest(function=function.__name__), self.assertRaises(BinaryError):
                function(data)

    def test_production_and_explicit_test_inventory(self):
        with patch("subprocess.Popen", side_effect=AssertionError("binary reader ran a command")):
            ordinary = validate_guest(module())
            test = validate_guest(module(instrumented=True), True)
        self.assertEqual(len(ordinary["imports"]), 1)
        self.assertEqual(len(test["imports"]), 2)
        self.assertEqual(ordinary["memories"][0]["maximum"], 8192)
        self.assertEqual(ordinary["defined_functions"], 6)
        for data, instrumentation in [(module(), True), (module(instrumented=True), False)]:
            with self.assertRaises(BinaryError):
                validate_guest(data, instrumentation)

    def test_truncation_inside_sections_rejects_as_guest(self):
        data = module()
        optional = inspect(data)["sections"][-1]
        before_optional_data = len(data) - (1 + len(unsigned(optional["bytes"])) + optional["bytes"])
        for end in range(len(data)):
            if end == before_optional_data:
                # An absent optional data section is a distinct valid module;
                # retained-file hashes, not structural parsing, bind its bytes.
                self.assertNotEqual(validate_guest(data[:end])["sha256"], validate_guest(data)["sha256"])
                continue
            with self.subTest(end=end), self.assertRaises(BinaryError):
                validate_guest(data[:end])

    def test_exact_inventory_signature_memory_stack_and_data(self):
        for changes in [{"clock_type": 0}, {"maximum": 8193}, {"maximum": 256},
                        {"stack": STACK_BYTES - 16}, {"data_offset": STACK_BYTES - 1},
                        {"extra_export": True}, {"start": True}]:
            with self.subTest(changes=changes), self.assertRaises(BinaryError):
                validate_guest(module(**changes))

    def test_section_order_duplicate_capacity_and_unsupported_features(self):
        header = b"\0asm\x01\0\0\0"
        malformed = [header + section(1, b"\0") * 2,
                     header + section(5, b"\0") + section(1, b"\0"),
                     header + section(13, b"\0"), header + section(1, unsigned(2**32 - 1)),
                     header + section(5, b"\x01\x03\0\x01"),
                     header + section(7, vector([b"\x01\xff\0\0"])),
                     header + section(1, b"\0\0"), header + b"\x01\x80\x80\x80\x80\x10"]
        for data in malformed:
            with self.subTest(data=data.hex()), self.assertRaises(BinaryError):
                inspect(data)
        with patch("wasm_binary.MAX_BYTES", 8), self.assertRaises(BinaryError):
            inspect(module())
        with self.assertRaises(BinaryError):
            inspect(bytearray(header))

    def test_function_code_and_export_indices(self):
        header = b"\0asm\x01\0\0\0"
        for data in [header + section(3, b"\x01\0"),
                     header + section(7, vector([name("x") + b"\0\0"])),
                     header + section(1, vector([b"\x60\0\0"])) + section(3, b"\x01\x01") + section(10, vector([b"\x02\0\x0b"]))]:
            with self.assertRaises(BinaryError):
                inspect(data)

    def test_leb_boundaries_padding_overflow_and_invalid_names(self):
        for bits in (32, 64):
            for value in (-(1 << (bits - 1)), -1, 0, (1 << (bits - 1)) - 1):
                self.assertEqual(Reader(signed(value)).signed(bits), value)
            with self.assertRaises(BinaryError):
                Reader(signed(1 << (bits - 1))).signed(bits)
        self.assertEqual(Reader(b"\x80\x80\x80\x80\0").unsigned(), 0)
        self.assertEqual(Reader(b"\xff\xff\xff\xff\x0f").unsigned(), 2**32 - 1)
        for encoded in [b"\x80", b"\x80\x80\x80\x80\x80\0", b"\xff\xff\xff\xff\x10"]:
            with self.assertRaises(BinaryError):
                Reader(encoded).unsigned()
        with self.assertRaises(BinaryError):
            Reader(b"\x01\xff").name()


if __name__ == "__main__":
    unittest.main()
