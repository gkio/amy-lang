"""Compares ordinary builds of two compilers or two programs, whose runs take turns.

measure.py RUNS A.amy=AMY B.amy=AMY -- ARGS...
Builds both, checks that they print the same, and says for each the median, the fastest and the spread (from the first to
the third quartile) of the processor time, the peak memory and the size, and how often the second was the faster one."""
import os
import resource
import statistics
import subprocess
import sys
import tempfile
from pathlib import Path


def run(program: str, args: list[str]) -> tuple[str, float, int]:
    """What it prints, its processor time in ms and its peak memory in KiB (bytes on macOS)."""
    read, write = os.pipe()
    child = os.fork()
    if child == 0:
        os.dup2(write, 1)
        os.execv(program, [program, *args])
    os.close(write)
    with os.fdopen(read) as out:
        text = out.read()
    _, status, used = os.wait4(child, 0)
    assert status == 0, f"{program} failed"
    return text, (used.ru_utime + used.ru_stime) * 1000, used.ru_maxrss


def section(program: str) -> int:
    lines = subprocess.run(["size", "-A", program], capture_output=True, text=True).stdout.splitlines()
    return sum(int(line.split()[1]) for line in lines if line.startswith(".text"))


runs = int(sys.argv[1])
split = sys.argv.index("--")
sides, args = [side.split("=") for side in sys.argv[2:split]], sys.argv[split + 1:]
with tempfile.TemporaryDirectory() as folder:
    programs, builds = [], [[], []]
    for i, (source, amy) in enumerate(sides):
        programs.append(str(Path(folder) / f"program{i}"))
    for _ in range(3):
        for i, (source, amy) in enumerate(sides):
            before = resource.getrusage(resource.RUSAGE_CHILDREN)
            env = {**os.environ, "XDG_CACHE_HOME": tempfile.mkdtemp(dir=folder)}
            subprocess.run([amy, "build", source, "-o", programs[i]], check=True, env=env)
            after = resource.getrusage(resource.RUSAGE_CHILDREN)
            builds[i].append((after.ru_utime + after.ru_stime - before.ru_utime - before.ru_stime) * 1000)
    times, memory, texts = [[], []], [[], []], set()
    for turn in range(runs):
        for i in ([0, 1] if turn % 2 == 0 else [1, 0]):
            text, ms, kib = run(programs[i], args)
            texts.add(text)
            times[i].append(ms)
            memory[i].append(kib)
    assert len(texts) == 1, f"they print different things: {texts}"
    print(f"load {os.getloadavg()[0]:.0f}, {runs} runs each, all print {texts.pop().strip()}")
    for i, (source, _) in enumerate(sides):
        low, middle, high = statistics.quantiles(times[i], n=4)
        print(f"{'AB'[i]} {source}: median {middle:.1f} ms, fastest {min(times[i]):.1f}, spread {low:.1f} to {high:.1f}; "
              f"peak {statistics.median(memory[i]):.0f} KiB; file {os.path.getsize(programs[i])}, code {section(programs[i])} bytes; "
              f"build {statistics.median(builds[i]):.0f} ms")
    ratios = [b / a for a, b in zip(*times)]
    print(f"B / A: median of pairs {statistics.median(ratios):.3f}, of the fastest {min(times[1]) / min(times[0]):.3f}; "
          f"B faster in {sum(r < 1 for r in ratios)} of {runs}")
