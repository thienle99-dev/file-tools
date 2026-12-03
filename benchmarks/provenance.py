"""Shared provenance helpers for the Phase 1 benchmark scripts.

`run.py` already writes a full manifest. `flow.py`, `startup.py` and
`multi_session.py` previously wrote only aggregate results, so their artifacts
could not be tied to a binary/fixture/commit (audit finding M-1). This module
gives those scripts the same provenance fields without duplicating the code.
"""

from __future__ import annotations

import hashlib
import platform
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
BIN = ROOT / "target" / "release" / "file-tools"


def sha256_file(path: Path) -> str:
    h = hashlib.sha256()
    with open(path, "rb") as fh:
        for chunk in iter(lambda: fh.read(1024 * 1024), b""):
            h.update(chunk)
    return h.hexdigest()


def git_commit(repo: Path = ROOT) -> str:
    try:
        return subprocess.run(
            ["git", "-C", str(repo), "rev-parse", "HEAD"],
            capture_output=True,
            text=True,
            timeout=5,
        ).stdout.strip()
    except (subprocess.SubprocessError, OSError):
        return "unknown"


def git_dirty(repo: Path = ROOT) -> bool:
    try:
        out = subprocess.run(
            ["git", "-C", str(repo), "status", "--porcelain"],
            capture_output=True,
            text=True,
            timeout=5,
        ).stdout
        return bool(out.strip())
    except (subprocess.SubprocessError, OSError):
        return False


def manifest(fixtures: list[Path] | None = None) -> dict:
    """Provenance block: commit, binary hash, fixture hashes, toolchain, env."""
    fixtures = fixtures or []
    return {
        "command": " ".join([sys.executable, *sys.argv]),
        "commit": git_commit(),
        "working_tree_dirty": git_dirty(),
        "binary_sha256": sha256_file(BIN) if BIN.exists() else "",
        "fixture_sha256": {
            f.name: sha256_file(f) for f in fixtures if f.exists()
        },
        "python_executable": sys.executable,
        "python_version": platform.python_version(),
        "os": f"{platform.system()} {platform.release()}",
        "machine": platform.machine(),
        "rustc": subprocess.run(
            ["rustc", "--version"], capture_output=True, text=True
        ).stdout.strip(),
        "cargo": subprocess.run(
            ["cargo", "--version"], capture_output=True, text=True
        ).stdout.strip(),
    }
