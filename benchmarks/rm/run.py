"""How long deleting a folder takes: amyrm against /bin/rm -rf, rip, and the least that it can cost (floor.c).

python3 benchmarks/rm/run.py [--amy amy] [--rounds 10] [--only 50000] [--place FOLDER] [--rip /path/to/rip]

Each run gets a new tree, the programs take turns, and who begins changes with each round. All of it happens in one new folder that
is deleted at the end, below FOLDER if there is one, which chooses the disk. There are always two numbers: when the program has
returned, so that the names are free, and when the space is free too.

rip (https://github.com/MilesCranmer/rip, `cargo install rip2`) keeps what it takes, as amyrm --bury does. There the second number
includes a second command, `rip --decompose` or `amyrm --empty --wait`. The first time that rip takes something out of a folder it
copies it, since the same folder is not in its graveyard yet. Later it renames. Both are measured.
"""
import argparse, os, shutil, signal, statistics, subprocess, sys, tempfile, time

here = os.path.dirname(os.path.abspath(__file__))
options = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
options.add_argument("--amy", default="amy")
options.add_argument("--rounds", type=int, default=10)
options.add_argument("--only", type=int, action="append", help="only the trees with so many files")
options.add_argument("--place", help="make the trees below this folder")
options.add_argument("--rip", help="the program rip, to compare with it too")
options = options.parse_args()

# Folders, files in each, and what to call it.
TREES = [(1, 1, "1 file"), (5, 20, "100 files in 5 folders"), (50, 20, "1,000 files in 50 folders"), (500, 20, "10,000 files in 500 folders"),
         (2500, 20, "50,000 files in 2,500 folders"), (1, 20000, "20,000 files in one folder")]

# So that the trees are deleted then too.
signal.signal(signal.SIGTERM, lambda *_: sys.exit(1))
place = os.path.realpath(tempfile.mkdtemp(prefix="amyrm-benchmark-", dir=options.place))
assert os.path.basename(place).startswith("amyrm-benchmark-") and os.listdir(place) == []
try:
    trees, state, programs, graves = f"{place}/trees", f"{place}/state", f"{place}/programs", f"{place}/graves"
    for folder in (trees, state, programs): os.mkdir(folder)
    amyrm, floor = f"{programs}/amyrm", f"{programs}/floor"
    subprocess.run([options.amy, "build", f"{here}/../../apps/rm/main.amy", "-o", amyrm], check=True)
    subprocess.run(["clang", "-O2", "-D_GNU_SOURCE", "-pthread", "-o", floor, f"{here}/floor.c"], check=True)
    # Inside of the home folder, as most of what people delete. Elsewhere amyrm has to ask the system where that is, which takes 2 to 3 ms.
    environment = {**os.environ, "HOME": place, "XDG_STATE_HOME": state, "RIP_GRAVEYARD": graves}
    # What to run, and for those that keep it, what frees the space.
    ways = {"rm -rf": (["/bin/rm", "-rf", "TREE"], None), "amyrm": ([amyrm, "TREE"], None), "amyrm --wait": ([amyrm, "--wait", "TREE"], None),
            "floor.c, 4 threads": ([floor, "delete", "TREE", "4"], None), "amyrm --bury": ([amyrm, "--bury", "TREE"], [amyrm, "--empty", "--wait"])}
    if options.rip:
        rip, empty = os.path.abspath(options.rip), [os.path.abspath(options.rip), "--decompose", "--force"]
        ways["rip, first time"] = ways["rip, later"] = ([rip, "--force", "TREE"], empty)

    def quiet(command): subprocess.run(command, env=environment, cwd=trees, check=True, stdout=subprocess.DEVNULL)

    def isWorking(): return bool(os.listdir(trees)) or os.path.isdir(f"{state}/amyrm/deleting") and bool(os.listdir(f"{state}/amyrm/deleting"))

    def run(way, tree):
        """Milliseconds until it returned, until the space was free, and of the processor, and KiB of memory."""
        command, empty = ways[way]
        assert not os.path.lexists(graves)
        if way == "rip, later":
            open(f"{trees}/before", "w").close()
            quiet([rip, "--force", "before"])
        start = time.perf_counter()
        process = subprocess.Popen([tree if word == "TREE" else word for word in command], env=environment, cwd=trees, stdout=subprocess.DEVNULL)
        _, status, usage = os.wait4(process.pid, 0)
        returned = time.perf_counter()
        assert status == 0 and not os.path.lexists(tree), way
        if empty: quiet(empty)
        while way == "amyrm" and isWorking():
            time.sleep(0.0005)
            assert time.perf_counter() - returned < 300, "the background does not end"
        free = time.perf_counter() if empty or way == "amyrm" else returned
        assert not isWorking(), way
        memory = usage.ru_maxrss // (1024 if sys.platform == "darwin" else 1)
        return (returned - start) * 1000, (free - start) * 1000, (usage.ru_utime + usage.ru_stime) * 1000, memory

    # macOS checks a new program when it starts for the first time.
    quiet([amyrm, "--help"])
    if options.rip: quiet([rip, "--version"])

    print(f"{options.rounds} rounds, load {os.getloadavg()[0]:.0f}, {os.cpu_count()} processors. Milliseconds: median (least)", flush=True)
    for folders, files, title in TREES:
        if options.only and folders * files not in options.only: continue
        found = {way: [] for way in ways}
        order, count = list(ways), 0
        for _ in range(options.rounds):
            order = order[1:] + order[:1]
            for way in order:
                count += 1
                tree = f"{trees}/amyrm-floor-{count}"
                quiet([floor, "make", tree, str(folders), str(files)])
                found[way].append(run(way, tree))
        print(f"\n{title}\n  {'':20}{'returned':>18}{'space free':>18}{'processor':>18}{'memory':>12}")
        for way, runs in found.items():
            columns = [f"{statistics.median(x):.1f} ({min(x):.1f})" for x in list(zip(*runs))[:3]]
            # What the background or the second command takes is not in there.
            hidden = way == "amyrm" or ways[way][1]
            print(f"  {way:20}{columns[0]:>18}{columns[1]:>18}{'-' if hidden else columns[2]:>18}{max(x[3] for x in runs):>8} KiB")
        for way in ways:
            if way == "rm -rf": continue
            ratios = [statistics.median(a[i] / b[i] for a, b in zip(found["rm -rf"], found[way])) for i in (0, 1)]
            print(f"  {way:20} returns {ratios[0]:.2f} times as fast as rm -rf, and the space is free {ratios[1]:.2f} times as fast (median of the rounds)", flush=True)
    print(f"\nload at the end {os.getloadavg()[0]:.0f}")
finally:
    shutil.rmtree(place)
