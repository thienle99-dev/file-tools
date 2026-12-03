"""Python + Polars prototype for the CSV benchmark (Phase 1).

Purpose: the third configuration of the functionally equivalent baseline. Helps
separate the benefit from the **engine** (pandas → Polars) from the benefit from
**changing language** (Python → Rust).

Must keep the **same** guarantees as the Rust build and the patched pandas baseline:

- History: snapshot after every operation, undo/redo moves exactly one step.
- Fingerprint: BLAKE3 by chunk, checked before replace.
- File write: temp in the same directory → fsync file → replace → fsync parent directory.
- Owner per target: two sessions on the same target get `file_conflict`.
- Auto-save: off by default, runs after commit, tied to the revision.

Chạy: `python benchmarks/python/polars_proto.py`
"""

from __future__ import annotations

import os
import tempfile
from dataclasses import dataclass, field
from pathlib import Path
from typing import Any, Callable

import blake3
import polars as pl

# ---------------------------------------------------------------------------
# Fingerprint and write coordinator (same algorithm as the Rust build)
# ---------------------------------------------------------------------------


def fingerprint_bytes(path: Path) -> str | None:
    """BLAKE3 by 1 MiB chunks. Returns None if the file does not exist yet."""
    if not path.exists():
        return None
    hasher = blake3.blake3()
    with open(path, "rb") as fh:
        for chunk in iter(lambda: fh.read(1024 * 1024), b""):
            hasher.update(chunk)
    return hasher.hexdigest()


def path_key(path: str | os.PathLike[str]) -> str:
    """Stable key by path."""
    p = Path(path)
    if p.exists():
        return str(p.resolve())
    parent = p.parent.resolve() if p.parent.exists() else p.parent.absolute()
    return str(parent / p.name)


class FileConflict(Exception):
    code = "file_conflict"


@dataclass
class WriteCoordinator:
    """One shared instance. Owner per target, fingerprint, atomic write."""

    owners: dict[str, str] = field(default_factory=dict)
    fingerprints: dict[str, str | None] = field(default_factory=dict)

    def acquire(self, path: str, owner: str) -> str:
        key = path_key(path)
        current = self.owners.get(key)
        if current is not None and current != owner:
            raise FileConflict(f"{key} đang thuộc owner {current!r}")
        self.owners[key] = owner
        return key

    def release(self, path: str, owner: str) -> None:
        key = path_key(path)
        if self.owners.get(key) == owner:
            del self.owners[key]

    def remember(self, path: str) -> None:
        key = path_key(path)
        self.fingerprints[key] = fingerprint_bytes(Path(key))

    def write(
        self,
        path: str,
        owner: str,
        writer: Callable[[Path], None],
        release_after: bool = False,
    ) -> str:
        key = self.acquire(path, owner)
        try:
            expected = self.fingerprints.get(key, "__unset__")
            if expected != "__unset__":
                actual = fingerprint_bytes(Path(key))
                if actual != expected:
                    raise FileConflict(f"{key} đã bị sửa ngoài")

            target = Path(key)
            target.parent.mkdir(parents=True, exist_ok=True)
            fd, tmp_name = tempfile.mkstemp(
                dir=str(target.parent), prefix=f".{target.name}.", suffix=".tmp"
            )
            os.close(fd)
            tmp = Path(tmp_name)
            try:
                writer(tmp)
                with open(tmp, "rb") as fh:
                    os.fsync(fh.fileno())
                os.replace(tmp, target)
                dir_fd = os.open(str(target.parent), os.O_RDONLY)
                try:
                    os.fsync(dir_fd)
                finally:
                    os.close(dir_fd)
            finally:
                if tmp.exists():
                    tmp.unlink(missing_ok=True)

            self.fingerprints[key] = fingerprint_bytes(target)
            return key
        finally:
            if release_after:
                self.release(path, owner)


# ---------------------------------------------------------------------------
# History: snapshot after every operation
# ---------------------------------------------------------------------------


@dataclass
class Revision:
    id: str
    operation: str
    frame: pl.DataFrame


@dataclass
class History:
    """snapshots[i] is the state AFTER operation i."""

    session_id: str
    max_history: int = 100
    seq: int = 0
    revisions: list[Revision] = field(default_factory=list)
    current_index: int = -1

    def push(self, operation: str, frame: pl.DataFrame) -> str:
        # Cut the redo branch.
        if self.current_index < len(self.revisions) - 1:
            self.revisions = self.revisions[: self.current_index + 1]

        self.seq += 1
        rev = Revision(id=f"{self.session_id}_{self.seq:06}", operation=operation, frame=frame)
        self.revisions.append(rev)
        self.current_index += 1

        while len(self.revisions) > self.max_history:
            self.revisions.pop(0)
            self.current_index -= 1
        return rev.id

    def can_undo(self) -> bool:
        return self.current_index >= 1

    def can_redo(self) -> bool:
        return self.current_index + 1 < len(self.revisions)

    def undo(self) -> Revision | None:
        if not self.can_undo():
            return None
        self.current_index -= 1
        return self.revisions[self.current_index]

    def redo(self) -> Revision | None:
        if not self.can_redo():
            return None
        self.current_index += 1
        return self.revisions[self.current_index]

    def current(self) -> Revision | None:
        if self.current_index < 0:
            return None
        return self.revisions[self.current_index]


# ---------------------------------------------------------------------------
# Auto-save
# ---------------------------------------------------------------------------


@dataclass
class AutoSaveConfig:
    """Off by default, never defaults to overwrite."""

    enabled: bool = False
    mode: str = "disabled"  # disabled | after_operation | periodic | hybrid
    strategy: str = "backup"  # overwrite | backup | versioned | custom
    interval_seconds: int = 300
    max_backups: int = 10
    backup_dir: str = ".csv_backups"
    custom_path: str | None = None

    def saves_after_operation(self) -> bool:
        return self.enabled and self.mode in ("after_operation", "hybrid")

    def target_for(self, session_id: str, source: str | None, seq: int) -> str | None:
        if self.strategy == "overwrite":
            return source
        if self.strategy == "backup":
            return os.path.join(self.backup_dir, f"backup_{session_id}_{seq:06}.csv")
        if self.strategy == "versioned":
            return os.path.join(self.backup_dir, f"version_{session_id}_v{seq:04}.csv")
        return self.custom_path


# ---------------------------------------------------------------------------
# Session
# ---------------------------------------------------------------------------


@dataclass
class Session:
    session_id: str
    history: History
    file_path: str | None = None
    autosave: AutoSaveConfig = field(default_factory=AutoSaveConfig)
    revision_seq: int = 0
    dirty_revision: int | None = None

    def frame(self) -> pl.DataFrame | None:
        cur = self.history.current()
        return cur.frame if cur else None


@dataclass
class SaveStatus:
    success: bool
    dirty: bool
    error: str | None = None
    code: str | None = None


@dataclass
class CommitResult:
    revision_id: str
    rows: int
    columns: int
    save: SaveStatus | None = None


class CsvService:
    """Same mutation → history → auto-save path as the Rust build."""

    def __init__(self, coordinator: WriteCoordinator) -> None:
        self.coordinator = coordinator
        self.sessions: dict[str, Session] = {}

    def create(self) -> str:
        sid = f"s{len(self.sessions) + 1}"
        self.sessions[sid] = Session(session_id=sid, history=History(session_id=sid))
        return sid

    def load(self, session_id: str, frame: pl.DataFrame, file_path: str | None) -> CommitResult:
        s = self.sessions[session_id]
        rev_id = s.history.push("load", frame)
        s.file_path = file_path
        if file_path:
            self.coordinator.remember(file_path)
        return CommitResult(rev_id, frame.height, frame.width)

    def commit(
        self, session_id: str, operation: str, apply: Callable[[pl.DataFrame], pl.DataFrame]
    ) -> CommitResult:
        s = self.sessions[session_id]
        current = s.frame()
        if current is None:
            raise ValueError("empty_dataframe")
        next_frame = apply(current)
        rev_id = s.history.push(operation, next_frame)
        s.revision_seq += 1
        save = self._autosave_after_commit(s)
        return CommitResult(rev_id, next_frame.height, next_frame.width, save)

    def undo(self, session_id: str) -> CommitResult:
        s = self.sessions[session_id]
        rev = s.history.undo()
        if rev is None:
            raise ValueError("no_operations_to_undo")
        save = self._autosave_after_commit(s)
        return CommitResult(rev.id, rev.frame.height, rev.frame.width, save)

    def redo(self, session_id: str) -> CommitResult:
        s = self.sessions[session_id]
        rev = s.history.redo()
        if rev is None:
            raise ValueError("no_operations_to_redo")
        save = self._autosave_after_commit(s)
        return CommitResult(rev.id, rev.frame.height, rev.frame.width, save)

    def _autosave_after_commit(self, s: Session) -> SaveStatus | None:
        if not s.autosave.saves_after_operation():
            return None
        frame = s.frame()
        if frame is None:
            return None
        target = s.autosave.target_for(s.session_id, s.file_path, s.revision_seq)
        if target is None:
            return None
        owner = f"csv:{s.session_id}"
        try:
            self.coordinator.write(target, owner, lambda tmp: frame.write_csv(tmp))
            s.dirty_revision = None
            return SaveStatus(success=True, dirty=False)
        except FileConflict as exc:
            s.dirty_revision = s.revision_seq
            return SaveStatus(success=False, dirty=True, error=str(exc), code=exc.code)
        except Exception as exc:  # noqa: BLE001
            s.dirty_revision = s.revision_seq
            return SaveStatus(success=False, dirty=True, error=str(exc), code="save_failed")

    def save(self, session_id: str, path: str) -> str:
        s = self.sessions[session_id]
        frame = s.frame()
        if frame is None:
            raise ValueError("empty_dataframe")
        return self.coordinator.write(path, f"csv:{session_id}", lambda tmp: frame.write_csv(tmp))


# ---------------------------------------------------------------------------
# Transformations (same semantics as the Rust build)
# ---------------------------------------------------------------------------


def filter_rows(df: pl.DataFrame, conditions: list[dict[str, Any]], mode: str = "and") -> pl.DataFrame:
    if not conditions:
        raise ValueError("no_conditions")
    if mode not in ("and", "or"):
        raise ValueError(f"unsupported_mode: {mode}")

    expr: pl.Expr | None = None
    for c in conditions:
        col = c["column"]
        op = c["operator"]
        val = c.get("value")
        if col not in df.columns:
            raise ValueError(f"column_not_found: {col}")

        e = pl.col(col)
        if op == "==":
            m = e == val
        elif op == "!=":
            m = e != val
        elif op == ">":
            m = e > val
        elif op == ">=":
            m = e >= val
        elif op == "<":
            m = e < val
        elif op == "<=":
            m = e <= val
        elif op == "contains":
            m = e.cast(pl.String).str.contains(str(val), literal=True)
        elif op == "starts_with":
            m = e.cast(pl.String).str.starts_with(str(val))
        elif op == "ends_with":
            m = e.cast(pl.String).str.ends_with(str(val))
        elif op == "in":
            m = e.is_in(val if isinstance(val, list) else [val])
        elif op == "not_in":
            m = ~e.is_in(val if isinstance(val, list) else [val])
        elif op == "is_null":
            m = e.is_null()
        elif op == "not_null":
            m = e.is_not_null()
        else:
            raise ValueError(f"unsupported_operator: {op}")

        expr = m if expr is None else (expr & m if mode == "and" else expr | m)

    return df.filter(expr)


def sort_data(df: pl.DataFrame, specs: list[tuple[str, bool]]) -> pl.DataFrame:
    if not specs:
        raise ValueError("no_sort_columns")
    for name, _ in specs:
        if name not in df.columns:
            raise ValueError(f"column_not_found: {name}")
    return df.sort(
        [n for n, _ in specs],
        descending=[not asc for _, asc in specs],
        maintain_order=True,
    )


def select_columns(df: pl.DataFrame, names: list[str]) -> pl.DataFrame:
    for n in names:
        if n not in df.columns:
            raise ValueError(f"column_not_found: {n}")
    return df.select(names)


def rename_columns(df: pl.DataFrame, mapping: dict[str, str]) -> pl.DataFrame:
    for old in mapping:
        if old not in df.columns:
            raise ValueError(f"column_not_found: {old}")
    new_names = [mapping.get(c, c) for c in df.columns]
    if len(set(new_names)) != len(new_names):
        dupes = sorted({n for n in new_names if new_names.count(n) > 1})
        raise ValueError(f"duplicate_column_names: {dupes}")
    return df.rename(mapping)


def remove_columns(df: pl.DataFrame, names: list[str]) -> pl.DataFrame:
    for n in names:
        if n not in df.columns:
            raise ValueError(f"column_not_found: {n}")
    return df.drop(names)


def add_constant_column(df: pl.DataFrame, name: str, value: Any) -> pl.DataFrame:
    if name in df.columns:
        raise ValueError(f"column_exists: {name}")
    return df.with_columns(pl.lit(value).alias(name))


def group_by_aggregate(
    df: pl.DataFrame, group_by: list[str], aggregations: dict[str, str]
) -> pl.DataFrame:
    if not group_by:
        raise ValueError("no_group_columns")
    for g in group_by:
        if g not in df.columns:
            raise ValueError(f"column_not_found: {g}")

    aggs = []
    for col_name, func in aggregations.items():
        if col_name not in df.columns:
            raise ValueError(f"column_not_found: {col_name}")
        e = pl.col(col_name)
        if func == "count":
            a = e.count()
        elif func == "sum":
            a = e.sum()
        elif func == "mean":
            a = e.mean()
        elif func == "min":
            a = e.min()
        elif func == "max":
            a = e.max()
        else:
            raise ValueError(f"unsupported_aggregation: {func}")
        aggs.append(a.alias(f"{col_name}_{func}"))

    out = df.group_by(group_by).agg(aggs)
    order = list(group_by) + [f"{c}_{f}" for c, f in aggregations.items()]
    out = out.select(order)
    # Row order after group_by is unspecified; sort by the group columns to be reproducible.
    return out.sort(group_by, maintain_order=True)


def preview(df: pl.DataFrame, limit: int = 5) -> list[dict[str, Any]]:
    """First `limit` rows, NaN/±Infinity become None."""
    head = df.head(limit)
    rows = head.to_dicts()
    for row in rows:
        for k, v in row.items():
            if isinstance(v, float) and (v != v or v in (float("inf"), float("-inf"))):
                row[k] = None
    return rows


if __name__ == "__main__":
    # Smoke test nhanh.
    coord = WriteCoordinator()
    svc = CsvService(coord)
    sid = svc.create()
    df = pl.DataFrame({"a": [1, 2, 3, 4], "b": ["x", "y", "x", "y"]})
    svc.load(sid, df, None)
    r = svc.commit(sid, "filter", lambda d: filter_rows(d, [{"column": "a", "operator": ">", "value": 1}]))
    print("filter ->", r.rows, "dòng")
    r = svc.undo(sid)
    print("undo ->", r.rows, "dòng")
    r = svc.redo(sid)
    print("redo ->", r.rows, "dòng")
    g = svc.commit(sid, "group_by", lambda d: group_by_aggregate(d, ["b"], {"a": "sum"}))
    print("group ->", g.rows, "dòng")
    print("preview:", preview(svc.sessions[sid].frame()))
