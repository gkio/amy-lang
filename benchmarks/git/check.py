"""Compares amygit with git on random repositories.

    python3 check.py AMYGIT [SECONDS] [SEED]

Each round makes a repository in a new folder, changes it at random, and asks both. amygit runs with AMYGIT_STRICT=1, so
that a question it hands over is counted and not taken for an answer. All is gone at the end.
"""
import os, random, shutil, subprocess, sys, tempfile, time

amygit = os.path.abspath(sys.argv[1])
seconds = float(sys.argv[2]) if len(sys.argv) > 2 else 45
seed = int(sys.argv[3]) if len(sys.argv) > 3 else random.randrange(1 << 30)
home = tempfile.mkdtemp(prefix="amygit-check-")
env = {"PATH": os.environ["PATH"], "HOME": home, "LANG": "C", "GIT_OPTIONAL_LOCKS": "0"}
with open(f"{home}/.gitconfig", "w") as f:
    f.write("[user]\n\tname = t\n\temail = t@example.invalid\n[init]\n\tdefaultBranch = main\n")
STEMS = ["a", "b", "ab", "a-b", "a.b", "foo", "Foo2", "bar", "x y", "é", 'q"t', "tab\tx", "build", "out", "keep", "#n", "!m", "[z]", "a\\b", "z0"]
ENDS = ["", "", ".o", ".c", ".log", ".txt"]
RULES = ["*.o", "*.log", "!keep.log", "build/", "/out", "out/", "foo/bar", "/a/", "**/b", "a/**", "a/**/b", "*b*", "?", "[ab]", "[!a]*", "[[:digit:]]*", "\\#n",
         "\\!m", "!*.c", "x\\ y", "x y  ", "foo", "!foo", "/*", "!/a", "!/foo", "*/ab", "a-*", "F*", "[a-c].c", "**/foo/**", "é", "*.t?t", "!build/", "\\[z\\]", "a/*", "!a/b"]


def git(*words, cwd, check=True, input=None, more={}):
    return subprocess.run(["git", *words], cwd=cwd, env={**env, **more}, check=check, input=input, stdout=subprocess.PIPE, stderr=subprocess.PIPE).stdout


def name(r): return r.choice(STEMS) + r.choice(ENDS)


def folders(root):
    return [d for d, _, _ in os.walk(root) if "/.git" not in d]


def files(root):
    return [f"{d}/{f}" for d, _, fs in os.walk(root) if "/.git" not in d for f in fs]


def grow(r, root, count):
    """Adds files, links and folders at random places."""
    for _ in range(count):
        path = f"{r.choice(folders(root))}/{name(r)}"
        if os.path.lexists(path): continue
        kind = r.random()
        if kind < 0.35: os.mkdir(path)
        elif kind < 0.42: os.symlink(r.choice(["a", "nowhere", "..", "b/c"]), path)
        elif kind < 0.5 and not os.path.lexists(f"{os.path.dirname(path)}/.gitignore"):
            with open(f"{os.path.dirname(path)}/.gitignore", "w") as f:
                f.write("".join(r.choice(RULES) + r.choice(["\n", "\n", "\r\n"]) for _ in range(r.randrange(1, 5))) + r.choice(["", "*.x"]))
        else:
            with open(path, "w") as f: f.write(r.choice(["", "x", "y", "hello\n", "line\r\n", "z" * r.randrange(3000)]))


def change(r, root):
    for path in files(root):
        what = r.random()
        if what < 0.06: os.unlink(path)
        elif os.path.islink(path): continue
        elif what < 0.12:
            with open(path, "a") as f: f.write("more")
        elif what < 0.18:
            with open(path) as f: text = f.read()
            with open(path, "w") as f: f.write(text[::-1])
        elif what < 0.21: os.chmod(path, 0o755)
        elif what < 0.24: os.utime(path, (1, 1))
        elif what < 0.26:
            os.unlink(path)
            os.symlink("a", path)
        elif what < 0.28:
            os.unlink(path)
            os.mkdir(path)
            with open(f"{path}/in", "w") as f: f.write("x")
    for path in folders(root)[1:]:
        if r.random() < 0.05 and os.path.isdir(path): shutil.rmtree(path)
        elif r.random() < 0.03 and os.path.isdir(path):
            shutil.rmtree(path)
            r.choice([lambda: os.symlink(".", path), lambda: open(path, "w").close()])()


def ask(root, words, cwd):
    ours = subprocess.run([amygit, *words], cwd=cwd, env={**env, "AMYGIT_STRICT": "1"}, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
    if ours.returncode == 3: return ours.stderr.decode().strip()
    theirs = subprocess.run(["git", *words], cwd=cwd, env=env, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
    if ours.returncode == theirs.returncode and ours.stdout == theirs.stdout: return ""
    print(f"DIFFERENT: seed {seed}, {' '.join(words)} in {cwd}\n--- git ({theirs.returncode})\n{theirs.stdout.decode()}--- amygit ({ours.returncode})\n"
          f"{ours.stdout.decode()}{ours.stderr.decode()}")
    return None


def history(r, root):
    """Commits with up to four parents, dates that repeat or go back, and odd messages, in packs, loose, and with or without a commit-graph."""
    tree = git("mktree", cwd=root, input=b"").decode().strip()
    made = []
    for i in range(r.randrange(1, 60)):
        parents = r.sample(made[-6:], min(len(made), r.choice([0, 1, 1, 1, 1, 1, 2, 2, 4]))) if made else []
        date = f"{1700000000 + r.choice([i, i, i // 5, -i]) * 60} +0200"
        message = r.choice(["one", "two\nlines", "\n\n  late \n\nbody", "", "é ü", "tab\tin", "a\n \nb", "x" * 300, " \r\nz"])
        words = ["commit-tree", tree, *[w for p in parents for w in ("-p", p)]]
        made.append(git(*words, cwd=root, input=message.encode(), more={"GIT_AUTHOR_DATE": date, "GIT_COMMITTER_DATE": date}).decode().strip())
        if r.random() < 0.04: git("update-ref", f"refs/heads/b{i}", made[-1], cwd=root); git("repack", "-dq", cwd=root)
        if r.random() < 0.02: git("update-ref", f"refs/heads/b{i}", made[-1], cwd=root); git("commit-graph", "write", "--reachable", cwd=root)
    git("update-ref", "refs/heads/main", made[-1], cwd=root)
    if r.random() < 0.3: git("gc", "-q", cwd=root)


LOGS = [["log", "--oneline"], ["rev-list", "HEAD"], ["rev-list", "--count", "HEAD"], ["log", "--oneline", "-n", "3"], ["rev-list", "-n", "4", "main"]]
WAYS = [["status", "--porcelain"], ["status", "--porcelain", "-uall"], ["status", "--porcelain", "-uno"], ["status", "-z"], ["status", "-s"], ["status"], ["status", "-uno"]]
end = time.time() + seconds
rounds = same = 0
handed = {}
failed = False
try:
    while time.time() < end and not failed:
        r = random.Random(seed * 100003 + rounds)
        root = f"{home}/r{rounds}"
        os.mkdir(root)
        git("init", "-q", cwd=root)
        grow(r, root, r.randrange(2, 60))
        if r.random() < 0.9:
            git("add", "-A", *(["-f"] if r.random() < 0.3 else []), cwd=root)
            if r.random() < 0.9: git("commit", "-qm", "one", "--allow-empty", cwd=root)
            if r.random() < 0.4 and git("branch", cwd=root):
                git("update-ref", "refs/remotes/origin/main", "HEAD", cwd=root)
                for key, value in ("remote.origin.fetch", "+refs/heads/*:refs/remotes/origin/*"), ("branch.main.remote", "origin"), ("branch.main.merge", "refs/heads/main"):
                    git("config", key, value, cwd=root)
        if r.random() < 0.3: git("config", "color.status", r.choice(["always", "never"]), cwd=root)
        if r.random() < 0.1: git("config", "core.quotepath", "false", cwd=root)
        if r.random() < 0.2:
            # Starts at the worktree, wherever git runs.
            git("config", "core.excludesfile", ".git/own", cwd=root)
            with open(f"{root}/.git/own", "w") as f: f.write(r.choice(RULES))
        if r.random() < 0.3: git("gc", "-q", cwd=root)
        for _ in range(r.randrange(1, 4)):
            change(r, root)
            grow(r, root, r.randrange(0, 15))
            if r.random() < 0.4:
                some = [f for f in files(root) if r.random() < 0.3]
                if some: git("add", "-f", "--", *some, cwd=root, check=False)
            if r.random() < 0.2: git("rm", "-rq", "--cached", "--ignore-unmatch", name(r), cwd=root, check=False)
            for words in WAYS:
                result = ask(root, words, r.choice(folders(root)) if "--porcelain" not in words and "-z" not in words else root)
                if result is None: failed = True; break
                if result: handed[result] = handed.get(result, 0) + 1
                else: same += 1
            if failed: break
        if not failed and rounds % 3 == 0:
            history(r, root)
            for words in LOGS:
                result = ask(root, words, root)
                if result is None: failed = True; break
                if result: handed[result] = handed.get(result, 0) + 1
                else: same += 1
        if not failed: shutil.rmtree(root)
        rounds += 1
finally:
    if not failed: shutil.rmtree(home)
print(f"seed {seed}: {rounds} repositories, {same} answers the same, handed over: {handed or 'none'}")
sys.exit(1 if failed else 0)
