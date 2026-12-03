"""Measure child process resources with `os.wait4` to get true peak RSS.

`ps -o rss=` returns RSS at one instant, not the peak. `os.wait4` returns
`ru_maxrss` — the true peak RSS of the child process over its lifetime.
"""

from __future__ import annotations

import os
import subprocess
import sys


def peak_rss_kb_of_child(proc: subprocess.Popen) -> int:
    """Peak RSS of the child process, in KB.

    Must be called **after** the child process exits. On macOS `ru_maxrss` is
    in bytes; on Linux it is in KB.
    """
    try:
        _, status, usage = os.wait4(proc.pid, 0)
    except ChildProcessError:
        # Process was already waited elsewhere.
        return 0
    except OSError:
        return 0

    if sys.platform == "darwin":
        return int(usage.ru_maxrss) // 1024
    return int(usage.ru_maxrss)


def peak_rss_kb_self() -> int:
    """Peak RSS of the current process, in KB."""
    import resource

    usage = resource.getrusage(resource.RUSAGE_SELF)
    if sys.platform == "darwin":
        return int(usage.ru_maxrss) // 1024
    return int(usage.ru_maxrss)
