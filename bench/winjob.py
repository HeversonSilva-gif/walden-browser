"""Measure and close only processes launched by this benchmark on Windows."""
import ctypes as c
from ctypes import wintypes as w
from contextlib import contextmanager
import os
from pathlib import Path
import secrets
import subprocess
from threading import Event
import time
import uuid

if os.name != "nt" or c.sizeof(c.c_void_p) != 8:
    raise RuntimeError("Requer Windows e Python de 64 bits.")

k32 = c.WinDLL("kernel32", use_last_error=True)
user = c.WinDLL("user32", use_last_error=True)
PTR, HANDLE, DWORD = c.c_void_p, w.HANDLE, w.DWORD
Q, SIZE, PSTR = c.c_longlong, c.c_size_t, w.LPWSTR
ENUM_FN = c.WINFUNCTYPE(w.BOOL, w.HWND, w.LPARAM)


def api(dll, name, result, *args):
    fn = getattr(dll, name)
    fn.restype, fn.argtypes = result, list(args)
    return fn


def checked(result):
    if not result:
        raise c.WinError(c.get_last_error())
    return result


class Startup(c.Structure):
    _fields_ = (
        [("cb", DWORD), ("reserved", PSTR), ("desktop", PSTR), ("title", PSTR)]
        + [(s, DWORD) for s in ("x", "y", "cx", "cy", "xc", "yc", "fill", "flags")]
        + [("show", w.WORD), ("count", w.WORD), ("reserved2", PTR)]
        + [(s, HANDLE) for s in ("stdin", "stdout", "stderr")]
    )


class Process(c.Structure):
    _fields_ = [("proc", HANDLE), ("thread", HANDLE), ("pid", DWORD), ("tid", DWORD)]


class ExtendedLimit(c.Structure):
    _fields_ = [
        ("process_time", Q), ("job_time", Q), ("flags", DWORD),
        ("ws_min", SIZE), ("ws_max", SIZE), ("process_limit", DWORD),
        ("affinity", SIZE), ("priority", DWORD), ("scheduling", DWORD),
        ("io", Q * 6), ("memory", SIZE * 4),
    ]


class Accounting(c.Structure):
    _fields_ = [(s, Q) for s in ("user", "kernel", "period_user", "period_kernel")] + [
        (s, DWORD) for s in ("faults", "total", "active", "terminated")
    ]


class Counters(c.Structure):
    _fields_ = [("cb", DWORD), ("page_faults", DWORD)] + [
        (s, SIZE) for s in (
            "peak_ws", "ws", "peak_paged", "paged", "peak_nonpaged", "nonpaged",
            "commit", "peak_commit", "private", "private_ws", "shared_commit",
        )
    ]


class ProcessIds(c.Structure):
    _fields_ = [("assigned", DWORD), ("count", DWORD), ("ids", SIZE * 512)]


class Memory(c.Structure):
    _fields_ = [("length", DWORD), ("load", DWORD), ("total", SIZE), ("free", SIZE), ("other", SIZE * 5)]


assert (c.sizeof(Startup), c.sizeof(ExtendedLimit), c.sizeof(Counters), c.sizeof(Memory)) == (104,144,96,64)
create_desktop = api(user, "CreateDesktopW", HANDLE, PSTR, PSTR, PTR, DWORD, DWORD, PTR)
close_desktop = api(user, "CloseDesktop", w.BOOL, HANDLE)
enum_windows = api(user, "EnumDesktopWindows", w.BOOL, HANDLE, ENUM_FN, w.LPARAM)
window_pid = api(user, "GetWindowThreadProcessId", DWORD, w.HWND, c.POINTER(DWORD))
post = api(user, "PostMessageW", w.BOOL, w.HWND, w.UINT, w.WPARAM, w.LPARAM)
visible = api(user, "IsWindowVisible", w.BOOL, w.HWND)
get_rect = api(user, "GetWindowRect", w.BOOL, w.HWND, c.POINTER(w.RECT))
position = api(user, "SetWindowPos", w.BOOL, w.HWND, w.HWND, c.c_int, c.c_int, c.c_int, c.c_int, w.UINT)
create_job = api(k32, "CreateJobObjectW", HANDLE, PTR, PSTR)
set_job = api(k32, "SetInformationJobObject", w.BOOL, HANDLE, c.c_int, PTR, DWORD)
query_job = api(k32, "QueryInformationJobObject", w.BOOL, HANDLE, c.c_int, PTR, DWORD, PTR)
assign = api(k32, "AssignProcessToJobObject", w.BOOL, HANDLE, HANDLE)
spawn = api(k32, "CreateProcessW", w.BOOL, PSTR, PSTR, PTR, PTR, w.BOOL, DWORD, PTR, PSTR, PTR, PTR)
resume = api(k32, "ResumeThread", DWORD, HANDLE)
stop = api(k32, "TerminateProcess", w.BOOL, HANDLE, w.UINT)
close = api(k32, "CloseHandle", w.BOOL, HANDLE)
open_process = api(k32, "OpenProcess", HANDLE, DWORD, w.BOOL, DWORD)
memory = api(k32, "K32GetProcessMemoryInfo", w.BOOL, HANDLE, PTR, DWORD)
handle_count = api(k32, "GetProcessHandleCount", w.BOOL, HANDLE, c.POINTER(DWORD))
memory_status = api(k32, "GlobalMemoryStatusEx", w.BOOL, PTR)
system_times = api(k32, "GetSystemTimes", w.BOOL, PTR, PTR, PTR)
wait = api(k32, "WaitForSingleObject", DWORD, HANDLE, DWORD)


class SessionDisplay:
    """Observe display transitions without forcing the monitor or PC awake."""

    def __init__(self):
        self.ready = Event()
        self.on = Event()
        self.interruptions = 0

    def update(self, state):
        if state == 1:  # PowerMonitorOn
            self.on.set()
        else:
            self.on.clear()
            self.interruptions += 1
        self.ready.set()

    def wait_until_on(self):
        if not self.ready.wait(timeout=10):
            raise RuntimeError("O Windows não informou o estado da tela.")
        if not self.on.is_set():
            print("Aguardando a tela da sessão ligar.", flush=True)
            while not self.on.wait(timeout=5):
                pass  # Allow Ctrl+C during long pauses on Windows.
        return self.interruptions


@contextmanager
def session_display(enabled):
    if not enabled:
        yield None
        return
    power = c.WinDLL("powrprof")
    register = api(power, "PowerSettingRegisterNotification", DWORD, PTR, DWORD, PTR, c.POINTER(HANDLE))
    unregister = api(power, "PowerSettingUnregisterNotification", DWORD, HANDLE)
    # GUID_SESSION_DISPLAY_STATUS. POWERBROADCAST_SETTING starts with a GUID,
    # a DWORD byte count, then the setting's value (a DWORD for this event).
    guid = uuid.UUID("2B84C20E-AD23-4DDF-93DB-05FFBD7EFCA5").bytes_le
    display = SessionDisplay()

    @c.WINFUNCTYPE(DWORD, PTR, DWORD, PTR)
    def receive(context, event, setting):
        if (event == 0x8013 and setting and c.string_at(setting, 16) == guid
                and DWORD.from_address(setting + 16).value == 4):
            display.update(DWORD.from_address(setting + 20).value)
        return 0

    params = (PTR * 2)(c.cast(receive, PTR), None)
    handle = HANDLE()
    error = register(guid, 2, params, c.byref(handle))  # DEVICE_NOTIFY_CALLBACK
    if error:
        raise c.WinError(error)
    try:
        yield display
    finally:
        error = unregister(handle)
        if error:
            raise c.WinError(error)


def free_mib():
    x = Memory(length=c.sizeof(Memory))
    checked(memory_status(c.byref(x)))
    return x.free // 1048576


def commit_headroom_mib():
    return reserves_mib()[1]


def reserves_mib():
    x = Memory(length=c.sizeof(Memory))
    checked(memory_status(c.byref(x)))
    # Available physical memory, available commit and current commit limit.
    # A system-managed paging file may change the limit during a test.
    return x.free // 1048576, x.other[1] // 1048576, x.other[0] // 1048576


def system_cpu():
    idle, kernel, user_time = Q(), Q(), Q()
    checked(system_times(c.byref(idle), c.byref(kernel), c.byref(user_time)))
    return (kernel.value + user_time.value - idle.value) * 1e-7


class Desktop:
    """Private, never switched onto the user's display. No window capture."""
    def __init__(self):
        self.name = "WaldenTest-" + secrets.token_hex(8)

    def __enter__(self):
        self.handle = checked(create_desktop(self.name, None, None, 0, 0x1ff, None))
        return self

    def __exit__(self, *_):
        close_desktop(self.handle)


class Job:
    """Suspend before joining the job, so the first child is counted too."""
    def __init__(self, desktop, argv, env, log=None):
        self.desktop = desktop
        self.job = checked(create_job(None, None))
        self.process = Process()
        try:
            limit = ExtendedLimit(flags=0x2000)  # JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE
            checked(set_job(self.job, 9, c.byref(limit), c.sizeof(limit)))
            si = Startup(cb=c.sizeof(Startup), desktop=desktop.name)
            args = c.create_unicode_buffer(subprocess.list2cmdline([str(a) for a in argv]))
            block = c.create_unicode_buffer("\0".join(
                f"{key}={env[key]}" for key in sorted(env,key=str.upper)
            ) + "\0")
            # CREATE_SUSPENDED | CREATE_UNICODE_ENVIRONMENT. Normal GUI browser.
            self.started = time.perf_counter()
            # Integrated checks can capture their own stdout and stderr.
            # Normal benchmark runs do not inherit file handles.
            if log is not None:
                import msvcrt
                si.flags = 0x100  # STARTF_USESTDHANDLES
                si.stdout = si.stderr = msvcrt.get_osfhandle(log.fileno())
                os.set_handle_inheritable(si.stdout, True)
            try:
                checked(spawn(str(argv[0]), args, None, None, log is not None, 0x404, block,
                              str(Path(argv[0]).parent), c.byref(si), c.byref(self.process)))
            finally:
                if log is not None:
                    os.set_handle_inheritable(si.stdout, False)
            checked(assign(self.job, self.process.proc))
            if resume(self.process.thread) == 0xffffffff:
                raise c.WinError(c.get_last_error())
            close(self.process.thread)
        except Exception:
            if self.process.proc:
                stop(self.process.proc, 1)
                close(self.process.proc)
                close(self.process.thread)
            close(self.job)
            raise

    def query(self, kind, result):
        checked(query_job(self.job, kind, c.byref(result), c.sizeof(result), None))
        return result

    def ids(self):
        ids = self.query(3, ProcessIds())
        if ids.count != ids.assigned:
            raise RuntimeError("Lista de processos incompleta")
        return set(ids.ids[:ids.count])

    def cpu(self):
        x = self.query(1, Accounting())
        return (x.user + x.kernel) * 1e-7

    def memory(self, *, details=False):
        ws = priv = private_ws = count = 0
        shared = handles = 0
        all_handles = True
        failed = set()
        for pid in self.ids():
            handle = open_process(0x1000, False, pid)  # query limited information
            if not handle:
                failed.add(pid)
                continue
            try:
                info = Counters(cb=c.sizeof(Counters))
                if not memory(handle, c.byref(info), info.cb):
                    failed.add(pid)
                    continue
                count += 1
                ws += info.ws
                priv += info.private
                private_ws += info.private_ws
                if details:
                    shared += info.shared_commit
                    n = DWORD()
                    if handle_count(handle, c.byref(n)):
                        handles += n.value
                    else:
                        all_handles = False
            finally:
                close(handle)
        if failed.intersection(self.ids()):
            raise RuntimeError(f"Falha de leitura de memória em {len(failed)} processos")
        if not count or not 0 < private_ws <= ws:
            raise RuntimeError("Sem medida válida da memória residente privada")
        values = {"private_ws": private_ws / 1048576, "private_commit": priv / 1048576,
                  "ws_sum": ws / 1048576, "processes": count}
        if details:
            # Shared pages can be counted by several processes. Keep this
            # diagnostic separate from private RAM and from public scores.
            values["shared_commit_sum"] = shared / 1048576
            if all_handles:
                values["handles"] = handles
        return values

    def windows(self):
        pids = self.ids()
        targets = []
        @ENUM_FN
        def match(hwnd, _):
            pid, rect = DWORD(), w.RECT()
            window_pid(hwnd, c.byref(pid))
            if pid.value in pids and visible(hwnd) and get_rect(hwnd, c.byref(rect)):
                size = rect.right-rect.left, rect.bottom-rect.top
                if size[0] > 380 and size[1] > 240:
                    targets.append((hwnd, *size))
            return True
        enum_windows(self.desktop.handle, match, 0)
        return targets

    def resize(self):
        for hwnd, width, height in self.windows():
            # A Chromium notification bubble can be a top-level window too.
            # Enlarging it covers the movie and causes playback to be throttled.
            if width>=850 and height>=480 and (width,height)!=(1240,800):
                position(hwnd, None, 0, 0, 1240, 800, 0x14)

    def finish(self, *, emergency=False):
        try:
            # A decoder flood can exhaust system commit during the normal
            # grace period. Only this job was created with KILL_ON_JOB_CLOSE.
            if emergency:
                return False
            for hwnd, *_ in self.windows():
                post(hwnd, 0x10, 0, 0)  # WM_CLOSE to this job's top-level windows
            end = time.perf_counter()+7
            while self.ids() and time.perf_counter() < end:
                time.sleep(0.1)
            return not self.ids()
        finally:
            # Kill-on-close can only affect the executable we created and its children.
            close(self.job)
            wait(self.process.proc, 2500)
            close(self.process.proc)
