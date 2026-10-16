"""Exercise public CLI project inspection, cross-file rename and execution.

Run after cargo build --offline --locked. Outputs live under ignored artifacts/.
The original example is never modified.
"""
import json
import argparse
import subprocess
from demo_support import ARTIFACT_ROOT, ROOT, binary

CLI = binary()
options=argparse.ArgumentParser(description=__doc__)
options.add_argument("--data",action="store_true",help="demonstrate the typed-list data project instead of the GCD project")
args=options.parse_args()
OUT = ARTIFACT_ROOT / ("data-demo" if args.data else "project-demo")
ENTRY = ROOT / "examples" / ("data" if args.data else "project") / "main.origin"
target_module,target_symbol,new_name=("stats.origin","sorted","ordered_copy") if args.data else ("math.origin","gcd","greatest_common_divisor")


def call(*args):
    result = subprocess.run([str(CLI), *map(str, args), "--json"], check=True, capture_output=True, encoding="utf-8")
    return json.loads(result.stdout)


def save(name, value):
    path = OUT / name
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(value, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    return path


OUT.mkdir(parents=True, exist_ok=True)
inspection = call("project-inspect", ENTRY)
sources = {module["path"]: module["source"] for module in inspection["modules"]}
target = next(module for module in inspection["modules"] if module["path"] == target_module)
symbol = next(symbol for symbol in target["semantic"]["symbols"] if symbol["name"] == target_symbol)
request = {"schema_version": "origin.project-rename/0.15", "expected_sources": sources,
           "symbol_id": symbol["id"], "new_name": new_name}
save("inspection.json", inspection)
request_path = save("request.json", request)
preview = call("project-rename", ENTRY, request_path)
save("preview.json", preview)
assert preview["base_sources"] == sources
file_count=len({edit["path"] for edit in preview["edits"]})
assert file_count == (2 if args.data else 3)
save("ast.json",call("ast",ENTRY))
save("module-ast.json",call("ast",ENTRY.parent/target_module))
for path, source in preview["new_sources"].items():
    target = OUT / "renamed" / path
    target.parent.mkdir(parents=True, exist_ok=True)
    target.write_bytes(source.encode("utf-8"))
before = call("project-run", ENTRY)
after = call("project-run", OUT / "renamed" / "main.origin")
assert before == after
assert call("project-inspect", ENTRY) == inspection
save("execution.json", after)
print(f"Validated {len(preview['edits'])} edits across {file_count} files; unchanged output: {after['output']}")
print(f"Original project untouched. Review artifacts: {OUT}")
