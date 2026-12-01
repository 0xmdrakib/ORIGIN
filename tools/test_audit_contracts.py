"""Independent shape/path tests for the limited local contract auditor.

The portable-path oracle is deliberately separate from the schema regular
expression. These tests do not execute source, approve transactions, or replace
the compiler's byte, source correspondence, and disk authority checks.
"""
import contextlib
import copy
import io
import os
from pathlib import Path
import random
import runpy
import sys
import unittest
from unittest.mock import patch
import uuid

ROOT = Path(__file__).resolve().parents[1]


def portable_path(path):
    if len(path.encode("utf-8")) > 1024 or not path.endswith(".origin"):
        return False
    components = path.split("/")
    if len(components) > 64:
        return False
    for component in components:
        if (not component or component in [".", ".."] or len(component) > 255
                or component.endswith(".")
                or not all(char.isascii() and (char.isalnum() or char in "_.-")
                           for char in component)):
            return False
        stem = component.split(".")[0].upper()
        if (stem in ["CON", "PRN", "AUX", "NUL"]
                or len(stem) == 4 and stem[:3] in ["COM", "LPT"] and stem[3] in "123456789"):
            return False
    return True


class TransactionContracts(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        # Golden fixtures still run. Generated samples are independently audited
        # by verify.py; stale work-in-progress artifact folders are not fixtures.
        artifacts = ROOT / "artifacts" / ("contract-audit-unused-" + uuid.uuid4().hex)
        assert not artifacts.exists()
        with patch.dict(os.environ, {"ORIGIN_ARTIFACT_DIR": str(artifacts)}):
            with patch.object(sys, "argv", ["audit_contracts.py"]):
                with contextlib.redirect_stdout(io.StringIO()):
                    cls.audit = runpy.run_path(str(ROOT / "tools/audit_contracts.py"))
        cls.schemas = cls.audit["BY_VERSION"]
        version = cls.schemas["origin.project-apply/0.1"]["properties"]["compiler_version"]["const"]
        cls.request = {"schema_version": "origin.project-apply/0.1",
                       "compiler_version": version, "entry": "main.origin",
                       "expected_sources": {"main.origin": "print(1);"},
                       "symbol_id": "main.origin#s6", "new_name": "renamed",
                       "reviewed_sources": {"main.origin": "print(1);"}}
        cls.journal = {"schema_version": "origin.edit-journal/0.1", "state": "prepared",
                       "request": cls.request}
        cls.recovery = {"schema_version": "origin.edit-recovery/0.1", "action": "rollback",
                        "expected_journal": cls.journal,
                        "expected_current_hex": {"main.origin": "7072696e742831293b"}}
        cls.inspection = {"schema_version": "origin.edit-inspection/0.1", "journal": cls.journal,
                          "current_hex": cls.recovery["expected_current_hex"],
                          "suggested_recovery": cls.recovery}
        cls.report = {"schema_version": "origin.project-apply-result/0.1", "entry": "main.origin",
                      "action": "apply", "changed_files": ["main.origin"],
                      "sources": cls.request["reviewed_sources"], "pending_cleanup": False,
                      "coordination": "project_lease_and_file_locks", "durability": "file_sync_only"}
        cls.shapes = [cls.request, cls.journal, cls.recovery, cls.inspection, cls.report,
                      {"schema_version": "origin.edit-recovery-result/0.1", "result": cls.report},
                      {"schema_version": "origin.edit-recovery-result/0.1", "result": None}]

    def accepted(self, value):
        schema = self.schemas[value["schema_version"]]
        return self.audit["accepts"](value, schema, schema)

    def rejected_change(self, value, key, replacement):
        changed = copy.deepcopy(value)
        changed[key] = replacement
        self.assertFalse(self.accepted(changed), (value["schema_version"], key, replacement))

    def test_closed_required_shapes_and_cross_document_references(self):
        for value in self.shapes:
            self.assertTrue(self.accepted(value), value["schema_version"])
            for key in value:
                missing = copy.deepcopy(value)
                del missing[key]
                schema = self.schemas[value["schema_version"]]
                self.assertFalse(self.audit["accepts"](missing, schema, schema), key)
            self.rejected_change(value, "observer", "untrusted callback")
        nested = copy.deepcopy(self.inspection)
        nested["suggested_recovery"]["expected_journal"]["request"]["observer"] = "callback"
        self.assertFalse(self.accepted(nested))
        unknown = copy.deepcopy(self.inspection)
        unknown["suggested_recovery"]["expected_journal"]["request"]["compiler_version"] = "999.0.0"
        self.assertFalse(self.accepted(unknown))
        discard = {"schema_version": "origin.edit-recovery/0.1", "action": "discard_preparation",
                   "expected_journal": None, "expected_current_hex": {}}
        self.assertTrue(self.accepted(discard))

    def test_portable_path_regex_against_independent_oracle(self):
        path_schema = self.schemas["origin.project-apply/0.1"]["properties"]["entry"]
        paths = ["main.origin", ".origin", "x/.origin", "./x.origin", "../x.origin", "/x.origin",
                 "x//x.origin", "CON.origin", "cOn.TXT/main.origin", "LPT9/main.origin",
                 "COM0/main.origin", "x.origin\n", "x\\main.origin", "বাংলা.origin",
                 "a" * 248 + ".origin", "a" * 249 + ".origin",
                 "/".join(["a"] * 63 + ["x.origin"]), "/".join(["a"] * 64 + ["x.origin"]),
                 "/".join(["a" * 255] * 3 + ["b" * 249 + ".origin"]),
                 "/".join(["a" * 255] * 3 + ["b" * 250 + ".origin"])]
        rng = random.Random(26)
        for _ in range(5000):
            components = ["".join(rng.choice("ab._-012/AUXcomlpt9")
                                  for _ in range(rng.randrange(0, 18)))
                          for _ in range(rng.randrange(1, 5))]
            paths.append("/".join(components) + rng.choice([".origin", ".txt", ".origin\n"]))
        for path in paths:
            with self.subTest(path=path):
                self.assertEqual(self.audit["accepts"](path, path_schema, path_schema), portable_path(path))

    def test_source_maps_and_identifiers_are_bounded(self):
        for key, replacement in [
                ("expected_sources", {}), ("reviewed_sources", {"../escape.origin": ""}),
                ("expected_sources", {"std:unknown": ""}),
                ("expected_sources", {f"a-{i}.origin": "" for i in range(65)}),
                ("reviewed_sources", {"main.origin": "x" * (1_048_576 + 1)}),
                ("new_name", "x\n"), ("new_name", "x" * 257), ("new_name", "বাংলা"),
                ("symbol_id", "x" * 2049), ("entry", "NUL.origin"), ("compiler_version", "999.0.0")]:
            self.rejected_change(self.request, key, replacement)
        forbidden = self.schemas["origin.project-apply/0.1"]["properties"]["new_name"]["not"]["enum"]
        for keyword in forbidden:
            self.rejected_change(self.request, "new_name", keyword)
        full = copy.deepcopy(self.request)
        full["expected_sources"] = {f"a-{i}.origin": "" for i in range(64)}
        full["reviewed_sources"] = {"main.origin": "x" * 1_048_576}
        self.assertTrue(self.accepted(full))
        library = copy.deepcopy(self.request)
        library["expected_sources"].update({key: "" for key in ["std:io", "std:result", "std:fs", "std:list", "std:number"]})
        self.assertTrue(self.accepted(library))

    def test_raw_hex_and_progress_tags_are_closed(self):
        for invalid in [{"main.origin": "a"}, {"main.origin": "AA"}, {"main.origin": "aa\n"},
                        {"main.origin": "gg"}, {"../x.origin": "aa"}, {"std:io": "aa"},
                        {"main.origin": "aa" * (1_048_576 + 1)},
                        {f"a-{i}.origin": "" for i in range(65)}]:
            self.rejected_change(self.recovery, "expected_current_hex", invalid)
        self.rejected_change(self.recovery, "action", "force")
        self.rejected_change(self.journal, "state", "unwritten")
        self.rejected_change(self.report, "action", "discard_preparation")
        self.rejected_change(self.report, "coordination", "none")
        self.rejected_change(self.report, "durability", "atomic_power_loss_safe")
        self.rejected_change(self.report, "pending_cleanup", "false")
        self.rejected_change(self.report, "changed_files", ["../escape.origin"])
        self.rejected_change(self.report, "changed_files", ["x.origin"] * 65)


if __name__ == "__main__":
    unittest.main()
