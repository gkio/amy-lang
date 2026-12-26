"""Times amygit against git, in turns, and only if both give the same answer.

    python3 run.py AMYGIT REPOSITORY [SECONDS]

Prints the least and the median of time and processor time. On a busy computer the processor time says more: a program with
one thread waits longer for its turn there than one with ten. `/usr/bin/git` on macOS looks for the real one first, which
takes 15 ms, so this asks `xcrun` for that.
"""
import os, statistics, subprocess, sys, time

amygit, repository = os.path.abspath(sys.argv[1]), sys.argv[2]
seconds = float(sys.argv[3]) if len(sys.argv) > 3 else 40
found = subprocess.run(["xcrun", "-f", "git"], capture_output=True, text=True) if sys.platform == "darwin" else None
git = found.stdout.strip() if found and found.returncode == 0 else "git"
env = {**os.environ, "AMYGIT_STRICT": "1", "GIT_OPTIONAL_LOCKS": "0"}
CASES = ["status", "status -uno", "log --oneline", "log --oneline -n 10", "rev-list HEAD", "rev-list --count HEAD"]


def run(program, words):
    start = time.perf_counter()
    p = subprocess.Popen([program, *words], cwd=repository, env=env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    _, _, used = os.wait4(p.pid, 0)
    return (time.perf_counter() - start) * 1e3, (used.ru_utime + used.ru_stime) * 1e3, used.ru_maxrss / (1 << 20 if sys.platform == "darwin" else 1 << 10)


ready = []
for case in CASES:
    ours, theirs = (subprocess.run([p, *case.split()], cwd=repository, env=env, capture_output=True) for p in (amygit, git))
    if ours.returncode == 3: print(f"{case}: {ours.stderr.decode().strip()}")
    elif (ours.stdout, ours.returncode) != (theirs.stdout, theirs.returncode): sys.exit(f"{case}: the answers differ")
    else: ready.append(case)
results = {(case, p): [] for case in ready for p in (git, amygit)}
end = time.time() + seconds
rounds = 0
while time.time() < end or rounds < 3:
    for case, program in results: results[case, program].append(run(program, case.split()))
    rounds += 1
print(f"{rounds} rounds in turns, load {os.getloadavg()[0]:.0f}\n")
print("| | git, ms | amygit, ms | | git, CPU ms | amygit, CPU ms | | git, MB | amygit, MB |\n| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |")
for case in ready:
    a, b = ([statistics.median(x[i] for x in results[case, p]) for i in range(3)] for p in (git, amygit))
    print(f"| `{case}` | {a[0]:.1f} | {b[0]:.1f} | {a[0] / b[0]:.1f}× | {a[1]:.1f} | {b[1]:.1f} | {a[1] / b[1]:.1f}× | {a[2]:.0f} | {b[2]:.0f} |")
