"""Failure-path tests for the evidence runner, using real isolated child processes."""
import contextlib
import io
import hashlib
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
import zipfile

from verify import ROOT, Step, run_verification


class VerificationTests(unittest.TestCase):
    def setUp(self):
        parent = (ROOT / "artifacts/verification-tests").resolve()
        parent.mkdir(parents=True, exist_ok=True)
        self.temporary = tempfile.TemporaryDirectory(prefix="case-", dir=parent)
        self.root = Path(self.temporary.name)
        def cleanup():
            # Verify the final absolute target before recursive fixture cleanup.
            if not self.root.resolve().is_relative_to(parent) or self.root.resolve() == parent:
                raise RuntimeError("verification fixture cleanup escaped its test directory")
            self.temporary.cleanup()
        self.addCleanup(cleanup)
        (self.root / "compiler").mkdir()
        (self.root / "compiler/main.rs").write_text("// source\n", encoding="utf-8")
        self.output = self.root / "artifacts/verification"

    def command(self, name, code):
        return Step(name, (sys.executable, "-X", "utf8", "-c", code))

    def verify(self, steps, timeout=10):
        console = io.StringIO()
        with contextlib.redirect_stdout(console):
            status, path = run_verification(self.root, self.output, steps, timeout)
        self.console = console.getvalue()
        return status, json.loads(path.read_text(encoding="utf-8"))

    def test_success_keeps_logs_and_source_evidence_and_fresh_outputs(self):
        step = self.command("write", "import os,pathlib; p=pathlib.Path(os.environ['ORIGIN_ARTIFACT_DIR']); p.mkdir(); (p/'sample.json').write_text('{}'); print('verified')")
        first_code, first = self.verify([step])
        second_code, second = self.verify([step])
        self.assertEqual((first_code, second_code), (0, 0))
        self.assertEqual(second["status"], "passed")
        self.assertNotEqual(first["run_directory"], second["run_directory"])
        self.assertEqual(second["sources_before"], second["sources_after"])
        self.assertEqual(second["changed_sources"], [])
        archive = Path(second["source_archive"]["path"])
        self.assertEqual(second["source_archive"]["sha256"], hashlib.sha256(archive.read_bytes()).hexdigest())
        self.assertEqual(first["source_archive"]["sha256"], second["source_archive"]["sha256"])
        with zipfile.ZipFile(archive) as snapshot:
            self.assertEqual(set(snapshot.namelist()), set(second["sources_before"]))
            for name, expected in second["sources_before"].items():
                self.assertEqual(hashlib.sha256(snapshot.read(name)).hexdigest(), expected)
        self.assertIn("samples/sample.json", second["artifacts"])
        self.assertEqual(Path(second["steps"][0]["log"]).read_text().strip(), "verified")
        self.assertEqual(second["steps"][0]["log_sha256"],
                         hashlib.sha256(Path(second["steps"][0]["log"]).read_bytes()).hexdigest())
        self.assertEqual(json.loads((Path(first["run_directory"]) / "report.json").read_text())["status"], "passed")

    def test_failure_replaces_prior_green_and_never_runs_later_steps(self):
        self.verify([self.command("success", "pass")])
        code, result = self.verify([self.command("failure", "import sys; print('bad'); sys.exit(7)"),
                                    self.command("must not run", "from pathlib import Path; Path('leaked').touch()")])
        self.assertEqual(code, 1)
        self.assertEqual(result["status"], "failed")
        self.assertEqual(result["steps"][0]["exit_code"], 7)
        self.assertIn("bad", self.console.splitlines())
        self.assertEqual(result["steps"][1]["status"], "not_run")
        self.assertFalse((self.root / "leaked").exists())

    def test_source_mutation_cannot_receive_a_pass_even_when_commands_succeed(self):
        code, result = self.verify([self.command("mutate", "from pathlib import Path; Path('compiler/main.rs').write_text('// changed')")])
        self.assertEqual(code, 1)
        self.assertEqual(result["steps"][0]["status"], "passed")
        self.assertEqual(result["status"], "failed")
        self.assertEqual(result["changed_sources"], ["compiler/main.rs"])

    def test_experiment_source_mutation_is_included_in_the_evidence_boundary(self):
        (self.root / "experiments").mkdir()
        (self.root / "experiments/model.rs").write_text("// original", encoding="utf-8")
        code, result = self.verify([self.command("mutate experiment", "from pathlib import Path; Path('experiments/model.rs').write_text('// changed')")])
        self.assertEqual(code, 1)
        self.assertEqual(result["status"], "failed")
        self.assertEqual(result["changed_sources"], ["experiments/model.rs"])

    def test_timeout_is_failure_and_releases_lock(self):
        code, result = self.verify([self.command("hang", "import time; time.sleep(30)")], timeout=0.1)
        self.assertEqual(code, 1)
        self.assertEqual(result["steps"][0]["status"], "timed_out")
        self.assertFalse((self.output / "running.lock").exists())

    def test_missing_executable_is_reported_as_failure(self):
        code, result = self.verify([Step("missing", (str(self.root / "no-such-executable"),))])
        self.assertEqual(code, 1)
        self.assertEqual(result["status"], "failed")
        self.assertIn("error", result["steps"][0])

    def test_competing_run_does_not_replace_owned_report(self):
        _, report = self.verify([self.command("success", "pass")])
        latest = self.output / "latest.json"
        original = latest.read_bytes()
        (self.output / "running.lock").write_text("owned")
        with contextlib.redirect_stdout(io.StringIO()):
            code, _ = run_verification(self.root, self.output, [self.command("unused", "pass")])
        self.assertEqual(code, 2)
        self.assertEqual(latest.read_bytes(), original)
        self.assertEqual(report["status"], "passed")

    def test_empty_plan_fails_instead_of_certifying_nothing(self):
        code, result = self.verify([])
        self.assertEqual(code, 1)
        self.assertEqual(result["status"], "failed")

    def test_running_report_replaces_prior_green_before_child_executes(self):
        self.verify([self.command("success", "pass")])
        code, result = self.verify([self.command("observe", "import json; from pathlib import Path; r=json.loads(Path('artifacts/verification/latest.json').read_text()); assert r['status']=='running'; assert r['steps'][0]['status']=='running'")])
        self.assertEqual(code, 0)
        self.assertEqual(result["status"], "passed")

    def test_contract_audit_requires_generated_samples_and_enabled_assertions(self):
        import os
        env = os.environ.copy()
        env.update(ORIGIN_ARTIFACT_DIR=str(self.root / "missing-samples"), PYTHONOPTIMIZE="0")
        for extra in [[], ["-O"]]:
            result = subprocess.run([sys.executable, *extra, str(ROOT / "tools/audit_contracts.py"), "--require-generated"],
                                    capture_output=True, env=env, timeout=10)
            self.assertNotEqual(result.returncode, 0)
            self.assertIn(b"missing generated samples" if not extra else b"require enabled assertions", result.stderr)


if __name__ == "__main__":
    unittest.main()
