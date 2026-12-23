"""Measures memory and disk use of the test runners. Apart from the times, since watching a program slows it down.

Memory: every 2 ms, what all processes of a command have in memory is added up. Memory that several of them share counts for
each, and what lasts less than 2 ms can be missed. The system also tells the most that a single process had.

Disk: how large everything is before and after, and the most that lay in the folder for temporary files. The system counts
how much each process writes, but only until it ends, so what is asked every 2 ms misses the last writes: the true
number is higher. It counts what programs write and what goes to the disk separately. What the disk writes itself cannot be
measured this way."""
import ctypes
import os
import platform
import shutil
import statistics
import subprocess
import threading
import time

from suites import COMMAND, SUITES, TOOLS, Project, out

INTERVAL = 0.002
system = ctypes.CDLL(None)
known = platform.system() == "Darwin"


def usage(process):
    """Memory now, and bytes written so far: to files, and to the disk. From `rusage_info_v4` in `sys/resource.h`."""
    numbers = (ctypes.c_uint64 * 64)()
    if system.proc_pid_rusage(process, 4, numbers) != 0:
        return None
    return numbers[8], numbers[29], numbers[19]


def family(process):
    """A process and all that it started."""
    found, children = [process], (ctypes.c_int * 1024)()
    for parent in found:
        count = system.proc_listchildpids(parent, children, ctypes.sizeof(children))
        found.extend(children[:max(count, 0)])
    return found


def size(folder):
    """Bytes that files take on the disk, and how many files there are."""
    total = count = 0
    for path, _, names in os.walk(folder):
        for name in names:
            try:
                data = os.lstat(os.path.join(path, name))
            except FileNotFoundError:
                continue
            total += data.st_blocks * 512
            count += 1
    return total, count


def watch(project):
    """Runs the tests once and returns what they needed."""
    command = subprocess.Popen(COMMAND[project.tool], cwd=project.source, env=project.environment, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    printed = []
    reader = threading.Thread(target=lambda: printed.append(command.stdout.read()))
    reader.start()
    most, written, temporary, looked = 0, {}, 0, 0
    while True:
        ended, status, used = os.wait4(command.pid, os.WNOHANG)
        if ended:
            break
        if known:
            now = {process: found for process in family(command.pid) if (found := usage(process))}
            most = max(most, sum(memory for memory, _, _ in now.values()))
            written |= {process: counts for process, (_, *counts) in now.items()}
        if time.perf_counter() - looked > 0.02:
            temporary = max(temporary, size(project.folder / "tmp")[0])
            looked = time.perf_counter()
        time.sleep(INTERVAL)
    command.returncode = os.waitstatus_to_exitcode(status)
    reader.join()
    project.check(subprocess.CompletedProcess(command.args, command.returncode, printed[0], b""))
    unit = 1 if known else 1024
    return {
        "memory of all processes": most or None,
        "memory of the largest process": used.ru_maxrss * unit,
        "written to files, at least": sum(files for files, _ in written.values()) if known else None,
        "written to the disk, at least": sum(disk for _, disk in written.values()) if known else None,
        "temporary files": temporary,
    }


def kept(project):
    """What lies on the disk because the tests ran, without the sources."""
    places = {"Amy": ["cache"], "Rust": ["suite/target"], "Bun": ["cache"], "Node": ["cache"]}.get(project.tool)
    if places:
        return [sum(sizes) for sizes in zip(*(size(project.folder / place) for place in places))]
    # Shared with the other Go projects, so only the difference means something.
    return list(size(out / "go-cache"))


def measure():
    found = {}
    for suite in SUITES[1:3]:
        for tool in TOOLS:
            shutil.rmtree(out / "resources", ignore_errors=True)
            before = list(size(out / "go-cache")) if tool == "Go" else [0, 0]
            project = Project(tool, suite, out / "resources", 777)
            states = {"fresh": [watch(project)]}
            footprint = [now - then for now, then in zip(kept(project), before)]
            for _ in range(2):
                project = Project(tool, suite, out / "resources", 778 + len(states["fresh"]))
                states["fresh"].append(watch(project))
            states["unchanged"] = [watch(project) for _ in range(5)]
            start = kept(project)
            states["edit"] = []
            for _ in range(20):
                project.edit_test()
                states["edit"].append(watch(project))
            growth = [now - then for now, then in zip(kept(project), start)]
            found.setdefault(suite.name, {})[tool] = {"states": states, "kept after the first run": footprint, "added by all edits": growth}
    shutil.rmtree(out / "resources", ignore_errors=True)
    return found


def table(found):
    def shown(number):
        return "?" if number is None else f"{number / 2**20:.1f}"
    for state, title in [("fresh", "Fresh build"), ("unchanged", "Unchanged rerun"), ("edit", "After an edit to one test")]:
        print(f"\n{title}, in MiB: memory of all processes / the largest process / written to files, at least / temporary files\n\n| | {' | '.join(TOOLS)} |\n| --- |{' ---: |' * len(TOOLS)}")
        for suite, tools in found.items():
            cells = []
            for tool in TOOLS:
                runs = tools[tool]["states"][state]
                parts = [None if runs[0][key] is None else statistics.median(run[key] for run in runs) for key in runs[0] if "disk" not in key]
                cells.append(" / ".join(map(shown, parts)))
            print(f"| {suite} | {' | '.join(cells)} |")
    print(f"\nKept on the disk after the first run, and added by the edits, in MiB (files):\n\n| | {' | '.join(TOOLS)} |\n| --- |{' ---: |' * len(TOOLS)}")
    for suite, tools in found.items():
        cells = [", ".join(f"{shown(size)} ({count})" for size, count in [tools[tool]["kept after the first run"], tools[tool]["added by all edits"]]) for tool in TOOLS]
        print(f"| {suite} | {' | '.join(cells)} |")
