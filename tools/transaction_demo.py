"""Independent checked disk-edit CLI consumer and exact-byte host oracles.

The crash/restart boundary is exercised by the Rust integration clients, which
terminate a real subprocess at write boundaries. This client installs no source
or JSON callback and compares actual disk bytes rather than trusting a report.
"""
import json
import os
from pathlib import Path
import selectors
import stat
import subprocess
import sys
import tempfile

from demo_support import ARTIFACT_ROOT, binary


OUT = ARTIFACT_ROOT / "transaction-demo"
OUT.mkdir(parents=True, exist_ok=True)
FILES = OUT / "files"
FILES.mkdir(exist_ok=True)


def save(name, value):
    path = OUT / (name + ".json")
    path.write_text(
        json.dumps(value, ensure_ascii=False, indent=2) + "\n", encoding="utf-8"
    )
    return path


def cli(name, *args, status=0, machine=True):
    command = [str(binary()), *map(str, args)]
    if machine:
        command.append("--json")
    result = subprocess.run(command, capture_output=True, timeout=60)
    assert result.returncode == status and not result.stderr, (
        name, result.returncode, result.stdout[:2000], result.stderr[:1000]
    )
    value = json.loads(result.stdout)
    save(name, value)
    return value


def expect_error(name, code, *args):
    value = cli(name, *args, status=1)
    assert value["diagnostics"][0]["code"] == code, (name, value)
    return value


def tree(label):
    root = Path(tempfile.mkdtemp(prefix=label + "-", dir=FILES))
    (root / "lib.origin").write_bytes(
        '// বাংলা 🧪 — library\r\nfn twice(n:Int)->Int{return n*2;}'.encode("utf-8")
    )
    (root / "main.origin").write_bytes(
        ('// editor বাংলা 🧪\r\nimport "lib.origin" as math;'
         'print(math.twice(20)+math.twice(1));').encode("utf-8")
    )
    (root / "values.test.origin").write_bytes(b"assert(2*3==6);")
    return root


def assert_sources(root, expected):
    for path, text in expected.items():
        if not path.startswith("std:"):
            assert (root / path).read_bytes() == text.encode("utf-8"), path


version = subprocess.run(
    [str(binary()), "--version"], capture_output=True, timeout=15, check=True
)
assert not version.stderr
version_words = version.stdout.decode("utf-8").strip().split()
assert len(version_words) == 3 and version_words[0] == "ORIGIN"
compiler_version = version_words[1]

root = tree("apply")
entry = root / "main.origin"
before = cli("before", "project-run", entry)
assert before["output"] == ["42"]
inspection = cli("inspection", "project-inspect", entry)
module = next(m for m in inspection["modules"] if m["path"] == "lib.origin")
symbol = next(s for s in module["semantic"]["symbols"] if s["name"] == "twice")
sources = {m["path"]: m["source"] for m in inspection["modules"]}
rename = {
    "schema_version": "origin.project-rename/0.15",
    "expected_sources": sources,
    "symbol_id": symbol["id"],
    "new_name": "doubled",
}
rename_path = save("rename-request", rename)
preview = cli("preview", "project-rename", entry, rename_path)
assert sorted(preview["new_sources"]) == sorted(sources)
assert sum(sources[p] != text for p, text in preview["new_sources"].items()) == 2
apply_request = {
    "schema_version": "origin.project-apply/0.1",
    "compiler_version": compiler_version,
    "entry": "main.origin",
    "expected_sources": sources,
    "symbol_id": symbol["id"],
    "new_name": "doubled",
    "reviewed_sources": preview["new_sources"],
}
apply_path = save("apply-request", apply_request)
metadata = {p: (root / p).stat() for p in sources if not p.startswith("std:")}
# Success remains reviewable JSON when --json is omitted.
applied = cli("applied", "project-apply", root, apply_path, machine=False)
assert applied["schema_version"] == "origin.project-apply-result/0.1"
assert applied["action"] == "apply" and applied["pending_cleanup"] is False
assert applied["changed_files"] == ["lib.origin", "main.origin"]
assert applied["sources"] == preview["new_sources"]
assert applied["coordination"] == "project_lease_and_file_locks"
assert applied["durability"] == "file_sync_only"
assert_sources(root, preview["new_sources"])
for path, old in metadata.items():
    current = (root / path).stat()
    assert stat.S_IMODE(current.st_mode) == stat.S_IMODE(old.st_mode), path
    if old.st_ino:
        assert (current.st_dev, current.st_ino) == (old.st_dev, old.st_ino), path
assert (root / ".origin-edit.lock").is_file()
assert (root / ".origin-edit.lock").read_bytes() == b""
assert not (root / ".origin-edit").exists()
assert cli("after", "project-run", entry)["output"] == before["output"]
expect_error("stale", "E0822", "project-apply", root, apply_path)
assert_sources(root, preview["new_sources"])

# A source mismatch is a valid wire request, rejected by checked rename semantics.
tampered_root = tree("tampered")
tampered = json.loads(json.dumps(apply_request))
tampered["reviewed_sources"]["lib.origin"] += "\n// unrelated change\n"
tampered_path = save("tampered-request", tampered)
expect_error("tampered", "E0822", "project-apply", tampered_root, tampered_path)
assert_sources(tampered_root, sources)
assert not (tampered_root / ".origin-edit").exists()

# Malformed wire is retained as text, separate from positive schema samples.
callback = json.loads(json.dumps(apply_request))
callback["observer"] = {"event": "after_truncate", "action": "exit"}
callback_path = OUT / "invalid-wire-callback.txt"
callback_path.write_text(json.dumps(callback), encoding="utf-8")
expect_error("callback-rejected", "E0407", "project-apply", tampered_root, callback_path)
duplicate = json.dumps(apply_request).replace(
    '"expected_sources": {', '"expected_sources": {"lib.origin":"", ', 1
)
duplicate_path = OUT / "invalid-wire-duplicate.txt"
duplicate_path.write_text(duplicate, encoding="utf-8")
expect_error("duplicate-rejected", "E0407", "project-apply", tampered_root, duplicate_path)
assert_sources(tampered_root, sources)

# Empty control residue is inspectable without attempting to compile source.
pending_root = tree("pending")
(pending_root / ".origin-edit").mkdir()
expect_error("pending-check", "E0820", "check", pending_root / "lib.origin")
expect_error("pending-project-check", "E0820", "project-check", pending_root / "main.origin")
expect_error("pending-tests", "E0820", "test", pending_root)
pending = cli("pending-inspection", "project-edit-inspect", pending_root, machine=False)
assert pending["schema_version"] == "origin.edit-inspection/0.1"
assert pending["journal"] is None and pending["current_hex"] == {}
assert pending["suggested_recovery"] == {
    "schema_version": "origin.edit-recovery/0.1",
    "action": "discard_preparation",
    "expected_journal": None,
    "expected_current_hex": {},
}
discard_path = save("discard-request", pending["suggested_recovery"])
discarded = cli("discarded", "project-edit-recover", pending_root, discard_path, machine=False)
assert discarded == {"schema_version": "origin.edit-recovery-result/0.1", "result": None}
assert not (pending_root / ".origin-edit").exists()
assert (pending_root / ".origin-edit.lock").is_file()
assert_sources(pending_root, sources)
assert cli("discarded-check", "project-check", pending_root / "main.origin")["diagnostics"] == []

# Unix uses flock for std::fs::File locks; an independent process can therefore
# hold the coordinator without importing or calling the compiler implementation.
# Windows locking/restart boundaries are covered by native Rust clients; this
# client avoids substituting a different CRT lock API for LockFileEx.
cross_process = "native Rust clients on Windows"
if os.name == "posix":
    holder_source = (
        "import fcntl,sys\n"
        "with open(sys.argv[1],'r+b') as handle:\n"
        " fcntl.flock(handle.fileno(),fcntl.LOCK_EX|fcntl.LOCK_NB)\n"
        " print('locked',flush=True)\n"
        " sys.stdin.buffer.read(1)\n"
    )
    holder = subprocess.Popen(
        [sys.executable, "-c", holder_source, str(root / ".origin-edit.lock")],
        stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE,
    )
    try:
        with selectors.DefaultSelector() as ready:
            ready.register(holder.stdout, selectors.EVENT_READ)
            assert ready.select(timeout=10), "independent lock holder did not start"
        assert holder.stdout.readline() == b"locked\n"
        expect_error("concurrent-read", "E0820", "project-check", entry)
        expect_error("concurrent-apply", "E0820", "project-apply", root, apply_path)
        assert_sources(root, preview["new_sources"])
        output, errors = holder.communicate(b"x", timeout=10)
        assert holder.returncode == 0 and not output and not errors
    finally:
        if holder.poll() is None:
            holder.kill()
            holder.communicate(timeout=10)
    cross_process = "independent Python flock process plus native Rust clients"

(OUT / "host-checks.txt").write_text(
    "Checked source maps and symbol identity came from project-inspect; "
    "project-rename produced the exact reviewed postimages.\n"
    "Python compared every actual UTF-8 disk postimage, retained CRLF and Unicode, "
    "verified output 42 and file object/mode preservation.\n"
    "Stale and tampered requests left actual source bytes unchanged.\n"
    "Pending control blocked standalone/project/test source commands; "
    "inspection/discard preserved source and retained the empty coordinator.\n"
    "Unknown callback and duplicate-map wire were rejected before writes.\n"
    "Lock coverage: " + cross_process + ".\n"
    "File-sync-only reports do not claim power-loss durability or "
    "atomic visibility to non-cooperating external tools.\n",
    encoding="utf-8",
)
print(
    "Disk edits: Unicode multi-file checked apply, exact physical postimages, "
    "stale/tampered/unknown/duplicate rejection, file metadata, pending-source "
    "refusal and inspect/discard CLI workflows passed."
)
