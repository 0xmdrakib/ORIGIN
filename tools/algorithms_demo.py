"""Capture and verify the algorithm example through the real CLI."""
import json
import subprocess

from demo_support import ARTIFACT_ROOT, ROOT, binary

output = ARTIFACT_ROOT / "control-flow"
output.mkdir(parents=True, exist_ok=True)
for command in ["ast", "inspect", "run"]:
    result = subprocess.run(
        [str(binary()), command, "examples/algorithms.origin", "--json"],
        cwd=ROOT, capture_output=True, check=True, timeout=30,
    )
    value = json.loads(result.stdout)
    if command == "run":
        assert value["output"] == ["3628800", "21", "true", "25"], value
    (output / (command + ".json")).write_text(
        json.dumps(value, ensure_ascii=False, indent=2) + "\n", encoding="utf-8", newline="\n",
    )
print("Algorithm CLI output verified; syntax, inspection and execution captured.")
