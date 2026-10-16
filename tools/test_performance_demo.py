"""Command discovery regressions; these do not run the performance suite."""
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest
from unittest.mock import patch

from demo_support import ARTIFACT_ROOT, ROOT
from performance_demo import installed_command


class PerformanceCommandTests(unittest.TestCase):
    def test_installed_rust_compiler_proxy_is_invokable(self):
        # The engineering gate requires rustc before running these tests.
        selected = shutil.which("rustc")
        self.assertIsNotNone(selected, "the verified Rust toolchain is required")
        command = installed_command("rustc")
        self.assertEqual(command, str(Path(selected).absolute()))
        result = subprocess.run([command, "--version"], capture_output=True, timeout=30)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertTrue(result.stdout.startswith(b"rustc "), result.stdout)
        self.assertEqual(result.stderr, b"")

    def test_missing_installed_command_is_an_explicit_failure(self):
        with patch("performance_demo.shutil.which", return_value=None):
            with self.assertRaisesRegex(RuntimeError, "requires installed rustc"):
                installed_command("rustc")

    @unittest.skipIf(os.name == "nt", "actual Unix symlink/multicall regression requires Unix")
    def test_symlink_proxy_keeps_argv_zero_dispatch(self):
        parent = (ARTIFACT_ROOT / "performance-command-tests").resolve()
        self.assertTrue(parent.is_relative_to(ROOT))
        parent.mkdir(parents=True, exist_ok=True)
        with tempfile.TemporaryDirectory(prefix="proxy-", dir=parent) as directory:
            folder = Path(directory).resolve()
            self.assertEqual(folder.parent, parent)
            dispatcher = folder / "multicall"
            dispatcher.write_text(
                '#!/bin/sh\ncase "${0##*/}" in\n'
                'rustc) printf "rustc proxy selected\\n" ;;\n'
                '*) printf "wrong proxy name\\n" >&2; exit 64 ;;\nesac\n',
                encoding="utf-8", newline="\n")
            dispatcher.chmod(0o700)
            proxy = folder / "rustc"
            proxy.symlink_to(dispatcher.name)
            with patch.dict(os.environ, {"PATH": str(folder)}):
                command = installed_command("rustc")
                result = subprocess.run([command, "--version"], capture_output=True, timeout=5)
                wrong = subprocess.run([str(proxy.resolve()), "--version"],
                                       capture_output=True, timeout=5)
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertEqual(result.stdout, b"rustc proxy selected\n")
            self.assertEqual(result.stderr, b"")
            self.assertEqual(wrong.returncode, 64)
            self.assertEqual(wrong.stderr, b"wrong proxy name\n")


if __name__ == "__main__":
    unittest.main()
