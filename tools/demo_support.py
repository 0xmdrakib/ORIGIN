"""Paths/package identity shared by clients; no compiler implementation imports."""
import os
import re
from pathlib import Path

if not __debug__:
    raise RuntimeError("ORIGIN verification clients require enabled assertions")

ROOT = Path(__file__).resolve().parents[1]
ARTIFACT_ROOT = Path(os.environ.get("ORIGIN_ARTIFACT_DIR", ROOT / "artifacts")).resolve()


def binary(name="origin"):
    return ROOT / "target" / "debug" / (name + (".exe" if os.name == "nt" else ""))


def package_version():
    # Read this repository's literal package version, rather than embedding a
    # stale release number in clients. This is not a general TOML parser. Reject
    # an unfamiliar manifest representation; retain Python 3.10 compatibility.
    source = (ROOT / "Cargo.toml").read_text(encoding="utf-8")
    package = re.search(r"(?ms)^\[package\]\s*\n(.*?)(?=^\[|\Z)", source)
    version = re.search(r'^version\s*=\s*"([0-9A-Za-z.+-]+)"\s*$', package[1], re.M) if package else None
    if version is None:
        raise RuntimeError("expected a literal Cargo package version")
    return version[1]
