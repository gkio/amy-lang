"""Turns hyperfine 2 results into a Markdown table."""
import json
import statistics
import sys
from pathlib import Path

print("| Benchmark | Language | Median | Fastest | CPU cycles | Peak memory |")
print("| --- | --- | ---: | ---: | ---: | ---: |")
for path in map(Path, sys.argv[1:]):
    for result in json.loads(path.read_text())["results"]:
        def values(key):
            return [run[key]["value"] for run in result["measurements"]]

        times = [seconds * 1000 for seconds in values("time_wall_clock")]
        print(
            f"| {path.stem} | {result['name']} | {statistics.median(times):.1f} ms | {min(times):.1f} ms"
            f" | {min(values('cpu_cycles')) / 1e6:.0f} M | {max(values('memory_peak_resident')) / 2**20:.1f} MiB |"
        )
