"""Use PDH English names on localized Windows. Keep only this job's GPU engine usage."""
from collections import defaultdict
import ctypes as c
from ctypes import wintypes as w
import re
from statistics import median

from winjob import api, DWORD, HANDLE, PTR

dll = c.WinDLL("pdh")
open_query = api(dll, "PdhOpenQueryW", DWORD, w.LPCWSTR, c.c_size_t, PTR)
add_counter = api(dll, "PdhAddEnglishCounterW", DWORD, HANDLE, w.LPCWSTR, c.c_size_t, PTR)
collect = api(dll, "PdhCollectQueryData", DWORD, HANDLE)
formatted = api(dll, "PdhGetFormattedCounterArrayW", DWORD, HANDLE, DWORD, PTR, PTR, PTR)
close_query = api(dll, "PdhCloseQuery", DWORD, HANDLE)
DOUBLE, MORE_DATA = 0x200, 0x800007D2


class Item(c.Structure):
    _fields_ = [("name", w.LPWSTR), ("status", DWORD), ("value", c.c_double)]


def grouped(items, pids):
    # Aggregate the same physical engine across processes, then use the busiest
    # engine of a type. Do not add the utilization of unrelated GPU engines.
    engine = defaultdict(float)
    for name, value in items:
        match = re.fullmatch(r"pid_(\d+)_(.*)_engtype_([^#]+)(?:#\d+)?", name or "")
        if match and int(match[1]) in pids and 0 <= value <= 100:
            engine[match[3], match[2]] += value
    result = {}
    for (kind, _), percentage in engine.items():
        result[kind] = round(min(100, max(result.get(kind, 0), percentage)), 4)
    return result


class Gpu:
    def __enter__(self):
        self.query, self.counter = HANDLE(), HANDLE()
        self.frames = []
        self.status = open_query(None, 0, c.byref(self.query))
        if not self.status:
            self.status = add_counter(self.query, r"\GPU Engine(*)\Utilization Percentage", 0,
                                      c.byref(self.counter))
        self.begin_interval()
        return self

    def begin_interval(self):
        """Drop earlier activity and start a fresh PDH rate calculation."""
        self.frames.clear()
        if not self.status:
            self.status = collect(self.query)

    def sample(self, pids):
        if self.status or collect(self.query):
            return
        for _ in range(3):
            length, count = DWORD(), DWORD()
            args = self.counter, DOUBLE, c.byref(length), c.byref(count)
            if formatted(*args, None) != MORE_DATA or not 0 < length.value <= 16 * 1024 * 1024:
                return
            data = c.create_string_buffer(length.value)
            status = formatted(*args, data)
            if status == MORE_DATA:
                continue
            if status or count.value * c.sizeof(Item) > c.sizeof(data):
                return
            entries = (Item * count.value).from_buffer(data)
            output = grouped(((row.name, row.value) for row in entries if row.status in (0, 1)), pids)
            if output:
                self.frames.append(output)
            return

    def stats(self):
        keys = sorted(set().union(*self.frames))
        return {"samples": len(self.frames),
                "median_pct": {k: round(median(x[k] for x in self.frames if k in x), 3)
                               for k in keys},
                "peak_pct": {k: max(x[k] for x in self.frames if k in x) for k in keys}}

    def __exit__(self, *_):
        if self.query:
            close_query(self.query)
