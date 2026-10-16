"""Independent CLI/framed-LSP propagation client and real-file value oracle."""
import json
from pathlib import Path
import random
import subprocess
import tempfile
from demo_support import ARTIFACT_ROOT, ROOT, binary
from editor_demo import frame, read_frames, position, offset, request, notify

output = ARTIFACT_ROOT / "propagation-demo"
output.mkdir(parents=True, exist_ok=True)
project = ROOT / "examples/propagation"
originals = {p.name: p.read_bytes() for p in project.glob("*.origin")}


def save(name, value):
    (output / (name + ".json")).write_text(json.dumps(value, ensure_ascii=False, indent=2) + "\n",
                                           encoding="utf-8", newline="\n")
    return value


def cli(name, *args, status=0):
    r = subprocess.run([str(binary()), *map(str, args), "--json"], capture_output=True, timeout=30)
    assert r.returncode == status and not r.stderr, (name, r.returncode, r.stdout, r.stderr)
    return save(name, json.loads(r.stdout))


for name in originals:
    r = subprocess.run([str(binary()), "fmt", str(project / name), "--check"], capture_output=True, timeout=30)
    assert r.returncode == 0, (name, r.stdout, r.stderr)
inspection = cli("inspection", "project-inspect", project / "main.origin")
assert inspection["schema_version"] == "origin.project/0.16"
modules = {m["path"]: m for m in inspection["modules"]}
sources = {p: m["source"] for p, m in modules.items()}
file_names = [p for p, m in modules.items() if not m["read_only"]]
symbols = {s["id"]: s for m in modules.values() for s in m["semantic"]["symbols"]}
contracts = modules["task.origin"]["semantic"]["propagations"]
assert len(contracts) == 4
for contract in contracts:
    a, b = contract["operator"]["start"], contract["operator"]["end"]
    assert sources["task.origin"].encode("utf-8")[a:b] == b"?"
    assert symbols[contract["function"]]["kind"] == "function"
    assert symbols[contract["success_variant"]]["name"] == "Ok"
    assert symbols[contract["error_variant"]]["name"] == "Err"
    assert symbols[contract["success_field"]]["name"] == "value"
    assert symbols[contract["error_field"]]["name"] == "error"
    assert contract["result_type"]["Enum"]["arguments"][0] == contract["value_type"]
    assert contract["result_type"]["Enum"]["arguments"][1] == contract["error_type"]
    assert contract["return_type"]["Enum"]["arguments"][1] == contract["error_type"]
assert modules["std:result"]["read_only"] and modules["std:result"]["source_kind"] == "bundled_standard_library"
cli("ast", "ast", project / "task.origin")
cli("result-ast", "ast", ROOT / "compiler/stdlib/result.origin")
effects = cli("effects", "project-effects", project / "main.origin")
assert effects["potential_grants"] == ["read", "create"]
denied = cli("denied", "project-run", project / "main.origin")
assert denied["output"] == ["AuthorityDenied{}"] and denied["io"]["attempted_operations"] == 1


def case(name, text, expected, *, entry=project / "main.origin", create=True, existing=None, missing=False, status=0):
    folder = Path(tempfile.mkdtemp(prefix=name + "-", dir=output))
    reads, writes = folder / "reads", folder / "writes"
    reads.mkdir()
    writes.mkdir()
    if not missing:
        (reads / "input.txt").write_bytes(text.encode("utf-8"))
    if existing is not None:
        (writes / "report.txt").write_bytes(existing)
    args = ["project-run", entry, "--allow-read", reads]
    if create:
        args += ["--allow-create", writes]
    report = cli(name, *args, status=status)
    if status == 0:
        assert report["output"] == expected, (name, report)
    return report, writes / "report.txt"


report, path = case("success", "3\n-2\n6\n", ["sum=7"])
assert path.read_bytes() == b"sum=7" and report["io"]["bytes_written"] == 5
assert report["io"]["bytes_read"] == len(b"3\n-2\n6\n")
assert report["io"]["attempted_operations"] == 2
report, path = case("invalid-row", "4\nbad\n8\n", ["row=2: invalid decimal character at position 0"])
assert not path.exists() and report["io"]["attempted_operations"] == 1
report, path = case("overflow-row", "9223372036854775808\n", ["row=1: integer out of range"])
assert not path.exists() and report["io"]["attempted_operations"] == 1
report, path = case("minimum-int", "-9223372036854775808\n", ["sum=-9223372036854775808"])
assert path.read_bytes() == b"sum=-9223372036854775808"
report, path = case("sum-overflow", "9223372036854775807\n1\n", [], status=1)
assert report["diagnostics"][0]["code"] == "E0302" and "output" not in report
assert not path.exists() and report["io"]["attempted_operations"] == 1
report, path = case("missing", "", ["NotFound{}"], missing=True)
assert not path.exists() and report["io"]["attempted_operations"] == 1
report, path = case("create-denied", "1\n", ["AuthorityDenied{}", "created=false, bytes=0"], create=False)
assert not path.exists() and report["io"]["attempted_operations"] == 2
report, path = case("already-exists", "1\n", ["AlreadyExists{}", "created=false, bytes=0"], existing=b"preserved")
assert path.read_bytes() == b"preserved" and report["io"]["bytes_written"] == 0

# A primitive trap after successful physical IO remains a trap, with its ledger.
trap = Path(tempfile.mkdtemp(prefix="trap-source-", dir=output))
for name in file_names:
    (trap / name).write_text(sources[name] + ("\nassert(false);\n" if name == "main.origin" else ""), encoding="utf-8", newline="\n")
report, path = case("post-write-trap", "1\n2\n", [], entry=trap / "main.origin", status=1)
assert report["diagnostics"][0]["code"] == "E0316" and "output" not in report
assert path.read_bytes() == b"sum=3" and report["io"]["events"][-1]["created"]

# Independent Python totals on actual files, including blank rows and signs.
rng = random.Random(12012)
for number in range(64):
    values = [rng.randint(-99, 99) for _ in range(rng.randint(0, 8))]
    text = "\n".join(" " + str(n) + " " for n in values) + "\n\n"
    total = sum(values)
    report, path = case(f"oracle-{number:02d}", text, [f"sum={total}"])
    assert path.read_bytes() == f"sum={total}".encode("utf-8")
    assert report["io"]["attempted_operations"] == 2

# Checked project edits retain the operator's error/return/field contracts.
target = next(s for s in modules["task.origin"]["semantic"]["symbols"] if s["name"] == "Error")
request_path = output / "request.json"
save("request", {"schema_version": "origin.project-rename/0.15", "expected_sources": sources,
                 "symbol_id": target["id"], "new_name": "Problem"})
preview = cli("preview", "project-rename", project / "main.origin", request_path)
copy = Path(tempfile.mkdtemp(prefix="renamed-", dir=output))
for name in file_names:
    (copy / name).write_text(preview["new_sources"][name], encoding="utf-8", newline="\n")
report, path = case("renamed-execution", "1\n2\n", ["sum=3"], entry=copy / "main.origin")
assert path.read_bytes() == b"sum=3"
stale = json.loads(request_path.read_text(encoding="utf-8"))
stale["expected_sources"]["task.origin"] += " "
(output / "stale-request.txt").write_text(json.dumps(stale), encoding="utf-8", newline="\n")
cli("stale", "project-rename", project / "main.origin", output / "stale-request.txt", status=1)

# Framed LSP: unsaved Unicode operator hover/definition, exact readonly source,
# versioned error-type rename, broken operand rejection and repaired effects.
sources["task.origin"] = "// unsaved বাংলা😀\r\n" + sources["task.origin"]
uris = {p: (project / p).as_uri() for p in file_names}
text = sources["task.origin"]
question = text.index("read(path)?") + len("read(path)")
query = {"textDocument": {"uri": uris["task.origin"]}, "position": position(text, question)}
messages = [request(1, "initialize", {"rootUri": project.as_uri(), "initializationOptions": {"entry": "main.origin"}, "capabilities": {"workspace": {"workspaceEdit": {"documentChanges": True}}}}), notify("initialized", {})]
versions = {"main.origin": 3, "task.origin": 4}
for name, version in versions.items():
    messages.append(notify("textDocument/didOpen", {"textDocument": {"uri": uris[name], "languageId": "origin", "version": version, "text": sources[name]}}))
error_query = {"textDocument": {"uri": uris["task.origin"]}, "position": position(text, text.index("enum Error") + len("enum "))}
virtual_uri = "origin-stdlib:/result.origin"
messages += [request(2, "textDocument/hover", query), request(3, "textDocument/definition", query),
             request(4, "origin/virtualDocument", {"uri": virtual_uri}), request(5, "textDocument/rename", {**error_query, "newName": "Problem"}),
             request(6, "textDocument/prepareRename", query)]
broken = text.replace("read(path)?", "1?", 1)
messages += [notify("textDocument/didChange", {"textDocument": {"uri": uris["task.origin"], "version": 5}, "contentChanges": [{"text": broken}]}), request(7, "textDocument/hover", query),
             notify("textDocument/didChange", {"textDocument": {"uri": uris["task.origin"], "version": 6}, "contentChanges": [{"text": text}]}), request(8, "origin/effects", {}),
             request(9, "shutdown", None), notify("exit", None)]
r = subprocess.run([str(binary("origin-lsp")), "--stdio"], input=b"".join(map(frame, messages)), capture_output=True, timeout=30)
assert r.returncode == 0 and not r.stderr, (r.returncode, r.stderr)
replies = read_frames(r.stdout)
by_id = {m["id"]: m for m in replies if "id" in m}
for number in [1, 2, 3, 4, 5, 8, 9]:
    assert "error" not in by_id[number], by_id[number]
assert by_id[6]["error"]["code"] == -32803 and by_id[7]["error"]["code"] == -32803
assert "? value: Text\nerror: task.origin::Error\nreturns from sum:" in by_id[2]["result"]["contents"]["value"]
assert by_id[3]["result"]["uri"] == virtual_uri
assert by_id[4]["result"]["text"] == modules["std:result"]["source"] and by_id[4]["result"]["readOnly"]
assert by_id[8]["result"]["sources"]["task.origin"] == text
assert by_id[8]["result"]["potential_grants"] == ["read", "create"]
save("lsp-effects", by_id[8]["result"])
for document in by_id[5]["result"]["documentChanges"]:
    name = next(p for p in file_names if uris[p] == document["textDocument"]["uri"])
    assert document["textDocument"]["version"] == versions.get(name)
    original = sources[name]
    changed = original
    replacements = [(offset(original, e["range"]["start"]), offset(original, e["range"]["end"]), e["newText"]) for e in document["edits"]]
    for a, b, replacement in sorted(replacements, reverse=True):
        assert original[a:b] == "Error"
        changed = changed[:a] + replacement + changed[b:]
    (copy / name).write_text(changed, encoding="utf-8", newline="\n")
report, path = case("lsp-renamed-execution", "3\n4\n", ["sum=7"], entry=copy / "main.origin")
assert path.read_bytes() == b"sum=7"
(output / "lsp-transcript.txt").write_text(json.dumps({"client": messages, "server": replies}, ensure_ascii=False, indent=2) + "\n", encoding="utf-8", newline="\n")
for name, data in originals.items():
    assert (project / name).read_bytes() == data
print("Propagation: 64 real-file host-oracle batches; typed read/row/write errors, skipped creation, preserved existing files and post-write trap ledger.")
print("CLI/LSP: exact operator contracts, Unicode unsaved hover/readonly definition, checked cross-file error-type rename, broken overlay rejection and repair.")
