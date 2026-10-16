"""Native replay path guards; synthetic files are never execution evidence."""
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import replay_composition_browser as replay


class ReplayPathTests(unittest.TestCase):
    def temporary(self, parent):
        parent = Path(parent).resolve(strict=True)
        temporary = tempfile.TemporaryDirectory(prefix="origin-replay-guard-", dir=parent)
        folder = Path(temporary.name).resolve(strict=True)

        def cleanup():
            if folder == parent or not folder.is_relative_to(parent):
                raise RuntimeError("replay fixture cleanup escaped its parent")
            temporary.cleanup()

        self.addCleanup(cleanup)
        return folder

    def inputs(self, folder):
        browser = folder / "browser/observations.json"
        compiled = folder / "composition-demo/provenance.json"
        proof = folder / "proof.json"
        for path in (browser, compiled, proof):
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(b"not JSON: admission must reject before reading")
        return browser, compiled, proof

    def assert_no_execution(self, paths, output):
        with patch.object(replay, "run", side_effect=AssertionError("started Native process")) as process, \
                patch.object(replay, "audit_composition", side_effect=AssertionError("read conformance before path admission")) as audit:
            with self.assertRaisesRegex(ValueError, "new distinct replay output"):
                replay.replay(*paths, output)
            process.assert_not_called()
            audit.assert_not_called()
        self.assertFalse(output.exists())

    def test_external_evidence_is_rejected_before_audit_or_process(self):
        folder = self.temporary(tempfile.gettempdir())
        self.assert_no_execution(self.inputs(folder), folder / "fresh-replay")

    def test_output_cannot_mutate_captured_or_inventoried_evidence(self):
        folder = self.temporary(replay.ROOT / "artifacts")
        paths = self.inputs(folder)
        for parent in (paths[0].parent, paths[1].parent):
            with self.subTest(parent=parent.name):
                self.assert_no_execution(paths, parent / "fresh-replay")


if __name__ == "__main__":
    unittest.main()
