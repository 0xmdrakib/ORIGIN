"""Independent CLI/LSP host-effect query client; no original source mutations."""
import json
from pathlib import Path
import subprocess
import tempfile

from demo_support import ARTIFACT_ROOT, ROOT, binary

output = ARTIFACT_ROOT / "effects-demo"
output.mkdir(parents=True, exist_ok=True)
project = ROOT / "examples/effects"
originals = {p.name: p.read_bytes() for p in project.glob("*.origin")}
for name in originals:
    formatted = subprocess.run([str(binary()), "fmt", str(project / name), "--check"],
                               cwd=ROOT, capture_output=True, timeout=30)
    assert formatted.returncode == 0, (name, formatted.stdout, formatted.stderr)


def save(name, value):
    (output / (name + ".json")).write_text(json.dumps(value, ensure_ascii=False, indent=2) + "\n",
                                           encoding="utf-8", newline="\n")
    return value


def cli(name, *args):
    result = subprocess.run([str(binary()), *map(str, args), "--json"],
                            cwd=ROOT, capture_output=True, timeout=30)
    assert result.returncode == 0 and not result.stderr, (result.returncode, result.stdout, result.stderr)
    return save(name, json.loads(result.stdout))


def check(report):
    nodes = {n["id"]: n for n in report["nodes"]}
    reached = set()
    for start, node in nodes.items():
        seen, pending, effects = set(), [start], set()
        while pending:
            current = pending.pop()
            if current in seen:
                continue
            seen.add(current)
            effects.update(nodes[current]["direct"])
            pending.extend(c["target"] for c in nodes[current]["calls"])
        assert set(node["transitive"]) == effects
        if start == report["entry_node"]:
            reached = seen
    for node in nodes.values():
        assert node["entry_reachable"] == (node["id"] in reached)
        source = report["sources"][node["path"]].encode("utf-8")
        for call in node["calls"]:
            span = call["span"]
            assert source[span["start"]:span["end"]].decode("utf-8") == nodes[call["target"]]["name"]
    return nodes


standalone = cli("standalone", "effects", ROOT / "examples/algorithms.origin")
assert standalone["potential_grants"] == []
check(standalone)
baseline = cli("project", "project-effects", project / "main.origin")
assert baseline["potential_grants"] == []
nodes = check(baseline)
assert any(n["name"] == "load" and n["transitive"] == ["file_read"] and not n["entry_reachable"]
           for n in nodes.values())
execution = cli("run-project", "project-run", project / "main.origin")
assert execution["output"] == ["36"] and execution["io"]["events"] == []
file_task = cli("file-task", "project-effects", ROOT / "examples/errors/file_main.origin")
assert file_task["potential_grants"] == ["read", "create"]
check(file_task)

copy = Path(tempfile.mkdtemp(prefix="case-", dir=output))
(copy / "worker.origin").write_bytes(originals["worker.origin"])
skipped = 'import "worker.origin" as worker; if false {worker.load();worker.save("skipped");} print(worker.square(6));'
(copy / "main.origin").write_text(skipped, encoding="utf-8", newline="\n")
report = cli("skipped", "project-effects", copy / "main.origin")
assert report["potential_grants"] == ["read", "create"]
check(report)
run = cli("run-skipped", "project-run", copy / "main.origin")
assert run["output"] == ["36"] and run["io"]["events"] == []
(copy / "main.origin").write_text('import "worker.origin" as w; assert(false); w.save("never");',
                                 encoding="utf-8", newline="\n")
trapping = cli("trap-analysis", "project-effects", copy / "main.origin")
assert trapping["potential_grants"] == ["create"]  # Query succeeds without running assert.
check(trapping)


def request(number, method, params):
    return {"jsonrpc": "2.0", "id": number, "method": method, "params": params}


def notify(method, params):
    return {"jsonrpc": "2.0", "method": method, "params": params}


def frame(message):
    body = json.dumps(message, ensure_ascii=False, separators=(",", ":")).encode("utf-8")
    return f"Content-Length: {len(body)}\r\n\r\n".encode("ascii") + body


uri = (project / "worker.origin").as_uri()
worker = "// editor-owned বাংলা😀\r\n" + originals["worker.origin"].decode("utf-8")
changed = worker.replace("return value * value;", 'io.read_text("numbers.txt"); io.write_text_new("report.txt","x"); return value * value;')
assert changed != worker
broken = changed.replace("return value * value;", "return false;")
messages = [request(1, "initialize", {"rootUri": project.as_uri(), "initializationOptions": {"entry": "main.origin"}, "capabilities": {}}),
            notify("initialized", {}),
            notify("textDocument/didOpen", {"textDocument": {"uri": uri, "languageId": "origin", "version": 1, "text": worker}}),
            request(2, "origin/effects", {}), request(3, "origin/effects", {"node": "not-a-filter"})]
for version, text, number in [(2, changed, 4), (3, broken, 5), (4, changed, 6)]:
    messages += [notify("textDocument/didChange", {"textDocument": {"uri": uri, "version": version}, "contentChanges": [{"text": text}]}),
                 request(number, "origin/effects", {})]
messages += [notify("textDocument/didClose", {"textDocument": {"uri": uri}}), request(7, "origin/effects", {}),
             request(8, "shutdown", None), notify("exit", None)]
result = subprocess.run([str(binary("origin-lsp")), "--stdio"], input=b"".join(map(frame, messages)),
                        capture_output=True, timeout=30)
assert result.returncode == 0 and not result.stderr, (result.returncode, result.stderr)
data, replies = result.stdout, []
while data:
    header, data = data.split(b"\r\n\r\n", 1)
    length = int(header.removeprefix(b"Content-Length: "))
    replies.append(json.loads(data[:length]))
    data = data[length:]
by_id = {r["id"]: r for r in replies if "id" in r}
assert by_id[1]["result"]["capabilities"]["experimental"]["originEffects"] is True
assert by_id[3]["error"]["code"] == -32602
assert by_id[5]["error"]["code"] == -32803
assert by_id[2]["result"]["potential_grants"] == []
assert by_id[4]["result"]["potential_grants"] == ["read", "create"]
assert by_id[4]["result"]["sources"]["worker.origin"] == changed
assert by_id[6]["result"] == by_id[4]["result"]
assert by_id[7]["result"] == baseline
for name, number in [("lsp-before", 2), ("lsp-after", 4)]:
    check(save(name, by_id[number]["result"]))
(output / "lsp-transcript.txt").write_text(json.dumps({"client": messages, "server": replies}, ensure_ascii=False, indent=2) + "\n",
                                             encoding="utf-8", newline="\n")
for name, source in originals.items():
    assert (project / name).read_bytes() == source
assert not (project / "report.txt").exists()
print("Effects: exact CLI/LSP snapshots, unused IO separation, transitive grants and conservative skipped calls verified.")
print("Queries do not execute programs; editor overlays/repair/close verified; originals untouched.")
print(f"Review artifacts: {output}")
