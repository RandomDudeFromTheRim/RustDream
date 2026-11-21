"""Start and check processes without ever showing a window on the user's screen.

Tools in this folder run while someone is using the machine. A console program
started from a process that has no console of its own (Python under the agent's
Bash tool, a detached watchdog) gets a fresh console window, which flashes on
screen and takes focus. Everything here starts children with CREATE_NO_WINDOW
and checks or ends processes through Win32 calls instead of running tasklist
or taskkill, which are console programs themselves.
"""

import ctypes
import os
import subprocess
import sys

NO_WINDOW = subprocess.CREATE_NO_WINDOW if os.name == "nt" else 0


def _prepare(kw):
    kw["creationflags"] = kw.get("creationflags", 0) | NO_WINDOW
    # A child with no window gets a hidden console of its own; without explicit
    # handles its output would go there instead of to our stdout/stderr.
    if not kw.get("capture_output"):
        for name, stream in (("stdout", sys.stdout), ("stderr", sys.stderr)):
            if kw.get(name) is None:
                try:
                    stream.flush()
                    kw[name] = stream.fileno()
                except (AttributeError, OSError, ValueError):
                    pass
    return kw


def run(cmd, **kw):
    """subprocess.run with no console window, output passed through."""
    return subprocess.run(cmd, **_prepare(kw))


def popen(cmd, **kw):
    """subprocess.Popen with no console window, output passed through."""
    return subprocess.Popen(cmd, **_prepare(kw))


if os.name == "nt":
    _k32 = ctypes.WinDLL("kernel32", use_last_error=True)
    _PROCESS_TERMINATE = 0x0001
    _PROCESS_QUERY_LIMITED = 0x1000
    _STILL_ACTIVE = 259

    def alive(pid):
        h = _k32.OpenProcess(_PROCESS_QUERY_LIMITED, False, int(pid))
        if not h:
            return False
        try:
            code = ctypes.c_ulong()
            return bool(_k32.GetExitCodeProcess(h, ctypes.byref(code))) and code.value == _STILL_ACTIVE
        finally:
            _k32.CloseHandle(h)

    def kill(pid):
        h = _k32.OpenProcess(_PROCESS_TERMINATE, False, int(pid))
        if not h:
            return False
        try:
            return bool(_k32.TerminateProcess(h, 1))
        finally:
            _k32.CloseHandle(h)
else:
    def alive(pid):
        try:
            os.kill(int(pid), 0)
            return True
        except OSError:
            return False

    def kill(pid):
        try:
            os.kill(int(pid), 9)
            return True
        except OSError:
            return False
