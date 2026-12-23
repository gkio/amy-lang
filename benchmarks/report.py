"""Prints a hyperfine 2 JSON file as one line per command: median, spread and peak memory."""
import json
import statistics
import sys

for path in sys.argv[1:]:
    for result in json.load(open(path))["results"]:
        runs = result["measurements"]
        of = lambda key: [run[key]["value"] for run in runs]
        times = [t * 1000 for t in of("time_wall_clock")]
        print(f"{result['command'].split('/')[-1]:16} {statistics.median(times):8.1f} ms"
              f"  ({min(times):.1f} to {max(times):.1f}, {len(runs)} runs)"
              f"  {max(of('memory_peak_resident')) / 2**20:7.1f} MiB"
              f"  {statistics.median(of('instructions')) / 1e6:9.0f} M instructions")
