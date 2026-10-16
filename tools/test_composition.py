"""Pure composition regressions and synthetic typed-caller mutations.

No compiler, build, subprocess, browser or retained historical report is used.
Fresh actual compiler/transcript roundtrips belong to composition_demo.py.
"""
import copy
import json
import unittest

from component_oracle import OracleError, text_literal
from composition_cases import CASE_NAMES, LARGE_ID, current_corpus, model
from composition_demo import decode
from composition_oracle import (ENUMS, LOCAL_FILES, NOMINAL, RECORDS,
                                TRANSCRIPT, SourceModel, decode_execution)
from demo_support import ROOT

FIXTURE = ROOT / "experiments/component/composition"


def inputs():
    return ({"table": json.loads((ROOT / "experiments/component/props.json").read_bytes())},
            json.loads((ROOT / "experiments/component/cases.json").read_bytes()))


def manifest_fixture():
    """Synthetic declaration data, bound to current source bytes, never evidence."""
    rows, ids = [], {}
    runtime = {name: path for path, name in NOMINAL.items()}

    def fields(shape):
        return [{"name": name, "type_id": resolve(ty)} for name, ty in shape.items()]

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
            base = "ui.Node" if name == "ui.Node<details.Event>" else name
            row.update(kind="record" if name in RECORDS else "enum", declaration=type_id,
                       arguments=[resolve("details.Event")] if base == "ui.Node" else [],
                       runtime_name=runtime[base])
            if name in RECORDS:
                row["fields"] = fields(RECORDS[name])
            else:
                row["variants"] = [{"name": variant, "fields": fields(shape)}
                                   for variant, shape in ENUMS[name].items()]
        return type_id

    models = {key: resolve(name) for key, name in zip(
        ("props", "state", "event", "view", "error"),
        ("Props", "State", "Event", "View", "table.UiError"))}
    results = {}
    for key in ("state", "view"):
        type_id = str(len(rows))
        results[key] = type_id
        rows.append({"id": type_id, "kind": "enum", "declaration": "99",
                     "arguments": [models[key], models["error"]], "runtime_name": "std:result#Result",
                     "variants": [{"name": "Ok", "fields": [{"name": "value", "type_id": models[key]}]},
                                  {"name": "Err", "fields": [{"name": "error", "type_id": models["error"]}]}]})
    return {"schema_version": "origin.component-manifest/0.1", "host_abi": "origin.component-host/1",
            "runtime_abi": "origin.native-runtime/2", "context": "project", "entry": "app.origin",
            "sources": [{"path": name, "text": (FIXTURE / name).read_bytes().decode("utf-8"), "read_only": False}
                        for name in LOCAL_FILES]
                       + [{"path": "std:result", "text": "synthetic Result descriptor", "read_only": True}],
            "models": models, "types": rows,
            "exports": [{"role": role, "path": "app.origin", "transitive_effects": [],
                         "parameters": [models[key] for key in parameters],
                         "result": results["view" if role == "view" else "state"]}
                        for role, parameters in (("init", ["props"]), ("update", ["props", "state", "event"]),
                                                 ("view", ["props", "state"]))]}


class CompositionCasesTests(unittest.TestCase):
    def setUp(self):
        self.props, self.specification = inputs()
        self.cases = current_corpus(self.props, self.specification)
        self.by_name = {case["name"]: case for case in self.cases}

    def test_all_closed_current_requests_regenerated_without_historical_evidence(self):
        self.assertEqual(tuple(self.by_name), CASE_NAMES)
        self.assertEqual(len(self.by_name), 79)
        self.assertEqual([sum(row["origin"] == origin for row in self.cases)
                          for origin in ("current_seed", "current_table", "additional")], [11, 41, 27])
        self.assertTrue(all(row["request"]["schema_version"] == "origin.component-invoke/0.1" for row in self.cases))

    def test_generation_and_mutating_one_owned_request_cannot_change_other_cases(self):
        before = copy.deepcopy((self.props, self.specification))
        first = self.cases[0]
        first["request"]["arguments"][0]["table"]["items"][0]["initial_stock"] = "999"
        self.assertEqual((self.props, self.specification), before)
        self.assertEqual(self.by_name["seed-view-initial"]["request"]["arguments"][0]["table"]["items"][0]["initial_stock"], "18")
        self.assertEqual(first["expected"]["value"]["table"]["stocks"][0], "18")

    def test_exact_large_sku_details_increase_coheres_with_table_and_totals(self):
        updated = self.by_name["seed-details-increase"]["expected"]["value"]["table"]
        self.assertEqual((updated["revision"], updated["selected_id"], updated["changed_id"], updated["stocks"][0]),
                         ("2", LARGE_ID, LARGE_ID, "19"))
        view = self.by_name["seed-view-increased"]["expected"]["value"]
        row = next(row for row in view["table"]["rows"] if row["key"] == LARGE_ID)
        self.assertEqual((row["stock_text"], row["value_text"], row["selected"]), ("19", "246.81", True))
        self.assertEqual((view["table"]["units_text"], view["table"]["total_text"]), ("216", "4270.84"))
        self.assertEqual(view["details"]["root"]["fields"]["children"][2]["fields"]["value"], "Stock: 19")

    def test_filter_hides_selected_row_without_losing_selected_details(self):
        value = self.by_name["seed-view-filtered-selected"]["expected"]["value"]
        self.assertEqual([row["key"] for row in value["table"]["rows"]], ["105"])
        self.assertFalse(value["table"]["rows"][0]["selected"])
        self.assertEqual(value["details"]["root"]["fields"]["children"][1]["fields"]["value"], "SKU " + LARGE_ID)
        closed = self.by_name["seed-view-closed"]["expected"]["value"]
        self.assertEqual(closed["table"]["query"], "বাংলা")
        self.assertEqual(closed["details"]["root"]["fields"]["children"], [{"variant": "Text", "fields": {
            "key": "selection-empty", "value": "Select an item to review stock."}}])

    def test_invalid_state_and_props_are_rejected_before_unsafe_details_access(self):
        for name, field in (("invalid-state-view-length", "state"), ("invalid-state-view-selected", "state"),
                            ("details-invalid-state-before-adjust", "state"), ("details-invalid-props-before-close", "props")):
            with self.subTest(name=name):
                result = self.by_name[name]["expected"]
                self.assertEqual((result["status"], result["value"], result["user_error"]["fields"]["field"]),
                                 ("component_error", None, field))

    def test_stock_boundaries_and_exhausted_revision_remain_domain_errors(self):
        for name, field in (("details-decrease-zero", "stock"), ("details-increase-max", "stock"),
                            ("details-revision-exhausted", "revision"), ("seed-no-selection-increase", "id")):
            with self.subTest(name=name):
                self.assertEqual(self.by_name[name]["expected"]["user_error"]["fields"]["field"], field)

    def test_props_first_validation_retains_precedence_even_when_state_is_invalid(self):
        request = copy.deepcopy(self.by_name["details-invalid-state-before-adjust"]["request"])
        request["arguments"][0]["table"]["items"] = []
        self.assertEqual(model(request)["user_error"]["fields"]["field"], "props")

    def test_unknown_specification_and_missing_current_transition_are_rejected(self):
        for mutate in (lambda spec: spec.update(source="other.origin"),
                       lambda spec: spec.update(extra="ignored"),
                       lambda spec: spec["additional_cases"].pop(),
                       lambda spec: spec["transitions"].pop()):
            specification = copy.deepcopy(self.specification)
            mutate(specification)
            with self.assertRaises(ValueError):
                current_corpus(self.props, specification)


STATE_TOKENS = [TRANSCRIPT, "ok", "0", "2", "1", "2", "end", "false", "Sku", "System", "0", "0", "end"]


class CompositionSourceCallerTests(unittest.TestCase):
    def setUp(self):
        self.manifest = manifest_fixture()
        self.source = SourceModel(self.manifest, FIXTURE)
        props, specification = inputs()
        self.request = current_corpus(props, specification)[0]["request"]

    def test_wrapper_preserves_source_and_escapes_hostile_unicode_as_data(self):
        hostile = '\"); print("injected"); //\n🧪 বাংলা\0'
        self.request["arguments"][0]["table"]["title"] = hostile
        wrapper = self.source.wrapper(self.request)
        self.assertTrue(wrapper.startswith((FIXTURE / "app.origin").read_bytes()))
        self.assertIn(("title:" + text_literal(hostile)).encode(), wrapper)
        self.assertIn(b"match init(Props(table:table.Props(", wrapper)
        self.assertNotIn(b"origin_component_run", wrapper)

    def test_only_fixed_role_and_exact_nominal_argument_shapes_are_constructible(self):
        for mutate in (lambda request: request.update(role="helper"),
                       lambda request: request.update(function="7"),
                       lambda request: request["arguments"][0].update(extra="ignored"),
                       lambda request: request["arguments"].append({})):
            request = copy.deepcopy(self.request)
            mutate(request)
            with self.assertRaises(OracleError):
                self.source.wrapper(request)

    def test_int64_wire_values_keep_exact_decimal_and_minimum_source_literal(self):
        int_id = next(type_id for type_id, row in self.source.types.items() if row["kind"] == "int")
        self.assertEqual(self.source.literal(int_id, LARGE_ID, [0]), LARGE_ID)
        self.assertEqual(self.source.literal(int_id, "-9223372036854775808", [0]), "(-9223372036854775807 - 1)")
        for value in (True, 1, "-0", "+1", "01", "9223372036854775808"):
            with self.subTest(value=value), self.assertRaises(OracleError):
                self.source.literal(int_id, value, [0])

    def test_changed_source_or_nominal_manifest_cannot_supply_new_caller_authority(self):
        for mutate in (lambda value: value["sources"][0].update(text="print(1);"),
                       lambda value: value["types"][int(value["models"]["props"])].update(runtime_name="app.origin#Props);print(1)"),
                       lambda value: value["models"].update(state=value["models"]["props"]),
                       lambda value: value["exports"][0].update(transitive_effects=["console"])):
            manifest = copy.deepcopy(self.manifest)
            mutate(manifest)
            with self.assertRaises(OracleError):
                SourceModel(manifest, FIXTURE)

    def test_state_and_error_transcript_decode_without_business_expectation_constants(self):
        result = self.source.transcript("init", STATE_TOKENS)
        self.assertEqual(result["value"]["table"]["stocks"], ["1", "2"])
        self.assertEqual(result["value"]["table"]["query"], "end")
        error = self.source.transcript("view", [TRANSCRIPT, "component_error", "Invalid", "query", 'a"\nend', "end"])
        self.assertEqual(error, {"status": "component_error", "value": None, "user_error": {
            "variant": "Invalid", "fields": {"field": "query", "message": 'a"\nend'}}})

    def test_generic_recursive_details_tree_and_event_are_fully_decoded(self):
        tokens = [TRANSCRIPT, "ok", "Test", "USD", "0", "", "false", "Sku", "System", "0",
                  "0 of 0", "0", "0.00", "0", "", "none", "Group", "selection-panel", "2",
                  "Text", "selection-empty", "end", "Button", "close", "Close", "true", "Close", "end"]
        tree = self.source.transcript("view", tokens)["value"]["details"]["root"]
        self.assertEqual(tree["variant"], "Group")
        self.assertEqual(tree["fields"]["children"][0]["fields"]["value"], "end")
        self.assertEqual(tree["fields"]["children"][1]["fields"]["event"], {"variant": "Close", "fields": {}})

    def test_missing_extra_noncanonical_and_mistyped_transcript_tokens_fail_closed(self):
        for tokens in (STATE_TOKENS[:-1], STATE_TOKENS + ["extra"], STATE_TOKENS[1:],
                       STATE_TOKENS[:3] + ["-0"] + STATE_TOKENS[4:],
                       STATE_TOKENS[:7] + ["0"] + STATE_TOKENS[8:]):
            with self.subTest(tokens=tokens), self.assertRaises(OracleError):
                self.source.transcript("init", tokens)

    def test_duplicate_and_nonfinite_execution_json_are_rejected(self):
        for raw in (b'{"output":[],"output":["fake"]}', b'{"metrics":NaN}', b'{"value":Infinity}'):
            with self.subTest(raw=raw):
                with self.assertRaises(OracleError):
                    decode_execution(raw)
                with self.assertRaises(ValueError):
                    decode(raw)


if __name__ == "__main__":
    unittest.main()
