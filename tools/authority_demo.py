"""Independent authority CLI/LSP client with scoped file and policy oracles."""
import json
from pathlib import Path
import random
import subprocess
import tempfile
from demo_support import ARTIFACT_ROOT, ROOT, binary
from editor_demo import frame, read_frames, position, offset, request, notify

output = ARTIFACT_ROOT / "authority-demo"
output.mkdir(parents=True, exist_ok=True)
project = ROOT / "examples/authority"
originals = {p.name: p.read_bytes() for p in project.glob("*.origin")}


def save(name, value):
    (output / (name + ".json")).write_text(json.dumps(value, ensure_ascii=False, indent=2) + "\n", encoding="utf-8", newline="\n")
    return value


def cli(name, *args, status=0):
    r = subprocess.run([str(binary()), *map(str, args), "--json"], capture_output=True, timeout=30)
    assert r.returncode == status and not r.stderr, (name, r.returncode, r.stdout, r.stderr)
    parsed = json.loads(r.stdout)
    if "io" in parsed:
        assert parsed["io"]["scoped_boundary"] == "directory_handles"
    return save(name, parsed)


for name in originals:
    r = subprocess.run([str(binary()), "fmt", str(project / name), "--check"], capture_output=True, timeout=30)
    assert r.returncode == 0, (name, r.stdout, r.stderr)
inspection = cli("inspection", "project-inspect", project / "main.origin")
modules = {m["path"]: m for m in inspection["modules"]}
sources = {p: m["source"] for p, m in modules.items()}
file_names = [p for p, m in modules.items() if not m["read_only"]]
library = modules["std:fs"]
assert library["source_kind"] == "bundled_standard_library" and library["read_only"]
opaque = [s for s in library["semantic"]["symbols"] if s["kind"] == "opaque"]
assert {s["name"] for s in opaque} == {"ReadDir", "CreateDir"}
assert {s["name"] for s in library["semantic"]["symbols"] if s.get("entry_only")} == {"read_root", "create_root"}
for symbol in opaque:
    assert symbol["ty"]["Opaque"]["id"] == symbol["id"]
    source = library["source"].encode("utf-8")
    assert source[symbol["declaration"]["start"]:symbol["declaration"]["end"]].decode("utf-8") == symbol["name"]
cli("ast", "ast", project / "task.origin")
assert len(cli("fs-ast", "ast", ROOT / "compiler/stdlib/fs.origin")["program"]["opaques"]) == 2
effects = cli("effects", "project-effects", project / "main.origin")
assert effects["schema_version"] == "origin.effects/0.8" and len(effects["effect_universe"]) == 8
assert effects["potential_grants"] == ["read", "create"]
reached = [n for n in effects["nodes"] if n["entry_reachable"]]
assert not any(s["authority"] == "ambient" for n in reached for s in n["sites"])
assert any(s["authority"] == "argument" and s["authority_argument"] == 0 for n in reached for s in n["sites"])
assert any(s["authority"] == "entry" and s["authority_argument"] is None for n in reached for s in n["sites"])
denied = cli("denied", "project-run", project / "main.origin", "--explicit-io")
assert denied["output"] == ["AuthorityDenied{}"] and denied["io"]["attempted_operations"] == 0
assert denied["io"]["authority"]["attempted_operations"] == 1 and denied["io"]["policy"] == "explicit_authority"


def validate_ledger(report):
    io = report["io"]
    scopes = {}
    events = sorted(io["authority"]["events"] + io["events"], key=lambda e: e["sequence"])
    assert len({e["sequence"] for e in events}) == len(events)
    for event in events:
        assert event["path_bytes"] == len(event["path"].encode("utf-8")) and not event["path_truncated"]
        if "scope" in event:
            if event["parent"] is not None:
                assert event["parent"] in scopes
            if event["scope"] is not None:
                assert event["outcome"]["status"] == "ok" and event["scope"] not in scopes
                scopes[event["scope"]] = event
        elif event["authority_scope"] is not None:
            assert event["authority_scope"] in scopes
    return scopes


def case(name, text, expected, *, entry=project / "main.origin", existing=None, read=True, create=True, explicit=True, invalid_directory=False):
    folder = Path(tempfile.mkdtemp(prefix=name + "-", dir=output))
    reads, writes = folder / "reads", folder / "writes"
    reads.mkdir()
    writes.mkdir()
    (reads / "inbox").mkdir()
    (writes / "outbox").mkdir()
    (reads / "inbox/input.txt").write_text(text, encoding="utf-8", newline="\n")
    (reads / "secret.txt").write_text("private", encoding="utf-8", newline="\n")
    if invalid_directory:
        (reads / "inbox/input.txt").unlink()
        (reads / "inbox").rmdir()
    target = writes / "outbox/report.txt"
    if existing is not None:
        target.write_bytes(existing)
    args = ["project-run", entry]
    if read:
        args += ["--allow-read", reads]
    if explicit:
        args += ["--explicit-io"]
    if create:
        args += ["--allow-create", writes]
    report = cli(name, *args)
    assert report["output"] == expected, (name, report)
    validate_ledger(report)
    return report, target


report, target = case("success", "3\n-2\n6\n", ["sum=7"])
assert target.read_bytes() == b"sum=7"
assert report["io"]["bytes_read"] == 7 and report["io"]["bytes_written"] == 5
assert [e["operation"] for e in report["io"]["authority"]["events"]] == ["acquire_read", "acquire_create", "narrow_read", "narrow_create"]
assert [e["path"] for e in report["io"]["authority"]["events"]] == ["", "", "inbox", "outbox"]
assert [e["authority_scope"] for e in report["io"]["events"]] == [3, 4]
report, target = case("invalid-row", "4\nbad\n8\n", ["row=2: invalid decimal character at position 0"])
assert not target.exists() and report["io"]["attempted_operations"] == 1
report, target = case("missing-scope", "", ["NotFound{}"], invalid_directory=True)
assert not target.exists() and report["io"]["attempted_operations"] == 0
report, target = case("create-denied", "1\n", ["AuthorityDenied{}"], create=False)
assert not target.exists() and report["io"]["attempted_operations"] == 0
assert report["io"]["authority"]["attempted_operations"] == 2
report, target = case("already-exists", "1\n", ["AlreadyExists{}", "created=false, bytes=0"], existing=b"preserved")
assert target.read_bytes() == b"preserved"

rng = random.Random(13013)
for number in range(64):
    values = [rng.randint(-99, 99) for _ in range(rng.randint(0, 8))]
    total = sum(values)
    report, target = case(f"oracle-{number:02d}", "\n".join(map(str, values)) + "\n\n", [f"sum={total}"])
    assert target.read_bytes() == f"sum={total}".encode("utf-8")
    assert report["io"]["authority"]["attempted_operations"] == 4 and report["io"]["attempted_operations"] == 2

# The same helper is denied in explicit mode; legacy-compatible execution
# intentionally demonstrates why merely passing a narrowed token is insufficient.
probe = Path(tempfile.mkdtemp(prefix="probe-", dir=output)) / "main.origin"
probe.write_text('import "std:fs" as fs;import "std:io" as io;import "std:result" as r;fn helper(root:fs.ReadDir){match io.read_text("secret.txt"){io.ReadResult::Ok{text:t}=>{print(t);}io.ReadResult::Err{error:e}=>{print(e);}}match fs.read_text(root,"../secret.txt"){r.Result::Ok{value:_}=>{assert(false);}r.Result::Err{error:e}=>{print(e);}}}match fs.read_root(){r.Result::Ok{value:root}=>{match fs.read_scope(root,"inbox"){r.Result::Ok{value:child}=>{helper(child);}r.Result::Err{error:e}=>{print(e);}}}r.Result::Err{error:e}=>{print(e);}}', encoding="utf-8", newline="\n")
report, _ = case("explicit-probe", "", ["AuthorityDenied{}", "InvalidPath{}"], entry=probe)
assert all(e["outcome"]["status"] == "error" for e in report["io"]["events"])
report, _ = case("compatible-probe", "", ["private", "InvalidPath{}"], entry=probe, explicit=False)
assert report["io"]["policy"] == "ambient_compatible"
assert report["io"]["events"][0]["authority_scope"] is None

# Source forgery and helper bootstrap fail before any execution.
for name, source, code in [
    ("forgery", 'import "std:fs" as fs;let forged=fs.ReadDir();', "E0260"),
    ("bootstrap-helper", 'import "std:fs" as fs;import "std:result" as r;import "std:io" as io;fn leak()->r.Result<fs.ReadDir,io.Error>{return fs.read_root();}', "E0261"),
]:
    file = output / (name + ".origin")
    file.write_text(source, encoding="utf-8", newline="\n")
    result = cli(name, "project-check", file, status=1)
    assert result["diagnostics"][0]["code"] == code

# Typed parameter rename follows opaque contracts through separate copied files.
target = next(s for s in modules["task.origin"]["semantic"]["symbols"] if s["name"] == "sum")
save("request", {"schema_version": "origin.project-rename/0.15", "expected_sources": sources, "symbol_id": target["id"], "new_name": "summarize"})
preview = cli("preview", "project-rename", project / "main.origin", output / "request.json")
copy = Path(tempfile.mkdtemp(prefix="renamed-", dir=output))
for name in file_names:
    (copy / name).write_text(preview["new_sources"][name], encoding="utf-8", newline="\n")
report, target = case("renamed-execution", "2\n5\n", ["sum=7"], entry=copy / "main.origin")
assert target.read_bytes() == b"sum=7"

# Standard framed LSP queries operate on an exact Unicode overlay.
sources["task.origin"] = "// unsaved বাংলা😀\r\n" + sources["task.origin"]
text = sources["task.origin"]
uris = {p: (project / p).as_uri() for p in file_names}
type_query = {"textDocument": {"uri": uris["task.origin"]}, "position": position(text, text.index("ReadDir"))}
main_query = {"textDocument": {"uri": uris["main.origin"]}, "position": position(sources["main.origin"], sources["main.origin"].index("read_root"))}
messages = [request(1, "initialize", {"rootUri": project.as_uri(), "initializationOptions": {"entry": "main.origin"}, "capabilities": {"workspace": {"workspaceEdit": {"documentChanges": True}}}}), notify("initialized", {})]
messages += [notify("textDocument/didOpen", {"textDocument": {"uri": uris["task.origin"], "languageId": "origin", "version": 4, "text": text}}), request(2, "textDocument/definition", type_query), request(3, "textDocument/hover", main_query), request(4, "origin/virtualDocument", {"uri": "origin-stdlib:/fs.origin"}), request(5, "textDocument/prepareRename", type_query), request(6, "origin/effects", {})]
broken = text + '\nfn leak(){let root=fs.read_root();}\n'
messages += [notify("textDocument/didChange", {"textDocument": {"uri": uris["task.origin"], "version": 5}, "contentChanges": [{"text": broken}]}), request(7, "origin/effects", {}), notify("textDocument/didChange", {"textDocument": {"uri": uris["task.origin"], "version": 6}, "contentChanges": [{"text": text}]}), request(8, "origin/effects", {}), request(9, "shutdown", None), notify("exit", None)]
r = subprocess.run([str(binary("origin-lsp")), "--stdio"], input=b"".join(map(frame, messages)), capture_output=True, timeout=30)
assert r.returncode == 0 and not r.stderr, (r.returncode, r.stderr)
replies = read_frames(r.stdout)
by_id = {m["id"]: m for m in replies if "id" in m}
for number in [1, 2, 3, 4, 6, 8, 9]:
    assert "error" not in by_id[number], by_id[number]
assert by_id[2]["result"]["uri"] == "origin-stdlib:/fs.origin"
assert "entry only: acquire authority here" in by_id[3]["result"]["contents"]["value"]
assert by_id[4]["result"]["text"] == library["source"] and by_id[4]["result"]["readOnly"]
assert by_id[5]["error"]["code"] == -32803 and by_id[7]["error"]["code"] == -32803
assert by_id[6]["result"] == by_id[8]["result"]
save("lsp-effects", by_id[8]["result"])
(output / "lsp-transcript.txt").write_text(json.dumps({"client": messages, "server": replies}, ensure_ascii=False, indent=2) + "\n", encoding="utf-8", newline="\n")
for name, data in originals.items():
    assert (project / name).read_bytes() == data
print("Authority: 64 scoped-file sum oracles; separate opaque read/create grants, bounded parent/scope ledger, failed forgery/bootstrap and no ambient bypass in explicit mode.")
print("CLI/LSP: eight-tag authority/resource-aware query, exact readonly opaque definitions, entry-only hover, checked copied rename and broken-overlay repair.")
