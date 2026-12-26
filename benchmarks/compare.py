#!/usr/bin/env python3
"""Says how much faster or slower a change made Amy: `benchmarks/compare.py [BEFORE]` writes `benchmarks/COMPARE.md`.

BEFORE is a commit. Without it, changes that are not committed are compared with the last commit. If there are none, the
last commit that changed the compiler is compared with the one before it.

First, the machine code of all programs in `benchmarks`, `apps` and `examples` is compared, which runs none of them. Then `amy profile compare`
says of each benchmark whose code changed whether it is faster, and why. It is the only one that judges.

Needs hyperfine 2 for the page and the other languages, which are Bun, Rust, Blood, Go and Zig if they are there. A compiler that is not in the path, like that
of Blood, can be unpacked into `target/blood`. `RUNS` says how often each version of Amy runs."""
import json
import math
import os
import re
import shlex
import shutil
import statistics
import subprocess
import sys
import tempfile
from concurrent.futures import ThreadPoolExecutor
from datetime import date
from pathlib import Path

import pictures

RUNS = int(os.environ.get("RUNS", "15"))
# Other languages are much slower than a change of Amy is large, so a few runs are enough.
OTHER_RUNS = 3
# The least that is called a change of all programs together.
THRESHOLD = 0.005
# How to ask for the version of the other languages.
LANGUAGES = {"bun": "bun --version", "rust": "rustc --version", "blood": "blood --version", "go": "go version", "zig": "zig version"}
# How to build a compiler that makes the same programs, but is itself built in 11 instead of 94 seconds of processor time after a change of
# one line. Not for measuring the compiler. Given like this, since earlier versions do not know this profile.
FAST = [part for setting in ('inherits="release"', "lto=false", "codegen-units=256", "opt-level=1", "incremental=true") for part in ("--config", f"profile.fast.{setting}")]
COMPILER = ["crates", "std", "Cargo.toml", "Cargo.lock", ":!crates/*/tests/*"]
root = Path(__file__).resolve().parents[1]
out = root / "target/compare"
os.environ["PATH"] += f"{os.pathsep}{root / 'target/blood'}"


def run(*command, **options):
    return subprocess.run(command, check=True, capture_output=True, **{"cwd": root, **options}).stdout


def git(*command):
    return run("git", *command).decode().strip()


def versions(given):
    """The commit to compare with, and how to call what is there now."""
    changed = git("status", "--porcelain", "--", *COMPILER)
    before = given or ("HEAD" if changed else git("rev-list", "-1", "HEAD", "--", *COMPILER) + "~1")
    now = f"<code>{git('rev-parse', '--short', 'HEAD')}</code>" + (" with changes that are not committed" if changed else "")
    return git("rev-parse", "--short", f"{before}^{{commit}}"), now


def build_now(profile="release"):
    run("cargo", "build", "--profile", profile, *(FAST if profile == "fast" else []), "--quiet")
    return root / f"target/{profile}/amy"


def build_before(commit, profile="release"):
    """Builds an earlier compiler once and keeps it."""
    compiler = out / "compilers" / (commit if profile == "release" else f"{commit}-{profile}")
    if not compiler.exists():
        # Not inside this folder, where cargo would take it for a part of this workspace.
        with tempfile.TemporaryDirectory() as source:
            # `-m` makes the files new. With the time of the commit, cargo would take them for those of an earlier build.
            run("tar", "-x", "-m", "-C", source, input=run("git", "archive", commit))
            run("cargo", "build", "--profile", profile, *(FAST if profile == "fast" else []), "--quiet", "--locked", "--target-dir", out / "cargo", cwd=source)
        compiler.parent.mkdir(exist_ok=True)
        shutil.copy(out / f"cargo/{profile}/amy", compiler)
    return compiler


def version(language):
    return re.search(r"[0-9.]+[0-9]", run(*LANGUAGES[language].split()).decode())[0]


def build_other(language, source, program):
    """Builds a program in another language, unless it is there and its source did not change since."""
    if program.exists() and program.stat().st_mtime > source.stat().st_mtime:
        return
    if language == "rust":
        run("rustc", "-C", "opt-level=3", "-C", "panic=abort", "-o", program, source)
    elif language == "go":
        run("go", "build", "-o", program, source)
    elif language == "zig":
        run("zig", "build-exe", "-O", "ReleaseFast", f"-femit-bin={program}", source)
    elif language == "blood":
        with tempfile.TemporaryDirectory() as project:
            shutil.copy(source, project)
            Path(project, "package.blood").write_text(f'Package {{ name: "{source.stem}", src: ".", entry: "{source.stem}.main" }}\n')
            # `--lto thin` makes it faster. The cache would otherwise go into the home folder.
            run("blood", "build", "--lto", "thin", "-o", program, cwd=project, env={**os.environ, "HOME": project})


def ask(amy, before, source, runs, arguments=()):
    """What `amy profile compare` says of a program that two compilers built."""
    # 30 is that it got slower.
    said = subprocess.run([amy, "profile", "compare", source, "--before", before, "--runs", str(runs), "--", *arguments], capture_output=True, cwd=root)
    return json.loads(said.stdout) if said.returncode in (0, 20, 30) else sys.exit(f"{source}: {said.stdout.decode()}{said.stderr.decode()}")


def sources():
    """All programs whose code is compared, by a short name."""
    found = [path for folder in ("benchmarks", "apps", "examples", "crates/amy_cli/tests/profile") for path in sorted((root / folder).rglob("*.amy"))]
    return {str(path.relative_to(root)): path for path in found if not path.name.endswith(".test.amy") and "node_modules" not in path.parts}


def calls_of(change):
    """How a function changed, in a few words."""
    old, new = change["machine_instructions"]
    size = "new" if old is None else "gone" if new is None else f"{new - old:+} instructions" if new != old else "other instructions"
    # More memory, copies or checks matter more than calls of helpers.
    first = ("malloc", "realloc", "free", "memcpy", "memmove", "copyText", "outside")
    calls = sorted(change["calls"].items(), key=lambda call: (call[0] not in first, -abs(call[1][1] - call[1][0])))
    return f"`{change['function']}` " + ", ".join([size, *(f"`{name}` {a} → {b}" for name, (a, b) in calls[:2])])


def code_rows(answers):
    """Of the programs whose machine code changed: those that changed the most come first."""
    changed = [(name, said["code"]) for name, said in answers.items() if said["status"] == "ok" and said["cause"]["what"] not in ("same-code", "layout")]
    return sorted(changed, key=lambda row: -abs(row[1]["machine_instructions"][1] / row[1]["machine_instructions"][0] - 1))


def build(name, now):
    """The commands that run one program in each language, after checking that all print the same."""
    source = root / f"benchmarks/{name}/{name}"
    others = [language for language, ask in LANGUAGES.items() if shutil.which(ask.split()[0])]
    built = {"amy": out / "amy" / name} | {language: out / f"{language}-{version(language)}" / name for language in others if language != "bun"}
    for program in built.values():
        program.parent.mkdir(exist_ok=True)
    run(now, "build", f"{source}.amy", "-o", built["amy"])
    for language in others:
        if language != "bun":
            build_other(language, source.with_suffix(".rs" if language == "rust" else f".{language}"), built[language])
    commands = {who: [str(built[who])] if who in built else ["bun", f"{source}.js"] for who in ("amy", *others)}
    commands = {who: [*command, *arguments(name)] for who, command in commands.items()}
    if len({run(*command) for command in commands.values()}) > 1:
        sys.exit(f"{name}: the programs print different things")
    return commands


def arguments(name):
    """What a benchmark reads, which is made once."""
    make = root / f"benchmarks/{name}/input.py"
    if not make.exists():
        return []
    text = out / f"{name}.txt"
    if not text.exists():
        text.write_bytes(run(sys.executable, make))
    return [str(text)]


def measure(programs):
    """The times of all programs in milliseconds, for comparing languages.

    Every round runs each program once. When the computer is busy for a while, that slows down one run of each program and
    not all runs of one."""
    times = {name: {who: [] for who in commands} for name, commands in programs.items()}
    for turn in range(OTHER_RUNS):
        print(f"\rRound {turn + 1} of {OTHER_RUNS}", end="", flush=True)
        order = [(name, who) for name, commands in programs.items() for who in commands]
        if turn % 2:
            order.reverse()
        with tempfile.NamedTemporaryFile(suffix=".json") as file:
            named = [part for name, who in order for part in ("--command-name", f"{name} {who}", shlex.join(programs[name][who]))]
            run("hyperfine", "--shell=none", "--output", "pipe", "--runs", "1", "--export-json", file.name, *named)
            for result in json.load(file)["results"]:
                name, who = result["name"].split()
                times[name][who].append(result["measurements"][0]["time_wall_clock"]["value"] * 1000)
    print()
    return times


def compare(name, times, said):
    """One benchmark: how long it takes before and now, what that means, and why."""
    if said["status"] == "build-failure":
        return None
    usual = {who: statistics.median(runs) for who, runs in times.items()}
    row = {"title": pictures.BENCHMARKS[name], "ratio": 1, "interval": (1, 1), "verdict": "same", "cause": said["cause"], "said": said}
    metrics = {metric["metric"]: metric for metric in said.get("metrics", [])}
    if said["verdict"] == "not-comparable":
        sys.exit(f"{name}: the programs print different things")
    if (elapsed := metrics.get("elapsed_ms")) is None:
        # The same code takes as long, so nobody measured it twice.
        return row | {"changed": False, "times": usual | {"before": usual["amy"], "now": usual["amy"]}}
    ratio = 1 + elapsed["change"]
    words = {"improved": f"{1 / ratio:.2f}× faster", "regressed": f"{ratio:.2f}× slower", "unchanged": "same"}
    row |= {"verdict": words.get(said["verdict"], "no clear change"), "times": usual | {"before": elapsed["a"], "now": elapsed["b"]}}
    # Code that only moved is no change.
    if said["cause"]["what"] != "layout":
        row |= {"ratio": ratio, "interval": tuple(1 + end for end in elapsed["change_95"])}
    return row | {"changed": said["verdict"] in ("improved", "regressed")}


def why(row):
    """The cause in a few words, with the function that it is in."""
    cause = row["cause"]
    names = [name for function in cause.get("functions", [])[:1] for name in (function["function"], *function["built_in"][:1])]
    words = {"same-code": "same code", "layout": "only moved", "none": "", "undecided": "", "more-work": "more instructions", "less-work": "fewer instructions", "other-instructions": "other instructions", "busy-computer": "busy computer"}
    what = words.get(cause["what"], cause["what"])
    if cause["what"] in ("more-work", "less-work"):
        change = next(metric["change"] for metric in row["said"]["metrics"] if metric["metric"] == "instructions")
        what = f"{abs(change):.1%} {what}"
    return what + (f" in `{'` with `'.join(names)}`" if names and what else "")


def headline(rows):
    """The geometric mean, in which every program counts the same, with what was measured of it. Many small changes make a large one."""
    ratio = statistics.geometric_mean(row["ratio"] for row in rows)
    # The programs are independent of each other, so the mean of all is known better than any one of them.
    margin = math.sqrt(sum((math.log(row["interval"][1] / row["interval"][0]) / 2) ** 2 for row in rows)) / len(rows)
    if abs(math.log(ratio)) <= max(margin, THRESHOLD):
        return "Amy is as fast as before"
    return f"Amy is {1 / ratio:.2f}× faster than before" if ratio < 1 else f"Amy is {ratio:.2f}× slower than before"


def averages(rows):
    """How much longer the other languages take than Amy, also as a geometric mean."""
    return {language: statistics.geometric_mean(row["times"][language] / row["times"]["amy"] for row in rows)
            for language in LANGUAGES if language in rows[0]["times"]}


def listed(words):
    return " and ".join(filter(None, [", ".join(words[:-1]), words[-1]]))


def show(milliseconds):
    return f"{milliseconds:.1f} ms" if milliseconds < 99.95 else f"{milliseconds:.0f} ms"


def processor():
    if sys.platform == "darwin":
        return run("sysctl", "-n", "machdep.cpu.brand_string").decode().strip()
    return next(line.split(":")[1].strip() for line in Path("/proc/cpuinfo").read_text().splitlines() if line.startswith("model name"))


def page(rows, before, now, answers):
    def picture(name, words):
        return f"""<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="../docs/images/{name}-dark.svg">
    <img alt="{words} The table below has the same numbers." src="../docs/images/{name}-light.svg">
  </picture>
</p>"""

    others = averages(rows)
    names = [language.title() for language in others]
    ratios = listed([f"{name} {ratio:.2f}" for name, ratio in zip(names, others.values())])
    versioned = [f"{language.title()} {version(language)}" for language in others]
    table = "\n".join(f"| {row['title']} | " + " | ".join(show(row["times"][who]) for who in ("before", "now")) + f" | {row['verdict']} | {why(row)} | "
                      + " | ".join(show(row["times"][who]) for who in ("amy", *others)) + " |" for row in rows)
    today = date.today()
    return f"""# {headline(rows)}

{picture("compare", "Bars with the time of each program now and before.")}

<p align="center">
  <i>Shorter is better. {processor()}, {today.day} {today:%B %Y}, {RUNS} runs each, before and now in turns.<br>
  Before is <code>{before}</code>, now is {now}.<br>
  Each run has the code elsewhere in memory, so that code which only moved does not count as a change.</i>
</p>

## Against {listed(names)}

{picture("compare-average", f"Bars with how long each language takes, where Amy is 1: {ratios}.")}

{picture("compare-languages", f"Bars with the time of each program in Amy and in {listed(names)}.")}

<p align="center">
  <i>Shorter is better, and each program has its own scale. This is Amy as <code>amy build</code> makes it.<br>
  {listed(versioned)} ran {OTHER_RUNS} times each.<br>
  The average is a geometric mean of these programs and not a general ranking.
  <a href="../BENCHMARKS.md#rules">Not every language does the same checks.</a></i>
</p>

<details>
<summary>The same numbers as a table</summary>

| | Before | Now | | Why | Amy | {" | ".join(names)} |
| --- | ---: | ---: | --- | --- | ---: |{" ---: |" * len(others)}
{table}

</details>

{details(rows)}
{changes(answers)}"""


def details(rows):
    """Where the time of the programs goes whose code changed."""
    measured = [row for row in rows if "parts" in row["said"]]
    if not measured:
        return ""
    def pair(values, scale=1, digits=1):
        old, new = (f"{value / scale:,.{digits}f}" for value in values)
        return old if old == new else f"{old} → {new}"
    def cells(said):
        yield from (pair(said["parts"][part]) if said["parts"][part] else "" for part in ("start_ms", "own_code_ms", "kernel_ms", "waiting_ms"))
        metrics = {metric["metric"]: (metric["a"], metric["b"]) for metric in said["metrics"]}
        yield from (pair(metrics[name], scale, digits) if name in metrics else "" for name, scale, digits in (("instructions", 1e6, 1), ("cycles", 1e6, 1), ("page_faults", 1, 0)))
        yield pair(metrics["peak_footprint_bytes" if "peak_footprint_bytes" in metrics else "peak_resident_bytes"], 1 << 20) if "peak_resident_bytes" in metrics else ""
        yield from (pair(said["counts"][name], 1, 0) if "counts" in said else "" for name in ("allocations", "copied_bytes"))
    table = "\n".join(f"| {row['title']} | {' | '.join(cells(row['said']))} |" for row in measured)
    return f"""<details>
<summary>Where the time goes</summary>

Start, own code, kernel and waiting add up to the time, in milliseconds. Programs whose code is the same are left out.

| | Start | Own code | Kernel | Waiting | M instructions | M cycles | Page faults | Peak MiB | Allocations | Copied bytes |
| --- |{" ---: |" * 10}
{table}

</details>
"""


def changes(answers):
    """What changed in the machine code of all programs."""
    rows = code_rows(answers)
    table = "\n".join(f"| `{name}` | {code['same']} | {code['larger'] + code['added']} | {code['smaller'] + code['removed']} | {code['rewritten']} | {'; '.join(calls_of(change) for change in code['changed'][:2])} |" for name, code in rows[:20])
    text = f"The machine code of {len(answers) - len(rows)} of {len(answers)} programs is the same as before."
    return f"""<details>
<summary>{text}</summary>

Functions that are the same, larger or new, smaller or gone, and as large but with other instructions. The programs with the largest change
come first.

| | Same | Larger | Smaller | Other | What changed the most |
| --- | ---: | ---: | ---: | ---: | --- |
{table}

</details>
""" if rows else f"{text}\n"


def main():
    before, now = versions(sys.argv[1] if len(sys.argv) > 1 else None)
    out.mkdir(parents=True, exist_ok=True)
    print(f"Building Amy as it is now and as it was in {before}")
    with ThreadPoolExecutor(4) as pool:
        old, amy = [job.result() for job in (pool.submit(build_before, before), pool.submit(build_now))]
    # Nothing runs yet, so all processors can work on it.
    with ThreadPoolExecutor(os.cpu_count()) as pool:
        answers = dict(zip(sources(), pool.map(lambda source: ask(amy, old, source, 0), sources().values())))
        # What neither compiler builds is no program.
        answers = {name: said for name, said in answers.items() if said["status"] == "ok"}
        for name, code in code_rows(answers):
            print(f"{name}: {'; '.join(calls_of(change) for change in code['changed'][:2])}")
        others = shutil.which("hyperfine")
        programs = dict(zip(pictures.BENCHMARKS, pool.map(lambda name: build(name, amy), pictures.BENCHMARKS))) if others else {}
    said = {}
    for name in pictures.BENCHMARKS:
        source = f"benchmarks/{name}/{name}.amy"
        said[name] = answers.get(source, {"status": "build-failure"})
        if said[name]["status"] == "ok" and said[name]["cause"]["what"] not in ("same-code", "layout"):
            print(f"\rComparing {name} with before", end="", flush=True)
            said[name] = ask(amy, old, root / source, RUNS, arguments(name))
    print()
    if not others:
        rows = [row for name in said if (row := compare(name, {"amy": [0]}, said[name]))]
        for row in rows:
            print(f"{row['title']:<26}{row['verdict']}  {why(row)}")
        sys.exit(f"{headline(rows)}. Without hyperfine, nothing is compared with other languages, and benchmarks/COMPARE.md stays as it was")
    times = measure(programs)
    rows = [row for name in programs if (row := compare(name, times[name], said[name]))]
    rows.sort(key=lambda row: row["ratio"])
    pictures.compared(rows, averages(rows), show)
    (root / "benchmarks/COMPARE.md").write_text(page(rows, before, now, answers))
    for row in rows:
        print(f"{row['title']:<26}{show(row['times']['before']):>9} → {show(row['times']['now']):>8}  {row['verdict']}  {why(row)}")
    print("Times as long as Amy: " + ", ".join(f"{language.title()} {ratio:.2f}" for language, ratio in averages(rows).items()))
    print(f"{headline(rows)}: benchmarks/COMPARE.md")


if __name__ == "__main__":
    try:
        main()
    except subprocess.CalledProcessError as error:
        sys.exit(f"{shlex.join(map(str, error.cmd))}\n{error.stderr.decode()}")
