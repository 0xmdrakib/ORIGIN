"""Exercise formatter/recovery through the public CLI without changing originals."""
import json
import subprocess
from demo_support import ARTIFACT_ROOT, ROOT, binary

EXE = binary()
OUT = ARTIFACT_ROOT / "tooling-demo"


def call(*args, expected=0):
    result = subprocess.run(
        [str(EXE), *map(str, args)], cwd=ROOT, capture_output=True,
        text=True, encoding="utf-8", check=False,
    )
    if result.returncode != expected:
        raise RuntimeError(f"CLI exit {result.returncode}: {result.stdout}\n{result.stderr}")
    return json.loads(result.stdout)


def save(name, value):
    path = OUT / name
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(value, ensure_ascii=False, indent=2) + "\n", encoding="utf-8", newline="\n")


def main():
    inspection = call("project-inspect", "examples/data/main.origin")
    originals = {module["path"]: module["source"] for module in inspection["modules"]}
    for path, source in originals.items():
        preview = call("fmt", ROOT / "examples" / "data" / path, "--json")
        assert preview["base_source"] == source
        save(f"previews/{path}.json", preview)
        output = OUT / "formatted" / path
        output.parent.mkdir(parents=True, exist_ok=True)
        output.write_text(preview["formatted_source"], encoding="utf-8", newline="\n")
        check = call("fmt", output, "--check", "--json")
        assert check["changed"] is False
    original = call("project-run", "examples/data/main.origin", "--json")
    formatted = call("project-run", OUT / "formatted" / "main.origin", "--json")
    assert original == formatted
    save("execution.json", formatted)
    recovery = call("recover", "examples/tooling/broken.origin", "--json", expected=1)
    assert len(recovery["diagnostics"]) >= 3
    assert any(error["code"] == "E0003" for error in recovery["diagnostics"])
    assert [f["name"]["text"] for f in recovery["program"]["functions"]] == ["first", "second"]
    save("recovery.json", recovery)
    clean = call("recover", OUT / "formatted" / "stats.origin", "--json")
    assert clean["diagnostics"] == [] and clean["diagnostics_truncated"] is False
    save("clean-recovery.json", clean)
    current = call("project-inspect", "examples/data/main.origin")
    assert originals == {module["path"]: module["source"] for module in current["modules"]}
    print(f"Formatted {len(originals)} modules; all format checks pass; complete data output unchanged.")
    print(f"Recovered {len(recovery['diagnostics'])} diagnostics and two function outlines; original sources untouched.")


if __name__ == "__main__":
    main()
