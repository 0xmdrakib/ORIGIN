"""Hostile captured-HTML/property regressions; no actual browser is executed."""
import copy
import json
from html import escape
from pathlib import Path
import tempfile
import unittest
from types import SimpleNamespace
from unittest.mock import patch

import audit_component as g
import audit_composition_browser as a


def html_capture(*, title="Canvas bag", injection="", disabled=False):
    attr = " disabled" if disabled else ""
    controls = "".join('<button id="' + identity + '"' + attr + '>control</button>' for identity in a.CONTROL_IDS)
    return ('<!doctype html><html><body><section id="composed-workspace" data-pending="false" data-checks="false" data-mounted="true" data-capture="open">'
            '<div id="inventory-root"><input id="inventory-search" value="stale HTML attribute"' + attr + '>'
            '<span class="stat-value">215</span><span class="stat-value">USD 4257.85</span><span class="stat-value">3</span>'
            '<table><tbody><tr><td><button class="item-select" aria-pressed="false"' + attr + '>' + escape(title) + '</button>'
            '<span class="sku">SKU 9007199254740993</span></td><td><span class="stock-badge">18</span></td>'
            '<td class="row-actions"><button' + attr + '>Decrease</button><button' + attr + '>Increase</button></td></tr></tbody></table>' + injection + '</div>'
            '<section id="details-root"><span class="origin-tree-text">Select an item to review stock.</span></section>'
            '<p id="inventory-status">16 of 16 items shown. 3 items at low stock.</p><p id="session-status">Ready</p><p id="update-status"></p>' + controls + '</section></body></html>')


def external_facts(html):
    parsed = a.CapturedDom(g, html).facts()
    return {"rows": parsed["rows"], "totals": parsed["totals"], "details": parsed["details"], "statuses": parsed["statuses"], "workspace": parsed["workspace"],
            "host_controls": parsed["host_controls"], "search": {"value": "actual DOM property", "disabled": parsed["search_disabled"], "validity": ""},
            "active": {"tag": "INPUT", "id": "inventory-search", "text": "", "intersects_viewport": True},
            "viewport": {"width": 1280, "height": 900, "document_width": 1280, "table_width": 1000, "table_scroll_width": 1000, "table_scroll_left": 0},
            "motion": {"override": False, "system": False, "active_animations": 0}}


class CompositionBrowserAuditTests(unittest.TestCase):
    def test_literal_hostile_text_and_high_sku_survive_independent_html_parse(self):
        title = '<script>alert("literal")</script> বাংলা 😀'
        facts = a.CapturedDom(g, html_capture(title=title)).facts()
        self.assertEqual(facts["rows"][0]["title"], title)
        self.assertEqual(facts["rows"][0]["sku"], "9007199254740993")

    def test_actual_markup_injection_or_duplicate_id_is_rejected(self):
        for injection in ('<img src="x">', '<script>alert(1)</script>', '<iframe></iframe>', '<p id="inventory-search">duplicate</p>'):
            with self.subTest(injection=injection), self.assertRaises(g.AuditError):
                a.CapturedDom(g, html_capture(injection=injection)).facts()

    def test_unknown_row_controls_or_extra_totals_are_rejected(self):
        for html in (html_capture().replace('<button>Increase</button>', '<button>Increase</button><button>extra</button>'),
                     html_capture().replace('<table>', '<span class="stat-value">unexpected</span><table>')):
            with self.assertRaises(g.AuditError):
                a.CapturedDom(g, html).facts()

    def test_html_joins_visible_data_but_input_value_is_explicit_dom_property(self):
        html = html_capture()
        facts = external_facts(html)
        a.actual_facts(g, facts)
        with tempfile.TemporaryDirectory() as directory:
            workspace = Path(directory)
            artifact = workspace / "artifacts"
            artifact.mkdir()
            path = artifact / "capture.html"
            path.write_text(html, encoding="utf-8")
            evidence = g.Evidence(workspace, artifact)
            parsed = a.parsed_capture(g, evidence, a.business.file_record(path), facts)
            self.assertEqual(parsed["rows"], facts["rows"])
            self.assertNotIn("search_value", parsed)
            forged = copy.deepcopy(facts)
            forged["rows"][0]["stock"] = "19"
            with self.assertRaises(g.AuditError):
                a.parsed_capture(g, evidence, a.business.file_record(path), forged)

    def test_driver_properties_reject_noncanonical_sku_and_unknown_fields(self):
        for mutate in (lambda facts: facts["rows"][0].update(sku="09007199254740993"),
                       lambda facts: facts["rows"][0].update(stock="1000001"),
                       lambda facts: facts["active"].update(intersects_viewport="true"),
                       lambda facts: facts["viewport"].update(width=float("nan")),
                       lambda facts: facts.update(unverified=True)):
            facts = external_facts(html_capture())
            mutate(facts)
            with self.assertRaises(g.AuditError):
                a.actual_facts(g, facts)

    def test_disabled_attribute_cannot_be_forged_as_enabled_dom_property(self):
        html = html_capture(disabled=True)
        facts = external_facts(html)
        self.assertTrue(a.all_disabled(facts))
        facts["host_controls"][0]["disabled"] = False
        self.assertFalse(a.all_disabled(facts))
        parsed = a.CapturedDom(g, html).facts()
        self.assertNotEqual(parsed["host_controls"], facts["host_controls"])

    def test_close_focus_requires_viewport_intersection_separately(self):
        before = external_facts(html_capture())
        after = copy.deepcopy(before)
        after["rows"][0].update(sku="105", title="বাংলা খাতা")
        after["active"]["intersects_viewport"] = False
        assertions = a.scenario_assertions("close-hidden-selection", before, after, [])
        self.assertTrue(assertions["focus_search"])
        self.assertFalse(assertions["focused_search_visible"])

    def test_normal_and_reduced_motion_assertions_use_actual_animation_facts(self):
        before = external_facts(html_capture())
        before["rows"][0]["stock"] = "20"
        after = copy.deepcopy(before)
        after["rows"][0]["stock"] = "21"
        after["totals"].update(units="218", total="USD 4296.82")
        after["motion"].update(override=True, active_animations=1)
        assertions = a.scenario_assertions("reduced-increase", before, after, [])
        self.assertTrue(assertions["stock_increased_once"])
        self.assertFalse(assertions["no_active_stock_animations"])
        after["motion"]["active_animations"] = 0
        self.assertTrue(all(a.scenario_assertions("reduced-increase", before, after, []).values()))

    def test_owned_empty_save_requires_both_pending_draft_witnesses(self):
        before = external_facts(html_capture())
        after = copy.deepcopy(before)
        after["rows"][0]["stock"] = "21"
        after["totals"].update(units="218", total="USD 4296.82")
        after["search"]["value"] = ""
        missing = a.scenario_assertions("save-owned-empty", before, after, [])
        self.assertFalse(missing["pending_desk_witnessed"])
        pending = copy.deepcopy(before)
        pending["workspace"]["pending"] = "true"
        pending["search"]["value"] = "Desk"
        latest = copy.deepcopy(pending)
        latest["search"]["value"] = ""
        witnessed = a.scenario_assertions("save-owned-empty", before, after, [{"facts": pending}, {"facts": latest}])
        self.assertTrue(witnessed["pending_desk_witnessed"])
        self.assertTrue(witnessed["pending_return_to_current_owned_empty"])

    def test_page_self_snapshot_is_bounded_and_finite(self):
        node = {"tag": "DIV", "text": None, "disabled": None, "value": None, "checked": None, "children": []}
        a.tree_snapshot(g, node)
        for _ in range(25):
            node = {**node, "children": [node]}
        with self.assertRaises(g.AuditError):
            a.tree_snapshot(g, node)
        for interval in (float("inf"), float("nan"), -1, True):
            with self.assertRaises(g.AuditError):
                a.finite(g, interval, "invalid interval")


class ReceiptCopyIdentityTests(unittest.TestCase):
    """Synthetic retained/original files are identity tests, never build proof."""
    def setUp(self):
        self.temporary = tempfile.TemporaryDirectory()
        self.addCleanup(self.temporary.cleanup)
        self.workspace = Path(self.temporary.name).resolve()
        self.artifacts = self.workspace / "artifacts"
        self.composition = self.artifacts / "gate/samples/composition-demo/provenance.json"
        self.folder = self.artifacts / "browser"
        self.original_path = self.composition.parent / "builds/release-wasm/receipt.json"
        self.retained_path = self.folder / "inputs/receipt.json"
        self.source_sha = "a" * 64
        self.value = {"receipt_version": "origin.component-build/1", "classification": "production", "profile": "release", "target": "wasm32-unknown-unknown", "source_manifest_sha256": self.source_sha}
        self.original_path.parent.mkdir(parents=True)
        self.retained_path.parent.mkdir(parents=True)
        self.root_patch = patch.object(a, "ROOT", self.workspace)
        self.root_patch.start()
        self.addCleanup(self.root_patch.stop)
        self.write_pair()

    def write_pair(self):
        raw = (json.dumps(self.value, sort_keys=True) + "\n").encode("utf-8")
        self.original_path.write_bytes(raw)
        self.retained_path.write_bytes(raw)
        self.original = a.business.file_record(self.original_path)
        self.retained = a.business.file_record(self.retained_path)

    def join(self, retained=None, original=None):
        return a.retained_receipt_join(g.Evidence(self.workspace, self.artifacts), retained or self.retained, original or self.original,
                                       self.folder, self.composition, self.source_sha)

    def test_same_bytes_distinct_exact_paths_preserve_both_identities(self):
        proof = self.join()
        self.assertNotEqual(self.original["path"], self.retained["path"])
        self.assertEqual(self.original["sha256"], self.retained["sha256"])
        self.assertEqual(proof["original"], self.original)
        self.assertEqual(proof["retained"], self.retained)
        self.assertEqual(proof["source_manifest_sha256"], self.source_sha)

    def test_identical_bytes_at_unapproved_original_or_retained_path_rejected(self):
        for key, path in (("retained", self.folder / "inputs/other.json"), ("original", self.composition.parent / "builds/debug-wasm/receipt.json")):
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(self.original_path.read_bytes())
            alternate = a.business.file_record(path)
            with self.subTest(key=key), self.assertRaises(g.AuditError):
                self.join(**{key: alternate})

    def test_forged_hash_size_or_numeric_size_rejected(self):
        for key in ("original", "retained"):
            genuine = getattr(self, key)
            for change in ({"sha256": "0" * 64}, {"bytes": str(int(genuine["bytes"]) + 1)}, {"bytes": int(genuine["bytes"])}, {"extra": True}):
                with self.subTest(key=key, change=change), self.assertRaises(g.AuditError):
                    self.join(**{key: {**genuine, **change}})

    def test_changed_retained_content_rejected_even_with_fresh_hash(self):
        self.retained_path.write_bytes(self.retained_path.read_bytes() + b" ")
        with self.assertRaises(g.AuditError):
            self.join()
        changed = a.business.file_record(self.retained_path)
        with self.assertRaises(g.AuditError):
            self.join(retained=changed)

    def test_equal_copies_with_forged_source_profile_target_or_classification_rejected(self):
        original = copy.deepcopy(self.value)
        for change in ({"source_manifest_sha256": "b" * 64}, {"profile": "debug"}, {"target": "native"}, {"classification": "instrumented"}, {"receipt_version": "future"}):
            self.value = {**original, **change}
            self.write_pair()
            with self.subTest(change=change), self.assertRaises(g.AuditError):
                self.join()

    def test_symlink_or_reparse_observation_rejected_before_open(self):
        real_lstat = Path.lstat
        def reparse(path, *args, **kwargs):
            observed = real_lstat(path, *args, **kwargs)
            if path == self.retained_path:
                return SimpleNamespace(st_mode=observed.st_mode, st_file_attributes=0x400)
            return observed
        with patch.object(Path, "lstat", reparse), self.assertRaises(g.AuditError):
            self.join()
        real_is_symlink = Path.is_symlink
        def symlink(path):
            return path == self.retained_path or real_is_symlink(path)
        with patch.object(Path, "is_symlink", symlink), self.assertRaises(g.AuditError):
            self.join()

    def observe_ancestor_change_after_read(self, change):
        """Simulate directory alias metadata changing after a real stable FD read.

        The receipt file and bytes stay real and unchanged. Only an ancestor's
        lstat observation changes, so file-only checks cannot reject this case.
        """
        real_fstat, real_lstat = a.os.fstat, Path.lstat
        state = {"fd_observations": 0, "read_finished": False}
        evidence = g.Evidence(self.workspace, self.artifacts)
        def fstat(fd):
            observed = real_fstat(fd)
            state["fd_observations"] += 1
            if state["fd_observations"] >= 2:
                state["read_finished"] = True
            return observed
        def lstat(path, *args, **kwargs):
            observed = real_lstat(path, *args, **kwargs)
            if path == self.retained_path.parent and state["read_finished"]:
                values = {key: getattr(observed, key) for key in ("st_mode", "st_dev", "st_ino", "st_size", "st_mtime_ns", "st_atime_ns", "st_ctime_ns")}
                values["st_file_attributes"] = getattr(observed, "st_file_attributes", 0)
                values.update(change(observed))
                return SimpleNamespace(**values)
            return observed
        with patch.object(a.os, "fstat", fstat), patch.object(Path, "lstat", lstat):
            return a.strict_receipt_bytes(evidence, self.retained, self.retained_path, "synthetic retained receipt")

    def test_ancestor_swap_after_read_rejected_even_with_unchanged_receipt(self):
        before = self.retained_path.read_bytes()
        for change in (lambda info: {"st_ino": info.st_ino + 1}, lambda info: {"st_file_attributes": 0x400},
                       lambda info: {"st_mode": a.stat.S_IFLNK | 0o777}):
            with self.subTest(change=change), self.assertRaises(g.AuditError):
                self.observe_ancestor_change_after_read(change)
        self.assertEqual(self.retained_path.read_bytes(), before)
        self.assertEqual(a.business.file_record(self.retained_path), self.retained)

    def test_unrelated_ancestor_mtime_change_preserves_exact_file_copy(self):
        observed = self.observe_ancestor_change_after_read(lambda info: {"st_mtime_ns": info.st_mtime_ns + 1})
        self.assertEqual(observed, self.retained_path.read_bytes())


if __name__ == "__main__":
    unittest.main()
