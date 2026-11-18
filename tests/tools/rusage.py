#!/usr/bin/env python3
"""Print rusage_info_v6 counters of a pid as one JSON line (proc_pid_rusage, flavor 6)."""
import ctypes, json, sys

F = ["user_time", "system_time", "pkg_idle_wkups", "interrupt_wkups", "pageins", "wired_size",
     "resident_size", "phys_footprint", "proc_start_abstime", "proc_exit_abstime",
     "child_user_time", "child_system_time", "child_pkg_idle_wkups", "child_interrupt_wkups",
     "child_pageins", "child_elapsed_abstime", "diskio_bytesread", "diskio_byteswritten",
     "qos_default", "qos_maintenance", "qos_background", "qos_utility", "qos_legacy",
     "qos_user_initiated", "qos_user_interactive", "billed_system_time", "serviced_system_time",
     "logical_writes", "lifetime_max_phys_footprint", "instructions", "cycles", "billed_energy",
     "serviced_energy", "interval_max_phys_footprint", "runnable_time", "flags", "user_ptime",
     "system_ptime", "pinstructions", "pcycles", "energy_nj", "penergy_nj"]


class RU(ctypes.Structure):
    _fields_ = [("uuid", ctypes.c_uint8 * 16)] + [(f, ctypes.c_uint64) for f in F] + [
        ("rest", ctypes.c_uint64 * 20)]


lib = ctypes.CDLL("/usr/lib/libproc.dylib")
tb = ctypes.CDLL("/usr/lib/libSystem.dylib")


class TB(ctypes.Structure):
    _fields_ = [("numer", ctypes.c_uint32), ("denom", ctypes.c_uint32)]


t = TB()
tb.mach_timebase_info(ctypes.byref(t))
r = RU()
if lib.proc_pid_rusage(int(sys.argv[1]), 6, ctypes.byref(r)) != 0:
    sys.exit(1)
d = {f: getattr(r, f) for f in F}
for k in ("user_time", "system_time", "user_ptime", "system_ptime", "runnable_time"):
    d[k + "_ns"] = d[k] * t.numer // t.denom
print(json.dumps(d))
