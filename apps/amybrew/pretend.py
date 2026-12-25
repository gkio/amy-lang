#!/usr/bin/env python3
"""Stands in for the programs of other package managers, so that `bundle` can be compared with brew without installing anything. Under
the names `code`, `mas`, `npm`, `go`, `cargo`, `uv` and `kubectl-krew` it keeps what it was told to install in a file beside it, and
writes down each command that changes something."""
import json, os, sys

HERE = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
LOG, GOBIN = f"{HERE}/log", f"{HERE}/go"
START = {
    "code": ["golang.go", "Ms-Python.python"], "mas": {"497799835": ["Xcode", "15.4"], "1444383602": ["Good\u200e Notes 5", "5.9"]}, "npm": {"prettier": "3.0.0", "old-tool": "1.0.0", "npm": "10.0.0"},
    "go": {"golang.org/x/tools/gopls": ["golang.org/x/tools/gopls", "v0.15.0"], "example.com/old/cmd/thing": ["example.com/old", "v1.0.0"]},
    "cargo": ["ripgrep v14.1.0", "old-crate v0.1.0", "from-git v0.2.0 (https://github.com/some/tool?branch=main#1a2b3c4d)", "local v0.1.0 (/somewhere/here)"],
    "uv": ["black v24.2.0 [required: >=24]", "ruff v0.4.0", "mkdocs v1.6.0 [with: mkdocs-material, rich>=13, <14]", "fromgit v1.0.0 [required: git+https://github.com/some/thing]", "jupyter v1.0.0 [extras: lab, all]"],
    "krew": {"ctx": "v0.9.5", "ns": "v0.9.5"},
}
NEWEST = {"prettier": "3.0.0", "old-tool": "2.0.0", "golang.org/x/tools/gopls": "v0.15.0", "example.com/old": "v1.2.0", "ripgrep": "14.1.0", "old-crate": "0.2.0", "black": False, "ruff": True, "ctx": "v0.9.5", "ns": "v0.10.0"}


def main():
    me, words = os.path.basename(sys.argv[0]), sys.argv[1:]
    kind = "krew" if me == "kubectl-krew" else me
    # One file for each, as several of them can run at the same time.
    own = f"{HERE}/{kind}.json"
    state = {kind: json.load(open(own)) if os.path.exists(own) else START[kind]}
    mine = state[kind]
    # A name with `broken` in it does not work, and takes all others of the same command with it.
    changes = {"code": words[:1] != ["--list-extensions"], "npm": words[0] in ("install", "uninstall"), "cargo": words[0] in ("install", "uninstall") and words[1:] != ["--list"],
               "uv": words[:2] in (["tool", "install"], ["tool", "uninstall"])}.get(kind, words[0] in ("install", "uninstall", "upgrade", "get"))
    if changes:
        # Brew also gives uv the extras in brackets of what has to go, and uv refuses that.
        if kind == "uv" and words[1] == "uninstall":
            words[2] = words[2].split("[")[0]
        open(LOG, "a").write(" ".join([me, *words]).replace(HERE, "HERE") + "\n")
        if any("broken" in word for word in words):
            sys.exit("cannot install that")
    names = [word for i, word in enumerate(words[1:]) if not word.startswith("-") and not words[i].startswith("--git") and not words[i].startswith("--branch")]
    if kind == "code":
        if not changes:
            print("\n".join(["Some note about an update", *mine]))
        for flag, name in zip(words, words[1:]):
            if flag == "--install-extension" and name.lower() not in [one.lower() for one in mine]:
                mine.append(name)
            if flag == "--uninstall-extension":
                state[kind] = [one for one in mine if one.lower() != name.lower()]
    elif kind == "mas":
        if words[0] == "list":
            print("\n".join(f"{number:>11}  {name}  ({version})" for number, (name, version) in mine.items()))
        elif words[0] == "outdated":
            print("497799835  Xcode  (15.4 -> 16.0)" if mine.get("497799835", ["", ""])[1] == "15.4" else "")
        for number in names if words[0] in ("install", "get", "upgrade") else []:
            # Only `get` works for what was never bought.
            if number == "1" and words[0] == "install":
                sys.exit("never bought")
            mine[number] = [mine.get(number, [f"App {number}"])[0], "16.0"]
        for number in names if words[0] == "uninstall" else []:
            del mine[number]
    elif kind == "npm":
        if words[0] == "list":
            print(json.dumps({"dependencies": {name: {"version": version} for name, version in mine.items()}}))
        elif words[0] == "root":
            print(f"{HERE}/lib/node_modules")
        elif words[0] == "outdated":
            old = {name: {"current": mine[name], "wanted": NEWEST[name], "latest": NEWEST[name], "location": f"{HERE}/lib/node_modules/{name}"} for name in words[words.index("--") + 1:] if NEWEST.get(name, mine[name]) != mine[name]}
            print(json.dumps(old))
            sys.exit(1 if old else 0)
        for name in words[1:] if changes else []:
            if name.startswith("-"):
                continue
            mine.pop(name, None)
            if words[0] == "install":
                mine[name] = NEWEST.get(name, "1.0.0")
    elif kind == "go":
        os.makedirs(GOBIN, exist_ok=True)
        if words[0] == "env":
            print({"GOBIN": "", "GOPATH": HERE + "/gopath"}[words[1]])
        elif words[:2] == ["version", "-m"]:
            for name, (module, version) in mine.items():
                file = f"{HERE}/gopath/bin/{os.path.basename(name)}"
                if os.path.exists(file) and words[2] in (file, os.path.dirname(file)):
                    print(f"{file}: go1.22.0\n\tpath\t{name}\n\tmod\t{module}\t{version}\th1:abc=\n\tbuild\t-compiler=gc")
        elif words[0] == "list":
            print(NEWEST.get(words[-1].split("@")[0], "v1.0.0"))
        elif words[0] == "install":
            name = words[1].split("@")[0]
            module = mine.get(name, [name])[0]
            mine[name] = [module, NEWEST.get(module, "v1.0.0")]
            program(name)
    elif kind == "cargo":
        if words == ["install", "--list"]:
            print("\n".join(f"{line}:\n    {line.split()[0]}" for line in mine))
        elif words[0] == "search":
            print(f'{words[-1]} = "{NEWEST.get(words[-1], "1.0.0")}"    # something')
        for name in names if changes else []:
            source = f" ({words[words.index('--git') + 1]}#9f8e7d6c)" if "--git" in words else ""
            state[kind] = mine = [line for line in mine if line.split()[0] != name] + ([f"{name} v{NEWEST.get(name, '1.0.0')}{source}"] if words[0] == "install" else [])
    elif kind == "uv":
        if words[:2] == ["tool", "list"]:
            print("\n".join(f"{line}\n- {line.split()[0]}" for line in mine))
        elif words[:2] == ["tool", "dir"]:
            print(f"{HERE}/tools")
        elif words[:1] == ["pip"]:
            print("Would install 1 package" if NEWEST.get(words[words.index("--upgrade-package") + 1]) else "Would make no changes", file=sys.stderr)
        elif words[:2] == ["tool", "install"]:
            name = words[2].split(" @ ")[0].split(">")[0]
            others = ", ".join(sorted(word for flag, word in zip(words, words[1:]) if flag == "--with"))
            state[kind] = [line for line in mine if line.split()[0] != name] + [f"{name} v9.0.0" + (f" [with: {others}]" if others else "")]
        elif words[:2] == ["tool", "uninstall"]:
            state[kind] = [line for line in mine if line.split()[0] != words[2].split("[")[0]]
    elif kind == "krew":
        if words[0] == "list":
            print("\n".join(mine))
        elif words[0] == "info":
            print(f"NAME: {words[1]}\nVERSION: {NEWEST.get(words[1], 'v1.0.0')}")
        for name in names if changes else []:
            mine.pop(name, None)
            if words[0] != "uninstall":
                mine[name] = NEWEST.get(name, "v1.0.0")
                receipt(name, mine[name])
    if changes:
        json.dump(state[kind], open(own, "w"), indent=1)


def program(name):
    os.makedirs(f"{HERE}/gopath/bin", exist_ok=True)
    open(f"{HERE}/gopath/bin/{os.path.basename(name)}", "w").write("#!/bin/sh\n")
    os.chmod(f"{HERE}/gopath/bin/{os.path.basename(name)}", 0o755)


def receipt(name, version):
    folder = f"{os.environ['HOME']}/.krew/receipts"
    os.makedirs(folder, exist_ok=True)
    open(f"{folder}/{name}.yaml", "w").write(f"apiVersion: krew.googlecontainertools.github.com/v1alpha2\nkind: Plugin\nspec:\n  homepage: https://example.com\n  version: {version}\nstatus:\n  source:\n    name: default\n")


def set_up(folder):
    """Makes them in a folder, of which `bin` has to come first in the PATH."""
    global HERE
    HERE = folder
    os.makedirs(f"{folder}/bin")
    os.makedirs(f"{folder}/lib/node_modules")
    for name in ("code", "mas", "npm", "go", "cargo", "uv", "kubectl-krew"):
        with open(f"{folder}/bin/{name}", "w") as file:
            file.write(open(__file__).read())
        os.chmod(f"{folder}/bin/{name}", 0o755)
    os.environ["HOME"] = os.path.dirname(folder)
    for name in START["go"]:
        program(name)
    for name, version in START["krew"].items():
        receipt(name, version)


if __name__ == "__main__":
    main()
