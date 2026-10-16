"""Independent generic CLI and framed LSP client, preserving original files."""
import json
from pathlib import Path
import subprocess
import tempfile
from demo_support import ARTIFACT_ROOT, ROOT, binary
from editor_demo import frame, read_frames, position, offset, request, notify

output = ARTIFACT_ROOT / "generics-demo"
output.mkdir(parents=True, exist_ok=True)
project = ROOT / "examples/generics"
originals = {p.name: p.read_bytes() for p in project.glob("*.origin")}
expected = ["12", "6", "-1", "ORIGIN", "None{}", "Ok{value: 42}"]

def save(name, value):
    (output / (name + ".json")).write_text(json.dumps(value, ensure_ascii=False, indent=2) + "\n", encoding="utf-8", newline="\n")
    return value

def cli(name, *args):
    r = subprocess.run([str(binary()), *map(str, args), "--json"], capture_output=True, timeout=30)
    assert r.returncode == 0 and not r.stderr, (r.returncode, r.stdout, r.stderr)
    return save(name, json.loads(r.stdout))

for name in originals:
    r = subprocess.run([str(binary()), "fmt", str(project / name), "--check"], capture_output=True, timeout=30)
    assert r.returncode == 0, (name, r.stdout, r.stderr)
inspection = cli("inspection", "project-inspect", project / "main.origin")
assert inspection["schema_version"] == "origin.project/0.16"
assert cli("execution", "project-run", project / "main.origin")["output"] == expected
cli("ast", "ast", project / "types.origin")
cli("effects", "project-effects", project / "main.origin")
library = next(m for m in inspection["modules"] if m["path"] == "types.origin")
parameters = [s for s in library["semantic"]["symbols"] if s["kind"] == "type_parameter"]
assert len(parameters) == 8
sources = {p: b.decode("utf-8") for p, b in originals.items()}
target = next(s for s in library["semantic"]["symbols"] if s["name"] == "unwrap_or")
parameter_id = target["type_parameters"][0]["Parameter"]["id"]
req = save("request", {"schema_version": "origin.project-rename/0.15", "expected_sources": sources, "symbol_id": parameter_id, "new_name": "Value"})
request_path = output / "request.json"
preview = cli("preview", "project-rename", project / "main.origin", request_path)
copy = Path(tempfile.mkdtemp(prefix="renamed-", dir=output))
for name, text in preview["new_sources"].items():
    (copy / name).write_text(text, encoding="utf-8", newline="\n")
assert cli("renamed-execution", "project-run", copy / "main.origin")["output"] == expected

# Unicode unsaved overlay keeps declaration/type parameter navigation exact.
sources["types.origin"] = "// unsaved বাংলা😀\r\n" + sources["types.origin"]
uris = {p: (project / p).as_uri() for p in sources}
text = sources["types.origin"]
start = text.index("fn unwrap_or<T")
use = text.index("fallback: T", start) + len("fallback: ")
query = {"textDocument": {"uri": uris["types.origin"]}, "position": position(text, use)}
messages = [request(1, "initialize", {"rootUri": project.as_uri(), "initializationOptions": {"entry": "main.origin"}, "capabilities": {"workspace": {"workspaceEdit": {"documentChanges": True}}}}), notify("initialized", {})]
for name, source in sources.items():
    messages.append(notify("textDocument/didOpen", {"textDocument": {"uri": uris[name], "languageId": "origin", "version": 3, "text": source}}))
messages += [request(2, "textDocument/definition", query), request(3, "textDocument/hover", {**query, "position": position(text, start + 3)}), request(4, "textDocument/rename", {**query, "newName": "Value"}), request(5, "shutdown", None), notify("exit", None)]
r = subprocess.run([str(binary("origin-lsp")), "--stdio"], input=b"".join(map(frame, messages)), capture_output=True, timeout=30)
assert r.returncode == 0 and not r.stderr, (r.returncode, r.stderr)
replies = read_frames(r.stdout)
by_id = {m["id"]: m for m in replies if "id" in m}
assert all("error" not in by_id[i] for i in range(1,6)), by_id
assert by_id[2]["result"]["range"]["start"] == position(text, start + len("fn unwrap_or<"))
assert "fn unwrap_or<T, E>" in by_id[3]["result"]["contents"]["value"]
changes = by_id[4]["result"]["documentChanges"]
assert len(changes) == 1 and changes[0]["textDocument"]["version"] == 3
changed = text
for edit in sorted(changes[0]["edits"], key=lambda e: offset(text, e["range"]["start"]), reverse=True):
    a,b = offset(text, edit["range"]["start"]),offset(text, edit["range"]["end"])
    assert text[a:b] == "T"
    changed = changed[:a] + edit["newText"] + changed[b:]
(copy / "types.origin").write_text(changed, encoding="utf-8", newline="\n")
assert cli("lsp-renamed-execution", "project-run", copy / "main.origin")["output"] == expected
(output / "lsp-transcript.txt").write_text(json.dumps({"client":messages,"server":replies},ensure_ascii=False,indent=2)+"\n",encoding="utf-8",newline="\n")
for name, data in originals.items(): assert (project / name).read_bytes() == data
print("Generic record/Option/Result/functions: inferred and contextual source execution, exact metadata, CLI and Unicode LSP parameter rename preserve output.")
