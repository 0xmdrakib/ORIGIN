"""Run recoverable user errors, enum inspection, exhaustive patterns and renames.

Requires cargo build --offline --locked. Saves reviewable copies under ignored
artifacts/enum-demo/ and verifies that original sources stay unchanged.
"""
import json
import subprocess
from demo_support import ARTIFACT_ROOT, ROOT, binary

CLI = binary()
ENTRY = ROOT / "examples/errors/main.origin"
OUT = ARTIFACT_ROOT / "enum-demo"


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
library = next(m for m in inspection["modules"] if m["path"] == "numbers.origin")
before = call("project-run", ENTRY)
assert before["output"][0] == "[12, -3, 7, -9223372036854775808]"
assert before["output"][2] == "all rows processed"
assert len(library["semantic"]["enums"]) == 2
save("inspection.json", inspection)
save("execution.json", before)
save("ast.json", call("ast", ENTRY))
save("numbers-ast.json", call("ast", ENTRY.parent / "numbers.origin"))
for old, new, variant in [("NumberResult", "ParsedNumber", "type"),
                          ("Ok", "Accepted", "variant"),
                          ("value", "number", "field")]:
    symbol = next(s for s in library["semantic"]["symbols"] if s["name"] == old)
    request = {"schema_version": "origin.project-rename/0.15", "expected_sources": sources,
               "symbol_id": symbol["id"], "new_name": new}
    preview = call("project-rename", ENTRY, save(f"{variant}-request.json", request))
    assert preview["base_sources"] == sources
    assert {e["path"] for e in preview["edits"]} == set(sources)
    save(f"{variant}-preview.json", preview)
    for path, source in preview["new_sources"].items():
        target = OUT / variant / path
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_text(source, encoding="utf-8", newline="\n")
    after = call("project-run", OUT / variant / "main.origin")
    assert after == before  # This example renders numbers/messages, not enum tags.
    save(f"{variant}-execution.json", after)
    print(f"{old} -> {new}: {len(preview['edits'])} checked edits across 2 files; output equal")
for path in sources:
    preview = call("fmt", ENTRY.parent / path)
    save(path + "-format.json", preview)
    target = OUT / "formatted" / path
    target.parent.mkdir(parents=True, exist_ok=True)
    target.write_text(preview["formatted_source"], encoding="utf-8", newline="\n")
    assert call("fmt", target, "--check")["changed"] is False
assert call("project-run", OUT / "formatted/main.origin") == before
standalone = OUT / "standalone.origin"
standalone.write_text("enum E{A{xs:List<Int>},B}match E::A(xs:[]){E::A{xs:n}=>{print(n);}E::B=>{}}",
                      encoding="utf-8", newline="\n")
for command in ["ast", "inspect", "recover", "fmt"]:
    save("standalone-" + command + ".json", call(command, standalone))
assert call("project-inspect", ENTRY) == inspection
print(f"All rows processed, original sources untouched, formatting preserves output: {OUT}")
