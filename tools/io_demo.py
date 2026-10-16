"""Real filesystem batch processing, authority failures, exclusive creation and post-write traps."""
import json
from pathlib import Path
import subprocess
import tempfile

from demo_support import ARTIFACT_ROOT, ROOT, binary

output = ARTIFACT_ROOT / "io-demo"
output.mkdir(parents=True, exist_ok=True)
workspace = Path(tempfile.mkdtemp(prefix="case-", dir=output))
read_root, create_root = workspace / "input", workspace / "output"
read_root.mkdir()
create_root.mkdir()
entry = ROOT / "examples/errors/file_main.origin"
for source in [entry, ROOT / "compiler/stdlib/io.origin"]:
    formatted = subprocess.run([str(binary()), "fmt", str(source), "--check"],
                               cwd=ROOT, capture_output=True, timeout=30)
    assert formatted.returncode == 0, (source, formatted.stdout, formatted.stderr)
originals = {p.name: p.read_bytes() for p in entry.parent.glob("*.origin")}
input_text = "12\r\n-3\ninvalid\n7\n9223372036854775808\n 5 \n\n+4\n"
(read_root / "numbers.txt").write_bytes(input_text.encode("utf-8"))


def call(name, *arguments, expected=0):
    result = subprocess.run([str(binary()), *map(str, arguments), "--json"],
                            cwd=ROOT, capture_output=True, timeout=30)
    assert result.returncode == expected, (name, result.returncode, result.stdout, result.stderr)
    assert not result.stderr, result.stderr
    value = json.loads(result.stdout)
    (output / (name + ".json")).write_text(json.dumps(value, ensure_ascii=False, indent=2) + "\n",
                                            encoding="utf-8", newline="\n")
    return value


inspection = call("inspection", "project-inspect", entry)
library = next(m for m in inspection["modules"] if m["path"] == "std:io")
assert library["source_kind"] == "bundled_standard_library" and library["read_only"] is True
assert library["source"] == (ROOT / "compiler/stdlib/io.origin").read_text(encoding="utf-8")
denied = call("denied", "project-run", entry)
assert denied["io"]["events"][0]["outcome"]["error"]["kind"] == "authority_denied"
assert not (create_root / "report.txt").exists()
valid, bad = [], 0
for row in input_text.splitlines():
    row = row.strip()
    if not row:
        continue
    try:
        number = int(row, 10)
        if not -(1 << 63) <= number < (1 << 63):
            raise ValueError("overflow")
        valid.append(number)
    except ValueError:
        bad += 1
expected = f"accepted={len(valid)}; rejected={bad}; sum={sum(valid)}\n"
arguments = ("project-run", entry, "--allow-read", read_root, "--allow-create", create_root)
run = call("run", *arguments)
assert (create_root / "report.txt").read_bytes() == expected.encode("utf-8")
assert run["output"] == [expected.strip(), f"created report.txt: {len(expected.encode('utf-8'))} bytes"]
assert run["io"]["attempted_operations"] == 2
assert run["io"]["bytes_read"] == len(input_text.encode("utf-8"))
assert run["io"]["bytes_written"] == len(expected.encode("utf-8"))
before = (create_root / "report.txt").read_bytes()
exists = call("exists", *arguments)
assert exists["io"]["events"][1]["outcome"]["error"]["kind"] == "already_exists"
assert exists["output"] == ["write failed: AlreadyExists{}", "created=false; bytes=0"]
assert exists["io"]["events"][1]["created"] is False
assert exists["io"]["events"][1]["transferred_bytes"] == 0
assert (create_root / "report.txt").read_bytes() == before
trap = workspace / "trap.origin"
trap.write_text('import "std:io" as io; io.write_text_new("before-trap.txt","preserved"); print("buffered"); assert(false);', encoding="utf-8")
failed = call("trap", "project-run", trap, "--allow-create", create_root, expected=1)
assert failed["diagnostics"][0]["code"] == "E0316"
assert "output" not in failed
assert failed["io"]["events"][0]["created"] is True
assert failed["io"]["bytes_written"] == 9
assert (create_root / "before-trap.txt").read_bytes() == b"preserved"
for name, source in originals.items():
    assert (entry.parent / name).read_bytes() == source
print(f"File batch: {expected.strip()}; report created exclusively in a separate granted output root.")
print("Denied access, existing-file preservation and post-write trap ledger verified; original sources untouched.")
print(f"Review artifacts: {output}")
