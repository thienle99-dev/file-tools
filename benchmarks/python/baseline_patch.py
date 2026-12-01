"""Baseline patch cho benchmark CSV Editor (Phase 0).

Mục đích: đưa source Python về hành vi tương đương chức năng với contract
trong `docs/contracts/behavior-contract.md`, để dùng làm baseline thứ hai
("baseline tương đương chức năng") bên cạnh baseline nguyên trạng.

Patch này CHỈ sửa correctness, không tối ưu hiệu năng:
  1. Undo/redo khôi phục đúng một thao tác (snapshot sau mỗi thao tác).
  2. Auto-save thực sự được gọi từ mutation path; mặc định tắt.
  3. Ghi file qua write coordinator: owner theo đích, fingerprint BLAKE3,
     temp file cùng thư mục + fsync + replace.

Không sửa checkout Python gốc. Áp dụng bằng `apply()` trong process benchmark.

Yêu cầu: `blake3` phải cài trong môi trường benchmark. Patch cố tình fail rõ
ràng nếu thiếu, thay vì âm thầm đổi thuật toán fingerprint.
"""

from __future__ import annotations

import asyncio
import functools
import hashlib
import logging
import os
import tempfile
from pathlib import Path
from typing import Any, Callable

try:
    import blake3
except ImportError as exc:  # pragma: no cover - môi trường thiếu dependency
    raise ImportError(
        "baseline_patch cần `blake3` để dùng cùng thuật toán fingerprint với "
        "prototype Rust. Cài bằng: uv pip install blake3"
    ) from exc

import pandas as pd

logger = logging.getLogger(__name__)

# ---------------------------------------------------------------------------
# 1. Fingerprint và write coordinator
# ---------------------------------------------------------------------------


def _fingerprint_bytes(path: Path) -> str | None:
    """BLAKE3 theo chunk. Trả None nếu file chưa tồn tại."""
    if not path.exists():
        return None
    hasher = blake3.blake3()
    with open(path, "rb") as fh:
        for chunk in iter(lambda: fh.read(1024 * 1024), b""):
            hasher.update(chunk)
    return hasher.hexdigest()


def _path_key(path: str | os.PathLike[str]) -> str:
    """Key ổn định theo đường dẫn: resolve symlink nếu tồn tại, nếu không thì
    chuẩn hoá thư mục cha + tên file."""
    p = Path(path)
    if p.exists():
        return str(p.resolve())
    parent = p.parent.resolve() if p.parent.exists() else p.parent.absolute()
    return str(parent / p.name)


def _inode_of(path: str | os.PathLike[str]) -> str | None:
    """Identity (device, inode) để hợp nhất hard link cùng inode."""
    try:
        st = os.stat(path)
    except OSError:
        return None
    return f"{st.st_dev}:{st.st_ino}"


class FileConflict(Exception):
    """Owner thứ hai hoặc file bị sửa ngoài."""

    code = "file_conflict"


class WriteCoordinator:
    """Một instance dùng chung cho toàn process.

    - Mỗi đích chỉ có một owner được ghi.
    - Fingerprint lưu theo đích; kiểm tra lại trước khi replace.
    - Ghi temp file cùng thư mục, fsync, rồi os.replace.
    - **Toàn bộ** thao tác ghi (kiểm tra fingerprint → temp → replace → cập nhật
      fingerprint) được tuần tự hoá theo key đích, nên hai write đồng thời cùng
      owner không thể đan xen.
    - Hard link cùng inode được hợp nhất thành một key.
    - Quyền session gắn với đích (`acquire_session`) tách khỏi quyền export một
      lần (`write(..., release_after=True)`), nên export vào đích của chính
      session không giải phóng quyền lâu dài.
    """

    def __init__(self) -> None:
        self._owners: dict[str, str] = {}
        self._fingerprints: dict[str, str | None] = {}
        self._lock = asyncio.Lock()
        # Khoá tuần tự hoá theo key đích, tách khỏi _lock bảo vệ dict.
        self._write_locks: dict[str, asyncio.Lock] = {}
        # Ánh xạ inode -> key để hợp nhất hard link.
        self._inode_index: dict[str, str] = {}

    # -- key ---------------------------------------------------------------

    def _key(self, path: str) -> str:
        """Key ổn định theo đường dẫn; hard link cùng inode trỏ về key đầu tiên."""
        inode = _inode_of(path)
        if inode is not None:
            existing = self._inode_index.get(inode)
            if existing is not None:
                return existing
        key = _path_key(path)
        if inode is not None:
            self._inode_index[inode] = key
        return key

    def _write_lock(self, key: str) -> asyncio.Lock:
        lock = self._write_locks.get(key)
        if lock is None:
            lock = asyncio.Lock()
            self._write_locks[key] = lock
        return lock

    # -- ownership ---------------------------------------------------------

    async def acquire(self, path: str, owner: str) -> str:
        key = self._key(path)
        async with self._lock:
            current = self._owners.get(key)
            if current is not None and current != owner:
                raise FileConflict(
                    f"{key} đang thuộc owner {current!r}, từ chối {owner!r}"
                )
            self._owners[key] = owner
            return key

    async def release(self, path: str, owner: str) -> None:
        key = self._key(path)
        async with self._lock:
            if self._owners.get(key) == owner:
                del self._owners[key]
                # Dọn lock ghi khi không còn owner và không ai đang giữ.
                lock = self._write_locks.get(key)
                if lock is not None and not lock.locked():
                    del self._write_locks[key]

    async def release_session(self, path: str, owner: str) -> None:
        """Giải phóng quyền của session khi đóng session hoặc chuyển đích."""
        await self.release(path, owner)

    def release_sync(self, path: str, owner: str) -> None:
        """Như `release()` nhưng sync, cho đường eviction không await được.

        Dọn cả owner lẫn write_lock, để không rò rỉ lock khi session bị evict.
        """
        key = self._key(path)
        if self._owners.get(key) == owner:
            del self._owners[key]
            lock = self._write_locks.get(key)
            if lock is not None and not lock.locked():
                del self._write_locks[key]

    # -- fingerprint -------------------------------------------------------

    def remember(self, path: str) -> None:
        """Ghi nhận fingerprint hiện tại (dùng khi load hoặc nhận đích)."""
        key = self._key(path)
        self._fingerprints[key] = _fingerprint_bytes(Path(key))

    def _check_unchanged(self, key: str) -> None:
        expected = self._fingerprints.get(key, "__unset__")
        if expected == "__unset__":
            # Chưa từng ghi nhận: chấp nhận và ghi nhận luôn.
            self._fingerprints[key] = _fingerprint_bytes(Path(key))
            return
        actual = _fingerprint_bytes(Path(key))
        if actual != expected:
            raise FileConflict(
                f"{key} đã bị sửa/xoá/thay thế bên ngoài "
                f"(expected={expected}, actual={actual})"
            )

    # -- write -------------------------------------------------------------

    async def write(
        self,
        path: str,
        owner: str,
        writer: Callable[[Path], None],
        release_after: bool = False,
        temp_suffix: str | None = None,
    ) -> str:
        """Ghi atomic vào `path` dưới quyền của `owner`.

        `writer` nhận một Path tạm và ghi nội dung vào đó.

        `release_after=False` (mặc định) giữ quyền sau khi ghi — dùng cho đích
        chỉnh sửa/auto-save gắn với session. `release_after=True` nhả quyền
        ngay — dùng cho export một lần sang đích **khác**.

        `temp_suffix` cho phép chọn phần mở rộng temp khớp định dạng (ví dụ
        `.xlsx` cho Excel), vì pandas suy engine từ phần mở rộng.
        """
        key = None
        acquired = False
        try:
            key = await self.acquire(path, owner)
            acquired = True
            lock = self._write_lock(key)
            # Tuần tự hoá toàn bộ thao tác ghi theo key đích.
            async with lock:
                self._check_unchanged(key)

                target = Path(key)
                target.parent.mkdir(parents=True, exist_ok=True)
                suffix = temp_suffix if temp_suffix is not None else ".tmp"
                fd, tmp_name = tempfile.mkstemp(
                    dir=str(target.parent), prefix=f".{target.name}.", suffix=suffix
                )
                os.close(fd)
                tmp = Path(tmp_name)
                try:
                    writer(tmp)
                    with open(tmp, "rb") as fh:
                        os.fsync(fh.fileno())
                    os.replace(tmp, target)
                    # fsync thư mục cha để bền vững entry rename.
                    dir_fd = os.open(str(target.parent), os.O_RDONLY)
                    try:
                        os.fsync(dir_fd)
                    finally:
                        os.close(dir_fd)
                finally:
                    if tmp.exists():
                        tmp.unlink(missing_ok=True)

                self._fingerprints[key] = _fingerprint_bytes(target)
                # Sau replace, inode đổi; ánh xạ inode mới về key cũ để lần
                # truy cập sau (kể cả qua hard link) vẫn trúng cùng key.
                inode = _inode_of(target)
                if inode is not None:
                    self._inode_index[inode] = key
                return key
        except asyncio.CancelledError:
            # F-17: task bị huỷ giữa lúc ghi. Tác vụ đã acquire owner; phải nhả
            # để không rò quyền vĩnh viễn. Ghi atomic đã xong hoặc chưa bắt đầu
            # nên không có file dở dang (temp được dọn trong finally lồng).
            if acquired and key is not None:
                await self.release(path, owner)
            raise
        finally:
            if release_after and acquired and key is not None:
                await self.release(path, owner)


COORDINATOR = WriteCoordinator()


# ---------------------------------------------------------------------------
# 2. History: snapshot sau mỗi thao tác, undo/redo đúng một bước
# ---------------------------------------------------------------------------


class PerOperationHistory:
    """Thay `HistoryManager` cho benchmark.

    Mô hình: `snapshots[i]` là trạng thái SAU thao tác i.
    `current_index` trỏ tới thao tác hiện tại.
    - undo: current_index -= 1, df = snapshots[current_index]
    - redo: current_index += 1, df = snapshots[current_index]
    - mutation mới: cắt history về current_index + 1
    """

    def __init__(self, session_id: str, max_history: int = 100) -> None:
        self.session_id = session_id
        self.max_history = max_history
        self.operations: list[dict[str, Any]] = []
        self.snapshots: list[pd.DataFrame] = []
        self.current_index = -1
        # Sequence đơn điệu cho operation ID; không reset khi cắt nhánh/retention.
        self._seq = 0
        # Sequence riêng cho audit ID.
        self._audit_seq = 0
        # Audit log riêng: không tạo revision, không cắt redo.
        self.audit: list[dict[str, Any]] = []

    # -- ghi ---------------------------------------------------------------

    def add_operation(
        self,
        operation_type: str,
        details: dict[str, Any],
        after_data: pd.DataFrame,
        metadata: dict[str, Any] | None = None,
    ) -> str:
        # Mutation mới cắt nhánh redo.
        if self.current_index < len(self.operations) - 1:
            self.operations = self.operations[: self.current_index + 1]
            self.snapshots = self.snapshots[: self.current_index + 1]

        # ID đơn điệu, không reset khi cắt nhánh redo hay retention.
        self._seq += 1
        op_id = f"{self.session_id}_{self._seq:06d}"
        self.operations.append(
            {
                "operation_id": op_id,
                "operation_type": operation_type,
                "details": details,
                "metadata": metadata or {},
            }
        )
        self.snapshots.append(after_data.copy())
        self.current_index += 1

        while len(self.operations) > self.max_history:
            self.operations.pop(0)
            self.snapshots.pop(0)
            self.current_index -= 1

        return op_id

    def add_audit(self, operation_type: str, details: dict[str, Any]) -> None:
        """Ghi audit log riêng: không tạo revision, không cắt redo."""
        # Dùng sequence riêng để ID audit không xen vào dải ID operation.
        self._audit_seq += 1
        self.audit.append(
            {
                "operation_id": f"{self.session_id}_audit_{self._audit_seq:06d}",
                "operation_type": operation_type,
                "details": details,
            }
        )

    def clear_history(self) -> None:
        """Xoá undo/redo và audit, GIỮ bảng hiện tại làm mốc cho lần sửa kế tiếp.

        Mốc được lưu ẩn: không hiện trong `get_history`, không undo được, nhưng
        là trạng thái mà lần undo đầu tiên sau clear quay về.
        """
        baseline = None
        if self.operations and 0 <= self.current_index < len(self.snapshots):
            baseline = self.snapshots[self.current_index].copy()
        self.operations.clear()
        self.snapshots.clear()
        self.audit.clear()
        self.current_index = -1
        if baseline is not None:
            self._seq += 1
            self.operations.append(
                {
                    "operation_id": f"{self.session_id}_{self._seq:06d}",
                    "operation_type": "clear_baseline",
                    "details": {"hidden": True},
                    "metadata": {},
                }
            )
            self.snapshots.append(baseline)
            self.current_index = 0

    # -- truy vấn ----------------------------------------------------------

    def can_undo(self) -> bool:
        # Không undo được thao tác load (revision gốc), TRỪ khi revision gốc là
        # mốc ẩn sau clear_history — khi đó undo lần sửa đầu tiên phải quay về nó.
        if self.current_index < 0:
            return False
        if self.current_index == 0:
            return self.operations[0].get("details", {}).get("hidden", False)
        return True

    def can_redo(self) -> bool:
        return self.current_index < len(self.operations) - 1

    # -- điều hướng --------------------------------------------------------

    def undo(self) -> tuple[dict[str, Any] | None, pd.DataFrame | None]:
        if not self.can_undo():
            return None, None
        undone = self.operations[self.current_index]
        self.current_index -= 1
        return undone, self.snapshots[self.current_index].copy()

    def redo(self) -> tuple[dict[str, Any] | None, pd.DataFrame | None]:
        if not self.can_redo():
            return None, None
        self.current_index += 1
        return self.operations[self.current_index], self.snapshots[self.current_index].copy()

    def restore_to_operation(
        self, operation_id: str
    ) -> tuple[dict[str, Any] | None, pd.DataFrame | None]:
        for i, op in enumerate(self.operations):
            if op["operation_id"] == operation_id:
                self.current_index = i
                return op, self.snapshots[i].copy()
        return None, None

    def get_history(self, limit: int | None = None) -> list[dict[str, Any]]:
        # Ẩn mốc nội bộ sau clear_history khỏi danh sách hiển thị.
        visible = [
            (i, op)
            for i, op in enumerate(self.operations)
            if not op.get("details", {}).get("hidden")
        ]
        start = 0 if limit is None else max(0, len(visible) - limit)
        out = []
        for i, op in visible[start:]:
            entry = dict(op)
            entry["index"] = i
            entry["is_current"] = i == self.current_index
            out.append(entry)
        return out

    def get_statistics(self) -> dict[str, Any]:
        return {
            "total_operations": len(self.operations),
            "current_position": self.current_index + 1,
            "can_undo": self.can_undo(),
            "can_redo": self.can_redo(),
        }


# ---------------------------------------------------------------------------
# 3. Áp dụng patch
# ---------------------------------------------------------------------------

# Tool mutation -> OperationType. Chỉ các tool này tạo revision.
_MUTATION_TOOLS: dict[str, str] = {
    "filter_rows": "filter",
    "sort_data": "sort",
    "select_columns": "select",
    "rename_columns": "rename",
    "add_column": "add_column",
    "remove_columns": "remove_column",
    "change_column_type": "change_type",
    "fill_missing_values": "fill_missing",
    "remove_duplicates": "remove_duplicates",
    "update_column": "update_column",
    "group_by_aggregate": "group_by",
}

# Tool audit: không tạo revision, không cắt redo, không auto-save.
_AUDIT_TOOLS = {
    "get_statistics",
    "get_column_statistics",
    "get_correlation_matrix",
    "get_value_counts",
    "detect_outliers",
    "profile_data",
    "validate_schema",
    "check_data_quality",
    "find_anomalies",
    "get_history",
    "get_auto_save_status",
    "get_session_info",
    "list_sessions",
}


def apply() -> dict[str, Any]:
    """Áp dụng patch vào process hiện tại. Trả báo cáo những gì đã thay đổi."""
    from src.csv_editor.models import auto_save as auto_save_mod
    from src.csv_editor.models import csv_session as session_mod
    from src.csv_editor.tools import analytics, io_operations, transformations, validation

    changed: list[str] = []

    # -- 3.1 Auto-save mặc định tắt ---------------------------------------
    _orig_config_init = auto_save_mod.AutoSaveConfig.__init__

    def _config_init(self, *args, **kwargs):  # type: ignore[no-untyped-def]
        kwargs.setdefault("enabled", False)
        kwargs.setdefault("mode", auto_save_mod.AutoSaveMode.DISABLED)
        kwargs.setdefault("strategy", auto_save_mod.AutoSaveStrategy.BACKUP)
        _orig_config_init(self, *args, **kwargs)

    auto_save_mod.AutoSaveConfig.__init__ = _config_init  # type: ignore[method-assign]
    changed.append("AutoSaveConfig mặc định tắt")

    # -- 3.1b trigger_save giữ mã lỗi (file_conflict) ----------------------
    _orig_trigger_save = auto_save_mod.AutoSaveManager.trigger_save

    async def _trigger_save(self, save_callback, trigger="manual"):  # type: ignore[no-untyped-def]
        result = await _orig_trigger_save(self, save_callback, trigger)
        # trigger_save gốc chỉ giữ `error`; bổ sung `code` để caller phân biệt
        # file_conflict với lỗi I/O khác.
        if not result.get("success") and "code" not in result:
            err = result.get("error") or ""
            if "đã bị sửa" in err or "đang thuộc owner" in err:
                result["code"] = "file_conflict"
        return result

    auto_save_mod.AutoSaveManager.trigger_save = _trigger_save  # type: ignore[method-assign]
    changed.append("trigger_save giữ mã lỗi file_conflict")

    # -- 3.2 History theo từng thao tác -----------------------------------
    _orig_session_init = session_mod.CSVSession.__init__

    def _session_init(self, *args, **kwargs):  # type: ignore[no-untyped-def]
        _orig_session_init(self, *args, **kwargs)
        if self.history_manager is not None:
            self.history_manager = PerOperationHistory(self.session_id)

    session_mod.CSVSession.__init__ = _session_init  # type: ignore[method-assign]
    changed.append("HistoryManager -> PerOperationHistory")

    # -- 3.3 record_operation: ghi snapshot SAU thao tác ------------------
    # Audit và file không tạo revision (contract §1) nhưng vẫn ghi audit log
    # riêng, để statistics/profile có dấu vết mà không cắt nhánh redo.
    _NON_REVISION_OPS = {
        "analyze",
        "validate",
        "quality_check",
        "anomaly_detection",
        "profile",
        "export",
    }

    def _record_operation(self, operation_type, details):  # type: ignore[no-untyped-def]
        if getattr(self, "_suppress_record", False):
            return
        if self.history_manager is None or self.df is None:
            return
        op_value = operation_type.value if hasattr(operation_type, "value") else str(operation_type)
        if op_value in _NON_REVISION_OPS:
            # Audit: ghi audit log riêng, không tạo revision, không cắt redo,
            # không auto-save.
            self.history_manager.add_audit(op_value, details)
            return
        self.history_manager.add_operation(
            operation_type=op_value,
            details=details,
            after_data=self.df,
            metadata={"file_path": self.file_path},
        )

    session_mod.CSVSession.record_operation = _record_operation  # type: ignore[method-assign]
    changed.append("record_operation ghi snapshot sau thao tác, audit vào log riêng")

    # -- 3.4 undo/redo/restore dùng PerOperationHistory -------------------
    def _attach_save_status(
        result: dict[str, Any],
        save_result: dict[str, Any] | None,
        revision_id: str | None = None,
    ) -> dict[str, Any]:
        """Gắn trạng thái lưu vào kết quả; không che lỗi lưu sau commit."""
        if save_result is None:
            return result
        if save_result.get("success"):
            result["save"] = {"success": True, "dirty": False}
            if revision_id is not None:
                result["save"]["revision_id"] = revision_id
        else:
            result["save"] = {
                "success": False,
                "committed": True,
                "dirty": True,
                "error": save_result.get("error"),
                "code": save_result.get("code", "save_failed"),
            }
            if revision_id is not None:
                result["save"]["revision_id"] = revision_id
            result["warnings"] = list(result.get("warnings") or []) + [
                "trạng thái đã đổi nhưng lưu thất bại"
            ]
        return result

    async def _undo(self):  # type: ignore[no-untyped-def]
        if self.history_manager is None:
            return {"success": False, "error": "History is not enabled"}
        op, snap = self.history_manager.undo()
        if snap is None:
            return {"success": False, "error": "no_operations_to_undo"}
        self.df = snap
        # Revision hiện tại sau undo là revision mà con trỏ đang trỏ tới.
        current = self.history_manager.operations[self.history_manager.current_index]
        save_result = await self.trigger_auto_save_if_needed()
        return _attach_save_status(
            {
                "success": True,
                "message": f"Undid operation: {op['operation_type']}",
                "operation": op,
                "can_undo": self.history_manager.can_undo(),
                "can_redo": self.history_manager.can_redo(),
            },
            save_result,
            current["operation_id"],
        )

    async def _redo(self):  # type: ignore[no-untyped-def]
        if self.history_manager is None:
            return {"success": False, "error": "History is not enabled"}
        op, snap = self.history_manager.redo()
        if snap is None:
            return {"success": False, "error": "no_operations_to_redo"}
        self.df = snap
        current = self.history_manager.operations[self.history_manager.current_index]
        save_result = await self.trigger_auto_save_if_needed()
        return _attach_save_status(
            {
                "success": True,
                "message": f"Redid operation: {op['operation_type']}",
                "operation": op,
                "can_undo": self.history_manager.can_undo(),
                "can_redo": self.history_manager.can_redo(),
            },
            save_result,
            current["operation_id"],
        )

    async def _restore(self, operation_id):  # type: ignore[no-untyped-def]
        if self.history_manager is None:
            return {"success": False, "error": "History is not enabled"}
        op, snap = self.history_manager.restore_to_operation(operation_id)
        if snap is None:
            return {"success": False, "error": f"operation_not_found: {operation_id}"}
        self.df = snap
        save_result = await self.trigger_auto_save_if_needed()
        return _attach_save_status(
            {"success": True, "message": f"Restored to {operation_id}", "shape": self.df.shape},
            save_result,
            operation_id,
        )

    session_mod.CSVSession.undo = _undo  # type: ignore[method-assign]
    session_mod.CSVSession.redo = _redo  # type: ignore[method-assign]
    session_mod.CSVSession.restore_to_operation = _restore  # type: ignore[method-assign]
    changed.append("undo/redo/restore khôi phục đúng một thao tác")

    # -- 3.5 Auto-save thực sự chạy từ mutation path ----------------------
    async def _trigger_auto_save(self):  # type: ignore[no-untyped-def]
        if not self.auto_save_manager.should_save_after_operation():
            return None
        return await self.auto_save_manager.trigger_save(self._save_callback, "after_operation")

    session_mod.CSVSession.trigger_auto_save_if_needed = _trigger_auto_save  # type: ignore[method-assign]
    changed.append("trigger_auto_save_if_needed được gọi từ mutation path")

    # -- 3.6 _save_callback qua coordinator -------------------------------
    # Phần mở rộng temp khớp định dạng, vì pandas suy engine từ đuôi file.
    _TEMP_SUFFIX = {
        "csv": ".csv",
        "tsv": ".tsv",
        "json": ".json",
        "excel": ".xlsx",
        "parquet": ".parquet",
    }

    async def _save_callback(self, file_path, format, encoding):  # type: ignore[no-untyped-def]
        if self.df is None:
            return {"success": False, "error": "No data to save"}
        owner = f"csv:{self.session_id}"
        df = self.df
        fmt = format.value if hasattr(format, "value") else str(format)

        def _writer(tmp: Path) -> None:
            if fmt == "csv":
                df.to_csv(tmp, index=False, encoding=encoding)
            elif fmt == "tsv":
                df.to_csv(tmp, sep="\t", index=False, encoding=encoding)
            elif fmt == "json":
                df.to_json(tmp, orient="records", indent=2)
            elif fmt == "excel":
                df.to_excel(tmp, index=False, engine="openpyxl")
            elif fmt == "parquet":
                df.to_parquet(tmp, index=False)
            else:
                raise ValueError(f"Unsupported format: {fmt}")

        try:
            key = await COORDINATOR.write(
                str(file_path),
                owner,
                _writer,
                release_after=False,
                temp_suffix=_TEMP_SUFFIX.get(fmt),
            )
            return {
                "success": True,
                "file_path": key,
                "rows": len(df),
                "columns": len(df.columns),
            }
        except FileConflict as exc:
            return {"success": False, "error": str(exc), "code": exc.code}
        except Exception as exc:  # noqa: BLE001
            return {"success": False, "error": str(exc)}

    session_mod.CSVSession._save_callback = _save_callback  # type: ignore[method-assign]
    changed.append("_save_callback qua write coordinator (atomic + fingerprint)")

    # -- 3.7 export_csv qua coordinator -----------------------------------
    _orig_export = io_operations.export_csv

    async def _export_csv(session_id, file_path=None, format=None, encoding="utf-8", index=False, ctx=None):  # type: ignore[no-untyped-def]
        from src.csv_editor.models import ExportFormat, OperationResult, get_session_manager

        mgr = get_session_manager()
        session = mgr.get_session(session_id)
        if not session or session.df is None:
            return OperationResult(
                success=False, message="Session not found or no data loaded",
                error="Invalid session ID",
            ).model_dump()

        # Giữ default CSV khi helper được gọi trực tiếp mà bỏ format.
        fmt = format if isinstance(format, ExportFormat) else ExportFormat(format or "csv")
        if not file_path:
            import datetime as _dt
            import uuid as _uuid

            ts = _dt.datetime.now().strftime("%Y%m%d_%H%M%S")
            ext = {
                ExportFormat.CSV: ".csv", ExportFormat.TSV: ".tsv",
                ExportFormat.JSON: ".json", ExportFormat.EXCEL: ".xlsx",
                ExportFormat.PARQUET: ".parquet", ExportFormat.HTML: ".html",
                ExportFormat.MARKDOWN: ".md",
            }[fmt]
            # Hậu tố duy nhất để hai export trong cùng giây không trùng đích.
            file_path = os.path.join(
                tempfile.gettempdir(),
                f"export_{session_id[:8]}_{ts}_{_uuid.uuid4().hex[:8]}{ext}",
            )

        df = session.df
        owner = f"csv:{session_id}"

        # Export vào đích đã gắn với chính session dùng quyền hiện tại và
        # KHÔNG nhả quyền lâu dài. Export sang đích khác là một lần, nhả sau.
        session_target = session.file_path
        same_as_session = (
            session_target is not None
            and _path_key(str(file_path)) == _path_key(str(session_target))
        )
        release_after = not same_as_session

        def _writer(tmp: Path) -> None:
            if fmt == ExportFormat.CSV:
                df.to_csv(tmp, encoding=encoding, index=index)
            elif fmt == ExportFormat.TSV:
                df.to_csv(tmp, sep="\t", encoding=encoding, index=index)
            elif fmt == ExportFormat.JSON:
                df.to_json(tmp, orient="records", indent=2)
            elif fmt == ExportFormat.EXCEL:
                df.to_excel(tmp, index=index, engine="openpyxl")
            elif fmt == ExportFormat.PARQUET:
                df.to_parquet(tmp, index=index)
            elif fmt == ExportFormat.HTML:
                df.to_html(tmp, index=index)
            elif fmt == ExportFormat.MARKDOWN:
                df.to_markdown(tmp, index=index)
            else:
                raise ValueError(f"Unsupported format: {fmt}")

        try:
            key = await COORDINATOR.write(
                str(file_path),
                owner,
                _writer,
                release_after=release_after,
                temp_suffix=_TEMP_SUFFIX.get(fmt.value),
            )
        except FileConflict as exc:
            return OperationResult(
                success=False, message="File conflict", error=str(exc)
            ).model_dump()
        except Exception as exc:  # noqa: BLE001
            return OperationResult(
                success=False, message="Failed to export data", error=str(exc)
            ).model_dump()

        # Export là audit: không tạo revision.
        return OperationResult(
            success=True,
            message=f"Successfully exported data to {fmt.value}",
            session_id=session_id,
            data={
                "file_path": key,
                "format": fmt.value,
                "rows_exported": len(df),
                "file_size_bytes": Path(key).stat().st_size,
            },
        ).model_dump()

    io_operations.export_csv = _export_csv  # type: ignore[assignment]
    changed.append("export_csv qua write coordinator, không tạo revision")

    # -- 3.8 Bọc tool mutation: snapshot trước, record sau, auto-save -----
    def _wrap_mutation(fn, op_type):  # type: ignore[no-untyped-def]
        @functools.wraps(fn)
        async def wrapper(session_id, *args, **kwargs):  # type: ignore[no-untyped-def]
            mgr = session_mod.get_session_manager()
            session = mgr.get_session(session_id)
            if not session or session.df is None:
                return await fn(session_id, *args, **kwargs)

            session._suppress_record = True
            try:
                result = await fn(session_id, *args, **kwargs)
            finally:
                session._suppress_record = False

            if isinstance(result, dict) and result.get("success"):
                revision_id = session.history_manager.add_operation(
                    operation_type=op_type,
                    details={"tool": fn.__name__},
                    after_data=session.df,
                    metadata={"file_path": session.file_path},
                )
                save_result = await session.trigger_auto_save_if_needed()
                # Mutation đã commit; nếu lưu thất bại phải nêu revision dirty
                # và lỗi, không giả vờ thành công đầy đủ (contract §3.3).
                if save_result is not None and not save_result.get("success"):
                    result = dict(result)
                    result["save"] = {
                        "success": False,
                        "committed": True,
                        "revision_id": revision_id,
                        "dirty": True,
                        "error": save_result.get("error"),
                        "code": save_result.get("code", "save_failed"),
                    }
                    result["warnings"] = list(result.get("warnings") or []) + [
                        f"mutation đã commit ở revision {revision_id} nhưng lưu thất bại"
                    ]
                elif save_result is not None:
                    result = dict(result)
                    result["save"] = {
                        "success": True,
                        "committed": True,
                        "revision_id": revision_id,
                        "dirty": False,
                    }
            return result

        return wrapper

    def _wrap_load(fn, op_type):  # type: ignore[no-untyped-def]
        """Load tool: session_id nằm trong kwargs hoặc kết quả, không phải tham số đầu."""

        @functools.wraps(fn)
        async def wrapper(*args, **kwargs):  # type: ignore[no-untyped-def]
            result = await fn(*args, **kwargs)
            if not (isinstance(result, dict) and result.get("success")):
                return result
            sid = result.get("session_id")
            if not sid:
                return result
            mgr = session_mod.get_session_manager()
            session = mgr.get_session(sid)
            if not session or session.df is None:
                return result
            # load_data đã ghi revision LOAD; không ghi thêm.
            await session.trigger_auto_save_if_needed()
            return result

        return wrapper

    for module in (transformations, analytics):
        for name, op_type in _MUTATION_TOOLS.items():
            if hasattr(module, name):
                setattr(module, name, _wrap_mutation(getattr(module, name), op_type))
    changed.append(f"bọc {len(_MUTATION_TOOLS)} tool mutation")

    # -- 3.9 load: ghi nhận fingerprint file nguồn ------------------------
    _orig_load = io_operations.load_csv

    async def _load_csv(file_path, *args, **kwargs):  # type: ignore[no-untyped-def]
        result = await _orig_load(file_path, *args, **kwargs)
        if isinstance(result, dict) and result.get("success"):
            try:
                COORDINATOR.remember(file_path)
            except OSError:
                pass
        return result

    io_operations.load_csv = _load_csv  # type: ignore[assignment]
    changed.append("load_csv ghi nhận fingerprint file nguồn")

    # -- 3.10 Sửa bug source nằm trong fixture bắt buộc -------------------
    # F-22: filter mode "or" khởi đầu từ mask toàn True -> luôn trả toàn bộ.
    _orig_filter = transformations.filter_rows

    async def _filter_rows(session_id, conditions, mode="and", ctx=None):  # type: ignore[no-untyped-def]
        mgr = session_mod.get_session_manager()
        session = mgr.get_session(session_id)
        if not session or session.df is None:
            return {"success": False, "error": "Invalid session or no data loaded"}
        if mode not in ("and", "or"):
            return {"success": False, "error": f"Unknown mode: {mode}"}

        df = session.df
        mask = None
        for condition in conditions:
            column = condition.get("column")
            operator = condition.get("operator")
            value = condition.get("value")
            if column not in df.columns:
                return {"success": False, "error": f"Column '{column}' not found"}
            col = df[column]
            if operator == "==":
                m = col == value
            elif operator == "!=":
                m = col != value
            elif operator == ">":
                m = col > value
            elif operator == "<":
                m = col < value
            elif operator == ">=":
                m = col >= value
            elif operator == "<=":
                m = col <= value
            elif operator == "contains":
                m = col.astype(str).str.contains(str(value), na=False)
            elif operator == "starts_with":
                m = col.astype(str).str.startswith(str(value), na=False)
            elif operator == "ends_with":
                m = col.astype(str).str.endswith(str(value), na=False)
            elif operator == "in":
                m = col.isin(value if isinstance(value, list) else [value])
            elif operator == "not_in":
                m = ~col.isin(value if isinstance(value, list) else [value])
            elif operator == "is_null":
                m = col.isna()
            elif operator == "not_null":
                m = col.notna()
            else:
                return {"success": False, "error": f"Unknown operator: {operator}"}
            mask = m if mask is None else (mask & m if mode == "and" else mask | m)

        if mask is None:
            return {"success": False, "error": "No conditions provided"}
        session.df = df[mask].reset_index(drop=True)
        return {
            "success": True,
            "rows_before": len(df),
            "rows_after": len(session.df),
            "rows_filtered": len(df) - len(session.df),
        }

    transformations.filter_rows = _filter_rows  # type: ignore[assignment]
    changed.append("F-22: filter_rows mode or khởi đầu từ mask rỗng")

    # F-25: value_counts gộp null với chuỗi "NaN".
    _orig_value_counts = analytics.get_value_counts

    async def _get_value_counts(session_id, column, normalize=False, sort=True,
                                ascending=False, top_n=None, ctx=None):  # type: ignore[no-untyped-def]
        mgr = session_mod.get_session_manager()
        session = mgr.get_session(session_id)
        if not session or session.df is None:
            return {"success": False, "error": "Invalid session or no data loaded"}
        if column not in session.df.columns:
            return {"success": False, "error": f"Column '{column}' not found"}
        col = session.df[column]
        counts = col.value_counts(normalize=normalize, sort=sort, ascending=ascending, dropna=False)
        if top_n:
            counts = counts.head(top_n)

        # Giữ tương thích map cũ cho key không trùng, nhưng thêm danh sách
        # cặp có tag kiểu để null và literal "<null>"/"NaN" không đè nhau.
        legacy: dict[str, Any] = {}
        buckets: list[dict[str, Any]] = []
        for value, count in counts.items():
            n = float(count) if normalize else int(count)
            if pd.isna(value):
                kind, text = "null", None
                legacy_key = "<null>"
            elif isinstance(value, bool):
                kind, text = "bool", str(value).lower()
                legacy_key = str(value)
            elif isinstance(value, (int, float)):
                kind, text = "number", str(value)
                legacy_key = str(value)
            else:
                kind, text = "string", str(value)
                legacy_key = str(value)
            buckets.append({"kind": kind, "value": text, "count": n})
            # Map cũ: nếu key đã tồn tại (va chạm), đánh dấu để không ghi đè.
            if legacy_key in legacy:
                legacy[legacy_key] = None  # không đại diện được; dùng buckets
            else:
                legacy[legacy_key] = n

        return {
            "success": True,
            "column": column,
            "value_counts": legacy,
            "value_counts_typed": buckets,
            "unique_values": int(col.nunique(dropna=False)),
            "null_count": int(col.isna().sum()),
            "total_count": len(session.df),
            "normalized": normalize,
        }

    analytics.get_value_counts = _get_value_counts  # type: ignore[assignment]
    changed.append("F-25: value_counts tách null khỏi chuỗi 'NaN'")

    # F-26: load_csv_from_content has_header=False -> cột tên integer bị
    # pydantic từ chối. Ép tên cột thành chuỗi.
    _orig_load_content = io_operations.load_csv_from_content

    async def _load_csv_from_content(content, delimiter=",", session_id=None,
                                     has_header=True, ctx=None):  # type: ignore[no-untyped-def]
        from io import StringIO

        from src.csv_editor.models import OperationResult

        try:
            df = pd.read_csv(StringIO(content), delimiter=delimiter,
                             header=0 if has_header else None)
            if not has_header:
                df.columns = [str(c) for c in df.columns]
            mgr = session_mod.get_session_manager()
            session = mgr.get_or_create_session(session_id)
            session.load_data(df, None)
            return OperationResult(
                success=True,
                message="Successfully loaded CSV from content",
                session_id=session.session_id,
                rows_affected=len(df),
                columns_affected=[str(c) for c in df.columns],
                data={"shape": df.shape, "preview": df.head(5).to_dict("records")},
            ).model_dump()
        except Exception as exc:  # noqa: BLE001
            return OperationResult(
                success=False, message="Failed to parse CSV content", error=str(exc)
            ).model_dump()

    io_operations.load_csv_from_content = _load_csv_from_content  # type: ignore[assignment]
    changed.append("F-26: load_csv_from_content ép tên cột thành chuỗi")

    # -- 3.11 Bọc lại các hàm vừa bị thay ở 3.10 --------------------------
    # 3.10 thay thế hàm gốc, nên phải bọc lại để vẫn tạo revision + auto-save.
    transformations.filter_rows = _wrap_mutation(
        transformations.filter_rows, _MUTATION_TOOLS["filter_rows"]
    )
    # load_csv_from_content KHÔNG bọc ở đây: bước 4.12 thay hàm này một lần nữa
    # rồi bọc ở 4.24. Bọc hai lần khiến trigger_auto_save chạy hai lần (B-02).
    changed.append("bọc lại filter_rows")

    # =====================================================================
    # 4. Mở rộng: các bug còn lại trong fixture bắt buộc (F-31…F-58)
    # =====================================================================

    # -- 4.1 F-56: filter sau drop null mất dòng do lệch index -----------
    # fill_missing_values(drop) không reset index; filter_rows tạo mask
    # RangeIndex rồi df[mask] căn theo index -> bỏ dòng khớp.
    # Sửa tại nguồn: dropna luôn reset index.
    _orig_fill_missing = transformations.fill_missing_values

    async def _fill_missing_values(session_id, strategy="drop", value=None,
                                   columns=None, ctx=None):  # type: ignore[no-untyped-def]
        result = await _orig_fill_missing(session_id, strategy, value, columns, ctx)
        if isinstance(result, dict) and result.get("success"):
            mgr = session_mod.get_session_manager()
            session = mgr.get_session(session_id)
            if session and session.df is not None:
                # Chuẩn hoá địa chỉ dòng sau mọi strategy.
                session.df = session.df.reset_index(drop=True)
        return result

    transformations.fill_missing_values = _fill_missing_values  # type: ignore[assignment]
    changed.append("F-56: fill_missing_values reset index")

    # -- 4.2 F-52: rename tạo tên cột trùng ------------------------------
    _orig_rename = transformations.rename_columns

    async def _rename_columns(session_id, mapping, ctx=None):  # type: ignore[no-untyped-def]
        mgr = session_mod.get_session_manager()
        session = mgr.get_session(session_id)
        if not session or session.df is None:
            return {"success": False, "error": "Invalid session or no data loaded"}
        missing = [c for c in mapping if c not in session.df.columns]
        if missing:
            return {"success": False, "error": f"Columns not found: {missing}"}
        # Tính kết quả cuối trước khi commit.
        new_cols = [mapping.get(c, c) for c in session.df.columns]
        if len(set(new_cols)) != len(new_cols):
            dupes = sorted({c for c in new_cols if new_cols.count(c) > 1})
            return {
                "success": False,
                "error": f"duplicate_column_names: {dupes}",
                "code": "duplicate_column_names",
            }
        session.df = session.df.rename(columns=mapping)
        return {"success": True, "renamed": mapping, "columns": session.df.columns.tolist()}

    transformations.rename_columns = _rename_columns  # type: ignore[assignment]
    changed.append("F-52: rename_columns từ chối tên trùng")

    # -- 4.3 F-42: ép bool theo bảng token -------------------------------
    _orig_change_type = transformations.change_column_type

    _TRUE_TOKENS = {"true", "t", "yes", "y", "1"}
    _FALSE_TOKENS = {"false", "f", "no", "n", "0"}

    async def _change_column_type(session_id, column, dtype, errors="coerce",
                                  ctx=None):  # type: ignore[no-untyped-def]
        if dtype != "bool":
            return await _orig_change_type(session_id, column, dtype, errors, ctx)

        mgr = session_mod.get_session_manager()
        session = mgr.get_session(session_id)
        if not session or session.df is None:
            return {"success": False, "error": "Invalid session or no data loaded"}
        if column not in session.df.columns:
            return {"success": False, "error": f"Column '{column}' not found"}

        col = session.df[column]
        original_dtype = str(col.dtype)
        null_before = int(col.isna().sum())

        def _to_bool(v):  # type: ignore[no-untyped-def]
            if pd.isna(v):
                return None
            if isinstance(v, bool):
                return v
            if isinstance(v, (int, float)):
                return bool(v)
            token = str(v).strip().lower()
            if token in _TRUE_TOKENS:
                return True
            if token in _FALSE_TOKENS:
                return False
            if errors == "raise":
                raise ValueError(f"cannot convert {v!r} to bool")
            if errors == "ignore":
                return v
            return None  # coerce

        try:
            converted = [_to_bool(v) for v in col]
        except ValueError as exc:
            return {"success": False, "error": str(exc), "code": "cast_error"}

        session.df[column] = pd.array(converted, dtype="boolean")
        null_after = int(session.df[column].isna().sum())
        return {
            "success": True,
            "column": column,
            "original_type": original_dtype,
            "new_type": str(session.df[column].dtype),
            "null_count_before": null_before,
            "null_count_after": null_after,
            "conversion_errors": null_after - null_before,
        }

    transformations.change_column_type = _change_column_type  # type: ignore[assignment]
    changed.append("F-42: change_column_type bool theo bảng token")

    # -- 4.4 F-23: forward/backward fill trên pandas 3.x -----------------
    # Đã sửa ở 4.1 bằng cách bọc; nhưng fillna(method=) vẫn lỗi. Sửa riêng.
    _orig_fill2 = transformations.fill_missing_values

    async def _fill_missing_values2(session_id, strategy="drop", value=None,
                                    columns=None, ctx=None):  # type: ignore[no-untyped-def]
        if strategy not in ("forward", "backward"):
            return await _orig_fill2(session_id, strategy, value, columns, ctx)

        mgr = session_mod.get_session_manager()
        session = mgr.get_session(session_id)
        if not session or session.df is None:
            return {"success": False, "error": "Invalid session or no data loaded"}
        df = session.df
        null_before = df.isnull().sum().to_dict()
        target = columns or df.columns.tolist()
        missing = [c for c in target if c not in df.columns]
        if missing:
            return {"success": False, "error": f"Columns not found: {missing}"}

        method = "ffill" if strategy == "forward" else "bfill"
        session.df = df.copy()
        session.df[target] = getattr(session.df[target], method)()
        session.df = session.df.reset_index(drop=True)
        return {
            "success": True,
            "strategy": strategy,
            "rows_before": len(df),
            "rows_after": len(session.df),
            "null_counts_before": null_before,
            "null_counts_after": session.df.isnull().sum().to_dict(),
        }

    transformations.fill_missing_values = _fill_missing_values2  # type: ignore[assignment]
    changed.append("F-23: forward/backward fill dùng ffill/bfill")

    # -- 4.5 F-39/F-40/F-80/F-81: quality và schema validation -----------
    _orig_quality = validation.check_data_quality

    _KNOWN_RULES = {"completeness", "duplicates", "uniqueness",
                    "data_types", "outliers", "consistency"}

    async def _check_data_quality(session_id, rules=None, ctx=None):  # type: ignore[no-untyped-def]
        mgr = session_mod.get_session_manager()
        session = mgr.get_session(session_id)
        if not session or session.df is None:
            return {"success": False, "error": "Invalid session or no data loaded"}
        df = session.df

        # F-39: bảng 0 dòng -> lỗi có mã, không NaN.
        if len(df) == 0:
            return {
                "success": False,
                "error": "empty_dataframe: quality check cần ít nhất 1 dòng",
                "code": "empty_dataframe",
            }

        # F-40: rule lạ -> lỗi có mã.
        if rules:
            unknown = [r.get("type") for r in rules if r.get("type") not in _KNOWN_RULES]
            if unknown:
                return {
                    "success": False,
                    "error": f"unsupported_rule: {unknown}",
                    "code": "unsupported_rule",
                }
            # F-80: rule tham chiếu cột thiếu -> lỗi.
            for r in rules:
                col = r.get("column")
                if col and col not in df.columns:
                    return {
                        "success": False,
                        "error": f"column_not_found: {col}",
                        "code": "column_not_found",
                    }

        result = await _orig_quality(session_id, rules, ctx)
        # F-39: chặn NaN lọt ra.
        if isinstance(result, dict) and result.get("success"):
            qr = result.get("quality_results", {})
            score = qr.get("overall_score")
            if score is None or (isinstance(score, float) and score != score):
                return {
                    "success": False,
                    "error": "undefined_score: không có rule nào áp dụng",
                    "code": "undefined_score",
                }
        return result

    validation.check_data_quality = _check_data_quality  # type: ignore[assignment]
    changed.append("F-39/F-40/F-80: quality validate rule, cột và bảng rỗng")

    # -- 4.6 F-78/F-77/F-79: find_anomalies ------------------------------
    _orig_find_anomalies = validation.find_anomalies

    async def _find_anomalies(session_id, columns=None, sensitivity=0.95,
                              methods=None, ctx=None):  # type: ignore[no-untyped-def]
        mgr = session_mod.get_session_manager()
        session = mgr.get_session(session_id)
        if not session or session.df is None:
            return {"success": False, "error": "Invalid session or no data loaded"}

        # F-78: validate method và sensitivity.
        allowed = {"statistical", "pattern", "missing"}
        if methods:
            bad = [m for m in methods if m not in allowed]
            if bad:
                return {
                    "success": False,
                    "error": f"unsupported_method: {bad}",
                    "code": "unsupported_method",
                }
        if not (0.0 <= sensitivity <= 1.0):
            return {
                "success": False,
                "error": f"sensitivity_out_of_range: {sensitivity}",
                "code": "sensitivity_out_of_range",
            }
        # F-79: bảng 0 dòng.
        if len(session.df) == 0:
            return {
                "success": False,
                "error": "empty_dataframe",
                "code": "empty_dataframe",
            }
        return await _orig_find_anomalies(session_id, columns, sensitivity, methods, ctx)

    validation.find_anomalies = _find_anomalies  # type: ignore[assignment]
    changed.append("F-77/F-78/F-79: find_anomalies validate tham số và bảng rỗng")

    # -- 4.7 F-43/F-44/F-71/F-72: đích lưu duy nhất và định dạng ---------
    # Export tự đặt tên: thêm hậu tố ngẫu nhiên để không trùng trong cùng giây.
    _orig_export2 = io_operations.export_csv

    async def _export_csv2(session_id, file_path=None, format=None, encoding="utf-8",
                           index=False, ctx=None):  # type: ignore[no-untyped-def]
        if file_path is None:
            import datetime as _dt
            import uuid as _uuid

            from src.csv_editor.models import ExportFormat

            fmt = format if isinstance(format, ExportFormat) else ExportFormat(format)
            ts = _dt.datetime.now().strftime("%Y%m%d_%H%M%S")
            ext = {
                ExportFormat.CSV: ".csv", ExportFormat.TSV: ".tsv",
                ExportFormat.JSON: ".json", ExportFormat.EXCEL: ".xlsx",
                ExportFormat.PARQUET: ".parquet", ExportFormat.HTML: ".html",
                ExportFormat.MARKDOWN: ".md",
            }[fmt]
            # F-71: hậu tố duy nhất, không chỉ timestamp theo giây.
            file_path = os.path.join(
                tempfile.gettempdir(),
                f"export_{session_id[:8]}_{ts}_{_uuid.uuid4().hex[:8]}{ext}",
            )
        return await _orig_export2(session_id, file_path, format, encoding, index, ctx)

    io_operations.export_csv = _export_csv2  # type: ignore[assignment]
    changed.append("F-71: export tự đặt tên có hậu tố duy nhất")

    # F-72: overwrite phải khớp định dạng nguồn.
    _orig_save_cb = session_mod.CSVSession._save_callback

    async def _save_callback2(self, file_path, format, encoding):  # type: ignore[no-untyped-def]
        fmt = format.value if hasattr(format, "value") else str(format)
        target = Path(file_path)
        # Nếu ghi đè chính file nguồn, định dạng phải khớp phần mở rộng.
        if self.file_path and _path_key(file_path) == _path_key(self.file_path):
            ext = target.suffix.lower().lstrip(".")
            expected = {"csv": "csv", "tsv": "tsv", "json": "json",
                        "excel": "xlsx", "parquet": "parquet"}.get(fmt)
            if expected and ext != expected:
                return {
                    "success": False,
                    "error": f"format_mismatch: nguồn .{ext} không khớp format {fmt}",
                    "code": "format_mismatch",
                }
        return await _orig_save_cb(self, file_path, format, encoding)

    session_mod.CSVSession._save_callback = _save_callback2  # type: ignore[method-assign]
    changed.append("F-72: overwrite kiểm tra định dạng khớp nguồn")

    # -- 4.8 F-45/F-73: retention chỉ xoá artifact của session -----------
    _orig_cleanup = auto_save_mod.AutoSaveManager._cleanup_old_backups

    async def _cleanup_old_backups(self):  # type: ignore[no-untyped-def]
        if not os.path.exists(self.config.backup_dir):
            return
        # Chỉ xét file khớp mẫu do chính manager này tạo.
        patterns = [
            f"backup_{self.session_id}_*",
            f"version_{self.session_id}_v*",
        ]
        files = []
        for pat in patterns:
            for p in Path(self.config.backup_dir).glob(pat):
                if p.is_file():
                    files.append({"path": p, "mtime": p.stat().st_mtime})
        files.sort(key=lambda x: x["mtime"])
        while len(files) > self.config.max_backups:
            oldest = files.pop(0)
            oldest["path"].unlink()
            logger.info(f"Removed old backup: {oldest['path']}")

    auto_save_mod.AutoSaveManager._cleanup_old_backups = _cleanup_old_backups  # type: ignore[method-assign]
    changed.append("F-45/F-73: backup cleanup chỉ xoá artifact của session")

    # -- 4.9 F-46/F-74: export_history format lạ -------------------------
    from src.csv_editor.models import history_manager as hist_mod

    _orig_export_hist = hist_mod.HistoryManager.export_history

    def _export_history(self, file_path, format="json"):  # type: ignore[no-untyped-def]
        if format not in ("json", "csv"):
            raise ValueError(f"unsupported_format: {format}")
        return _orig_export_hist(self, file_path, format)

    hist_mod.HistoryManager.export_history = _export_history  # type: ignore[method-assign]
    changed.append("F-46/F-74: export_history từ chối format lạ")

    # -- 4.10 F-36/F-62: load với session ID không tồn tại ---------------
    _orig_get_or_create = session_mod.SessionManager.get_or_create_session

    def _get_or_create_session(self, session_id=None):  # type: ignore[no-untyped-def]
        if session_id:
            session = self.get_session(session_id)
            if session:
                return session
            # F-62: ID có nhưng không tồn tại -> lỗi, không tạo mới.
            raise KeyError(f"invalid_session: {session_id}")
        new_id = self.create_session()
        return self.sessions[new_id]

    session_mod.SessionManager.get_or_create_session = _get_or_create_session  # type: ignore[method-assign]
    changed.append("F-62: load với session ID không tồn tại trả lỗi")

    # -- 4.11 F-37/F-63: load lỗi parse không chiếm quota ----------------
    _orig_load2 = io_operations.load_csv

    async def _load_csv2(file_path, encoding="utf-8", delimiter=",", session_id=None,
                         header=0, na_values=None, parse_dates=None, ctx=None):  # type: ignore[no-untyped-def]
        from src.csv_editor.models import OperationResult
        from src.csv_editor.utils.validators import validate_file_path

        ok, validated = validate_file_path(file_path)
        if not ok:
            return OperationResult(
                success=False, message=f"Invalid file path: {validated}", error=validated
            ).model_dump()

        mgr = session_mod.get_session_manager()
        # F-62: kiểm tra session trước khi parse.
        if session_id:
            existing = mgr.get_session(session_id)
            if not existing:
                return OperationResult(
                    success=False,
                    message="Session not found",
                    error=f"invalid_session: {session_id}",
                ).model_dump()

        # F-63: parse trước, chỉ tạo/ghi session sau khi thành công.
        try:
            params = {"filepath_or_buffer": validated, "encoding": encoding,
                      "delimiter": delimiter, "header": header}
            if na_values:
                params["na_values"] = na_values
            if parse_dates:
                params["parse_dates"] = parse_dates
            df = pd.read_csv(**params)
        except Exception as exc:  # noqa: BLE001
            return OperationResult(
                success=False, message="Failed to load CSV file", error=str(exc)
            ).model_dump()

        if session_id:
            session = existing
        else:
            new_id = mgr.create_session()
            session = mgr.sessions[new_id]
        session.load_data(df, validated)
        try:
            COORDINATOR.remember(validated)
        except OSError:
            pass

        return OperationResult(
            success=True,
            message="Successfully loaded CSV file",
            session_id=session.session_id,
            rows_affected=len(df),
            columns_affected=[str(c) for c in df.columns],
            data={
                "shape": df.shape,
                "dtypes": {c: str(d) for c, d in df.dtypes.items()},
                "memory_usage_mb": df.memory_usage(deep=True).sum() / (1024 * 1024),
                # F-55: preview tối đa 5 dòng.
                "preview": df.head(5).to_dict("records"),
            },
        ).model_dump()

    io_operations.load_csv = _load_csv2  # type: ignore[assignment]
    changed.append("F-37/F-55/F-62/F-63: load parse trước, preview 5 dòng")

    # -- 4.12 F-57: nạp lại từ content/URL bỏ đích cũ --------------------
    _orig_load_content2 = io_operations.load_csv_from_content

    async def _load_csv_from_content2(content, delimiter=",", session_id=None,
                                      has_header=True, ctx=None):  # type: ignore[no-untyped-def]
        result = await _orig_load_content2(content, delimiter, session_id, has_header, ctx)
        if isinstance(result, dict) and result.get("success"):
            mgr = session_mod.get_session_manager()
            session = mgr.get_session(result["session_id"])
            if session:
                # F-57: bỏ liên kết đích overwrite cũ.
                session.file_path = None
                session.auto_save_manager.original_file_path = None
        return result

    io_operations.load_csv_from_content = _load_csv_from_content2  # type: ignore[assignment]
    changed.append("F-57: nạp từ content bỏ đích overwrite cũ")

    # -- 4.13 F-58: một timer auto-save mỗi session ----------------------
    _orig_enable = session_mod.CSVSession.enable_auto_save

    async def _enable_auto_save(self, config):  # type: ignore[no-untyped-def]
        # Dừng timer cũ trước khi tạo manager mới.
        if getattr(self, "auto_save_manager", None) is not None:
            await self.auto_save_manager.stop_periodic_save()
        return await _orig_enable(self, config)

    session_mod.CSVSession.enable_auto_save = _enable_auto_save  # type: ignore[method-assign]
    changed.append("F-58: enable_auto_save dừng timer cũ")

    # -- 4.14 F-35/F-41: value_counts tách null (đã có ở 3.10) -----------
    # Đã xử lý ở 3.10; ghi nhận để không bỏ sót.

    # -- 4.15 F-47/F-60/F-61: clear_history giữ mốc undo -----------------
    # clear_history được implement trên PerOperationHistory (xem class), vì
    # session dùng PerOperationHistory chứ không dùng HistoryManager. Patch
    # HistoryManager ở đây sẽ là dead code.

    # -- 4.15b Finding: nhả quyền ghi khi đóng session -------------------
    # remove_session, TTL, eviction và shutdown phải dừng write rồi nhả owner.
    _orig_remove_session = session_mod.SessionManager.remove_session

    async def _remove_session(self, session_id):  # type: ignore[no-untyped-def]
        session = self.sessions.get(session_id)
        if session is not None:
            # Dừng timer trước khi nhả quyền.
            try:
                await session.auto_save_manager.stop_periodic_save()
            except Exception:  # noqa: BLE001
                pass
            # F-18: chờ thao tác ghi đang chạy trên đích của session kết thúc
            # rồi mới nhả quyền. Nếu nhả sớm, session khác có thể acquire cùng
            # đích trong khi write cũ còn chạy → hai writer cùng một file.
            target = session.file_path
            if target:
                key = COORDINATOR._key(target)
                lock = COORDINATOR._write_locks.get(key)
                if lock is not None:
                    async with lock:
                        pass
                await COORDINATOR.release_session(target, f"csv:{session_id}")
        return await _orig_remove_session(self, session_id)

    session_mod.SessionManager.remove_session = _remove_session  # type: ignore[method-assign]
    changed.append("đóng session nhả quyền ghi")

    # -- 4.16 F-50/F-66: capabilities khớp registry ----------------------
    # Sửa metadata trong get_server_info để dùng tên tool thật.
    import src.csv_editor.server as server_mod

    _orig_server_info = server_mod.get_server_info

    async def _get_server_info(ctx=None):  # type: ignore[no-untyped-def]
        info = await _orig_server_info(ctx)
        caps = info.get("capabilities", {})
        if "data_analysis" in caps:
            caps["data_analysis"] = [
                "get_statistics", "get_correlation_matrix", "group_by_aggregate",
                "get_value_counts", "detect_outliers", "profile_data",
            ]
        return info

    server_mod.get_server_info = _get_server_info  # type: ignore[assignment]
    changed.append("F-50/F-66: capabilities dùng tên tool thật")

    # -- 4.17 F-48/F-49/F-64/F-65: cấu hình runtime ----------------------
    # Đọc và validate một lần; áp dụng cho SessionManager và info/health.
    def _read_positive_int(name: str, default: int) -> int:
        raw = os.getenv(name)
        if raw is None or raw == "":
            return default
        try:
            value = int(raw)
        except ValueError as exc:
            raise SystemExit(
                f"{name} phải là số nguyên dương, nhận {raw!r}"
            ) from exc
        if value <= 0:
            raise SystemExit(f"{name} phải là số nguyên dương, nhận {raw!r}")
        return value

    try:
        cfg_max_file = _read_positive_int("CSV_MAX_FILE_SIZE", 1024)
        cfg_ttl = _read_positive_int("CSV_SESSION_TIMEOUT", 60)
        cfg_max_sessions = _read_positive_int("CSV_MAX_SESSIONS", 100)
    except SystemExit:
        raise

    _orig_mgr_init = session_mod.SessionManager.__init__

    def _mgr_init(self, max_sessions=None, ttl_minutes=None):  # type: ignore[no-untyped-def]
        _orig_mgr_init(
            self,
            max_sessions=cfg_max_sessions if max_sessions is None else max_sessions,
            ttl_minutes=cfg_ttl if ttl_minutes is None else ttl_minutes,
        )

    session_mod.SessionManager.__init__ = _mgr_init  # type: ignore[method-assign]
    changed.append("F-48/F-64: SessionManager đọc cấu hình runtime")

    # -- 4.18 F-53/F-75/F-76: resource data giới hạn và JSON nghiêm ngặt -
    _orig_get_csv_data = server_mod.get_csv_data

    RESOURCE_MAX_ROWS = 10_000
    RESOURCE_MAX_BYTES = 8 * 1024 * 1024

    async def _get_csv_data(session_id):  # type: ignore[no-untyped-def]
        mgr = session_mod.get_session_manager()
        session = mgr.get_session(session_id)
        if not session or session.df is None:
            return {"error": "Session not found or no data loaded"}
        df = session.df
        # F-75: kiểm tra trần trước khi dựng records.
        if len(df) > RESOURCE_MAX_ROWS:
            return {
                "error": "resource_too_large",
                "message": (
                    f"Bảng có {len(df)} dòng, vượt trần {RESOURCE_MAX_ROWS}. "
                    "Dùng export_csv để lấy toàn bộ dữ liệu."
                ),
                "rows": len(df),
                "max_rows": RESOURCE_MAX_ROWS,
            }
        # F-76: chuẩn hoá non-finite thành null, giống tool output.
        records = df.replace([float("inf"), float("-inf")], None).to_dict("records")
        payload = {"session_id": session_id, "data": records, "shape": df.shape}
        import json as _json

        encoded = _json.dumps(payload, ensure_ascii=False, allow_nan=False)
        if len(encoded.encode("utf-8")) > RESOURCE_MAX_BYTES:
            return {
                "error": "resource_too_large",
                "message": (
                    f"Phản hồi vượt trần {RESOURCE_MAX_BYTES} byte. "
                    "Dùng export_csv để lấy toàn bộ dữ liệu."
                ),
                "max_bytes": RESOURCE_MAX_BYTES,
            }
        return payload

    server_mod.get_csv_data = _get_csv_data  # type: ignore[assignment]
    changed.append("F-53/F-75/F-76: resource data giới hạn và JSON nghiêm ngặt")

    # -- 4.19 F-38/F-35: TTL/eviction qua luồng đóng ---------------------
    _orig_create_session = session_mod.SessionManager.create_session

    def _create_session(self):  # type: ignore[no-untyped-def]
        # B-01: dọn session hết TTL ngay tại đây. `_cleanup_expired` gốc chỉ
        # đánh dấu vào sessions_to_cleanup, và `cleanup_marked_sessions` không
        # được gọi ở đâu, nên session hết hạn vẫn chiếm quota và giữ owner ghi.
        expired = [sid for sid, s in self.sessions.items() if s.is_expired()]
        for sid in expired:
            evicted = self.sessions.pop(sid, None)
            self.sessions_to_cleanup.discard(sid)
            if evicted is None:
                continue
            try:
                import asyncio as _aio

                loop = _aio.get_event_loop()
                if loop.is_running():
                    loop.create_task(evicted.auto_save_manager.stop_periodic_save())
            except Exception:  # noqa: BLE001
                pass
            target = evicted.file_path
            if target:
                COORDINATOR.release_sync(target, f"csv:{sid}")
        self._cleanup_expired()
        if len(self.sessions) >= self.max_sessions:
            oldest = min(self.sessions.values(), key=lambda s: s.last_accessed)
            # F-38: dừng timer VÀ nhả quyền ghi trước khi bỏ session, nếu không
            # session mới sẽ bị chặn bởi owner còn sót.
            evicted = self.sessions.pop(oldest.session_id)
            try:
                import asyncio as _aio

                loop = _aio.get_event_loop()
                if loop.is_running():
                    loop.create_task(evicted.auto_save_manager.stop_periodic_save())
            except Exception:  # noqa: BLE001
                pass
            target = evicted.file_path
            if target:
                # Dùng release_sync để dọn cả owner lẫn write_lock, không chỉ pop
                # owner (trước đây bỏ sót _write_locks → rò rỉ lock).
                COORDINATOR.release_sync(target, f"csv:{evicted.session_id}")
        session = session_mod.CSVSession(ttl_minutes=self.ttl_minutes)
        self.sessions[session.session_id] = session
        return session.session_id

    session_mod.SessionManager.create_session = _create_session  # type: ignore[method-assign]
    changed.append("F-38: eviction dừng timer trước khi bỏ session")

    # -- 4.21 F-24: cast str giữ null là null ---------------------------
    # astype(str) biến NaN thành "nan". Dùng nullable string dtype.
    _orig_change_type2 = transformations.change_column_type

    async def _change_column_type2(session_id, column, dtype, errors="coerce",
                                   ctx=None):  # type: ignore[no-untyped-def]
        if dtype != "str":
            return await _orig_change_type2(session_id, column, dtype, errors, ctx)

        mgr = session_mod.get_session_manager()
        session = mgr.get_session(session_id)
        if not session or session.df is None:
            return {"success": False, "error": "Invalid session or no data loaded"}
        if column not in session.df.columns:
            return {"success": False, "error": f"Column '{column}' not found"}

        col = session.df[column]
        original_dtype = str(col.dtype)
        null_before = int(col.isna().sum())

        # Giữ null, chỉ ép giá trị không null thành chuỗi.
        converted = [
            None if pd.isna(v) else str(v) for v in col
        ]
        session.df[column] = pd.array(converted, dtype="string")
        null_after = int(session.df[column].isna().sum())
        return {
            "success": True,
            "column": column,
            "original_type": original_dtype,
            "new_type": str(session.df[column].dtype),
            "null_count_before": null_before,
            "null_count_after": null_after,
            "conversion_errors": null_after - null_before,
        }

    transformations.change_column_type = _change_column_type2  # type: ignore[assignment]
    changed.append("F-24: cast str giữ null là null")

    # -- 4.23 F-19/F-20/F-21: validator grammar công thức ----------------
    # Contract: grammar đóng (docs/contracts/formula-grammar.md). Chặn
    # aggregate, lambda, IfExp, f-string, matmul trước khi gọi df.eval.
    import re as _re

    _ALLOWED_FUNCS = {
        "abs", "round", "min", "max", "len", "upper", "lower", "trim",
        "is_null", "coalesce", "if",
    }
    _FORBIDDEN_PATTERNS = [
        (r"\blambda\b", "unsupported_expression: lambda"),
        (r"\bif\b(?!\s*\()", "unsupported_expression: IfExp"),
        (r"\belse\b", "unsupported_expression: IfExp"),
        (r"@", "unsupported_expression: matmul"),
        (r"\{", "unsupported_expression: f-string"),
        (r"\[", "unsupported_expression: subscript"),
        (r"\.", "unsupported_expression: attribute"),
    ]
    _AGGREGATES = {"sum", "mean", "count", "std", "var", "median", "min", "max"}

    def _validate_formula(formula: str, columns: list[str]) -> str | None:
        """Trả mã lỗi nếu công thức ngoài grammar, None nếu hợp lệ."""
        for pattern, code in _FORBIDDEN_PATTERNS:
            if _re.search(pattern, formula):
                return code
        # Kiểm tra hàm được gọi.
        for name in _re.findall(r"([A-Za-z_][A-Za-z0-9_]*)\s*\(", formula):
            if name not in _ALLOWED_FUNCS:
                if name in _AGGREGATES:
                    return f"unknown_function: {name} (aggregate không thuộc công thức)"
                return f"unknown_function: {name}"
        # Kiểm tra định danh: phải là cột, hằng true/false, hoặc hàm.
        for name in _re.findall(r"[A-Za-z_][A-Za-z0-9_]*", formula):
            if name in _ALLOWED_FUNCS or name in ("and", "or", "not", "true", "false"):
                continue
            if name not in columns:
                return f"unknown_column: {name}"
        return None

    _orig_add_column = transformations.add_column

    async def _add_column(session_id, name, value=None, formula=None,
                          ctx=None):  # type: ignore[no-untyped-def]
        if formula:
            mgr = session_mod.get_session_manager()
            session = mgr.get_session(session_id)
            if session and session.df is not None:
                err = _validate_formula(formula, session.df.columns.tolist())
                if err:
                    return {"success": False, "error": err, "code": "unsupported_expression"}
        return await _orig_add_column(session_id, name, value, formula, ctx)

    transformations.add_column = _add_column  # type: ignore[assignment]
    changed.append("F-19/F-20/F-21: validator grammar công thức")

    # -- 4.24 Bọc lại các tool mutation vừa bị thay ----------------------
    # `add_column`'s formula validator delegates to the mutation wrapper
    # installed in §3.8, so wrapping it again here would create two history
    # revisions for one column addition. The validator layer itself is not a
    # mutation wrapper; keep the existing inner wrapper as the single commit.
    for name in ("fill_missing_values", "rename_columns", "change_column_type"):
        setattr(
            transformations, name,
            _wrap_mutation(getattr(transformations, name), _MUTATION_TOOLS[name]),
        )
    io_operations.load_csv = _wrap_load(io_operations.load_csv, "load")
    io_operations.load_csv_from_content = _wrap_load(
        io_operations.load_csv_from_content, "load"
    )
    changed.append("bọc lại các tool mutation sau mở rộng")

    return {"changed": changed, "coordinator": COORDINATOR}
