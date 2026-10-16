import json
import os
from pathlib import Path
import subprocess
import sys
import time
import unittest

from process_measure import MeasurementError, MeasurementTimeout, OutputLimit, run


def allocation_probe():
    """Measure from a fresh supervisor, independent of other tests' heaps."""
    baseline = run([sys.executable, "-c", "import sys;sys.stdout.buffer.write(b'0\\n')"])
    size = 32 * 1_048_576
    allocated = run([
        sys.executable, "-c",
        f"data=bytearray({size});"
        "exec('for i in range(0,len(data),4096):\\n data[i]=123');"
        "import sys;sys.stdout.buffer.write((str(sum(data))+'\\n').encode())",
    ])
    return {
        "size": size,
        "baseline": {"peak": baseline.peak_working_set_bytes,
                     "stdout": baseline.stdout.decode("ascii"),
                     "returncode": baseline.returncode},
        "allocated": {"peak": allocated.peak_working_set_bytes,
                      "stdout": allocated.stdout.decode("ascii"),
                      "returncode": allocated.returncode},
    }


class ProcessMeasurementTests(unittest.TestCase):
    def child(self, source, **options):
        return run([sys.executable, "-c", source], **options)

    def test_actual_stdout_stderr_nonzero_exit_and_memory_are_retained(self):
        result = self.child("import os,sys;os.write(1,b'answer\\n');os.write(2,b'detail\\n');sys.exit(7)")
        self.assertEqual(result.returncode, 7)
        self.assertEqual(result.stdout, b"answer\n")
        self.assertEqual(result.stderr, b"detail\n")
        self.assertGreater(result.wall_ns, 0)
        self.assertGreater(result.peak_working_set_bytes, 0)
        self.assertEqual(result.memory_scope, "direct_child_lifetime_high_water_mark")
        if os.name == "nt":
            self.assertGreater(result.peak_commit_bytes, 0)
        else:
            self.assertIsNone(result.peak_commit_bytes)

    def test_touched_allocation_has_observable_output_and_larger_os_peak(self):
        # Linux wait4 retains the child's pre-exec fork memory. Large audit
        # fixtures in unittest discovery can otherwise mask this 32 MiB delta.
        probe = subprocess.run(
            [sys.executable, "-X", "utf8", "-c",
             "import json;from test_process_measure import allocation_probe;"
             "print(json.dumps(allocation_probe()))"],
            cwd=Path(__file__).resolve().parent,
            capture_output=True, text=True, encoding="utf-8", timeout=30, check=True,
        )
        self.assertEqual(probe.stderr, "")
        observations = json.loads(probe.stdout)
        size = observations["size"]
        baseline, allocated = observations["baseline"], observations["allocated"]
        self.assertEqual(baseline["returncode"], 0)
        self.assertEqual(baseline["stdout"], "0\n")
        self.assertEqual(allocated["stdout"], f"{size // 4096 * 123}\n")
        self.assertEqual(allocated["returncode"], 0)
        self.assertGreater(allocated["peak"], baseline["peak"] + size // 2)

    def test_timeout_kills_and_reaps_the_direct_child(self):
        started = time.monotonic()
        with self.assertRaises(MeasurementTimeout) as caught:
            self.child("import os,time;print(os.getpid(),flush=True);time.sleep(60)", timeout=1)
        error = caught.exception
        self.assertEqual(int(error.stdout.strip()), error.pid)
        self.assertIsNotNone(error.returncode, "timed out child was not reaped")
        self.assertNotEqual(error.returncode, 0)
        self.assertLess(time.monotonic() - started, 8)

    def test_combined_output_limit_terminates_a_real_producer(self):
        with self.assertRaises(OutputLimit) as caught:
            self.child("import os;exec('while True:\\n os.write(1,b\\\"x\\\"*4096);os.write(2,b\\\"y\\\"*4096)')",
                       output_limit=16_384, timeout=10)
        error = caught.exception
        self.assertLessEqual(len(error.stdout) + len(error.stderr), 16_384)
        self.assertIsNotNone(error.returncode)
        self.assertNotEqual(error.returncode, 0)

    def test_missing_executable_is_an_explicit_measurement_failure(self):
        missing = Path(__file__).resolve().parent / "not-an-existing-measurement-program"
        with self.assertRaises(MeasurementError) as caught:
            run([str(missing)])
        self.assertIn("cannot start", str(caught.exception))

    def test_invalid_measurement_limits_reject_before_starting_a_child(self):
        command = [str(Path(__file__).parent / "not-an-existing-measurement-program")]
        for value in [float("nan"), float("inf"), -float("inf"), 0, -1, True, "1"]:
            with self.subTest(timeout=value), self.assertRaises(ValueError):
                run(command, timeout=value)
        for value in [0, -1, True, 1.5, "1024", None]:
            with self.subTest(output_limit=value), self.assertRaises(ValueError):
                run(command, output_limit=value)


if __name__ == "__main__":
    unittest.main()
