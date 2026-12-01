"""Đo tài nguyên process con bằng `os.wait4` để lấy peak RSS thật.

`ps -o rss=` chỉ trả RSS tại một thời điểm, không phải peak. `os.wait4` trả
`ru_maxrss` — peak RSS thật của process con trong suốt vòng đời nó.
"""

from __future__ import annotations

import os
import subprocess
import sys


def peak_rss_kb_of_child(proc: subprocess.Popen) -> int:
    """Peak RSS của process con, tính bằng KB.

    Phải gọi **sau** khi process con kết thúc. Trên macOS `ru_maxrss` tính
    bằng byte; trên Linux tính bằng KB.
    """
    try:
        _, status, usage = os.wait4(proc.pid, 0)
    except ChildProcessError:
        # Process đã được wait ở nơi khác.
        return 0
    except OSError:
        return 0

    if sys.platform == "darwin":
        return int(usage.ru_maxrss) // 1024
    return int(usage.ru_maxrss)


def peak_rss_kb_self() -> int:
    """Peak RSS của process hiện tại, tính bằng KB."""
    import resource

    usage = resource.getrusage(resource.RUSAGE_SELF)
    if sys.platform == "darwin":
        return int(usage.ru_maxrss) // 1024
    return int(usage.ru_maxrss)
