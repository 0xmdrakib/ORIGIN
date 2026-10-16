"""Independent writer/finalization CLI/LSP client with streamed output and partial-effect oracles."""
import json
from pathlib import Path
import random
import subprocess
import tempfile
from demo_support import ARTIFACT_ROOT, ROOT, binary
from editor_demo import frame, read_frames, position, offset, request, notify

output = ARTIFACT_ROOT / "writers-demo"
output.mkdir(parents=True, exist_ok=True)
project = ROOT / "examples/writers"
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
resource_symbols = {s["name"]: s for s in library["semantic"]["symbols"] if s["kind"] == "resource"}
assert set(resource_symbols) == {"ReadFile", "WriteFile"}
assert next(s for s in library["semantic"]["symbols"] if s["name"] == "finish")["resource_finalizer"]
contracts = modules["task.origin"]["semantic"]["resource_scopes"]
assert len(contracts) == 2 and {c["protocol"] for c in contracts} == {"read", "write"}
for c in contracts:
    raw = sources["task.origin"].encode("utf-8")
    assert raw[c["keyword"]["start"]:c["keyword"]["end"]] == b"using"
    write = c["protocol"] == "write"
    name = "WriteFile" if write else "ReadFile"
    opened = "WriteOpenResult" if write else "ReadOpenResult"
    error = next(s["ty"] for s in modules["std:fs" if write else "std:io"]["semantic"]["symbols"] if s["name"] == ("WriteError" if write else "Error"))
    assert c["resource_type"] == resource_symbols[name]["ty"]
    assert c["open_type"] == next(s["ty"] for s in library["semantic"]["symbols"] if s["name"] == opened)
    assert c["error_type"] == error and c["release"] == "scope_exit_all_control_paths"
    assert c["finalization"] == ("explicit_finish_before_success" if write else "none")
    binding = next(s for s in modules["task.origin"]["semantic"]["symbols"] if s["id"] == c["binding"])
    assert binding["kind"] == "resource_binding" and not binding["mutable"] and binding["ty"] == c["resource_type"]
cli("ast", "ast", project / "task.origin")
assert len(cli("fs-ast", "ast", ROOT / "compiler/stdlib/fs.origin")["program"]["opaques"]) == 2
effects = cli("effects", "project-effects", project / "main.origin")
assert effects["schema_version"] == "origin.effects/0.8" and len(effects["effect_universe"]) == 8
assert effects["potential_grants"] == ["read", "create"]
reached = [n for n in effects["nodes"] if n["entry_reachable"]]
assert not any(s["authority"] == "ambient" for n in reached for s in n["sites"])
assert any(s["authority"] == "argument" and s["authority_argument"] == 0 for n in reached for s in n["sites"])
assert any(s["authority"] == "entry" and s["authority_argument"] is None for n in reached for s in n["sites"])
assert {s["target"] for n in reached for s in n["sites"] if s["effect"] == "resource_close"} == {"implicit:close_read", "implicit:close_write"}
assert any(s["effect"] == "resource_finish" for n in reached for s in n["sites"])
denied = cli("denied", "project-run", project / "main.origin", "--explicit-io")
assert denied["output"] == ["AuthorityDenied{}"] and denied["io"]["attempted_operations"] == 0
assert denied["io"]["authority"]["attempted_operations"] == 1 and denied["io"]["policy"] == "explicit_authority"


def validate_ledger(report):
    io, scopes, pending, active, closed, totals, finished = report["io"], {}, {}, {}, {}, {}, {}
    r = io["resources"]
    events = sorted(io["authority"]["events"] + io["events"] + r["events"], key=lambda e: e["sequence"])
    assert len({e["sequence"] for e in events}) == len(events)
    peak = opened = 0
    for e in events:
        if "path" in e:
            assert e["path_bytes"] == len(e["path"].encode()) and not e["path_truncated"]
        if "scope" in e:
            if e["parent"] is not None: assert e["parent"] in scopes
            if e["scope"] is not None:
                assert e["scope"] not in scopes and e["outcome"]["status"] == "ok"
                scopes[e["scope"]] = e
        elif "reason" in e:
            key = e["resource"]
            assert e["authority_scope"] in scopes
            if e["operation"] in ("open_read", "open_write"):
                assert key in pending and key not in active and key not in closed and e["reason"] is None and e["finalization"] is None
                assert pending.pop(key) == e["authority_scope"]
                active[key] = e
                opened += 1
                peak = max(peak, len(active))
            else:
                assert key in active and e["reason"] is not None
                first = active.pop(key)
                assert first["authority_scope"] == e["authority_scope"]
                if first["operation"] == "open_write":
                    assert e["operation"] == "close_write"
                    f = e["finalization"]
                    assert f["created"] and f["bytes"] == totals.get(key, 0)
                    if f["status"] == "finished": assert key in finished and finished[key]["status"] == "ok" and f["error"] is None
                    if f["status"] == "failed": assert key in finished and finished[key]["status"] == "error" and f["error"] == finished[key]["error"]
                    if f["status"] == "aborted": assert key not in finished
                else:
                    assert e["operation"] == "close_read" and e["finalization"] is None
                closed[key] = e
        else:
            if e["authority_scope"] is not None: assert e["authority_scope"] in scopes
            key, op = e["resource"], e["operation"]
            if op in ("open_read", "open_write") and e["outcome"]["status"] == "ok":
                assert key is not None and key not in pending and key not in active and key not in closed
                pending[key] = e["authority_scope"]
                assert e["created"] == (op == "open_write")
            elif op in ("read_line", "write_text", "finish_write"):
                assert key in active and active[key]["authority_scope"] == e["authority_scope"]
                if op == "write_text": totals[key] = totals.get(key, 0) + e["transferred_bytes"]
                if op == "finish_write": assert key not in finished; finished[key] = e["outcome"]
    assert not active and not pending and r["live_handles"] == 0
    assert r["opened_handles"] == r["closed_handles"] == opened == len(closed) and r["peak_handles"] == peak
    for status in ("finished", "failed", "aborted"):
        assert r[status + "_writers"] == sum(e["finalization"] is not None and e["finalization"]["status"] == status for e in closed.values())
    assert len(r["events"]) == 2 * opened <= 512
    assert io["bytes_read"] == sum(e["transferred_bytes"] for e in io["events"] if e["operation"] in ("read_text", "read_line"))
    assert io["bytes_written"] == sum(e["transferred_bytes"] for e in io["events"] if e["operation"] in ("write_text_new", "write_text"))
    return scopes


def case(name, text, expected, *, entry=project / "main.origin", existing=None, read=True, create=True, explicit=True, invalid_directory=False, status=0):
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
    report = cli(name, *args, status=status)
    assert report.get("output") == expected, (name, report)
    validate_ledger(report)
    return report, target


report, target = case("success", "3\n-2\n6\n", ["sum=7"])
assert target.read_bytes() == b"3\n-2\n6\nsum=7"
assert report["io"]["bytes_read"] == 7 and report["io"]["bytes_written"] == 12
assert [e["operation"] for e in report["io"]["authority"]["events"]] == ["acquire_read", "acquire_create", "narrow_read", "narrow_create"]
assert [e["path"] for e in report["io"]["authority"]["events"]] == ["", "", "inbox", "outbox"]
assert report["io"]["events"][0]["authority_scope"] == 3 and report["io"]["events"][-1]["authority_scope"] == 4
assert report["io"]["resources"]["events"][-1]["reason"] == "return"
success_io = report["io"]
assert [e["resource"] for e in success_io["resources"]["events"] if e["reason"] is not None] == [2, 1]
report, target = case("invalid-row", "4\nbad\n8\n", ["row=2: invalid decimal character at position 0"])
assert target.read_bytes() == b"4\n" and report["io"]["attempted_operations"] == 5
assert report["io"]["resources"]["aborted_writers"] == 1
report, target = case("missing-scope", "", ["NotFound{}"], invalid_directory=True)
assert not target.exists() and report["io"]["attempted_operations"] == 0
report, target = case("create-denied", "1\n", ["AuthorityDenied{}"], create=False)
assert not target.exists() and report["io"]["attempted_operations"] == 0
assert report["io"]["authority"]["attempted_operations"] == 2
report, target = case("already-exists", "1\n", ["AlreadyExists{}", "created=false, bytes=0"], existing=b"preserved")
assert target.read_bytes() == b"preserved"

# A trap after publication keeps the write and the earlier successful close.
post = Path(tempfile.mkdtemp(prefix="post-write-", dir=output))
for name, data in originals.items():
    (post / name).write_bytes(data + (b"\nassert(false);\n" if name == "main.origin" else b""))
folder = Path(tempfile.mkdtemp(prefix="trap-data-", dir=output))
reads, writes = folder / "reads", folder / "writes"
(reads / "inbox").mkdir(parents=True)
(writes / "outbox").mkdir(parents=True)
(reads / "inbox/input.txt").write_bytes(b"3\n4\n")
report = cli("post-write-trap", "project-run", post / "main.origin", "--explicit-io", "--allow-read", reads, "--allow-create", writes, status=1)
validate_ledger(report)
assert (writes / "outbox/report.txt").read_bytes() == b"3\n4\nsum=7"
assert report["io"]["resources"]["events"][-1]["reason"] == "return"
assert report["io"]["resources"]["finished_writers"] == 1 and report["io"]["bytes_written"] == 9

missing = Path(tempfile.mkdtemp(prefix="missing-finish-", dir=output))
for name, data in originals.items():
    text_data = data.decode("utf-8")
    if name == "task.origin": text_data = text_data.replace("match fs.finish(writer)", "match result.ok::<Int, fs.WriteError>(0)")
    (missing / name).write_text(text_data, encoding="utf-8", newline="\n")
report, target = case("missing-finish", "3\n4\n", None, entry=missing / "main.origin", status=1)
assert report["diagnostics"][0]["code"] == "E0280" and target.read_bytes() == b"3\n4\nsum=7"
assert report["io"]["resources"]["aborted_writers"] == 1

rng = random.Random(13013)
for number in range(64):
    values = [rng.randint(-99, 99) for _ in range(rng.randint(0, 8))]
    total = sum(values)
    report, target = case(f"oracle-{number:02d}", "\n".join(map(str, values)) + "\n\n", [f"sum={total}"])
    assert target.read_bytes() == ("".join(f"{v}\n" for v in values) + f"sum={total}").encode("utf-8")
    assert report["io"]["authority"]["attempted_operations"] == 4 and report["io"]["attempted_operations"] == len(values) + max(1, len(values)) + 6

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
    ("forgery", 'import "std:fs" as fs;let forged=fs.ReadFile();', "E0260"),
    ("escape", 'import "std:fs" as fs;fn leak(file:fs.WriteFile)->fs.WriteFile{return file;}', "E0271"),
    ("borrow-finish", 'import "std:fs" as fs;import "std:result" as r;fn unsafe_finish(file:fs.WriteFile)->r.Result<Int,fs.WriteError>{return fs.finish(file);}', "E0281"),
    ("open-outside", 'import "std:fs" as fs;fn leak(root:fs.ReadDir){let opened=fs.open_read(root,"x");}', "E0270"),
    ("generic-escape", 'import "std:fs" as fs;fn identity<T>(x:T)->T{return x;}fn leak(file:fs.ReadFile){identity(file);}', "E0273"),
    ("bootstrap-helper", 'import "std:fs" as fs;import "std:result" as r;import "std:io" as io;fn leak()->r.Result<fs.ReadDir,io.Error>{return fs.read_root();}', "E0261"),
]:
    file = output / (name + ".origin")
    file.write_text(source, encoding="utf-8", newline="\n")
    result = cli(name, "project-check", file, status=1)
    assert result["diagnostics"][0]["code"] == code

# Typed parameter rename follows opaque contracts through separate copied files.
target = next(s for s in modules["task.origin"]["semantic"]["symbols"] if s["kind"] == "resource_binding" and s["name"] == "writer")
save("request", {"schema_version": "origin.project-rename/0.15", "expected_sources": sources, "symbol_id": target["id"], "new_name": "stream"})
preview = cli("preview", "project-rename", project / "main.origin", output / "request.json")
copy = Path(tempfile.mkdtemp(prefix="renamed-", dir=output))
for name in file_names:
    (copy / name).write_text(preview["new_sources"][name], encoding="utf-8", newline="\n")
report, target = case("renamed-execution", "3\n-2\n6\n", ["sum=7"], entry=copy / "main.origin")
assert target.read_bytes() == b"3\n-2\n6\nsum=7" and report["io"] == success_io

# Standard framed LSP queries operate on an exact Unicode overlay.
sources["task.origin"] = "// unsaved বাংলা😀\r\n" + sources["task.origin"]
text = sources["task.origin"]
uris = {p: (project / p).as_uri() for p in file_names}
type_query = {"textDocument": {"uri": uris["task.origin"]}, "position": position(text, text.index("using writer"))}
main_query = {"textDocument": {"uri": uris["task.origin"]}, "position": position(text, text.index("using writer") + len("using "))}
messages = [request(1, "initialize", {"rootUri": project.as_uri(), "initializationOptions": {"entry": "main.origin"}, "capabilities": {"workspace": {"workspaceEdit": {"documentChanges": True}}}}), notify("initialized", {})]
messages += [notify("textDocument/didOpen", {"textDocument": {"uri": uris["task.origin"], "languageId": "origin", "version": 4, "text": text}}), request(2, "textDocument/definition", type_query), request(3, "textDocument/hover", main_query), request(4, "origin/virtualDocument", {"uri": "origin-stdlib:/fs.origin"}), request(5, "textDocument/prepareRename", type_query), request(6, "origin/effects", {})]
broken = text + '\nfn unsafe_finish(file:fs.WriteFile)->result.Result<Int,fs.WriteError>{return fs.finish(file);}\n'
assert broken != text
messages += [notify("textDocument/didChange", {"textDocument": {"uri": uris["task.origin"], "version": 5}, "contentChanges": [{"text": broken}]}), request(7, "origin/effects", {}), notify("textDocument/didChange", {"textDocument": {"uri": uris["task.origin"], "version": 6}, "contentChanges": [{"text": text}]}), request(8, "origin/effects", {}), request(10, "textDocument/rename", {**main_query, "newName": "stream"}), request(9, "shutdown", None), notify("exit", None)]
r = subprocess.run([str(binary("origin-lsp")), "--stdio"], input=b"".join(map(frame, messages)), capture_output=True, timeout=30)
assert r.returncode == 0 and not r.stderr, (r.returncode, r.stderr)
replies = read_frames(r.stdout)
by_id = {m["id"]: m for m in replies if "id" in m}
for number in [1, 2, 3, 4, 6, 8, 9, 10]:
    assert "error" not in by_id[number], by_id[number]
assert by_id[2]["result"]["uri"] == "origin-stdlib:/fs.origin"
assert "closed on every exit from its using block" in by_id[3]["result"]["contents"]["value"]
assert by_id[4]["result"]["text"] == library["source"] and by_id[4]["result"]["readOnly"]
assert by_id[5]["error"]["code"] == -32803 and by_id[7]["error"]["code"] == -32803
assert by_id[6]["result"] == by_id[8]["result"]
save("lsp-effects", by_id[8]["result"])
changes = by_id[10]["result"]["documentChanges"]
assert len(changes) == 1 and changes[0]["textDocument"]["uri"] == uris["task.origin"]
assert changes[0]["textDocument"]["version"] == 6
updated = text
edits = changes[0]["edits"]
for edit in sorted(edits, key=lambda e: offset(text, e["range"]["start"]), reverse=True):
    start, end = offset(text, edit["range"]["start"]), offset(text, edit["range"]["end"])
    updated = updated[:start] + edit["newText"] + updated[end:]
lsp_copy = Path(tempfile.mkdtemp(prefix="lsp-renamed-", dir=output))
for name in file_names:
    (lsp_copy / name).write_text(updated if name == "task.origin" else sources[name], encoding="utf-8", newline="\n")
report, target = case("lsp-renamed-execution", "3\n-2\n6\n", ["sum=7"], entry=lsp_copy / "main.origin")
assert target.read_bytes() == b"3\n-2\n6\nsum=7" and report["io"] == success_io

(output / "lsp-transcript.txt").write_text(json.dumps({"client": messages, "server": replies}, ensure_ascii=False, indent=2) + "\n", encoding="utf-8", newline="\n")
for name, data in originals.items():
    assert (project / name).read_bytes() == data
print("Writers: 64 streamed-output oracles; typed reader/writer protocols, balanced shared lifetimes, explicit finish, partial aborted output and missing-finalization rejection.")
print("CLI/LSP: close/finish query, readonly writer definitions, owned-binding hover, identical renamed traces and rejected borrowed finalization.")
