"""Synthetic bridge/transcript mutations; actual compiler roundtrips are client work.

These tests do not execute ORIGIN or implement inventory business rules.
"""
import copy
import json
import unittest

from component_oracle import (ENUMS, FIXTURE, PREFIX, RECORDS, ROUNDTRIP_TEXT,
                              TRANSCRIPT, Model, OracleError, decode_transcript,
                              int_literal, integer, prepare_oracle, text_literal)


def manifest_fixture():
    rows, ids = [], {}

    def resolve(name):
        if name in ids:
            return ids[name]
        type_id = str(len(rows))
        ids[name] = type_id
        row = {"id": type_id}
        rows.append(row)
        if name in ("Int", "Bool", "Text"):
            row["kind"] = name.lower()
        elif name.startswith("List<"):
            row.update(kind="list", element=resolve(name[5:-1]))
        else:
            row.update(kind="record" if name in RECORDS else "enum", declaration=type_id,
                       arguments=[], runtime_name="inventory.origin#" + name)
            if name in RECORDS:
                row["fields"] = fields(RECORDS[name])
            else:
                row["variants"] = [{"name": variant, "fields": fields(shape)}
                                   for variant, shape in ENUMS[name].items()]
        return type_id

    def fields(shape):
        return [{"name": name, "type_id": resolve(ty)} for name, ty in shape.items()]

    models = {key: resolve(name) for key, name in zip(
        ("props", "state", "event", "view", "error"), ("Props", "State", "Event", "View", "UiError"))}
    results = {}
    for name in ("state", "view"):
        type_id = str(len(rows))
        results[name] = type_id
        rows.append({"id": type_id, "kind": "enum", "declaration": "99",
                     "arguments": [models[name], models["error"]], "runtime_name": "std:result#Result",
                     "variants": [{"name": "Ok", "fields": [{"name": "value", "type_id": models[name]}]},
                                  {"name": "Err", "fields": [{"name": "error", "type_id": models["error"]}]}]})
    return {"schema_version": "origin.component-manifest/0.1", "host_abi": "origin.component-host/1",
            "runtime_abi": "origin.native-runtime/2", "context": "project", "entry": "inventory.origin",
            "sources": [{"path": "inventory.origin", "text": FIXTURE.read_bytes().decode(), "read_only": False},
                        {"path": "std:result", "text": "synthetic checked std Result", "read_only": True}],
            "models": models, "types": rows,
            "exports": [{"role": role, "path": "inventory.origin", "transitive_effects": [],
                         "parameters": [models[key] for key in keys],
                         "result": results["view" if role == "view" else "state"]}
                        for role, keys in (("init", ["props"]), ("update", ["props", "state", "event"]),
                                           ("view", ["props", "state"]))]}


def request_fixture(role="init"):
    props = {"title": "Test", "currency": "USD", "items": []}
    state = {"revision": "0", "stocks": ["1", "2"], "query": "end", "low_only": False,
             "sort": {"variant": "Sku", "fields": {}}, "theme": {"variant": "System", "fields": {}},
             "selected_id": "0", "changed_id": "0"}
    arguments = {"init": [props], "update": [props, state, {"variant": "Reset", "fields": {}}],
                 "view": [props, state]}[role]
    return {"schema_version": "origin.component-invoke/0.1", "role": role, "arguments": arguments}


STATE_TOKENS = [TRANSCRIPT, "ok", "0", "2", "1", "2", "end", "false", "Sku", "System", "0", "0", "end"]
ERROR_TOKENS = [TRANSCRIPT, "component_error", "Invalid", "query", 'a"\nend', "end"]


class ComponentOracleTests(unittest.TestCase):
    def setUp(self):
        self.manifest = manifest_fixture()

    def test_text_escaping_roundtrips_controls_unicode_and_source_injection(self):
        for value in ROUNDTRIP_TEXT:
            literal = text_literal(value)
            self.assertEqual(json.loads(literal), value)
            self.assertTrue(literal.isascii())
            self.assertNotIn("\n", literal)
        with self.assertRaises(OracleError):
            text_literal("\ud800")
        with self.assertRaises(OracleError):
            text_literal("x" * (1_048_576 + 1))

    def test_exact_int64_without_invalid_positive_minimum_token(self):
        for value in ["0", "-1", "9007199254740993", "9223372036854775807", "-9223372036854775808"]:
            self.assertEqual(integer(value), int(value))
        self.assertEqual(int_literal("-9223372036854775808"), "(-9223372036854775807 - 1)")
        for value in ["-0", "+1", "01", " 1", "1\n", "9223372036854775808", "-9223372036854775809", 1, True]:
            with self.subTest(value=value), self.assertRaises(OracleError):
                int_literal(value)

    def test_wrapper_has_exact_source_prefix_fixed_call_and_escaped_text(self):
        request = request_fixture()
        hostile = '"); print("injected"); //\n😀'
        request["arguments"][0]["title"] = hostile
        source = prepare_oracle(self.manifest, request)
        self.assertTrue(source.encode().startswith(FIXTURE.read_bytes()))
        self.assertIn("title:" + text_literal(hostile), source)
        self.assertNotIn('title:""); print("injected");', source)
        self.assertIn("match init(Props(", source)
        self.assertIn('print("component_error")', source)
        self.assertNotIn("origin_component_run", source)

    def test_source_mutation_is_rejected_before_wrapper_generation(self):
        manifest = copy.deepcopy(self.manifest)
        manifest["sources"][0]["text"] += "print(1);"
        with self.assertRaises(OracleError):
            prepare_oracle(manifest, request_fixture())
        with self.assertRaises(OracleError):
            prepare_oracle(self.manifest, request_fixture(), source="different")

    def test_manifest_cannot_inject_declaration_or_field_source(self):
        props = self.manifest["models"]["props"]
        for mutate in (lambda row: row.update(runtime_name="inventory.origin#Props);print(1)"),
                       lambda row: row["fields"][0].update(name="title);print(1)")):
            manifest = copy.deepcopy(self.manifest)
            mutate(manifest["types"][int(props)])
            with self.assertRaises(OracleError):
                Model(manifest)

    def test_manifest_nominal_and_result_argument_mismatch_is_rejected(self):
        manifest = copy.deepcopy(self.manifest)
        manifest["models"]["state"] = manifest["models"]["props"]
        with self.assertRaises(OracleError):
            Model(manifest)
        manifest = copy.deepcopy(self.manifest)
        result = manifest["types"][int(manifest["exports"][0]["result"])]
        result["arguments"][0] = manifest["models"]["props"]
        with self.assertRaises(OracleError):
            Model(manifest)

    def test_request_has_fixed_role_and_no_function_id_surface(self):
        for role in ["init);print(1)", "helper", 1, True]:
            request = request_fixture()
            request["role"] = role
            with self.assertRaises(OracleError):
                prepare_oracle(self.manifest, request)
        request = request_fixture()
        request["function"] = "3"
        with self.assertRaises(OracleError):
            prepare_oracle(self.manifest, request)

    def test_request_exact_fields_bool_and_enum_variants(self):
        for mutate in (lambda request: request["arguments"][0].update(extra="data"),
                       lambda request: request["arguments"][1].update(low_only=0),
                       lambda request: request["arguments"][2].update(variant="Reset);print(1)"),
                       lambda request: request["arguments"][1].update(revision="-0")):
            request = request_fixture("update")
            mutate(request)
            with self.assertRaises(OracleError):
                prepare_oracle(self.manifest, request)

    def test_state_and_error_transcripts_decode_without_business_logic(self):
        value = decode_transcript(self.manifest, "init", STATE_TOKENS)
        self.assertEqual(value["value"], request_fixture("view")["arguments"][1])
        self.assertEqual(value["status"], "ok")
        self.assertIsNone(value["user_error"])
        error = decode_transcript(self.manifest, "view", ERROR_TOKENS)
        self.assertEqual(error, {"status": "component_error", "value": None,
                                 "user_error": {"variant": "Invalid", "fields": {"field": "query", "message": 'a"\nend'}}})

    def test_text_equal_to_control_token_does_not_terminate_transcript(self):
        for text in ["end", "list", "component_error", TRANSCRIPT, "\0\n"]:
            tokens = list(STATE_TOKENS)
            tokens[6] = text
            self.assertEqual(decode_transcript(self.manifest, "update", tokens)["value"]["query"], text)

    def test_missing_extra_and_reordered_tokens_are_rejected(self):
        for tokens in [STATE_TOKENS[:-1], STATE_TOKENS + ["extra"], STATE_TOKENS[1:],
                       STATE_TOKENS[:3] + ["false"] + STATE_TOKENS[4:]]:
            with self.assertRaises(OracleError):
                decode_transcript(self.manifest, "init", tokens)

    def test_noncanonical_scalar_length_and_variant_transcripts_are_rejected(self):
        for index, replacement in [(2, "01"), (3, "02"), (3, "65537"), (7, "0"), (8, "Missing")]:
            tokens = list(STATE_TOKENS)
            tokens[index] = replacement
            with self.subTest(index=index, replacement=replacement), self.assertRaises(OracleError):
                decode_transcript(self.manifest, "init", tokens)
        with self.assertRaises(OracleError):
            decode_transcript(self.manifest, "init", [TRANSCRIPT, "ok", 1])


if __name__ == "__main__":
    unittest.main()
