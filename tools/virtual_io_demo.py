"""Actual CLI/compiled-native virtual storage conformance, not Wasm execution.

Validate/reuse the preceding twenty physical conformance builds, compare all
four engines and full logical/IO reports, then execute independently-oracled
host-policy failures. Only five extra checked programs require native builds.
"""
import copy
import hashlib
import json
import os
from pathlib import Path
import re
import stat

from build_native import build
from demo_support import ARTIFACT_ROOT, ROOT, binary, package_version
from process_measure import run

OUT = ARTIFACT_ROOT / "virtual-io-demo"
BUILDS = ARTIFACT_ROOT / "virtual-io-builds"
REPRESENTATION = ARTIFACT_ROOT / "value-representation-demo"
REUSED = ARTIFACT_ROOT / "value-representation-builds"
FIXTURES = ROOT / "experiments/virtual-io"
ENGINES = ["ast", "reference", "vm", "native"]
EXTRA_BUILDS = ["ambient-call", "unicode-narrow", "invalid-utf8", "bulk-write", "volume-prefix"]
INVALID_NAMES = ["malformed", "unknown", "duplicate", "oversized", "wrong-version", "noncanonical-hex",
                 "duplicate-path", "missing-root", "wrong-root-array", "wrong-root-object", "directory"]
CONFIG_CAP = 18 * 1_048_576
IMMUTABLE = {}
CAPTURES = []


def sha(data):
    return hashlib.sha256(data).hexdigest()


def exact(left, right):
    # JSON numeric/bool distinctions matter even though Python equates False
    # with zero and 1.0 with one. Key order is not a wire-level distinction.
    encoded = lambda value: json.dumps(value, sort_keys=True, ensure_ascii=False, separators=(",", ":"), allow_nan=False)
    return encoded(left) == encoded(right)


def file_sha(path):
    digest = hashlib.sha256()
    with Path(path).open("rb") as stream:
        for chunk in iter(lambda: stream.read(1_048_576), b""):
            digest.update(chunk)
    return digest.hexdigest()


def remember(path):
    path = Path(path).resolve(strict=True)
    assert path.is_file() and path.is_relative_to(ROOT), path
    digest = file_sha(path)
    if path in IMMUTABLE:
        assert IMMUTABLE[path] == digest, ("retained input changed", path)
    IMMUTABLE[path] = digest
    return {"path": str(path), "sha256": digest}


def parse(data):
    assert len(data) <= 96 * 1_048_576, "JSON response capacity"
    def pairs(items):
        value = {}
        for key, item in items:
            assert key not in value, ("duplicate returned JSON key", key)
            value[key] = item
        return value
    def constant(value):
        raise ValueError("nonfinite JSON value: " + value)
    return json.loads(data, object_pairs_hook=pairs, parse_constant=constant)


def load(path):
    remember(path)
    return parse(Path(path).read_bytes())


def save_config(name, value):
    path = OUT / (name + "-config.json")
    path.write_text(json.dumps(value, ensure_ascii=False, indent=2) + "\n", encoding="utf-8", newline="\n")
    remember(path)
    return path


def call(name, command, status=0, timeout=60, output_limit=1_048_576):
    result = run([*map(str, command), "--json"], cwd=ROOT, timeout=timeout, output_limit=output_limit)
    assert result.returncode == status and not result.stderr, (name, result.returncode, result.stdout[:3000], result.stderr[:1000])
    value = parse(result.stdout)
    path = OUT / (name + ".json")
    path.write_bytes(result.stdout)
    CAPTURES.append(remember(path))
    return value


def config(files=None, directories=None, read=None, create=None, policy="explicit_authority", **limits):
    return {"schema_version": "origin.virtual-io/0.1", "directories": directories or [],
            "files": [{"path": path, "bytes_hex": data.hex()} for path, data in sorted((files or {}).items())],
            "read_root": read, "create_root": create, "policy": policy, **limits}


def snapshot(directories, files):
    return {"schema_version": "origin.virtual-io-result/0.1", "boundary": "virtual_directories", "durability": "memory_only",
            "directories": sorted(directories),
            "files": [{"path": path, "bytes_hex": data.hex()} for path, data in sorted(files.items())]}


def cases():
    values = [
        ("flat-copy", ["32768", "0", "32767", "-1"], None, "none", True),
        ("record-loop", [str(128 ** 2)], None, "none", True),
        ("enum-loop", [str(128 * 127 // 2)], None, "none", True),
        ("result-loop", [str(128 * 127 // 2 - 3 * (42 * 43 // 2)), "43"], None, "none", True),
        ("empty-record-loop", ["256"], None, "none", True),
        ("empty-enum-loop", ["256"], None, "none", True),
        ("nested-isolation", ["[7, 9]", "[1, 2]", "[1, 9]", "true"], None, "none", False),
        ("closure-snapshot", ["[4, 2]", "[5, 2]", "[1, 9]"], None, "none", False),
        ("propagation-match", ["[1, 2]", "[8, 2]", "Err{error: Rejected{code: 7}}"], None, "none", False),
        ("depth-record-limit", None, "E0317", "none", False),
        ("depth-enum-limit", None, "E0317", "none", False),
        ("weight-record-limit", None, "E0312", "none", False),
        ("weight-enum-limit", None, "E0312", "none", False),
        ("copy-budget", None, "E0313", "none", False),
        ("reader-snapshot", ['Ok{value: ["row\\n"]}'] * 2, None, "reader", False),
        ("writer-finished", ["Ok{value: 6}"], None, "writer", False),
        ("writer-returned-error", ['Err{error: "stop"}'], None, "writer", False),
        ("writer-propagated-error", ['Err{error: "stop"}'], None, "writer", False),
        ("writer-trap", None, "E0316", "writer", False),
        ("writer-missing-finish", None, "E0280", "writer", False),
    ]
    expected = [{"name": name, "source": name + ".origin", "expected_output": output, "error": error, "io": io, "measure": measured}
                for name, output, error, io, measured in values]
    assert load(ROOT / "experiments/value-representation/cases.json") == expected, "closed representation inventory/oracles"
    return expected


def runtime_identity():
    paths = [ROOT / "Cargo.toml", ROOT / "Cargo.lock", *(ROOT / "compiler").rglob("*.rs")]
    manifest = {p.relative_to(ROOT).as_posix(): remember(p)["sha256"] for p in sorted(paths)}
    return sha(json.dumps(manifest, sort_keys=True, separators=(",", ":")).encode("utf-8"))


def validate_receipt(name, path, compiler, fixture, runtime_sha, release):
    receipt = load(path)
    assert set(receipt) == {"schema_version", "entry", "executable", "profile", "compiler_sha256", "runtime_source_sha256",
                            "generated_source_sha256", "executable_sha256", "executable_bytes", "workspace_lock_sha256", "command"}
    assert receipt["schema_version"] == "origin.native-build/0.1" and receipt["profile"] == ("release" if release else "debug")
    assert receipt["compiler_sha256"] == remember(compiler)["sha256"] and receipt["runtime_source_sha256"] == runtime_sha, name
    entry, executable, folder = Path(receipt["entry"]).resolve(strict=True), Path(receipt["executable"]).resolve(strict=True), Path(path).parent
    assert entry.is_relative_to(ARTIFACT_ROOT) and entry.name == fixture.name and entry.read_bytes() == fixture.read_bytes(), name
    assert executable.parent == folder and executable.is_relative_to(ARTIFACT_ROOT)
    assert remember(executable)["sha256"] == receipt["executable_sha256"] and executable.stat().st_size == receipt["executable_bytes"]
    remember(entry); remember(fixture)
    generated = folder / "build/src/main.rs"
    assert remember(generated)["sha256"] == receipt["generated_source_sha256"]
    emission = load(folder / "emission.json")
    assert emission["schema_version"] == "origin.native/0.2" and emission["runtime_abi"] == "origin.native-runtime/2"
    assert generated.read_bytes() == emission["rust_source"].encode("utf-8")
    assert receipt["workspace_lock_sha256"] == remember(ROOT / "Cargo.lock")["sha256"]
    manifest_path = folder / "build/Cargo.toml"
    remember(manifest_path)
    dependency = re.search(r'origin-lang\s*=\s*\{\s*path\s*=\s*("(?:[^"\\]|\\.)*")\s*\}', manifest_path.read_text(encoding="utf-8"))
    assert dependency and Path(json.loads(dependency[1])).resolve(strict=True) == ROOT, "native runtime dependency path"
    lock = folder / "build/Cargo.lock"
    remember(lock)
    assert lock.read_text(encoding="utf-8") == (ROOT / "Cargo.lock").read_text(encoding="utf-8") + \
        '\n[[package]]\nname = "origin-native"\nversion = "0.0.0"\ndependencies = ["origin-lang"]\n'
    assert receipt["command"] == ["cargo", "build", "--offline", "--locked", "--manifest-path", str(manifest_path),
                                   "--target-dir", str(ROOT / "target/native"), "--message-format=json", *( ["--release"] if release else [])]
    fresh = call(name + "-native-source", [compiler, "project-native", entry], output_limit=96 * 1_048_576)
    assert exact(fresh, emission), "fresh checked emission disagrees with retained generated source"
    return receipt


def comparable(value, physical=False):
    value = copy.deepcopy(value)
    value.pop("virtual_io", None)
    value.pop("vm", None); value.pop("native", None)
    assert set(value["metrics"]) == {"steps", "value_work", "peak_depth", "named_calls", "closure_calls", "native_callbacks", "elapsed_ns"}
    assert all(type(n) is int and n >= 0 for n in value["metrics"].values())
    value["metrics"].pop("elapsed_ns")
    assert value["io"]["scoped_boundary"] == ("directory_handles" if physical else "virtual_directories")
    value["io"]["scoped_boundary"] = "virtual_directories"
    return value


def engine_command(compiler, receipt, engine):
    if engine == "native":
        return [receipt["executable"]]
    return [compiler, "project-run", receipt["entry"], *({"ast": [], "reference": ["--ir-reference"], "vm": ["--ir-vm"]}[engine])]


def execute_case(name, compiler, receipt, request, expected_output, expected_snapshot, error=None, physical=False):
    configuration = save_config(name, request)
    reports = []
    for engine in ENGINES:
        value = call(name + "-" + engine, [*engine_command(compiler, receipt, engine), "--metrics", "--virtual-io", configuration], int(error is not None))
        assert value["schema_version"] == ("origin.diagnostics/0.17" if error else "origin.execution/0.17")
        assert exact(value["virtual_io"], expected_snapshot), (name, engine, value["virtual_io"], expected_snapshot)
        assert value["io"]["resources"]["live_handles"] == 0
        if error:
            assert [d["code"] for d in value["diagnostics"]] == [error]
            d = value["diagnostics"][0]
            assert 0 <= d["span"]["start"] < d["span"]["end"] <= Path(receipt["entry"]).stat().st_size
            assert value["path"] == Path(receipt["entry"]).name
        else:
            assert value["output"] == expected_output, (name, engine, value.get("output"), expected_output)
        if engine in ("native", "vm"):
            frames = value[engine]
            assert frames["live_slot_limit"] == 65536 and type(frames["peak_slots"]) is int and 0 <= frames["peak_slots"] <= 65536
            if engine == "native":
                assert frames["runtime_abi"] == "origin.native-runtime/2"
        if physical:
            before = load(REPRESENTATION / (name + "-" + engine + ".json"))
            assert exact(comparable(before, physical=True), comparable(value)), ("physical/virtual semantics differ", name, engine)
            for field in ("vm", "native"):
                assert exact(before.get(field), value.get(field)), ("physical/virtual frame counters differ", name, engine)
        reports.append(value)
    assert all(exact(comparable(value), comparable(reports[0])) for value in reports), ("four-engine virtual semantics differ", name)
    assert exact(reports[2]["vm"], {key: val for key, val in reports[3]["native"].items() if key != "runtime_abi"})
    print("Virtual IO conformance passed: " + name, flush=True)
    return reports[0]


def focused_cases():
    unicode_text = "হ্যালো 🧪\n"
    utf8_error = "Err{error: InvalidUtf8{}}"
    write_error = lambda kind, count, created: f"Err{{error: {{bytes: {count}, created: {str(created).lower()}, error: {kind}{{}}}}}}"
    ambient_seed = {"input.txt": b"value"}
    directories = ["ফল/🧪", "বাংলা", "ফল", "বাংলা/🧪"]
    unicode_seed = {"বাংলা/🧪/input.txt": unicode_text.encode("utf-8"), "outside.txt": b"secret"}
    defaults = {"operations": 256, "authority_operations": 256, "resources": 32, "file_bytes": 1_048_576,
                "read_bytes": 8 * 1_048_576, "write_bytes": 3}
    return [
        ("ambient-compatible", "ambient-call", config(ambient_seed, read="", create="", policy="ambient_compatible"),
         ['Ok{text: "value"}', "Ok{bytes: 3}", 'Ok{text: "new"}'], snapshot([], {**ambient_seed, "out.txt": b"new"})),
        ("ambient-explicit-denial", "ambient-call", config(ambient_seed, read="", create=""),
         ["Err{error: AuthorityDenied{}}", "Err{bytes: 0, created: false, error: AuthorityDenied{}}", "Err{error: AuthorityDenied{}}"], snapshot([], ambient_seed)),
        ("unicode-narrow", "unicode-narrow", config(unicode_seed, directories, read="বাংলা", create="ফল"),
         ["Ok{value: " + json.dumps(unicode_text, ensure_ascii=False) + "}", "Err{error: InvalidPath{}}", "Ok{value: 3}"],
         snapshot(directories, {**unicode_seed, "ফল/🧪/out.txt": "ন".encode("utf-8")})),
        ("invalid-utf8", "invalid-utf8", config({"bad.bin": b"\xff\n"}, read=""), [utf8_error] * 3, snapshot([], {"bad.bin": b"\xff\n"})),
        ("exclusive-collision", "bulk-write", config({"out.txt": b"old"}, create=""),
         [write_error("AlreadyExists", 0, False)], snapshot([], {"out.txt": b"old"})),
        ("volume-prefix", "volume-prefix", config(create="", volume_limits={"entries": 1, "bytes": 3}),
         [write_error("LimitReached", 3, True)] * 3, snapshot([], {"out.txt": b"abc"})),
        ("quota-before-create", "bulk-write", config(create="", io_limits=defaults),
         [write_error("LimitReached", 0, False)], snapshot([], {})),
    ]


def focus_io_oracle(name, value):
    io = value["io"]; resources = io["resources"]
    expected = {"ambient-compatible": (3, 8, 3, 0), "ambient-explicit-denial": (3, 0, 0, 0),
                "unicode-narrow": (3, len("হ্যালো 🧪\n".encode()), 3, 4), "invalid-utf8": (4, 4, 0, 1),
                "exclusive-collision": (1, 0, 0, 1), "volume-prefix": (4, 0, 3, 1), "quota-before-create": (1, 0, 0, 1)}[name]
    assert (io["attempted_operations"], io["bytes_read"], io["bytes_written"], io["authority"]["attempted_operations"]) == expected
    assert resources["opened_handles"] == resources["closed_handles"] == int(name in ("invalid-utf8", "volume-prefix"))
    assert resources["failed_writers"] == int(name == "volume-prefix")
    assert resources["finished_writers"] == resources["aborted_writers"] == 0
    if name == "volume-prefix":
        events = io["events"]
        assert [event["transferred_bytes"] for event in events] == [0, 3, 0, 0]
        assert events[0]["created"] is True and all(event["outcome"]["error"]["kind"] == "limit_reached" for event in events[1:])
        close = resources["events"][-1]
        assert close["reason"] == "scope_exit" and close["finalization"] == {
            "status": "failed", "created": True, "bytes": 3, "error": {"kind": "limit_reached"}}
    if name == "invalid-utf8":
        assert [event["transferred_bytes"] for event in io["events"]] == [2, 0, 2, 0]
        assert resources["events"][-1]["reason"] == "scope_exit"
    if name in ("exclusive-collision", "quota-before-create"):
        assert io["events"][0]["created"] is False and io["events"][0]["transferred_bytes"] == 0


def invalid_configurations():
    base = config(create="")
    encoded = lambda value: json.dumps(value, ensure_ascii=False).encode("utf-8")
    values = {
        "malformed": b"{", "unknown": encoded({**base, "source": "print(999);"}),
        "duplicate": b'{"schema_version":"origin.virtual-io/0.1",' + encoded(base)[1:],
        "oversized": b" " * (CONFIG_CAP + 1), "wrong-version": encoded({**base, "schema_version": "origin.virtual-io/9"}),
        "noncanonical-hex": encoded({**base, "files": [{"path": "bad", "bytes_hex": "FF"}]}),
        "duplicate-path": encoded({**base, "directories": ["same"], "files": [{"path": "same", "bytes_hex": ""}]}),
        "missing-root": encoded({key: value for key, value in base.items() if key != "read_root"}),
        "wrong-root-array": encoded({**base, "read_root": [{}]}), "wrong-root-object": encoded({**base, "read_root": {"path": ""}}),
    }
    folder = OUT / "invalid"; folder.mkdir(exist_ok=True)
    paths = {}
    for name, data in values.items():
        path = folder / (name + ".txt"); path.write_bytes(data); remember(path); paths[name] = path
    directory = folder / "directory-config.txt"; directory.mkdir(exist_ok=True); paths["directory"] = directory
    assert list(paths) == INVALID_NAMES
    return paths


def admission_rejections(compiler, receipt):
    commands = {"cli": [compiler, "project-run", receipt["entry"]], "native": [receipt["executable"]]}
    paths = invalid_configurations()
    fifo = None
    if os.name == "posix":
        fifo = OUT / "invalid/fifo-config.txt"
        assert fifo.parent.resolve().is_relative_to(OUT.resolve())
        if fifo.exists():
            assert stat.S_ISFIFO(fifo.lstat().st_mode), "refusing to replace unrelated FIFO fixture"
            fifo.unlink()
        os.mkfifo(fifo, 0o600); paths["fifo"] = fifo
    try:
        for name, path in paths.items():
            for engine, command in commands.items():
                value = call(name + "-" + engine + "-error", [*command, "--metrics", "--virtual-io", path], 1, timeout=5)
                assert value["schema_version"] == "origin.diagnostics/0.17"
                assert [d["code"] for d in value["diagnostics"]] == ["E0902"]
                assert not any(key in value for key in ("output", "virtual_io", "metrics", "native", "vm")), "invalid host config reached execution"
                io = value["io"]
                assert io["attempted_operations"] == io["bytes_read"] == io["bytes_written"] == io["authority"]["attempted_operations"] == 0
                assert io["events"] == io["authority"]["events"] == io["resources"]["events"] == []
                assert all(value == 0 for key, value in io["resources"].items() if key != "events")
                assert value["diagnostics"][0]["span"] == {"start": 0, "end": 0}
                if name == "oversized":
                    assert "exceeds request byte limit" in value["diagnostics"][0]["message"]
    finally:
        if fifo is not None:
            assert stat.S_ISFIFO(fifo.lstat().st_mode)
            fifo.unlink()
    print("Unix FIFO configuration admission: " + ("passed" if fifo is not None else "not applicable on Windows"), flush=True)
    valid = OUT / "ambient-compatible-config.json"
    flags = {
        "missing-value": ["--virtual-io", "--json"],
        "missing-json": ["--virtual-io", str(valid)],
        "duplicate-virtual": ["--virtual-io", str(valid), "--virtual-io", str(valid), "--json"],
        "incompatible-explicit": ["--virtual-io", str(valid), "--explicit-io", "--json"],
        "incompatible-read": ["--virtual-io", str(valid), "--allow-read", str(OUT), "--json"],
        "incompatible-create": ["--virtual-io", str(valid), "--allow-create", str(OUT), "--json"],
        "duplicate-json": ["--virtual-io", str(valid), "--json", "--json"],
        "duplicate-metrics": ["--virtual-io", str(valid), "--metrics", "--metrics", "--json"],
    }
    for name, tail in flags.items():
        for engine, command in commands.items():
            result = run([*map(str, command), *tail], cwd=ROOT, timeout=5)
            assert result.returncode == 2 and result.stdout == b"" and b"usage:" in result.stderr, (name, engine, result)
            for stream in ("stdout", "stderr"):
                path = OUT / ("flags-" + name + "-" + engine + "." + stream + ".txt")
                path.write_bytes(getattr(result, stream)); remember(path)
    return {"config_rejections": 2 * len(paths), "flag_rejections": 2 * len(flags),
            "unix_fifo": "passed" if fifo is not None else "not_applicable_windows"}


def main():
    assert ARTIFACT_ROOT.is_relative_to(ROOT), "artifacts must remain in workspace"
    for folder in (OUT, BUILDS, OUT / "files"):
        folder.mkdir(parents=True, exist_ok=True)
    inventory = cases()
    assert {p.name for p in FIXTURES.glob("*.origin")} == {name + ".origin" for name in EXTRA_BUILDS}, "closed virtual source fixtures"
    runtime_sha = runtime_identity()
    compilers = {False: binary(), True: ROOT / "target/release" / ("origin.exe" if os.name == "nt" else "origin")}
    for compiler in compilers.values():
        remember(compiler)
        version = run([str(compiler), "--version"], cwd=ROOT, timeout=15)
        assert version.returncode == 0 and not version.stderr and version.stdout.decode().strip() == "ORIGIN " + package_version() + " (experimental)"
    receipts = []
    for case in inventory:
        name = case["name"]; compiler = compilers[case["measure"]]
        path = REUSED / name / "receipt.json"
        receipt = validate_receipt(name, path, compiler, ROOT / "experiments/value-representation" / case["source"], runtime_sha, case["measure"])
        receipts.append(path)
        files = {"input.txt": b"row\n"} if case["io"] != "none" else {}
        request = config(files, read="" if case["io"] == "reader" else None, create="" if case["io"] == "writer" else None,
                         policy="ambient_compatible" if case["io"] == "none" else "explicit_authority")
        expected_files = {**files, **({"out.txt": b"prefix"} if case["io"] == "writer" else {})}
        execute_case(name, compiler, receipt, request, case["expected_output"], snapshot([], expected_files), case["error"], physical=True)
    extra = {}
    for name in EXTRA_BUILDS:
        fixture = FIXTURES / (name + ".origin"); remember(fixture)
        entry = OUT / "files" / fixture.name; entry.write_bytes(fixture.read_bytes()); remember(entry)
        assert call(name + "-check", [compilers[False], "project-check", entry])["diagnostics"] == []
        print("Virtual IO focused native build: " + name, flush=True)
        path = BUILDS / name / "receipt.json"
        if path.exists():
            # Repeated runs may reuse an exact checked build; stale evidence is
            # rejected rather than silently accepted or needlessly rebuilt.
            extra[name] = validate_receipt(name, path, compilers[False], fixture, runtime_sha, False)
        else:
            build(entry, path.parent, compilers[False], release=False)
            extra[name] = validate_receipt(name, path, compilers[False], fixture, runtime_sha, False)
        receipts.append(path)
    for name, program, request, output, expected in focused_cases():
        value = execute_case(name, compilers[False], extra[program], request, output, expected)
        focus_io_oracle(name, value)
    negative = admission_rejections(compilers[False], extra["bulk-write"])
    for path, checksum in IMMUTABLE.items():
        assert file_sha(path) == checksum, ("source/config/build/query changed during client", path)
    (OUT / "native-receipts.txt").write_text("\n".join(map(str, receipts)) + "\n", encoding="utf-8", newline="\n")
    provenance = {"report_version": "origin.virtual-io-client/1", "scope": "Actual native-host virtual storage; no Wasm guest/browser execution or disk durability claim",
                  "runtime_source_sha256": runtime_sha, "reused_native_receipts": 20, "additional_native_receipts": 5,
                  "four_engine_cases": 27, **negative, "captures": CAPTURES,
                  "retained_files": [{"path": str(path), "sha256": checksum} for path, checksum in sorted(IMMUTABLE.items())]}
    (OUT / "provenance.txt").write_text(json.dumps(provenance, ensure_ascii=False, indent=2) + "\n", encoding="utf-8", newline="\n")
    print("Virtual IO: 20 reused checked native builds, 5 focused builds, 27 four-engine cases, exact physical/virtual semantics, IO and byte snapshots passed; "
          + str(negative["config_rejections"] + negative["flag_rejections"]) + " admission/flag rejections.")


if __name__ == "__main__":
    main()
