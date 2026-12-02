"""What bench/run.py takes from Linux (wait4, sched_setaffinity, /proc),
on Windows, through the Win32 API (ctypes).

- the CPU time of a process: GetProcessTimes, read on its handle after
  it ended (the handle keeps the process object);
- its largest resident set: PeakWorkingSetSize of GetProcessMemoryInfo,
  the high-water mark of its working set, as VmHWM;
- its CPUs: SetProcessAffinityMask, right after it started (it runs
  unpinned for that moment, before it has done anything measured).
"""

import ctypes
from ctypes import wintypes

PROCESS_SET_INFORMATION = 0x0200
PROCESS_QUERY_INFORMATION = 0x0400
PROCESS_VM_READ = 0x0010

_k32 = ctypes.WinDLL("kernel32", use_last_error=True)
_psapi = ctypes.WinDLL("psapi", use_last_error=True)

_k32.OpenProcess.restype = wintypes.HANDLE
_k32.OpenProcess.argtypes = [wintypes.DWORD, wintypes.BOOL, wintypes.DWORD]
_k32.CloseHandle.argtypes = [wintypes.HANDLE]
_k32.SetProcessAffinityMask.argtypes = [wintypes.HANDLE, ctypes.c_size_t]
_k32.GetProcessTimes.argtypes = [wintypes.HANDLE] + [ctypes.POINTER(wintypes.FILETIME)] * 4


class _Counters(ctypes.Structure):
    _fields_ = [
        ("cb", wintypes.DWORD),
        ("PageFaultCount", wintypes.DWORD),
        ("PeakWorkingSetSize", ctypes.c_size_t),
        ("WorkingSetSize", ctypes.c_size_t),
        ("QuotaPeakPagedPoolUsage", ctypes.c_size_t),
        ("QuotaPagedPoolUsage", ctypes.c_size_t),
        ("QuotaPeakNonPagedPoolUsage", ctypes.c_size_t),
        ("QuotaNonPagedPoolUsage", ctypes.c_size_t),
        ("PagefileUsage", ctypes.c_size_t),
        ("PeakPagefileUsage", ctypes.c_size_t),
    ]


_psapi.GetProcessMemoryInfo.argtypes = [wintypes.HANDLE, ctypes.POINTER(_Counters), wintypes.DWORD]


class Usage:
    """The fields of resource.struct_rusage that bench/run.py reads."""

    def __init__(self, utime, stime):
        self.ru_utime = utime
        self.ru_stime = stime


def open_process(pid):
    """A handle of the process, or None."""
    h = _k32.OpenProcess(PROCESS_SET_INFORMATION | PROCESS_QUERY_INFORMATION | PROCESS_VM_READ, False, pid)
    return h or None


def close(h):
    if h:
        _k32.CloseHandle(h)


def set_affinity(h, cpus):
    mask = 0
    for c in cpus:
        mask |= 1 << c
    if not _k32.SetProcessAffinityMask(h, mask):
        raise OSError(ctypes.get_last_error(), "SetProcessAffinityMask")


def _seconds(ft):
    return ((ft.dwHighDateTime << 32) | ft.dwLowDateTime) / 1e7


def usage(h):
    """User and kernel CPU time, as Usage."""
    t = [wintypes.FILETIME() for _ in range(4)]
    if not _k32.GetProcessTimes(h, *[ctypes.byref(x) for x in t]):
        return None
    return Usage(_seconds(t[3]), _seconds(t[2]))


def peak_kib(h):
    """The largest working set so far, in KiB, or None."""
    c = _Counters()
    c.cb = ctypes.sizeof(c)
    if not _psapi.GetProcessMemoryInfo(h, ctypes.byref(c), c.cb):
        return None
    return c.PeakWorkingSetSize // 1024


def peak_rss_kib(pid):
    h = open_process(pid)
    if not h:
        return None
    try:
        return peak_kib(h)
    finally:
        close(h)


def cpu_name():
    try:
        import winreg

        with winreg.OpenKey(winreg.HKEY_LOCAL_MACHINE, r"HARDWARE\DESCRIPTION\System\CentralProcessor\0") as k:
            return winreg.QueryValueEx(k, "ProcessorNameString")[0].strip()
    except OSError:
        return None
