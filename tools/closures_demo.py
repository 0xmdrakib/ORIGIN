"""Independent explicit-capture, ordered callback and Unicode LSP client."""
import json
from pathlib import Path
import random
import subprocess
import tempfile
from demo_support import ARTIFACT_ROOT, ROOT, binary
from editor_demo import frame, read_frames, position, offset, request, notify

output = ARTIFACT_ROOT / "closures-demo"
output.mkdir(parents=True, exist_ok=True)
project = ROOT / "examples/closures"
originals = {p.name: p.read_bytes() for p in project.glob("*.origin")}
expected = ["[5, 7, 9]", "[7, 9]", "16", "26", "ORIGIN", "13"]


def save(name, value):
    (output / (name + ".json")).write_text(json.dumps(value, ensure_ascii=False, indent=2) + "\n", encoding="utf-8", newline="\n")
    return value


def cli(name, *args, status=0):
    result = subprocess.run([str(binary()), *map(str, args), "--json"], capture_output=True, timeout=30)
    assert result.returncode == status and not result.stderr, (result.returncode, result.stdout, result.stderr)
    return save(name, json.loads(result.stdout))


for name in originals:
    result = subprocess.run([str(binary()), "fmt", str(project / name), "--check"], capture_output=True, timeout=30)
    assert result.returncode == 0, (name, result.stdout, result.stderr)
inspection = cli("inspection", "project-inspect", project / "main.origin")
assert inspection["schema_version"] == "origin.project/0.16"
modules = {m["path"]: m for m in inspection["modules"]}
sources = {p: m["source"] for p, m in modules.items()}
assert cli("execution", "project-run", project / "main.origin")["output"] == expected
cli("ast", "ast", project / "main.origin")
cli("factories-ast", "ast", project / "factories.origin")
effects = cli("effects", "project-effects", project / "main.origin")
assert effects["schema_version"] == "origin.effects/0.8"
closures = [(p, c) for p, m in modules.items() for c in m["semantic"]["closures"]]
assert len(closures) == 5
assert len(effects["function_value_targets"]) == 5
assert set(effects["function_value_targets"]) == {c["symbol_id"] for _, c in closures}
assert sum(n["kind"] == "closure" for n in effects["nodes"]) == 5
symbol_index = {s["id"]: s for m in modules.values() for s in m["semantic"]["symbols"]}
for path, closure in closures:
    assert symbol_index[closure["symbol_id"]]["kind"] == "closure"
    assert sources[path][closure["keyword"]["start"]:closure["keyword"]["end"]] == "fn"
    for capture in closure["captures"]:
        assert capture["mode"] == "copy_immutable"
        assert capture["ty"] == symbol_index[capture["symbol_id"]]["ty"]
        assert any(r["symbol_id"] == capture["symbol_id"] and r["span"] == capture["span"] and r["role"] == "capture" for r in modules[path]["semantic"]["references"])
        assert any(r["symbol_id"] == capture["symbol_id"] and r["owner"] == closure["symbol_id"] and r["role"] == "capture_read" for r in modules[path]["semantic"]["references"])

work = Path(tempfile.mkdtemp(prefix="oracle-", dir=output))
rng = random.Random(1801)
for case in range(40):
    values = [rng.randrange(-10, 11) for _ in range(case % 13)]
    factor, captured_offset, threshold = rng.randrange(-3, 4), rng.randrange(-8, 9), rng.randrange(-10, 11)
    mapped = [n * factor + captured_offset for n in values]
    kept = [n for n in mapped if n > threshold]
    source = f'import "std:list" as list;var amount={captured_offset};let factor={factor};let limit={threshold};'
    source += 'let transform=fn [amount,factor](value:Int)->Int{print(value);return value*factor+amount;};amount=999;'
    source += f'let input:List<Int>={json.dumps(values)};let mapped=list.map(input,transform);let kept=list.filter(mapped,fn [limit](value:Int)->Bool{{return value>limit;}});print(mapped);print(kept);print(list.fold(kept,0,fn [](sum:Int,value:Int)->Int{{return sum+value;}}));'
    entry = work / "main.origin"
    entry.write_text(source, encoding="utf-8", newline="\n")
    result = cli(f"oracle-{case:02d}", "project-run", entry)
    assert result["output"] == [str(n) for n in values] + [json.dumps(mapped), json.dumps(kept), str(sum(kept))], (case, result)

for name, source, code in [
    ("missing-capture", 'let op=fn [missing](){};', "E0292"),
    ("duplicate-capture", 'let value=1;let op=fn [value,value](){};', "E0292"),
    ("implicit-capture", 'let value=1;let op=fn []()->Int{return value;};', "E0206"),
    ("capture-write", 'var value=1;let op=fn [value](){value=2;};', "E0293"),
    ("resource-capture", 'import "std:fs" as fs;fn borrow(file:fs.ReadFile){let op=fn [file](){};}', "E0271"),
    ("resource-signature", 'import "std:fs" as fs;let op=fn [](file:fs.ReadFile){};', "E0271"),
    ("bootstrap", 'import "std:fs" as fs;let op=fn [](){fs.read_root();};', "E0261"),
]:
    entry = work / "main.origin"
    entry.write_text(source, encoding="utf-8", newline="\n")
    assert cli(name, "project-check", entry, status=1)["diagnostics"][0]["code"] == code

target = next(s for s in modules["main.origin"]["semantic"]["symbols"] if s["name"] == "offset")
save("request", {"schema_version": "origin.project-rename/0.15", "expected_sources": sources, "symbol_id": target["id"], "new_name": "amount"})
preview = cli("preview", "project-rename", project / "main.origin", output / "request.json")
copy = Path(tempfile.mkdtemp(prefix="renamed-", dir=output))
for name in originals:
    (copy / name).write_text(preview["new_sources"][name], encoding="utf-8", newline="\n")
assert cli("renamed-execution", "project-run", copy / "main.origin")["output"] == expected

sources["main.origin"] = "// unsaved বাংলা😀\r\n" + sources["main.origin"]
uris = {p: (project / p).as_uri() for p in originals}
text = sources["main.origin"]
capture = text.index("fn [offset]") + len("fn [")
query = {"textDocument": {"uri": uris["main.origin"]}, "position": position(text, capture)}
keyword_query = {**query, "position": position(text, text.index("fn [offset]"))}
messages = [request(1, "initialize", {"rootUri": project.as_uri(), "initializationOptions": {"entry": "main.origin"}, "capabilities": {"workspace": {"workspaceEdit": {"documentChanges": True}}}}), notify("initialized", {})]
for name in originals:
    messages.append(notify("textDocument/didOpen", {"textDocument": {"uri": uris[name], "languageId": "origin", "version": 3, "text": sources[name]}}))
messages += [request(2, "textDocument/definition", query), request(3, "textDocument/hover", query), request(4, "textDocument/rename", {**query, "newName": "amount"}), request(5, "textDocument/hover", keyword_query), request(6, "textDocument/prepareRename", keyword_query), request(7, "origin/effects", {})]
broken = text.replace("return value * 2 + offset;", "offset = 1; return value * 2 + offset;")
assert broken != text
messages += [notify("textDocument/didChange", {"textDocument": {"uri": uris["main.origin"], "version": 4}, "contentChanges": [{"text": broken}]}), request(8, "origin/effects", {}), notify("textDocument/didChange", {"textDocument": {"uri": uris["main.origin"], "version": 5}, "contentChanges": [{"text": text}]}), request(9, "origin/effects", {}), request(10, "shutdown", None), notify("exit", None)]
result = subprocess.run([str(binary("origin-lsp")), "--stdio"], input=b"".join(map(frame, messages)), capture_output=True, timeout=30)
assert result.returncode == 0 and not result.stderr, (result.returncode, result.stderr)
replies = read_frames(result.stdout)
by_id = {m["id"]: m for m in replies if "id" in m}
assert all("error" not in by_id[i] for i in [1, 2, 3, 4, 5, 7, 9, 10]), by_id
assert by_id[2]["result"]["range"]["start"] == position(text, text.index("var offset") + len("var "))
assert "copy_immutable" in by_id[3]["result"]["contents"]["value"]
assert "anonymous declaration is read-only" in by_id[5]["result"]["contents"]["value"]
assert "error" in by_id[6] and "error" in by_id[8]
assert by_id[7]["result"] == by_id[9]["result"]
save("lsp-effects", by_id[7]["result"])
changes = by_id[4]["result"]["documentChanges"]
assert len(changes) == 1 and changes[0]["textDocument"]["version"] == 3 and len(changes[0]["edits"]) == 4
changed = text
for edit in sorted(changes[0]["edits"], key=lambda e: offset(text, e["range"]["start"]), reverse=True):
    a, b = offset(text, edit["range"]["start"]), offset(text, edit["range"]["end"])
    assert text[a:b] == "offset"
    changed = changed[:a] + edit["newText"] + changed[b:]
for name in originals:
    (copy / name).write_text(changed if name == "main.origin" else sources[name], encoding="utf-8", newline="\n")
assert cli("lsp-renamed-execution", "project-run", copy / "main.origin")["output"] == expected
(output / "lsp-transcript.txt").write_text(json.dumps({"client": messages, "server": replies}, ensure_ascii=False, indent=2) + "\n", encoding="utf-8", newline="\n")
for name, data in originals.items():
    assert (project / name).read_bytes() == data
print("Explicit closures: 40 independent ordered/snapshot oracles, exact captures/effects, boundary rejection, checked rename and Unicode LSP readonly/repair preserve output.")
