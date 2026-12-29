"""Read-only snapshot of desktop browser usage. No files, network or window titles."""
import argparse
import ctypes as c
import os
from statistics import median
import time

from winjob import (Counters, DWORD, HANDLE, PTR, SIZE, api, checked, close, free_mib,
                    k32, memory, open_process, system_times, w)

BROWSERS = {
    "brave.exe": "Brave", "chrome.exe": "Chrome", "firefox.exe": "Firefox",
    "msedge.exe": "Edge", "walden.exe": "Walden", "waldenapp.exe": "Walden",
    "zen.exe": "Zen",
}


class ProcessEntry(c.Structure):
    _fields_ = [
        ("size", DWORD), ("references", DWORD), ("pid", DWORD), ("heap", SIZE),
        ("module", DWORD), ("threads", DWORD), ("parent", DWORD), ("priority", w.LONG),
        ("flags", DWORD), ("name", w.WCHAR * 260),
    ]


snapshot = api(k32, "CreateToolhelp32Snapshot", HANDLE, DWORD, DWORD)
first = api(k32, "Process32FirstW", w.BOOL, HANDLE, PTR)
advance = api(k32, "Process32NextW", w.BOOL, HANDLE, PTR)
session_id = api(k32, "ProcessIdToSessionId", w.BOOL, DWORD, PTR)
times = api(k32, "GetProcessTimes", w.BOOL, HANDLE, PTR, PTR, PTR, PTR)


def processes():
    session = DWORD()
    checked(session_id(os.getpid(), c.byref(session)))
    listing = snapshot(2, 0)  # TH32CS_SNAPPROCESS
    if listing == HANDLE(-1).value:
        raise c.WinError(c.get_last_error())
    try:
        row = ProcessEntry(size=c.sizeof(ProcessEntry))
        found = first(listing, c.byref(row))
        while found:
            name = BROWSERS.get(row.name.casefold())
            other = DWORD()
            if name and session_id(row.pid, c.byref(other)) and other.value == session.value:
                yield name, row.pid
            found = advance(listing, c.byref(row))
        if c.get_last_error() != 18:  # ERROR_NO_MORE_FILES
            raise c.WinError(c.get_last_error())
    finally:
        close(listing)


def read_process(pid):
    handle = open_process(0x1000, False, pid)  # PROCESS_QUERY_LIMITED_INFORMATION
    if not handle:
        return None
    try:
        created, exited, kernel, user = (c.c_uint64() for _ in range(4))
        ram = Counters(cb=c.sizeof(Counters))
        if (not times(handle, c.byref(created), c.byref(exited), c.byref(kernel), c.byref(user))
                or exited.value or not memory(handle, c.byref(ram), ram.cb)):
            return None
        return created.value, kernel.value + user.value, ram.private_ws
    finally:
        close(handle)


def sample():
    groups = {}
    for name, pid in processes():
        group = groups.setdefault(name, {})
        reading = read_process(pid)
        if reading is None:
            groups[name] = None
        elif group is not None:
            created, ticks, private = reading
            group[pid, created] = (ticks, private)
    idle, kernel, user = (c.c_uint64() for _ in range(3))
    checked(system_times(c.byref(idle), c.byref(kernel), c.byref(user)))
    return kernel.value + user.value, idle.value, free_mib(), groups


def summarize(samples):
    capacity = samples[-1][0] - samples[0][0]
    idle = samples[-1][1] - samples[0][1]
    if capacity <= 0 or not 0 <= idle <= capacity:
        raise ValueError("Contadores do Windows indisponíveis.")
    rows = []
    for name in sorted({n for *_, groups in samples for n in groups}):
        groups = [s[3].get(name) for s in samples]
        ram = [sum(v[1] for v in group.values()) for group in groups if group]
        used = total = valid = 0
        for i, (before, after) in enumerate(zip(groups, groups[1:])):
            if not before or not after or before.keys() != after.keys():
                continue
            elapsed = samples[i+1][0] - samples[i][0]
            cpu = sum(after[k][0] - before[k][0] for k in before)
            if elapsed > 0 and 0 <= cpu <= elapsed:
                used += cpu
                total += elapsed
                valid += 1
        rows.append((name, median(ram) / 2**20 if ram else None,
                     100 * used / total if total else None, valid))
    return 100 * (capacity - idle) / capacity, median(s[2] for s in samples), rows


def number(value, unit):
    return "—" if value is None else f"{value:.2f}{unit}".replace(".", ",")


def main():
    parser = argparse.ArgumentParser(description="RAM privada e CPU dos navegadores nesta sessão.")
    parser.add_argument("--segundos", type=int, default=15)
    args = parser.parse_args()
    if not 2 <= args.segundos <= 300:
        parser.error("Escolha uma duração entre 2 e 300 segundos.")
    print(f"Medindo por {args.segundos} s. Nenhum dado será salvo.", flush=True)
    readings = [sample()]
    for _ in range(args.segundos):
        time.sleep(1)
        readings.append(sample())
    cpu, free, rows = summarize(readings)
    print(f"CPU total {number(cpu, '%')}   RAM disponível {number(free / 1024, ' GiB')}")
    if not rows:
        print("Nenhum navegador reconhecido nesta sessão.")
        return
    print(f"{'Programa':12}{'RAM privada':>15}{'CPU':>12}{'Intervalos de CPU':>22}")
    for name, ram, cpu, valid in rows:
        print(f"{name:12}{number(ram, ' MiB'):>15}{number(cpu, '%'):>12}"
              f"{str(valid) + '/' + str(args.segundos):>22}")
    print("A CPU descarta intervalos com processos alterados. Um traço indica falta de dados.")


if __name__ == "__main__":
    main()
