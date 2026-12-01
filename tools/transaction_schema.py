"""Closed query/input schemas for provisional checked disk rename transactions.

These contracts describe JSON structure. The compiler additionally enforces
UTF-8 byte totals, exact source/journal correspondence, checked rename validity,
disk identity, authority, locking, and recovery freshness. JSON is not authority.
"""
import json
from pathlib import Path
from demo_support import package_version

ROOT = Path(__file__).resolve().parents[1]
SOURCE_BYTES = 1_048_576


def obj(properties):
    return {"type": "object", "required": list(properties),
            "additionalProperties": False, "properties": properties}


def ref(name):
    return {"$ref": "urn:origin:" + name + ":0.1"}


def nullable(item):
    return {"anyOf": [item, {"type": "null"}]}


def module_path():
    # ASCII portable components mirror analysis::component/module_path. Explicit
    # end-of-input assertions avoid JavaScript/Python '$' accepting a final LF.
    devices = (r"[Cc][Oo][Nn]|[Pp][Rr][Nn]|[Aa][Uu][Xx]|[Nn][Uu][Ll]|"
               r"[Cc][Oo][Mm][1-9]|[Ll][Pp][Tt][1-9]")
    component = (r"(?!(?:" + devices + r")(?:\.|/|$))"
                 r"[A-Za-z0-9_.-]{0,254}[A-Za-z0-9_-]")
    return {"type": "string", "maxLength": 1024,
            "pattern": r"^(?=.{1,1024}$)(?=.*\.origin$)" + component
                       + r"(?:/" + component + r"){0,63}(?![\s\S])",
            "description": "Normalized portable .origin path: at most 64 ASCII components, each at most 255 bytes, no trailing dot or Windows reserved device stem."}


def source_key():
    return {"anyOf": [module_path(),
                       {"enum": ["std:io", "std:result", "std:fs", "std:list", "std:number"]}]}


def source_map():
    return {"type": "object", "minProperties": 1, "maxProperties": 64,
            "propertyNames": source_key(),
            "additionalProperties": {"type": "string", "maxLength": SOURCE_BYTES},
            "description": "Compiler also enforces at most 1 MiB UTF-8 per value and 4 MiB combined UTF-8 values; maxLength counts Unicode code points, not bytes."}


def hex_map():
    return {"type": "object", "maxProperties": 64,
            "propertyNames": module_path(),
            "additionalProperties": {"type": "string", "maxLength": 2 * SOURCE_BYTES,
                                     "pattern": r"^(?:[0-9a-f]{2})*(?![\s\S])"},
            "description": "Canonical lowercase raw-file bytes. Compiler additionally enforces 8 MiB combined hex bytes and exact full source-file coverage from the inspected journal."}


def documents():
    compiler_version = package_version()
    identifier = {"type": "string", "maxLength": 256,
                  "pattern": r"^[A-Za-z_][A-Za-z0-9_]*(?![\s\S])",
                  "not": {"enum": ["fn", "record", "enum", "opaque", "resource",
                                   "using", "match", "import", "as", "let", "var",
                                   "if", "else", "while", "for", "in", "break",
                                   "continue", "return", "true", "false"]}}
    apply = obj({"schema_version": {"const": "origin.project-apply/0.1"},
                 "compiler_version": {"const": compiler_version},
                 "entry": module_path(), "expected_sources": source_map(),
                 "symbol_id": {"type": "string", "maxLength": 2048},
                 "new_name": identifier, "reviewed_sources": source_map()})
    journal = obj({"schema_version": {"const": "origin.edit-journal/0.1"},
                   "state": {"enum": ["prepared", "committed", "restored"]},
                   "request": ref("project-apply")})
    recovery = obj({"schema_version": {"const": "origin.edit-recovery/0.1"},
                    "action": {"enum": ["rollback", "complete", "discard_preparation"]},
                    "expected_journal": nullable(ref("edit-journal")),
                    "expected_current_hex": hex_map()})
    inspection = obj({"schema_version": {"const": "origin.edit-inspection/0.1"},
                      "journal": nullable(ref("edit-journal")),
                      "current_hex": hex_map(), "suggested_recovery": ref("edit-recovery")})
    report = obj({"schema_version": {"const": "origin.project-apply-result/0.1"},
                  "entry": module_path(), "action": {"enum": ["apply", "rollback", "complete"]},
                  "changed_files": {"type": "array", "maxItems": 64, "items": module_path()},
                  "sources": source_map(), "pending_cleanup": {"type": "boolean"},
                  "coordination": {"const": "project_lease_and_file_locks"},
                  "durability": {"const": "file_sync_only"}})
    recovered = obj({"schema_version": {"const": "origin.edit-recovery-result/0.1"},
                     "result": nullable(ref("project-apply-result"))})
    descriptions = {
        "project-apply": "Exact reviewed checked-rename request. Admission rechecks the compiler version, compiles expected_sources, recomputes rename, and requires exact reviewed_sources before any source write.",
        "edit-journal": "Private write-ahead journal. Prepared/committed/restored record progress; source and authority are rechecked during inspection/recovery. File sync alone is not a power-loss or multi-file atomicity guarantee.",
        "edit-recovery": "Explicit recovery decision bound to an exact inspected journal and exact raw disk bytes. Relationship checks and lock acquisition are compiler responsibilities.",
        "edit-inspection": "Recovery inspection of one pending transaction under the project lease. suggested_recovery is a reviewable request, not automatic execution.",
        "project-apply-result": "Checked apply or recovery result. pending_cleanup means control files remain and source readers must continue to reject the pending transaction.",
        "edit-recovery-result": "Recovery command result. Null means journal-free control residue was removed while source bytes were preserved.",
    }
    return {name: {"$schema": "https://json-schema.org/draft/2020-12/schema",
                   "$id": "urn:origin:" + name + ":0.1",
                   "title": "ORIGIN provisional " + name + " 0.1",
                   "description": descriptions[name], **schema}
            for name, schema in [("project-apply", apply), ("edit-journal", journal),
                                 ("edit-recovery", recovery), ("edit-inspection", inspection),
                                 ("project-apply-result", report), ("edit-recovery-result", recovered)]}


if __name__ == "__main__":
    for name, document in documents().items():
        (ROOT / "docs/schemas" / (name + ".schema.json")).write_text(
            json.dumps(document, indent=2) + "\n", encoding="utf-8", newline="\n")
