"""Bounded measurements of one direct child, without compiler imports.

Wall time includes creation, captured output and parent drain/reaper overhead.
Unix's explicit 1 ms reaping poll is observer overhead, not program execution.
Memory is the OS lifetime high
water mark of the direct child, not the supervisor or a descendant process tree.
The Windows backend explicitly depends on CPython's retained Popen._handle.
Unix owns wait4 reaping; RUSAGE_CHILDREN's cumulative maximum is never used.
"""
from dataclasses import dataclass
import math
import os
import subprocess
import sys
import threading
import time

UNIX_POLL_INTERVAL_SECONDS = 0.001


class MeasurementError(RuntimeError):
    def __init__(self, message, *, command, pid=None, returncode=None,
                 stdout=b"", stderr=b""):
        super().__init__(message)
        self.command = command
        self.pid = pid
        self.returncode = returncode
        self.stdout = stdout
        self.stderr = stderr


class MeasurementTimeout(MeasurementError):
    pass


class OutputLimit(MeasurementError):
    pass


@dataclass(frozen=True)
class Result:
    command: list
    returncode: int
    stdout: bytes
    stderr: bytes
    wall_ns: int
    peak_working_set_bytes: int
    peak_commit_bytes: object
    memory_backend: str
    memory_scope: str = "direct_child_lifetime_high_water_mark"


def _windows_memory(process):
    import ctypes
    from ctypes import wintypes

    handle = getattr(process, "_handle", None)
    if handle is None:
        raise RuntimeError("Windows memory measurements require CPython Popen._handle")

    class Counters(ctypes.Structure):
        _fields_ = [
            ("cb", wintypes.DWORD), ("PageFaultCount", wintypes.DWORD),
            ("PeakWorkingSetSize", ctypes.c_size_t),
            ("WorkingSetSize", ctypes.c_size_t),
            ("QuotaPeakPagedPoolUsage", ctypes.c_size_t),
            ("QuotaPagedPoolUsage", ctypes.c_size_t),
            ("QuotaPeakNonPagedPoolUsage", ctypes.c_size_t),
            ("QuotaNonPagedPoolUsage", ctypes.c_size_t),
            ("PagefileUsage", ctypes.c_size_t),
            ("PeakPagefileUsage", ctypes.c_size_t),
        ]

    counters = Counters()
    counters.cb = ctypes.sizeof(counters)
    function = ctypes.WinDLL("kernel32", use_last_error=True).K32GetProcessMemoryInfo
    function.argtypes = [wintypes.HANDLE, ctypes.c_void_p, wintypes.DWORD]
    function.restype = wintypes.BOOL
    if not function(wintypes.HANDLE(int(handle)), ctypes.byref(counters), counters.cb):
        raise ctypes.WinError(ctypes.get_last_error())
    return (counters.PeakWorkingSetSize, counters.PeakPagefileUsage,
            "windows.K32GetProcessMemoryInfo.CPython_Popen_handle")


def run(command, *, cwd=None, env=None, timeout=30, output_limit=1_048_576):
    """Capture a finite direct child and measure its lifetime.

    Output_limit bounds stdout and stderr together. Timeouts kill/reap the direct
    child. Programs which retain inherited pipes in descendants are outside the
    supported workload: capture still fails within a bounded interval, without
    waiting forever on a Python buffered-reader lock or an orphan's write end.
    """
    if (isinstance(timeout, bool) or not isinstance(timeout, (int, float))
            or not math.isfinite(timeout) or timeout <= 0):
        raise ValueError("timeout must be a positive finite number")
    if isinstance(output_limit, bool) or not isinstance(output_limit, int) or output_limit < 1:
        raise ValueError("output_limit must be a positive integer")
    if os.name != "nt" and sys.platform not in ("linux", "darwin"):
        raise MeasurementError("unsupported per-child memory platform", command=list(command))
    command = list(map(os.fspath, command))
    started = time.perf_counter_ns()
    deadline = time.monotonic() + timeout
    try:
        # FileIO avoids a buffered read lock when failed capture must close a
        # pipe from the supervising thread. Readers use raw os.read below.
        process = subprocess.Popen(command, cwd=cwd, env=env, stdin=subprocess.DEVNULL,
                                   stdout=subprocess.PIPE, stderr=subprocess.PIPE, bufsize=0)
    except OSError as error:
        raise MeasurementError(f"cannot start measured child: {error}", command=command) from error

    ended = threading.Event()
    stop = threading.Event()
    data = [bytearray(), bytearray()]
    mutex = threading.Lock()
    lifecycle = threading.Lock()
    faults = []
    usage = []
    reaping_errors = []

    def kill():
        with lifecycle:
            if ended.is_set():
                return
            try:
                if os.name == "nt":
                    process.kill()
                else:
                    # Popen.kill/poll can reap on Unix; wait4 below is sole owner.
                    import signal
                    os.kill(process.pid, signal.SIGKILL)
            except ProcessLookupError:
                pass
            except OSError as error:
                with mutex:
                    faults.append((MeasurementError, f"cannot terminate measured child: {error}"))

    def drain(index, pipe):
        descriptor = pipe.fileno()
        try:
            while not stop.is_set():
                try:
                    chunk = os.read(descriptor, 65_536)
                except InterruptedError:
                    continue
                if not chunk:
                    return
                with mutex:
                    available = output_limit - len(data[0]) - len(data[1])
                    data[index].extend(chunk[:available])
                    exceeded = len(chunk) > available
                    if exceeded:
                        faults.append((OutputLimit, "measured child exceeded combined output limit"))
                if exceeded:
                    kill()
                    return
        except OSError as error:
            if not stop.is_set():
                with mutex:
                    faults.append((MeasurementError, f"cannot capture measured output: {error}"))
                kill()
        finally:
            # A failed workload can leave an orphan holding the pipe write end.
            # Close from this reader only after its native read returned; another
            # thread's close can block on Windows CRT's descriptor lock.
            if stop.is_set():
                try:
                    pipe.close()
                except OSError:
                    pass

    readers = [threading.Thread(target=drain, args=(index, pipe), daemon=True)
               for index, pipe in enumerate((process.stdout, process.stderr))]
    for reader in readers:
        reader.start()

    def reap_unix():
        try:
            while True:
                # Reaping and ended publication share kill's lock: a drain
                # failure cannot signal a PID after wait4 made it reusable.
                with lifecycle:
                    pid, status, child_usage = os.wait4(process.pid, os.WNOHANG)
                    if pid:
                        process.returncode = os.waitstatus_to_exitcode(status)
                        usage.append(child_usage)
                        ended.set()
                        return
                time.sleep(UNIX_POLL_INTERVAL_SECONDS)
        except OSError as error:
            with lifecycle:
                reaping_errors.append(error)
                ended.set()

    reaper = None
    timed_out = False
    try:
        if os.name == "nt":
            try:
                process.wait(timeout=max(0.001, deadline - time.monotonic()))
                ended.set()
            except subprocess.TimeoutExpired:
                timed_out = True
                kill()
                try:
                    process.wait(timeout=5)
                    ended.set()
                except subprocess.TimeoutExpired:
                    raise RuntimeError("measured direct child did not terminate after kill")
        else:
            reaper = threading.Thread(target=reap_unix, daemon=True)
            reaper.start()
            if not ended.wait(max(0, deadline - time.monotonic())):
                timed_out = True
                kill()
                if not ended.wait(5):
                    raise RuntimeError("measured direct child did not terminate after kill")
            if reaping_errors:
                raise RuntimeError(f"cannot reap measured child with wait4: {reaping_errors[0]}")
        for reader in readers:
            reader.join(max(0, deadline - time.monotonic()))
        if any(reader.is_alive() for reader in readers):
            timed_out = True
        wall_ns = time.perf_counter_ns() - started
        if timed_out:
            raise MeasurementTimeout("measured child or output capture exceeded timeout",
                                     command=command, pid=process.pid, returncode=process.returncode,
                                     stdout=bytes(data[0]), stderr=bytes(data[1]))
        if faults:
            kind, message = faults[0]
            raise kind(message, command=command, pid=process.pid, returncode=process.returncode,
                       stdout=bytes(data[0]), stderr=bytes(data[1]))
        if os.name == "nt":
            # Readers reached EOF. Finalize Popen's pipe bookkeeping before the
            # memory query, retaining the process handle until this returns.
            remaining_stdout, remaining_stderr = process.communicate(timeout=1)
            if remaining_stdout or remaining_stderr:
                raise RuntimeError("capture left unexpected unread output")
            peak, commit, backend = _windows_memory(process)
        else:
            peak = usage[0].ru_maxrss * (1024 if sys.platform == "linux" else 1)
            commit = None
            backend = "unix.wait4.ru_maxrss." + ("KiB_to_bytes" if sys.platform == "linux" else "bytes")
        if peak <= 0 or (commit is not None and commit <= 0):
            raise RuntimeError("OS did not provide positive lifetime memory counters")
        return Result(command, process.returncode, bytes(data[0]), bytes(data[1]),
                      wall_ns, peak, commit, backend)
    except MeasurementError:
        raise
    except Exception as error:
        raise MeasurementError(str(error), command=command, pid=process.pid,
                               returncode=process.returncode,
                               stdout=bytes(data[0]), stderr=bytes(data[1])) from error
    finally:
        if not ended.is_set():
            kill()
            ended.wait(5)
        stop.set()
        # Never close a descriptor while its reader may be blocked in native
        # IO. Daemon readers close their own pipe once that unsupported orphan
        # ends; failed capture itself returns within these bounded joins.
        for pipe, reader in zip((process.stdout, process.stderr), readers):
            if not reader.is_alive():
                try:
                    pipe.close()
                except OSError:
                    pass
        for reader in readers:
            reader.join(0.1)
        if reaper is not None:
            reaper.join(0.1)
