"""Exercise ORIGIN inspection and validated rename through its public CLI."""

import argparse
import json
from pathlib import Path
import subprocess

from demo_support import ARTIFACT_ROOT, binary


def main():
    root = Path(__file__).resolve().parents[1]
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, default=binary())
    parser.add_argument("--output-dir", type=Path, default=ARTIFACT_ROOT / "demo")
    args = parser.parse_args()
    executable = args.binary.resolve()
    if not executable.is_file():
        parser.error("build the interpreter first: cargo build --offline --locked")

    def invoke(*arguments):
        result = subprocess.run([str(executable), *map(str, arguments), "--json"], cwd=root, capture_output=True, text=True, encoding="utf-8", check=True)
        return json.loads(result.stdout)

    def save_json(name, data):
        (output / name).write_bytes((json.dumps(data, ensure_ascii=False, indent=2) + "\n").encode("utf-8"))

    source_path = root / "examples" / "hello.origin"
    original_bytes = source_path.read_bytes()
    inspection = invoke("inspect", source_path)
    symbol = next(s for s in inspection["semantic"]["symbols"] if s["name"] == "answer")
    request = {"schema_version": "origin.rename/0.18", "expected_source": inspection["source"], "symbol_id": symbol["id"], "new_name": "result"}
    output = args.output_dir.resolve()
    output.mkdir(parents=True, exist_ok=True)
    save_json("inspection.json", inspection)
    save_json("request.json", request)
    preview = invoke("rename", source_path, output / "request.json")
    save_json("preview.json", preview)
    renamed_path = output / "renamed.origin"
    renamed_path.write_bytes(preview["new_source"].encode("utf-8"))
    before = invoke("run", source_path)
    after = invoke("run", renamed_path)
    if before != after or source_path.read_bytes() != original_bytes:
        raise RuntimeError("rename demo changed execution output or original source")
    save_json("execution.json", after)
    print(f"Validated {len(preview['edits'])} symbol edits; execution output is unchanged.")
    print(f"Output: {after['output']}")
    print(f"Review artifacts: {output}")


if __name__ == "__main__":
    main()
