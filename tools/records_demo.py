"""Exercise typed records, project inspection and field/type rename through the CLI.

Build with cargo build --offline --locked first. Originals remain untouched;
reviewable requests, previews, copied projects and executions go to artifacts/.
"""
import json
import subprocess
from demo_support import ARTIFACT_ROOT, ROOT, binary

CLI = binary()
ENTRY = ROOT / "examples" / "records" / "main.origin"
OUT = ARTIFACT_ROOT / "records-demo"


def call(*args):
    result = subprocess.run([str(CLI), *map(str, args), "--json"], check=True,
                            capture_output=True, encoding="utf-8")
    return json.loads(result.stdout)


def save(name, value):
    path = OUT / name
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(value, ensure_ascii=False, indent=2) + "\n",
                    encoding="utf-8", newline="\n")
    return path


inspection = call("project-inspect", ENTRY)
sources = {m["path"]: m["source"] for m in inspection["modules"]}
model = next(m for m in inspection["modules"] if m["path"] == "models.origin")
before = call("project-run", ENTRY)
assert before["output"][2:] == ["730", "655"]
save("inspection.json", inspection)
save("execution.json", before)
save("ast.json", call("ast", ENTRY))
save("models-ast.json", call("ast", ENTRY.parent / "models.origin"))
for old_name, new_name, variant in [("Product", "StockItem", "type"),
                                    ("quantity", "count", "field")]:
    symbol = next(s for s in model["semantic"]["symbols"] if s["name"] == old_name)
    request = {"schema_version": "origin.project-rename/0.15", "expected_sources": sources,
               "symbol_id": symbol["id"], "new_name": new_name}
    preview = call("project-rename", ENTRY, save(f"{variant}-request.json", request))
    assert preview["base_sources"] == sources
    changed_files = {e["path"] for e in preview["edits"]}
    assert changed_files == ({"models.origin", "inventory.origin"}
                             if variant == "type" else set(sources))
    save(f"{variant}-preview.json", preview)
    destination = OUT / variant
    for name, source in preview["new_sources"].items():
        target = destination / name
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_text(source, encoding="utf-8", newline="\n")
    after = call("project-run", destination / "main.origin")
    if variant == "type":
        assert before == after  # Type names are not part of record rendering.
    else:
        # Field names ARE rendered. Numerical results and executable assertions
        # stay equal, while the intentional field-label change remains visible.
        assert after["output"] == [line.replace("quantity:", "count:")
                                   for line in before["output"]]
    save(f"{variant}-execution.json", after)
    print(f"{old_name} -> {new_name}: {len(preview['edits'])} checked edits across {len(changed_files)} files")
assert call("project-inspect", ENTRY) == inspection
print(f"Inventory totals: {before['output'][2:]}; originals untouched; artifacts: {OUT}")
