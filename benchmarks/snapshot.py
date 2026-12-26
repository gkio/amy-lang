#!/usr/bin/env python3
"""Keeps what a version of Amy costs, and compares two: `benchmarks/snapshot.py [BEFORE [AFTER]]`.

BEFORE and AFTER are commits. Without them, the newest `origin/main` is compared with what is in this folder. Each is built and measured
in a new container with the same Linux, so nothing that is installed here matters. Needs only Docker and Python, and for `--page` what `amy build --wasm` needs.

- **Smoke:** every program in `examples` and `apps` still compiles, and every benchmark still prints the same.
- **Judged:** instructions, estimated cycles, memory and size. They are nearly the same in each run, also on a busy computer.
- **Only shown:** the time, since a container shares its computer.

What a commit costs is kept in `benchmarks/snapshots`, and never measured twice. Those of x86_64 are from GitHub, which adds one after each
merge that changed the compiler or the library. `--page` also writes `target/page/index.html`, which shows
all snapshots, and `--page` alone only that. Ends with 30 if something got worse, and with 1 if something broke."""
import hashlib
import json
import os
import platform
import shutil
import subprocess
import sys
import tarfile
import tempfile
from concurrent.futures import ThreadPoolExecutor
from datetime import datetime, timezone
from pathlib import Path
from time import perf_counter

import compare
import instructions

IMAGE = "amy-benchmarks"
RUNS = 3
# The checklist of single operations, and what of it does something else each time, so that only its time would say something.
BASICS, TIMED = "benchmarks/basics/basics.amy", ("Threads", "Files", "Time")
# What is compared: how to call it, what one unit is, and from which share and which amount on it is a change.
JUDGED = {"cycles": ("Cycles, estimated", 1e6, "M", 0.005, 50_000), "instructions": ("Instructions", 1e6, "M", 0.005, 50_000),
          "memory": ("Memory", 1024, "MB", 0.05, 512), "size": ("Size of the program", 1024, "KB", 0.02, 4096)}
# What the compiler reads to be measured itself.
COMPILED = {"Compiling AmyBuild": "apps/amybuild/amybuild.amy", "Compiling Amy Edit": "apps/edit/main.amy"}
# More programs than `instructions.py` has: what they do, where they are, and what they are given. Nothing with several threads, since
# valgrind runs one at a time.
MORE = {
    "Sorting what is nearly in order": ("small/order", []),
    "Writing JSON with escapes": ("small/escapes", []),
    "Constants in a function": ("small/constants", []),
    "Borrowing texts": ("borrow/borrowed", []),
    "Copying texts": ("borrow/copied", []),
    "`map` and `filter`": ("chains/eager", []),
    "Generators": ("chains/generator", []),
    "Expressions": ("expressions/expressions", []),
    "Callbacks": ("functions/callbacks", [10_000, 100]),
    "Making functions": ("functions/create", [10_000, 100]),
    "Maps with texts": ("keys/text", []),
    "Maps with structs": ("keys/struct", []),
    "Printing a struct": ("log/log", ["nested", 20_000]),
    "Writing a log": ("log/log", ["matched", 100_000]),
}
folder = compare.root / "benchmarks/snapshots"
arch = {"aarch64": "arm64"}.get(platform.machine(), platform.machine())


def programs_listed():
    """All programs that are counted: a title, the source and the arguments."""
    return [*instructions.programs(), *((title, compare.root / f"benchmarks/{path}.amy", arguments) for title, (path, arguments) in MORE.items())]


# ---- in the container ----

def sha(*parts):
    all_ = hashlib.sha256()
    for part in parts:
        all_.update(part if isinstance(part, bytes) else str(part).encode())
    return all_.hexdigest()[:16]


def run_alone(command):
    """The least time in milliseconds and the least memory in KB of some runs."""
    seen = []
    for _ in range(RUNS):
        begin = perf_counter()
        # Python would count its own memory as that of the program.
        ran = subprocess.run(["/usr/bin/time", "-f", "%M", *map(str, command)], check=True, stdout=subprocess.DEVNULL, stderr=subprocess.PIPE)
        seen.append(((perf_counter() - begin) * 1000, int(ran.stderr.split()[-1])))
    return round(min(ms for ms, _ in seen), 1), min(kb for _, kb in seen)


def measure():
    """Builds the compiler in `/given/compiler.tar`, and says what it and the programs of this folder cost."""
    begin = perf_counter()
    say = lambda words: print(f"{perf_counter() - begin:5.0f} s{words}", file=sys.stderr, flush=True)
    source = Path("/compiler")
    source.mkdir()
    # `-m` makes the files new, else cargo would take them for those of an earlier build.
    compare.run("tar", "-x", "-m", "-C", source, "-f", "/given/compiler.tar")
    say("  builds the compiler")
    subprocess.run(["cargo", "build", "--release", "--quiet", "--locked", "--target-dir", compare.root / "target/cargo"], check=True, cwd=source, stdout=sys.stderr)
    amy = compare.root / "target/cargo/release/amy"
    shutil.rmtree(compare.out, ignore_errors=True)
    compare.out.mkdir(parents=True)

    tried = [name for name in compare.sources() if name.startswith(("examples/", "apps/"))]
    say(f"  compiles {len(tried)} programs")
    with ThreadPoolExecutor() as pool:
        works = list(pool.map(lambda name: subprocess.run([amy, "ir", compare.root / name], capture_output=True).returncode == 0, tried))

    listed = programs_listed()
    say(f"  counts {len(listed)} benchmarks")
    os.environ["LD_PRELOAD"] = "/usr/local/lib/same.so"
    basics = compare.out / "basics"
    built = subprocess.run([amy, "build", compare.root / BASICS, "-o", basics], capture_output=True).returncode == 0
    names = [name for name in compare.run(basics, "--names").decode().splitlines() if not name.startswith(TIMED)] if built else []
    say(f"  and {len(names)} single operations")
    # The longest first, so that none is left at the end that all others wait for.
    with ThreadPoolExecutor() as pool:
        compiled = [pool.submit(count_run, path.replace("/", "-"), amy, "ir", compare.root / path) for path in COMPILED.values()]
        counted = [pool.submit(instructions.count, amy, "now", number, *program[1:]) for number, program in enumerate(listed)]
        singles = [pool.submit(count_run, f"basics-{number}", basics, "--once", name) for number, name in enumerate(names)]
    compiled, counted, singles = ([one.result() for one in all_] for all_ in (compiled, counted, singles))
    say("  measures the time and memory")
    programs = {}
    for number, ((title, path, arguments), counts) in enumerate(zip(listed, counted)):
        given = [Path(part).read_bytes() if isinstance(part, Path) else part for part in arguments]
        programs[title] = {"source": sha(path.read_bytes(), *given)}
        if counts:
            program = compare.out / f"counted-now-{number}"
            ms, kb = run_alone([program, *arguments])
            programs[title] |= {"prints": sha(counts[1]), "instructions": counts[0], "cycles": sum(counts[2].values()),
                                "memory": kb, "ms": ms, "size": program.stat().st_size}
    for (title, path), counts in zip(COMPILED.items(), compiled):
        path = compare.root / path
        programs[title] = {"source": sha(*(file.read_bytes() for file in sorted(path.parent.rglob("*.amy"))))}
        if counts:
            ms, kb = run_alone([amy, "ir", path])
            programs[title] |= {"instructions": counts[0], "cycles": counts[1], "memory": kb, "ms": ms, "size": amy.stat().st_size}
    for number, name in enumerate(names):
        programs[name] = {"source": sha((compare.root / BASICS).read_bytes())}
        if singles[number]:
            programs[name] |= {"instructions": singles[number][0], "cycles": singles[number][1], "memory": 0, "ms": 0, "size": 0}
    print(json.dumps({"system": f"{platform.system()} {arch}", "clang": compare.run("clang", "--version").decode().splitlines()[0],
                      "smoke": {"tried": len(tried), "failed": [name for name, fine in zip(tried, works) if not fine]}, "programs": programs}))


def count_run(name, *command):
    """The instructions and cycles of a program, or None if it failed."""
    listed = compare.out / f"run-{name}"
    if subprocess.run(["valgrind", "--tool=cachegrind", *instructions.CACHES, f"--cachegrind-out-file={listed}", *map(str, command)], capture_output=True).returncode:
        return None
    text = listed.read_text(errors="replace")
    events, total = (next(line for line in text.splitlines() if line.startswith(start)).split()[1:] for start in ("events:", "summary:"))
    costs = dict(zip(events, map(int, total)))
    return costs["Ir"], sum(instructions.CYCLES.get(event, 0) * count for event, count in costs.items())


# ---- outside of it ----

def pack(path, commit=None):
    """Puts all files of a commit into an archive, or those that are here now."""
    if commit:
        path.write_bytes(compare.run("git", "archive", commit))
        return
    with tarfile.open(path, "w") as archive:
        for name in compare.git("ls-files", "-co", "--exclude-standard").splitlines():
            if (compare.root / name).is_file():
                archive.add(compare.root / name, name)


def take(commit):
    """What a commit costs, or what is here now if that is None."""
    kept = folder / arch / f"{commit}.json" if commit else compare.root / "target/snapshots/now.json"
    if commit and kept.exists():
        return json.loads(kept.read_text())
    print(f"{commit or 'what is here now'}:", file=sys.stderr)
    docker = shutil.which("docker") or sys.exit("this needs Docker, or something that has its command, such as OrbStack")
    container = compare.root / "benchmarks/container"
    subprocess.run([docker, "build", "-q", "-t", IMAGE, container], check=True, stdout=subprocess.DEVNULL)
    with tempfile.TemporaryDirectory() as given:
        # The programs are always those of this folder, so that both compilers get the same.
        pack(Path(given, "programs.tar"))
        pack(Path(given, "compiler.tar"), commit)
        said = subprocess.run([docker, "run", "--rm", "-v", f"{given}:/given:ro", "-v", f"{IMAGE}:/amy/target", "-e", "CARGO_HOME=/amy/target/cargo-home", IMAGE,
                               "sh", "-c", "tar -xf /given/programs.tar && exec python3 benchmarks/snapshot.py --inside"], stdout=subprocess.PIPE)
    if said.returncode:
        sys.exit(f"{commit or 'what is here now'} could not be measured")
    title, when = (compare.git("show", "-s", f"--format={what}", commit or "HEAD") for what in ("%s", "%cI"))
    snapshot = {"commit": commit or "now", "title": title if commit else "What is not committed", "date": when if commit else datetime.now(timezone.utc).isoformat(timespec="seconds"), "container": sha((container / "Dockerfile").read_bytes()), **json.loads(said.stdout)}
    kept.parent.mkdir(parents=True, exist_ok=True)
    kept.write_text(json.dumps(snapshot, indent=1) + "\n")
    return snapshot


def changed(what, old, new):
    """-1 if it got better, 1 if it got worse, else 0."""
    *_, share, least = JUDGED[what]
    old, new = old[what], new[what]
    return 0 if abs(new - old) < max(old * share, least) else 1 if new > old else -1


def show(before, after):
    """Prints the comparison, and returns how to end."""
    if before["container"] != after["container"] or before["system"] != after["system"]:
        sys.exit("these were measured in different containers. Delete the older one and take it again")
    broken = [f"`{name}` does not compile any more" for name in after["smoke"]["failed"] if name not in before["smoke"]["failed"]]
    rows, worse, better, same, left = [], 0, 0, 0, []
    for title, new in after["programs"].items():
        old = before["programs"].get(title)
        if not old or old["source"] != new["source"] or "cycles" not in old:
            left.append(title)
        elif "cycles" not in new:
            broken.append(f"{title}: does not compile any more")
        else:
            if old.get("prints") != new.get("prints"):
                broken.append(f"{title}: prints something else")
            ways = [changed(what, old, new) for what in JUDGED]
            worse, better = worse + (1 in ways), better + (-1 in ways)
            if not any(ways):
                same += 1
                continue
            cells = [f"{old[what] / unit:,.1f} → {new[what] / unit:,.1f} {name} ({new[what] / old[what] - 1:+.1%})" if way else f"{new[what] / unit:,.1f} {name}" if new[what] else "" for way, (what, (_, unit, name, *_)) in zip(ways, JUDGED.items())]
            cells.append(f"{old['ms']:.1f} → {new['ms']:.1f} ms" if new["ms"] else "")
            rows.append((-abs(new["cycles"] / old["cycles"] - 1), f"| {title} | {' | '.join(cells)} |"))
    print(f"## `{before['commit']}` → `{after['commit']}`\n")
    print(f"{worse} of {len(rows) + same} programs and single operations got worse in something, {better} better, {same} stayed the same. {after['smoke']['tried'] - len(after['smoke']['failed'])} programs compile on Linux, and {len(broken) or 'none'} broke.")
    print(*[f"\n**Broken:** {what}" for what in broken], sep="")
    if rows:
        print(f"\n| | {' | '.join(title for title, *_ in JUDGED.values())} | Time, not judged |\n| --- |{' ---: |' * (len(JUDGED) + 1)}")
        print(*[row for _, row in sorted(rows)], sep="\n")
    if left:
        print(f"\nLeft out, since the program itself is another one now: {', '.join(left)}")
    return 1 if broken else 30 if worse else 0


def page(more=()):
    """Writes the page with all snapshots into `target/page`, for any web server. The page is a program in Amy, and gets them as JSON. Those of
    other processors are left out, since their instructions are others."""
    kept = {one["commit"]: one for one in [*(json.loads(path.read_text()) for path in (folder / arch).glob("*.json")), *more]}
    costs = ("cycles", "instructions", "memory", "size", "ms")
    data = [{**{name: one[name] for name in ("commit", "title", "date", "system")}, "tried": one["smoke"]["tried"], "failed": one["smoke"]["failed"],
             "programs": [{"name": title.replace("`", ""), "source": cost["source"], **{name: cost[name] for name in costs}} for title, cost in one["programs"].items() if "cycles" in cost]}
            for one in sorted(kept.values(), key=lambda one: datetime.fromisoformat(one["date"]))]
    to, source = compare.root / "target/page", compare.root / "benchmarks/page"
    built = subprocess.run([compare.build_now(), "build", "--wasm", source / "main.amy", "-o", to])
    if built.returncode:
        sys.exit(built.returncode)
    shutil.copy(source / "index.html", to)
    # The other languages were measured on a Mac, by hand: `run.sh` made this page.
    shutil.copy(compare.root / "benchmarks/report.html", to / "languages.html")
    (to / "snapshots.json").write_text(json.dumps(data, separators=(",", ":")))
    print(f"\n{to}", file=sys.stderr)


def give(*given):
    """Prints for `benchmarks/quick` where the two compilers are and what to run with them. A version is a commit, or a compiler itself."""
    compare.out.mkdir(parents=True, exist_ok=True)
    versions = [one for one in given if one != "--compiler"]
    files = [Path(one).resolve() for one in versions if Path(one).is_file()]
    # The compiler itself can only be measured if it was built as everybody gets it.
    whole = "--compiler" in given or len(files) == 2
    profile = "release" if whole else "fast"
    take = lambda version: Path(version).resolve() if Path(version).is_file() else compare.build_before(compare.git("rev-parse", "--short", f"{version}^{{commit}}"), profile)
    before = take(versions[0] if versions else compare.versions(None)[0])
    after = take(versions[1]) if versions[1:] else compare.build_now(profile)
    compiled = [(title, compare.root / path, []) for title, path in COMPILED.items()] if whole else []
    said = lambda listed: [{"title": title, "source": str(source), "arguments": [str(one) for one in arguments]} for title, source, arguments in listed]
    print(json.dumps({"before": str(before), "after": str(after), "root": str(compare.root), "programs": said(programs_listed()), "compiled": said(compiled)}))


def main():
    if sys.argv[1:2] == ["--give"]:
        return give(*sys.argv[2:])
    given = [argument for argument in sys.argv[1:] if argument != "--page"]
    if given == ["--inside"]:
        return measure()
    if sys.argv[1:] == ["--page"]:
        return page()
    if not given:
        compare.run("git", "fetch", "--quiet", "origin", "main")
    short = lambda commit: compare.git("rev-parse", "--short=7", f"{commit}^{{commit}}")
    before = take(short(given[0] if given else "origin/main"))
    dirty = compare.git("status", "--porcelain", "--", *compare.COMPILER)
    after = take(short(given[1]) if given[1:] else None if dirty else short("HEAD"))
    code = show(before, after)
    if "--page" in sys.argv:
        page([before, after])
    return code


if __name__ == "__main__":
    sys.exit(main())
