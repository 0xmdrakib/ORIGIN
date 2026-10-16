"""Independent function-value/list oracle and framed Unicode LSP client."""
import json
from pathlib import Path
import random
import subprocess
import tempfile
from demo_support import ARTIFACT_ROOT, ROOT, binary
from editor_demo import frame, read_frames, position, offset, request, notify

output = ARTIFACT_ROOT / "functions-demo"
output.mkdir(parents=True, exist_ok=True)
project = ROOT / "examples/callbacks"
originals = {p.name: p.read_bytes() for p in project.glob("*.origin")}
expected = ["[1, 4, 9, 16, 25, 36]", "[4, 16, 36]", "56", '["4", "16", "36"]', "12", "49"]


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
assert modules["std:list"]["source"] == (ROOT / "compiler/stdlib/list.origin").read_text(encoding="utf-8")
assert cli("execution", "project-run", project / "main.origin")["output"] == expected
cli("ast", "ast", project / "main.origin")
cli("operations-ast", "ast", project / "operations.origin")
cli("list-ast", "ast", ROOT / "compiler/stdlib/list.origin")
effects = cli("effects", "project-effects", project / "main.origin")
assert effects["schema_version"] == "origin.effects/0.8"
assert len(effects["function_value_targets"]) == 5
assert sum(len(n["indirect_calls"]) for n in effects["nodes"]) == 5
identity = next(s for s in modules["main.origin"]["semantic"]["symbols"] if s["name"] == "identity")
assert identity["ty"] == {"Function": {"parameters": ["Int"], "result": "Int"}}
references = modules["main.origin"]["semantic"]["references"]
assert sum(r["role"] == "function_value" for r in references) == 6

# Independent seeded oracle checks empty/nonempty values, negatives, order,
# repeated callbacks and changing result type. Each program has fresh limits.
work = Path(tempfile.mkdtemp(prefix="oracle-", dir=output))
rng = random.Random(1701)
library = sources["operations.origin"]
for case in range(40):
    values = [rng.randrange(-20, 21) for _ in range(case % 15)]
    squares = [n * n for n in values]
    even = [n for n in squares if n % 2 == 0]
    body = library + '\nimport "std:list" as list;\n'
    body += f'let input:List<Int>={json.dumps(values)};let mapped=list.map(input,fn square);let kept=list.filter(mapped,fn even);print(mapped);print(kept);print(list.fold(kept,0,fn add));print(list.map(kept,fn render));'
    entry = work / "main.origin"
    entry.write_text(body, encoding="utf-8", newline="\n")
    report = cli(f"oracle-{case:02d}", "project-run", entry)
    assert report["output"] == [json.dumps(squares), json.dumps(even), str(sum(even)), json.dumps([str(n) for n in even])], (case, report)

for name, source, code in [
    ("signature", 'fn f(x:Int)->Int{return x;}let op:Fn(Text)->Int=fn f;', "E0203"),
    ("not-callable", 'let op=1;op(2);', "E0291"),
    ("intrinsic", 'let op=fn print;', "E0290"),
    ("bootstrap", 'import "std:fs" as fs;let op=fn fs.read_root;', "E0290"),
    ("finalizer", 'import "std:fs" as fs;let op=fn fs.finish;', "E0290"),
    ("resource", 'import "std:fs" as fs;let op=fn fs.read_line;', "E0271"),
]:
    entry = work / "main.origin"
    entry.write_text(source, encoding="utf-8", newline="\n")
    assert cli(name, "project-check", entry, status=1)["diagnostics"][0]["code"] == code

# Rename follows named function references and preserves callback execution.
target = next(s for s in modules["operations.origin"]["semantic"]["symbols"] if s["name"] == "square")
save("request", {"schema_version": "origin.project-rename/0.15", "expected_sources": sources, "symbol_id": target["id"], "new_name": "squared"})
preview = cli("preview", "project-rename", project / "main.origin", output / "request.json")
copy = Path(tempfile.mkdtemp(prefix="renamed-", dir=output))
for name in originals:
    (copy / name).write_text(preview["new_sources"][name], encoding="utf-8", newline="\n")
assert cli("renamed-execution", "project-run", copy / "main.origin")["output"] == expected

# Function-reference definition, callback-parameter hover/rename, virtual
# library source and effect invalidation all use a Unicode unsaved overlay.
sources["operations.origin"] = "// unsaved বাংলা😀\r\n" + sources["operations.origin"]
uris = {p: (project / p).as_uri() for p in originals}
text = sources["operations.origin"]
use = text.index("return operation(") + len("return ")
query = {"textDocument": {"uri": uris["operations.origin"]}, "position": position(text, use)}
main_text = sources["main.origin"]
reference_query = {"textDocument": {"uri": uris["main.origin"]}, "position": position(main_text, main_text.index("fn ops.square") + len("fn ops."))}
messages = [request(1, "initialize", {"rootUri": project.as_uri(), "initializationOptions": {"entry": "main.origin"}, "capabilities": {"workspace": {"workspaceEdit": {"documentChanges": True}}}}), notify("initialized", {})]
for name in originals:
    messages.append(notify("textDocument/didOpen", {"textDocument": {"uri": uris[name], "languageId": "origin", "version": 3, "text": sources[name]}}))
messages += [request(2, "textDocument/definition", reference_query), request(3, "textDocument/hover", query), request(4, "textDocument/rename", {**query, "newName": "transform"}), request(5, "origin/virtualDocument", {"uri": "origin-stdlib:/list.origin"}), request(6, "origin/effects", {})]
broken = text.replace("operation(value)", "operation(false)")
messages += [notify("textDocument/didChange", {"textDocument": {"uri": uris["operations.origin"], "version": 4}, "contentChanges": [{"text": broken}]}), request(7, "origin/effects", {}), notify("textDocument/didChange", {"textDocument": {"uri": uris["operations.origin"], "version": 5}, "contentChanges": [{"text": text}]}), request(8, "origin/effects", {}), request(9, "shutdown", None), notify("exit", None)]
result = subprocess.run([str(binary("origin-lsp")), "--stdio"], input=b"".join(map(frame, messages)), capture_output=True, timeout=30)
assert result.returncode == 0 and not result.stderr, (result.returncode, result.stderr)
replies = read_frames(result.stdout)
by_id = {m["id"]: m for m in replies if "id" in m}
assert all("error" not in by_id[i] for i in [1, 2, 3, 4, 5, 6, 8, 9]), by_id
assert by_id[2]["result"]["uri"] == uris["operations.origin"]
assert by_id[2]["result"]["range"]["start"] == position(text, text.index("fn square") + len("fn "))
assert "Fn(T) -> U" in by_id[3]["result"]["contents"]["value"]
assert "error" in by_id[7] and by_id[8]["result"] == by_id[6]["result"]
save("lsp-effects", by_id[6]["result"])
changes = by_id[4]["result"]["documentChanges"]
assert len(changes) == 1 and changes[0]["textDocument"]["version"] == 3
changed = text
for edit in sorted(changes[0]["edits"], key=lambda e: offset(text, e["range"]["start"]), reverse=True):
    a, b = offset(text, edit["range"]["start"]), offset(text, edit["range"]["end"])
    assert text[a:b] == "operation"
    changed = changed[:a] + edit["newText"] + changed[b:]
for name in originals:
    (copy / name).write_text(changed if name == "operations.origin" else sources[name], encoding="utf-8", newline="\n")
assert cli("lsp-renamed-execution", "project-run", copy / "main.origin")["output"] == expected
(output / "lsp-transcript.txt").write_text(json.dumps({"client": messages, "server": replies}, ensure_ascii=False, indent=2) + "\n", encoding="utf-8", newline="\n")
for name, data in originals.items():
    assert (project / name).read_bytes() == data
print("Function values: 40 independent list oracles, source types/effects, rejection boundaries, checked rename and Unicode LSP overlay/repair preserve execution.")
