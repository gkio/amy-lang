"""Checks the same finite models with `amy tla`, with TLA-ts, and with TLC on a specification written by hand.

    python3 run.py --amy AMY --tlc tla2tools.jar --tla-ts node_modules/tla/dist/cli.js [--java java] [--node node] [--rounds 5]

All three have to find the same number of different states and the same depth. The tools take turns, so that a busy computer is
unfair to none of them. Of each number, the table has the median. "start" is the same model, stopped after its first state."""
import argparse, os, re, shutil, statistics, subprocess, tempfile, time

HERE = os.path.dirname(os.path.abspath(__file__))
MODELS = ["queue", "clients"]


def run(command, folder):
    """Seconds, seconds of processors, peak memory in MB, output."""
    with tempfile.TemporaryFile() as output:
        start = time.perf_counter()
        process = subprocess.Popen(command, cwd=folder, stdout=output, stderr=subprocess.STDOUT)
        _, _, usage = os.wait4(process.pid, 0)
        seconds = time.perf_counter() - start
        output.seek(0)
        return seconds, usage.ru_utime + usage.ru_stime, usage.ru_maxrss / 1024, output.read().decode()


def states(text):
    """Different states and depth, as TLC, TLA-ts or `amy tla` print them."""
    found = re.search(r"searched +(\d+) states, \d+ generated, (\d+) deep", text)
    if found:
        return found.groups()
    distinct = re.findall(r"([\d,]+) distinct states found", text)
    depth = re.findall(r"depth of the complete state graph search is (\d+)", text)
    return (distinct[-1].replace(",", ""), depth[-1]) if distinct and depth else None


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--amy", required=True)
    parser.add_argument("--tlc", required=True)
    parser.add_argument("--tla-ts", required=True)
    parser.add_argument("--java", default="java")
    parser.add_argument("--node", default="node")
    parser.add_argument("--rounds", type=int, default=5)
    args = parser.parse_args()
    os.environ.update(AMY_TLC=os.path.abspath(args.tlc), AMY_JAVA=args.java)
    tlc = [args.java, "-XX:+UseSerialGC", "-Djava.io.tmpdir=.", "-cp", os.path.abspath(args.tlc), "tlc2.TLC", "-workers", "1", "-metadir", "states"]
    ts = [args.node, os.path.abspath(args.tla_ts), "-workers", "1", "-noTE", "-deadlock"]
    folder = tempfile.mkdtemp()
    for name in os.listdir(HERE):
        shutil.copy(os.path.join(HERE, name), folder)
    for name in MODELS:
        # Stops TLC and TLA-ts in the first state.
        with open(f"{folder}/{name}_start.cfg", "w") as config:
            config.write("INIT Init\nNEXT Next\nINVARIANT Never\n")
        text = open(f"{folder}/{name}.tla").read()
        open(f"{folder}/{name}_start.tla", "w").write(text.replace(f"MODULE {name}", f"MODULE {name}_start").replace("\n====", "\nNever == FALSE\n===="))
        text = open(f"{folder}/{name}.tla.ts").read()
        open(f"{folder}/{name}_start.tla.ts", "w").write(text + "\nexport const never = () => false;\n")
    results = {}
    for _ in range(args.rounds):
        for name in MODELS:
            for tool, what, command in [
                ("amy tla", "translate", [args.amy, "tla", "export", f"{name}.tla.amy", "out"]),
                ("amy tla", "start", [args.amy, "tla", "--states", "1", f"{name}.tla.amy"]),
                ("amy tla", "all", [args.amy, "tla", f"{name}.tla.amy"]),
                ("TLA-ts", "start", [*ts, f"{name}_start.tla.ts"]),
                ("TLA-ts", "all", [*ts, f"{name}.tla.ts"]),
                ("TLC, by hand", "start", [*tlc, f"{name}_start"]),
                ("TLC, by hand", "all", [*tlc, name]),
            ]:
                seconds, cpu, memory, text = run(command, folder)
                results.setdefault((name, tool, what), []).append((seconds, cpu, memory))
                if what == "all":
                    found = states(text)
                    assert found and results.setdefault((name, "states"), found) == found, (name, tool, text[-2000:])
    shutil.rmtree(folder)
    print("| Model | | Translating | First state | Searching | States each second | All, processor time | Peak memory |")
    print("| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: |")
    for name in MODELS:
        count, depth = results[name, "states"]
        for tool in ["amy tla", "TLA-ts", "TLC, by hand"]:
            def median(what, i):
                return statistics.median(one[i] for one in results[name, tool, what])
            searching = median("all", 0) - median("start", 0)
            translating = f"{median('translate', 0) * 1000:.0f} ms" if tool == "amy tla" else ""
            print(f"| {name}: {int(count):,} states, {depth} deep | {tool} | {translating} | {median('start', 0):.2f} s | {searching:.2f} s "
                  f"| {int(count) / searching:,.0f} | {median('all', 1):.1f} s | {median('all', 2):.0f} MB |")


main()
