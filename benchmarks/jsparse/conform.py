"""Compares the trees of the parser with those that Acorn and TypeScript-ESLint make: conform.py [suite...]
With real programs, it compares them with those of Oxc: conform.py oxc <file or folder...>
Or it damages real programs in many ways, to see that nothing makes the parser crash or use memory that is not its own:
conform.py fuzz <seconds> <file or folder...>
And it chooses the trees for `cargo test`, few that have every kind of node and field: conform.py sample

The suites are test262, jsx and typescript. The trees are those of https://github.com/oxc-project/estree-conformance, which
Oxc uses as well, and the rules for what counts are the same as its own. Everything is downloaded into a cache once, about
3.5 GB. A mismatch that is known is in KNOWN with its reason; any other makes this fail.
"""
import collections
import html
import json
import os
import pathlib
import random
import re
import subprocess
import sys
import tempfile
import time
from concurrent.futures import ProcessPoolExecutor

ROOT = pathlib.Path(__file__).parents[2]
CACHE = pathlib.Path(os.environ.get("JSPARSE_CACHE", pathlib.Path.home() / ".cache/amy-jsparse"))
TREES = CACHE / "estree-conformance/tests"
BATCH = ROOT / "target/bench/jsparse/batch"
SANITIZED = ROOT / "target/bench/jsparse/batch-sanitized"
# With the checks, a function needs up to eight times the stack that it needs otherwise.
CHECKED = ["/bin/sh", "-c", 'ulimit -s "$(ulimit -Hs)" 2>/dev/null; exec "$0" "$1"', SANITIZED]
OXC = ROOT / "target/bench/jsparse/rust-target/release/jsparse-oxc"
SOURCES = {
    "estree-conformance": ("https://github.com/oxc-project/estree-conformance", "72f76c3f58d906eb88ee20fcabe55a3310b014ef", None),
    "test262": ("https://github.com/tc39/test262", "3bdf15a6e251c469fea90cc613486b84272785a7", ["/test/"]),
    "acorn-jsx": ("https://github.com/acornjs/acorn-jsx", "8ed96d6ddec2065204ba07d924bb2e7bca539ea6", None),
    "typescript": ("https://github.com/microsoft/TypeScript", "fa381208a351c8293d38ea796aed80374e92b87a",
                   ["/tsc/testdata/tests/cases/", "/tsc/testdata/baselines/reference/**/*.errors.txt"]),
}
# The codes of errors that no parser finds are listed there.
OXC_CONSTANTS = "https://raw.githubusercontent.com/oxc-project/oxc/92f1781b/tasks/coverage/src/typescript/constants.rs"
SCRIPT, MODULE, EITHER = range(3)
JS, JSX, TS, TSX, DTS = range(5)
# Trees that differ, or that are none here, and why.
ESCAPES = "the expected tree is wrong: TypeScript loses the character behind an escape with braces in a name"
KNOWN = {
    "compiler/extendedUnicodeEscapeSequenceIdentifiers.ts": ESCAPES,
    "compiler/unicodeEscapesInNames01.ts": ESCAPES,
    "compiler/unicodeEscapesInNames03.ts": ESCAPES,
    "compiler/taggedTemplateNestedInvalidEscape.ts": "the expected tree is wrong: `\\u{}` has no value",
}
# TypeScript makes a tree of these and reports nothing, but no engine runs them. `parse` has to make the same tree, and `check` refuses them.
REFUSED = {
    "compiler/jsdocThisTagWithThisParameter.ts": "a parameter called `this` in JavaScript",
    "conformance/es6/moduleExportsSystem/topLevelVarHoistingCommonJS.ts": "`with` in a module, behind `@ts-ignore`",
}
# Wrong programs that need to know which names a scope has. To find those is not the task of this parser.
NEEDS_SCOPES = re.compile(r"redecl|bound-names|dup-|-duplicate|hoist-lex|binding-exists|early-lex-and-var|"
                          r"early-export-(global|unresolvable)|static-init-invalid-lex|early-catch-(function|lex)|/block-scope/")

# A case: name, language, goal, form of the tree ("js", "ts" or "none"), text, where the expected tree is.
Case = collections.namedtuple("Case", "name language goal form text expected")


def fetch(name):
    address, commit, paths = SOURCES[name]
    folder = CACHE / name
    if folder.exists():
        return
    folder.mkdir(parents=True)
    git = ["git", "-C", str(folder)]
    subprocess.run(git + ["init", "-q"], check=True)
    if paths:
        subprocess.run(git + ["sparse-checkout", "set", "--no-cone", *paths], check=True)
    subprocess.run(git + ["fetch", "-q", "--depth", "1", "--filter=blob:none", address, commit], check=True)
    subprocess.run(git + ["checkout", "-q", "FETCH_HEAD"], check=True)


# The cases

def test262():
    """Returns those with a tree, and those that have to be refused."""
    trees, wrong = [], []
    for path in sorted((CACHE / "test262/test").rglob("*.js")):
        name = str(path.relative_to(CACHE / "test262/test"))
        if name.endswith("_FIXTURE.js") or name.startswith("staging/"):
            continue
        text = path.read_bytes()
        head = re.search(rb"/\*---(.*?)---\*/", text, re.S)
        meta = head[1].decode("utf8", "replace") if head else ""
        flags = re.search(r"^flags:\s*\[(.*?)\]", meta, re.M)
        flags = [flag.strip() for flag in flags[1].split(",")] if flags else re.findall(r"^\s+-\s*(module|onlyStrict|noStrict|raw)\s*$", meta, re.M)
        goal = MODULE if "module" in flags else SCRIPT
        if re.search(r"negative:\s*\n(\s+.*\n)*?\s+phase:\s*parse", meta):
            wrong.append(Case(name, JS, goal, "none", b'"use strict";\n' + text if "onlyStrict" in flags else text, None))
            continue
        expected = TREES / "test262/test" / (name + "on")
        if expected.exists():
            trees.append(Case(name, JS, goal, "js", text, (str(expected), None)))
    return trees, wrong


def jsx():
    trees = [Case(path.name, JSX, MODULE, "js", path.read_bytes(), (str(path.with_suffix(".json")), None))
             for path in sorted((TREES / "acorn-jsx/pass").glob("*.jsx"))]
    wrong = [Case(path.name, JSX, MODULE, "none", path.read_bytes(), None) for path in sorted((TREES / "acorn-jsx/fail").glob("*.jsx"))]
    return trees, wrong


OPTION = re.compile(r"^//\s*@(\w+)\s*:\s*([^\r\n]*)")


def units(path):
    """The files in one test, as (name, text), and the options."""
    text = path.read_bytes().decode("utf8", "replace").removeprefix("\ufeff")
    lines = re.split(r"\r?\n", text)
    if lines[-1] == "":
        lines.pop()
    found, options, name, content = [], {}, None, ""
    for line in lines:
        option = OPTION.match(line)
        if option is None:
            content += ("\n" if content else "") + line
        elif option[1].lower() == "filename":
            if name is not None:
                found.append((name, content))
                content = ""
            name = option[2].strip()
        else:
            options[option[1].lower()] = option[2].strip()
    return found + [(name or path.name, content)], options


def split(options, name):
    return [part.strip().lower() for part in options.get(name, "").split(",") if part.strip()]


def kind_of(name, options):
    """Its language and goal, or None if it is no program."""
    match = re.search(r"[^/](\.d(?:\.[^./]+)?)?\.([mc]?)([jt]s)(x?)$", name.lower())
    if match is None or match[2] and match[4]:
        return None
    jsx = bool(match[4]) or "jsx" in options
    if match[1] and match[3] == "ts":
        language = DTS
    elif match[3] == "ts":
        language = TSX if jsx else TS
    else:
        language = JSX if jsx else JS
    goal = MODULE if match[2] == "m" else EITHER
    detection = (split(options, "moduledetection") or ["auto"])[0]
    if not match[1] and (detection == "force" or detection == "auto" and match[4] and (split(options, "jsx") or [""])[0] == "react-jsx"):
        goal = MODULE
    return language, goal


def error_codes(path, options):
    """The numbers of all errors that TypeScript finds in a test."""
    codes = set()
    for file in BASELINES.get(path.stem, []):
        codes.update(re.findall(r"error\s+TS(\d{4,5}):\s", file.read_text("utf8", "replace")))
    return codes


BASELINES = collections.defaultdict(list)
# Oxc skips these: the first five because it refuses them, the last because the expected tree is wrong.
SKIPPED = {
    "compiler/arrayFromAsync.ts", "compiler/regexInvalidUtf8WithUnicodeFlag.ts",
    "conformance/classes/propertyMemberDeclarations/staticPropertyNameConflicts.ts", "conformance/es2019/importMeta/importMeta.ts",
    "conformance/esDecorators/esDecorators-decoratorExpression.1.ts", "conformance/es6/templates/templateStringMultiline3.ts",
}


def typescript():
    constants = CACHE / "oxc-constants.rs"
    if not constants.exists():
        subprocess.run(["curl", "-sSfL", "-o", str(constants), OXC_CONSTANTS], check=True)
    unsupported = set(re.findall(r'"(\d{4,5})"', constants.read_text()))
    ignored = set(re.findall(r'"([^"/]+\.tsx?)"', constants.read_text()))
    for file in (CACHE / "typescript/tsc/testdata/baselines/reference").rglob("*.errors.txt"):
        BASELINES[re.sub(r"(\([^()]*\))?\.errors\.txt$", "", file.name)].append(file)
    cases, trees, wrong = CACHE / "typescript/tsc/testdata/tests/cases", [], []
    for path in sorted(cases.rglob("*.ts*")):
        name = str(path.relative_to(cases))
        if not name.startswith(("compiler/", "conformance/")) or name in SKIPPED or path.name in ignored:
            continue
        parts, options = units(path)
        parts = [(part, text, kind) for part, text in parts if (kind := kind_of(part, options))]
        expected = TREES / "typescript/tsc/testdata/tests/cases" / (name + ".md")
        failing = error_codes(path, options) - unsupported
        if not expected.exists() or failing:
            continue
        for number, (part, text, (language, goal)) in enumerate(parts):
            if name in REFUSED:
                wrong.append(Case(f"{name}#{number}", language, goal, "none", text.encode(), None))
            trees.append(Case(f"{name}#{number}", language, goal, "ts-parse" if name in REFUSED else "ts", text.encode(), (str(expected), number)))
    return trees, wrong


# Comparing

def expected_tree(where):
    path, number = where
    text = pathlib.Path(path).read_text("utf8")
    if number is None:
        return json.loads(text)
    trees = re.findall(r"__ESTREE_TEST__:AST:\n```json\n(.*?)\n```\n", text, re.S)
    return json.loads(trees[number])


def difference(have, want, path=""):
    """Where two trees differ first, as text, or None."""
    if type(have) is not type(want) and not (isinstance(have, (int, float)) and isinstance(want, (int, float)) and not isinstance(have, bool) and not isinstance(want, bool)):
        return f"{path}: {brief(have)} instead of {brief(want)}"
    if isinstance(want, dict):
        if have.get("type") != want.get("type"):
            return f"{path}: {brief(have)} instead of {brief(want)}"
        kind = want.get("type", "")
        for key in list(want) + [key for key in have if key not in want]:
            if key not in have or key not in want:
                return f"{kind}.{key}: {'missing' if key not in have else 'too much'}: {brief(have.get(key, want.get(key)))}"
            found = difference(have[key], want[key], f"{kind}.{key}")
            if found:
                return found
        return None
    if isinstance(want, list):
        for one, other in zip(have, want):
            found = difference(one, other, path + "[]")
            if found:
                return found
        return None if len(have) == len(want) else f"{path}: {len(have)} items instead of {len(want)}"
    return None if have == want else f"{path}: {brief(have)} instead of {brief(want)}"


def brief(value):
    if isinstance(value, dict) and "type" in value:
        return f"{value['type']}@{value.get('start')}-{value.get('end')}"
    return json.dumps(value)[:60]


def run(cases, program=BATCH):
    """What the parser says to each: ("ok", json), ("error", message), or ("crash", why), also if it does not come to an end."""
    results = []
    while len(results) < len(cases):
        rest = cases[len(results):]
        with tempfile.NamedTemporaryFile(suffix=".batch") as file:
            for case in rest:
                file.write(f"{case.language} {case.goal} {case.form} {len(case.text)}\n".encode() + case.text)
            file.flush()
            try:
                done = subprocess.run([*program, file.name] if isinstance(program, list) else [program, file.name], capture_output=True, timeout=100)
                out, why = done.stdout, done.stderr.decode("utf8", "replace")[:300]
            except subprocess.TimeoutExpired as late:
                out, why = late.stdout or b"", "it takes too long"
        at = 0
        # What stops in the middle of an answer has given none.
        while (line := out.find(b"\n", at)) >= 0:
            words = out[at:line].decode("utf8", "replace").split(" ", 1)
            at = line + 1
            if words[0] == "ok":
                size = int(words[1])
                if at + size >= len(out):
                    break
                results.append(("ok", out[at:at + size]))
                at += size + 1
            else:
                results.append(("error", words[1]))
        if len(results) < len(cases):
            results.append(("crash", why))
    return results


def compare(cases):
    """The names of all that differ, with how."""
    wrong = []
    for case, (state, value) in zip(cases, run(cases)):
        if state == "crash":
            wrong.append((case.name, f"crash: {value}"))
        elif case.expected is None:
            if state == "ok":
                wrong.append((case.name, "accepted"))
        elif state == "error":
            wrong.append((case.name, f"refused: {value.split(' ', 1)[1]}"))
        else:
            found = difference(json.loads(value), expected_tree(case.expected))
            if found:
                wrong.append((case.name, found))
    return wrong


def with_entities(node):
    """Oxc leaves `&lt;` in the value of a text in JSX as it is. Acorn and TypeScript-ESLint do not, and neither do we."""
    if node.get("type") == "JSXText":
        node["value"] = re.sub(r"&(#[0-9]+|#x[0-9a-fA-F]+|[a-zA-Z][a-zA-Z0-9]*);", lambda found: html.unescape(found[0]), node["raw"])
    return node


def compare_oxc(cases):
    wrong = []
    for case, (state, value), (other, theirs) in zip(cases, run(cases), run(cases, OXC)):
        if state != other:
            wrong.append((case.name, f"{state} {value[:100] if state != 'ok' else ''}, but Oxc says {other} {theirs[:100] if other != 'ok' else ''}"))
        elif state == "ok" and (found := difference(json.loads(value), json.loads(theirs, object_hook=with_entities))):
            wrong.append((case.name, found))
    return wrong


SKIPPED_FOLDERS = {"node_modules", ".git", "target", "dist", "out", ".next"}


def programs(roots):
    """All programs in these folders, without what others have written or a tool has made."""
    for root in map(pathlib.Path, roots):
        paths = [root] if root.is_file() else (pathlib.Path(folder) / name for folder, folders, names in os.walk(root)
                                               if folders.__setitem__(slice(None), sorted(set(folders) - SKIPPED_FOLDERS)) is None for name in sorted(names))
        for path in paths:
            if path.is_file() and not path.is_symlink() and (kind := kind_of(path.name, {})):
                language, goal = kind
                # Oxc takes JSX in every file with JavaScript.
                yield Case(str(path), JSX if language == JS else language, goal, "ts" if language >= TS else "js", path.read_bytes(), None)


def against_oxc(roots, pool, limit):
    cases = list(programs(roots))
    batches, size = [[]], 0
    for case in cases:
        if size > 1_000_000:
            batches.append([])
            size = 0
        batches[-1].append(case)
        size += len(case.text)
    wrong = [item for part in pool.map(compare_oxc, batches) for item in part]
    print(f"{len(cases)} programs with {sum(len(case.text) for case in cases)} bytes, {len(wrong)} differ")
    for name, how in wrong[:limit]:
        print(f"  {how[:200]}\n    {name}")
    return wrong


def damaged(text, others, chance):
    """The same with a few changes: bytes and pieces that are gone, there twice, elsewhere, or that mean something else."""
    text = bytearray(text)
    for _ in range(chance.choice([1, 1, 2, 5, 30])):
        at = chance.randrange(len(text) + 1)
        end = min(len(text), at + chance.choice([1, 1, 2, 5, 20, 200]))
        what = chance.randrange(8)
        if what == 0:
            del text[at:end]
        elif what == 1:
            text[at:at] = text[at:end] * chance.choice([1, 2, 50])
        elif what == 2:
            text[at:end] = bytes(chance.randrange(256) for _ in range(end - at))
        elif what == 3:
            text[at:at] = chance.choice(SIGNS)
        elif what == 4:
            text[at:at] = chance.choice(SIGNS) * chance.choice([10, 1000, 5000])
        elif what == 5:
            other = chance.choice(others).text
            start = chance.randrange(len(other) + 1)
            text[at:end] = other[start:start + chance.choice([3, 30, 300])]
        elif what == 6:
            del text[at:]
        else:
            text[at:end] = chance.choice(SIGNS)
    return bytes(text)


SIGNS = [sign.encode("utf8", "surrogatepass") for sign in """( ) [ ] { } < > , ; : ? ! . ... => = == + - ++ -- * ** / // /* */ <!-- --> & && | || ?? ?. ' " ` ${ \\ @ # #! ~ ^ %
    0 0x 1e 1_ 1n .5 09 a \\u \\u{ \\x \\u0061 async await yield let const var function class extends new super this import export default from as
    of in for if else do while with switch case try catch return throw get set static enum namespace module declare abstract type interface
    infer keyof typeof is asserts satisfies readonly unique accessor using <a> </a> </> /> &amp; \u2028 \ufeff \u00e9 \U0001f600 \ud800""".split()] + [b" ", b"\n", b"\r", b"\0", b"\xff"]


def fuzz(job):
    """Damages some of the cases until the time is over. Returns how many texts there were, how many were still programs, and crashes."""
    cases, seed, seconds = job
    chance, start, count, fine, crashes = random.Random(seed), time.monotonic(), 0, 0, []
    while time.monotonic() - start < seconds and not crashes:
        batch = [case._replace(text=damaged(case.text, cases, chance), form=chance.choice(["js", "ts"]), language=chance.choice([case.language] * 5 + list(range(5))),
                               goal=chance.randrange(3)) for case in chance.choices(cases, k=100)]
        for case, (state, value) in zip(batch, run(batch, CHECKED)):
            count += 1
            fine += state == "ok"
            if state == "crash":
                crashes.append((case, value))
    return count, fine, crashes


def features(node, found):
    """Each field of each kind of node in a tree, with roughly what is in it."""
    if isinstance(node, list):
        for part in node:
            features(part, found)
    elif isinstance(node, dict):
        kind = node.get("type", "")
        for key, value in node.items():
            exact = isinstance(value, bool) or key in ("kind", "operator", "accessibility", "phase", "sourceType")
            what = value if exact else bool(value) if isinstance(value, list) else type(value).__name__
            found.add(f"{kind}.{key}={what}")
            features(value, found)
    return found


def sample():
    file = ROOT / "crates/amy_cli/tests/jsparse/trees.jsonl"
    cases = []
    for suite in ("jsx", "test262", "typescript"):
        for case in globals()[suite]()[0]:
            # Of the files in one test, the first is enough.
            if len(case.text) < 900 and not case.name.endswith(tuple("#%d" % i for i in range(1, 100))) and case.name.split("#")[0] not in KNOWN | REFUSED:
                tree = expected_tree(case.expected)
                size = len(json.dumps(tree, separators=(",", ":")))
                if size < 12_000:
                    cases.append((case, tree, size, features(tree, set())))
    missing, chosen = set().union(*(case[3] for case in cases)), []
    while missing:
        best = max(cases, key=lambda case: len(case[3] & missing) / (300 + len(case[0].text) + case[2] / 4))
        chosen.append(best)
        missing -= best[3]
    with open(file, "w", encoding="utf8") as out:
        for case, tree, _, _ in chosen:
            line = {"name": case.name.split("#")[0], "language": case.language, "goal": case.goal, "form": case.form, "text": case.text.decode(), "tree": tree}
            out.write(json.dumps(line, separators=(",", ":"), ensure_ascii=False) + "\n")
    print(f"{len(chosen)} programs with {sum(len(case[0].text) for case in chosen)} bytes, {sum(case[2] for case in chosen)} bytes of trees")


def report(title, cases, pool, limit):
    size = 100
    wrong = [item for part in pool.map(compare, [cases[i:i + size] for i in range(0, len(cases), size)]) for item in part]
    files = {name.split("#")[0] for name, _ in wrong}
    total = len({case.name.split("#")[0] for case in cases})
    scopes = [item for item in wrong if item[1] == "accepted" and NEEDS_SCOPES.search("/" + item[0])]
    new = [item for item in wrong if item[0].split("#")[0] not in KNOWN and item not in scopes]
    print(f"{title}: {total - len(files)} of {total}" + (f", {len(scopes)} need scopes and are not covered" if scopes else ""))
    for name in sorted(files & KNOWN.keys()):
        print(f"  known: {name}: {KNOWN[name]}")
    groups = collections.defaultdict(list)
    for name, how in new:
        groups[re.sub(r"\d+", "N", how)[:90]].append((name, how))
    for how, items in sorted(groups.items(), key=lambda group: -len(group[1]))[:limit]:
        print(f"  {len(items):5}  {items[0][1][:170]}\n         {items[0][0]}")
    return new


def main():
    BATCH.parent.mkdir(parents=True, exist_ok=True)
    if sys.argv[1:2] == ["oxc"]:
        subprocess.run([ROOT / "target/release/amy", "build", ROOT / "benchmarks/jsparse/batch.amy", "-o", BATCH], check=True)
        subprocess.run(["cargo", "build", "--release", "--quiet", "--locked", "--manifest-path", ROOT / "benchmarks/jsparse/oxc/Cargo.toml",
                        "--target-dir", OXC.parents[1]], check=True)
        with ProcessPoolExecutor(8) as pool:
            sys.exit(bool(against_oxc(sys.argv[2:], pool, 25)))
    if sys.argv[1:2] == ["fuzz"]:
        subprocess.run([ROOT / "target/release/amy", "build", "--sanitize", ROOT / "benchmarks/jsparse/batch.amy", "-o", SANITIZED], check=True)
        cases = [case for case in programs(sys.argv[3:]) if len(case.text) < 50_000]
        with ProcessPoolExecutor(4) as pool:
            seed = random.randrange(1 << 30)
            results = list(pool.map(fuzz, [(random.sample(cases, min(len(cases), 500)), seed + i, float(sys.argv[2])) for i in range(4)]))
        crashes = [crash for result in results for crash in result[2]]
        print(f"{sum(result[0] for result in results)} damaged programs, {sum(result[1] for result in results)} of them still programs, {len(crashes)} crashes")
        for number, (case, how) in enumerate(crashes):
            place = BATCH.parent / f"crash-{number}"
            place.write_bytes(f"{case.language} {case.goal} {case.form} {len(case.text)}\n".encode() + case.text)
            print(f"  {place}: {how}")
        sys.exit(bool(crashes))
    if sys.argv[1:2] == ["sample"]:
        return sample()
    names = [name for name in sys.argv[1:] if not name.isdigit()] or ["jsx", "test262", "typescript"]
    limit = next((int(word) for word in sys.argv[1:] if word.isdigit()), 25)
    for name in SOURCES:
        fetch(name)
    subprocess.run([ROOT / "target/release/amy", "build", ROOT / "benchmarks/jsparse/batch.amy", "-o", BATCH], check=True)
    failed = False
    with ProcessPoolExecutor(8) as pool:
        for name in names:
            trees, wrong = globals()[name]()
            failed |= bool(report(f"{name}, trees", trees, pool, limit))
            if wrong:
                failed |= bool(report(f"{name}, wrong programs", wrong, pool, limit))
    sys.exit(failed)


if __name__ == "__main__":
    main()
