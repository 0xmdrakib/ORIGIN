"""Independent standard-library LSP client; never edits original example files."""
from pathlib import Path
import argparse
import json
import subprocess
from demo_support import ARTIFACT_ROOT, ROOT, binary


def frame(message):
    body = json.dumps(message, ensure_ascii=False, separators=(",", ":")).encode("utf-8")
    return f"Content-Length: {len(body)}\r\n\r\n".encode("ascii") + body


def read_frames(data):
    messages = []
    while data:
        header, data = data.split(b"\r\n\r\n", 1)
        length = int(header.removeprefix(b"Content-Length: "))
        messages.append(json.loads(data[:length]))
        data = data[length:]
    return messages


def position(text, at):
    prefix = text[:at]
    return {"line": prefix.count("\n"), "character": len(prefix.rsplit("\n", 1)[-1].encode("utf-16-le")) // 2}


def offset(text, point):
    lines = text.splitlines(keepends=True)
    if point["line"] == len(lines) and text.endswith("\n"):
        assert point["character"] == 0
        return len(text)
    prefix = sum(map(len, lines[:point["line"]]))
    units = 0
    for at, character in enumerate(lines[point["line"]]):
        if units == point["character"]:
            return prefix + at
        units += len(character.encode("utf-16-le")) // 2
    assert units == point["character"]
    return prefix + len(lines[point["line"]])


def request(number, method, params):
    return {"jsonrpc": "2.0", "id": number, "method": method, "params": params}


def notify(method, params):
    return {"jsonrpc": "2.0", "method": method, "params": params}


def run(binary, *arguments):
    completed = subprocess.run([str(binary), *map(str, arguments)], capture_output=True, check=True, timeout=30)
    return json.loads(completed.stdout)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, default=binary())
    parser.add_argument("--server", type=Path, default=binary("origin-lsp"))
    args = parser.parse_args()
    project = ROOT / "examples/errors"
    originals = {p.name: p.read_bytes() for p in project.glob("*.origin")}
    sources = {name: originals[name].decode("utf-8") for name in ["main.origin", "numbers.origin"]}
    sources["numbers.origin"] = "// unsaved editor buffer 😀 বাংলা\r\n" + sources["numbers.origin"]
    uris = {name: (project / name).as_uri() for name in sources}
    main_source = sources["main.origin"]
    library = sources["numbers.origin"]
    call = {"textDocument": {"uri": uris["main.origin"]}, "position": position(main_source, main_source.index("parse_number("))}
    type_name = {"textDocument": {"uri": uris["numbers.origin"]}, "position": position(library, library.index("NumberResult"))}
    messages = [request(1, "initialize", {"rootUri": project.as_uri(), "initializationOptions": {"entry": "main.origin"}, "capabilities": {"workspace": {"workspaceEdit": {"documentChanges": True}}, "textDocument": {"publishDiagnostics": {"versionSupport": True}}}}), notify("initialized", {})]
    versions = {"main.origin": 11, "numbers.origin": 12}
    for name, source in sources.items():
        messages.append(notify("textDocument/didOpen", {"textDocument": {"uri": uris[name], "languageId": "origin", "version": versions[name], "text": source}}))
    messages += [request(2, "textDocument/definition", call), request(3, "textDocument/references", {**type_name, "context": {"includeDeclaration": True}}), request(4, "textDocument/hover", call), request(5, "textDocument/rename", {**type_name, "newName": "ParsedNumber"}), request(6, "textDocument/documentSymbol", {"textDocument": {"uri": uris["numbers.origin"]}}), request(7, "textDocument/formatting", {"textDocument": {"uri": uris["main.origin"]}, "options": {"tabSize": 4, "insertSpaces": True}})]
    broken = library.replace("return i;", "return false;", 1)
    assert broken != library
    messages += [notify("textDocument/didChange", {"textDocument": {"uri": uris["numbers.origin"], "version": 13}, "contentChanges": [{"text": broken}]}), request(8, "textDocument/definition", call), notify("textDocument/didChange", {"textDocument": {"uri": uris["numbers.origin"], "version": 14}, "contentChanges": [{"text": library}]}), request(9, "textDocument/definition", call), request(10, "shutdown", None), notify("exit", None)]
    completed = subprocess.run([str(args.server), "--stdio"], input=b"".join(map(frame, messages)), capture_output=True, check=True, timeout=30)
    assert completed.stderr == b"", completed.stderr
    replies = read_frames(completed.stdout)
    by_id = {message["id"]: message for message in replies if "id" in message}
    for number in [1, 2, 3, 4, 5, 6, 7, 9, 10]:
        assert "error" not in by_id[number], by_id[number]
    assert by_id[1]["result"]["capabilities"]["positionEncoding"] == "utf-16"
    assert by_id[2]["result"]["uri"] == uris["numbers.origin"]
    assert by_id[2]["result"]["range"]["start"] == position(library, library.index("parse_number("))
    assert len(by_id[3]["result"]) == 10
    assert by_id[8]["error"]["code"] == -32803
    assert by_id[9]["result"] == by_id[2]["result"]
    assert any(message.get("params", {}).get("diagnostics") for message in replies)
    edits = by_id[5]["result"]["documentChanges"]
    assert len(edits) == 2
    changed = sources.copy()
    edit_count = 0
    for document in edits:
        name = next(name for name, uri in uris.items() if uri == document["textDocument"]["uri"])
        assert document["textDocument"]["version"] == versions[name]
        original = sources[name]
        replacements = [(offset(original, edit["range"]["start"]), offset(original, edit["range"]["end"]), edit["newText"]) for edit in document["edits"]]
        for start, end, text in sorted(replacements, reverse=True):
            assert original[start:end] == "NumberResult"
            changed[name] = changed[name][:start] + text + changed[name][end:]
            edit_count += 1
    assert edit_count == 10
    output = ARTIFACT_ROOT / "editor-demo"
    output.mkdir(parents=True, exist_ok=True)
    copied = output / "renamed"
    copied.mkdir(exist_ok=True)
    for name, source in changed.items():
        (copied / name).write_text(source, encoding="utf-8", newline="\n")
    original_run = run(args.binary, "project-run", project / "main.origin", "--json")
    renamed_run = run(args.binary, "project-run", copied / "main.origin", "--json")
    assert original_run["output"] == renamed_run["output"]
    run(args.binary, "project-check", copied / "main.origin", "--json")
    for name, data in originals.items():
        assert (project / name).read_bytes() == data
    for name, value in {"transcript": {"client": messages, "server": replies}, "original-run": original_run, "renamed-run": renamed_run}.items():
        (output / f"{name}.json").write_text(json.dumps(value, ensure_ascii=False, indent=2) + "\n", encoding="utf-8", newline="\n")
    print("LSP: Unicode unsaved definition, 10 resolved type sites, 10 versioned edits across 2 files")
    print("Broken dependency blocks navigation; repair restores it; copied renamed program checks and preserves output")
    print(f"Original files untouched; transcript: {output}")


if __name__ == "__main__":
    main()
