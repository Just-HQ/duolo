#!/usr/bin/env python3
"""Measure how much memory, CPU and GPU desktop apps use, the same way for each (macOS only).

An app counts as its main process plus every process macOS holds it responsible for that runs from its own bundle
or from WebKit (helpers, renderers, WebKit's web content and GPU processes). Agent CLIs, shells and anything else
started in a terminal are left out: this is the app's own cost, not its agents'.

    scripts/measure-resources.py Duolo Orca            # 60 seconds
    scripts/measure-resources.py Duolo --seconds 120
    scripts/measure-resources.py 84429 12345         # main processes by pid, for two copies of one app

Memory is the physical footprint (Activity Monitor's "Memory" column) at the end. CPU and GPU are averaged over the
interval, as a percentage of one core and of the GPU. CPU includes short-lived children the app reaped meanwhile
(git, for example), but not agents still running; an agent that exits during the interval adds all its time. Wakeups per second are how often the app wakes the CPU,
which is what costs battery when it sits idle.

For numbers that can be compared, start each app fresh with the same project and the same tasks open, leave it idle
for two minutes, then measure: once with the window in front and once with it hidden.
"""

import argparse
import ctypes
import re
import subprocess
import sys
import time

if sys.platform != "darwin":
    sys.exit("measure-resources.py only runs on macOS")

libc = ctypes.CDLL("/usr/lib/libSystem.B.dylib")

responsible_for = libc.responsibility_get_pid_responsible_for_pid
responsible_for.restype = ctypes.c_int
responsible_for.argtypes = [ctypes.c_int]


class RusageInfoV2(ctypes.Structure):
    _fields_ = [("uuid", ctypes.c_uint8 * 16)] + [
        (name, ctypes.c_uint64)
        for name in (
            "user_time", "system_time", "pkg_idle_wkups", "interrupt_wkups", "pageins", "wired_size",
            "resident_size", "phys_footprint", "proc_start_abstime", "proc_exit_abstime", "child_user_time",
            "child_system_time", "child_pkg_idle_wkups", "child_interrupt_wkups", "child_pageins",
            "child_elapsed_abstime", "diskio_bytesread", "diskio_byteswritten",
        )
    ]


RUSAGE_INFO_V2 = 2
proc_pid_rusage = libc.proc_pid_rusage
proc_pid_rusage.restype = ctypes.c_int
proc_pid_rusage.argtypes = [ctypes.c_int, ctypes.c_int, ctypes.POINTER(RusageInfoV2)]


class Timebase(ctypes.Structure):
    _fields_ = [("numer", ctypes.c_uint32), ("denom", ctypes.c_uint32)]


# CPU times in rusage are Mach absolute time units, not nanoseconds, on Apple silicon.
timebase = Timebase()
libc.mach_timebase_info(ctypes.byref(timebase))
TICK_NS = timebase.numer / timebase.denom

WEBKIT = "/System/Library/Frameworks/WebKit.framework/"


def processes():
    out = subprocess.check_output(["ps", "-axo", "pid=,comm="], text=True)
    for line in out.splitlines():
        pid, _, path = line.strip().partition(" ")
        yield int(pid), path.strip()


def app_pids(app):
    all_procs = list(processes())
    if app.isdigit():
        # A main process's pid, for when two copies of the same app run side by side.
        main = int(app)
        path = dict(all_procs).get(main)
        if path is None or ".app/Contents/MacOS/" not in path:
            sys.exit(f"process {app} isn't an app's main process")
        bundle = path[path.rindex("/", 0, path.index(".app/Contents/MacOS/")):path.index("MacOS/")]
    else:
        bundle = f"/{app}.app/Contents/"
        mains = [pid for pid, path in all_procs if f"{bundle}MacOS/" in path and responsible_for(pid) == pid]
        if not mains:
            sys.exit(f"{app} isn't running")
        main = min(mains)
    return [pid for pid, path in all_procs
            if (bundle in path or path.startswith(WEBKIT)) and responsible_for(pid) == main]


def rusage(pid):
    info = RusageInfoV2()
    if proc_pid_rusage(pid, RUSAGE_INFO_V2, ctypes.byref(info)) != 0:
        return None
    return info


def gpu_ns():
    """Accumulated GPU time per process, in nanoseconds. Apple silicon only: elsewhere it's empty."""
    out = subprocess.check_output(["ioreg", "-r", "-d", "1", "-w", "0", "-c", "AGXDeviceUserClient"], text=True)
    totals = {}
    # One block per GPU client: its creator's pid and the GPU time each of its command queues used.
    for block in out.split("+-o ")[1:]:
        creator = re.search(r'"IOUserClientCreator" = "pid (\d+),', block)
        if creator:
            pid = int(creator.group(1))
            used = sum(int(n) for n in re.findall(r'"accumulatedGPUTime"=(\d+)', block))
            totals[pid] = totals.get(pid, 0) + used
    return totals


def snapshot(pids):
    usage = {pid: rusage(pid) for pid in pids}
    return {pid: u for pid, u in usage.items() if u is not None}, gpu_ns(), time.monotonic()


def measure(app, seconds, also=()):
    pids = app_pids(app) + list(also)
    before, gpu_before, t0 = snapshot(pids)
    time.sleep(seconds)
    after, gpu_after, t1 = snapshot(pids)
    wall_ns = (t1 - t0) * 1e9
    common = before.keys() & after.keys()
    # Children the app started and already reaped, such as git, count too: their time moves into child_*.
    cpu = sum((after[p].user_time + after[p].system_time + after[p].child_user_time + after[p].child_system_time
               - before[p].user_time - before[p].system_time - before[p].child_user_time
               - before[p].child_system_time) for p in common) * TICK_NS
    wakeups = sum((after[p].pkg_idle_wkups + after[p].interrupt_wkups - before[p].pkg_idle_wkups
                   - before[p].interrupt_wkups) for p in common)
    gpu = sum(gpu_after.get(p, 0) - gpu_before.get(p, 0) for p in common)
    return {
        "processes": len(after),
        "memory_mb": sum(u.phys_footprint for u in after.values()) / 2**20,
        "cpu_pct": 100 * cpu / wall_ns,
        "gpu_pct": 100 * gpu / wall_ns,
        "wakeups_per_s": wakeups / (wall_ns / 1e9),
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    parser.add_argument("apps", nargs="+", help="app names as in /Applications, such as Duolo or Orca, or main process ids")
    parser.add_argument("--seconds", type=float, default=60)
    parser.add_argument("--also", type=int, action="append", default=[], metavar="PID",
                        help="count this process with the first app too, such as a daemon it started on its own")
    args = parser.parse_args()
    print(f"{'App':<12}{'Processes':>10}{'Memory':>12}{'CPU':>9}{'GPU':>9}{'Wakeups/s':>11}")
    for i, app in enumerate(args.apps):
        r = measure(app, args.seconds, args.also if i == 0 else ())
        print(f"{app:<12}{r['processes']:>10}{r['memory_mb']:>9.0f} MB{r['cpu_pct']:>8.1f}%"
              f"{r['gpu_pct']:>8.1f}%{r['wakeups_per_s']:>11.0f}")


if __name__ == "__main__":
    main()
