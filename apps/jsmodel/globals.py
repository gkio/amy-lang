"""Writes globals.txt from the npm package `globals` (MIT): globals.py [version]"""
import json, pathlib, sys, tarfile, io, urllib.request

LISTS = """es3 es5 es2015 es2016 es2017 es2018 es2019 es2020 es2021 es2022 es2023 es2024 es2025 es2026 browser worker serviceworker audioWorklet node
nodeBuiltin commonjs shared-node-browser denoBuiltin bunBuiltin vitest jest mocha jasmine jquery""".split()

version = sys.argv[1] if len(sys.argv) > 1 else "latest"
info = json.load(urllib.request.urlopen(f"https://registry.npmjs.org/globals/{version}"))
archive = tarfile.open(fileobj=io.BytesIO(urllib.request.urlopen(info["dist"]["tarball"]).read()))
all = json.load(archive.extractfile("package/globals.json"))
lines = [f"{name}: " + " ".join(word + "*" * all[name][word] for word in sorted(all[name])) for name in LISTS if name in all]
pathlib.Path(__file__).with_name("globals.txt").write_text("\n".join(lines) + "\n")
print(info["version"], len(lines), "lists")
