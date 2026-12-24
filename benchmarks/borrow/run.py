"""A scanner whose tokens borrow their text, against one with offsets and one that copies.

python3 benchmarks/borrow/run.py [amy]: builds the three, alternates them for a minute, prints user time and memory.
"""
import os, statistics, subprocess, sys, tempfile, time

here = os.path.dirname(os.path.abspath(__file__))
amy = sys.argv[1] if len(sys.argv) > 1 else "amy"
names = ["borrowed", "offsets", "copied"]
with tempfile.TemporaryDirectory() as dir:
    for name in names:
        subprocess.run([amy, "build", f"{here}/{name}.amy", "-o", f"{dir}/{name}"], check=True)
    times, memory, outputs = {name: [] for name in names}, dict.fromkeys(names, 0), set()
    end = time.time() + 60
    while time.time() < end:
        names = names[1:] + names[:1]
        for name in names:
            program = subprocess.Popen([f"{dir}/{name}"], stdout=subprocess.PIPE)
            outputs.add(program.stdout.read())
            _, status, usage = os.wait4(program.pid, 0)
            assert status == 0, name
            times[name].append(usage.ru_utime * 1000)
            memory[name] = max(memory[name], usage.ru_maxrss)
    assert len(outputs) == 1, outputs
    for name, t in times.items():
        size = os.path.getsize(f"{dir}/{name}")
        print(f"{name:9} {len(t)} runs, user ms: least {min(t):.0f}, median {statistics.median(t):.0f}, most {max(t):.0f}; {memory[name]} KiB, program {size} bytes")
