"""Checks amyjsonfmt without trusting any of its code: `check.py PROGRAM BATCH PART...`, where PROGRAM is
the command, BATCH the program from batch.amy, and a part `suite`, `random`, `tools` or `command`.

What it should print comes from a tokenizer and a layout written here a second time. `suite` needs a checkout of
JSONTestSuite in $JSONTESTSUITE, `tools` the npm packages oxfmt, @biomejs/biome and prettier in $NODE_TOOLS."""
import json
import os
import random
import re
import subprocess
import sys
import tempfile
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

STRING = rb'"(?:[^"\\\x00-\x1f]|\\(?:["\\/bfnrt]|u[0-9a-fA-F]{4}))*"'
NUMBER = rb'-?(?:0|[1-9][0-9]*)(?:\.[0-9]+)?(?:[eE][+-]?[0-9]+)?'
TOKEN = re.compile(rb'([ \t\r\n]*)(' + STRING + rb'|' + NUMBER + rb'|true|false|null|[{}\[\],:])')
DEEPEST = 1024


class Invalid(Exception):
    pass


def tokens(text):
    """Pairs of the spaces in front of a token and the token."""
    text.decode("utf-8")
    found, at = [], 0
    while match := TOKEN.match(text, at):
        found.append((match[1], match[2]))
        at = match.end()
    if text[at:].strip(b" \t\r\n"):
        raise Invalid(at)
    return found


def parse(text):
    """A tree of (kind, entries), where an entry is (spaces in front, key or None, value) and a value a tree or a token."""
    root, stack = [], []
    want = "value"
    target = root
    key, gap = None, b""
    for space, token in tokens(text):
        if want == "end":
            raise Invalid(token)
        if want in ("key", "key or close"):
            if token == b"}" and want == "key or close":
                target = stack.pop()
                want = "next" if stack else "end"
                continue
            if token[:1] != b'"':
                raise Invalid(token)
            key, gap, want = token, space, "colon"
        elif want == "colon":
            if token != b":":
                raise Invalid(token)
            want = "value"
        elif want in ("value", "value or close"):
            if token == b"]" and want == "value or close":
                target = stack.pop()
                want = "next" if stack else "end"
                continue
            if token in (b",", b":", b"}", b"]"):
                raise Invalid(token)
            if key is None:
                gap = space
            if token in (b"{", b"["):
                value = (token, [])
                target.append((gap, key, value))
                stack.append(target)
                if len(stack) > DEEPEST:
                    raise Invalid("too deep")
                target = value[1]
                want = "key or close" if token == b"{" else "value or close"
            else:
                target.append((gap, key, token))
                want = "next" if stack else "end"
            key = None
        else:
            kind = stack[-1][-1][2][0]
            if token == b",":
                want = "key" if kind == b"{" else "value"
            elif token == (b"}" if kind == b"{" else b"]"):
                target = stack.pop()
                want = "next" if stack else "end"
            else:
                raise Invalid(token)
    if want != "end":
        raise Invalid("the end")
    return root[0][2]


def expand(value, depth=0):
    if isinstance(value, bytes):
        return value
    kind, entries = value
    close = b"}" if kind == b"{" else b"]"
    if not entries:
        return kind + close
    line = b"\n" + b"  " * (depth + 1)
    inside = (b"," + line).join((key + b": " if key else b"") + expand(item, depth + 1) for _, key, item in entries)
    return kind + line + inside + b"\n" + b"  " * depth + close


def breaks(space):
    return len(re.findall(rb"\r\n|\r|\n", space))


def broken(value, records):
    """Whether it has to be on several lines, however wide they are."""
    if isinstance(value, bytes) or not value[1]:
        return False
    kind, entries = value
    items = [item for _, _, item in entries]
    return (kind == b"{" and breaks(entries[0][0]) > 0 or any(breaks(space) > 1 for space, _, _ in entries[1:])
            or records and kind == b"[" and len(items) > 1 and all(not isinstance(item, bytes) and item[0] == items[0][0] and len(item[1]) > 1 for item in items)
            or any(broken(item, records) for item in items))


def flat(value):
    if isinstance(value, bytes):
        return value
    kind, entries = value
    inside = b", ".join((key + b": " if key else b"") + flat(item) for _, key, item in entries)
    return b"[" + inside + b"]" if kind == b"[" else b"{ " + inside + b" }" if entries else b"{}"


def wrap(value, width, records, columns, depth=0, start=0, comma=0):
    if isinstance(value, bytes) or not value[1]:
        return flat(value)
    if not broken(value, records) and start + columns(flat(value)) + comma <= width:
        return flat(value)
    kind, entries = value
    indent = b"  " * (depth + 1)
    out = kind + b"\n" + indent
    fill = kind == b"[" and all(isinstance(item, bytes) and item[:1] in b"-0123456789" for _, _, item in entries)
    column = len(indent)
    for i, (space, key, item) in enumerate(entries):
        more = int(i + 1 < len(entries))
        empty = b"\n" if i and breaks(space) > 1 else b""
        if fill:
            size = len(item) + more
            if i and (empty or column + 1 + size > width):
                out += b"\n" + empty + indent
                column = len(indent)
            elif i:
                out += b" "
                column += 1
            out += item
            column += size
        else:
            if i:
                out += b"\n" + empty + indent
            name = key + b": " if key else b""
            out += name + wrap(item, width, records, columns, depth + 1, len(indent) + columns(name), more)
        out += b"," * more
    return out + b"\n" + b"  " * depth + (b"}" if kind == b"{" else b"]")


def columns(text):
    """The width of characters that the generated texts have."""
    return sum(0 if char in "\u0301\u200d" else 2 if char >= "\u1100" and char not in "\u2028\ud7ff\uee80\ufffd\uffff\U00010000\U0010ffff" else 1 for char in text.decode())


LAYOUTS = {
    (): lambda tree: expand(tree) + b"\n",
    ("--width", "80"): lambda tree: wrap(tree, 80, True, columns) + b"\n",
    ("--width", "30"): lambda tree: wrap(tree, 30, True, columns) + b"\n",
    # Biome counts no columns for control characters.
    ("--biome", "80"): lambda tree: wrap(tree, 80, False, lambda text: columns(re.sub("[\x7f-\x9f]", "", text.decode()).encode())) + b"\n",
}


# How many texts were formatted in parts.
cut = 0


def run(options, texts):
    """What the formatter makes of each text: its result, or None and the message."""
    layout, width = (options[0][2:], options[1]) if options else ("expand", "0")
    with tempfile.NamedTemporaryFile() as file:
        for text in texts:
            file.write(b"%d\n%s" % (len(text), text))
        file.flush()
        out = subprocess.run([batch, layout, width, file.name], check=True, stdout=subprocess.PIPE, timeout=100).stdout
    results, at = [], 0
    for _ in texts:
        end = out.index(b"\n", at)
        status, length = out[at:end].split()
        result = out[end + 1:end + 1 + int(length)]
        assert status in (b"ok", b"BAD_JSON"), status
        results.append((result, None) if status == b"ok" else (None, result))
        at = end + 2 + int(length)
    global cut
    cut += int(re.fullmatch(rb"cut ([0-9]+)\n", out[at:])[1])
    return results


def check(texts):
    """Compares every layout of each text with what it should be. Returns which texts are valid."""
    trees = []
    for text in texts:
        try:
            trees.append(parse(text))
        except (Invalid, UnicodeDecodeError):
            trees.append(None)
    for options, layout in LAYOUTS.items():
        good = []
        for text, tree, (result, message) in zip(texts, trees, run(options, texts)):
            if tree is None:
                assert result is None, (options, text[:300], "was accepted")
                assert re.fullmatch(rb"line [0-9]+, column [0-9]+: [^\n]+", message), (text[:300], message)
                continue
            assert result is not None, (options, text[:300], message)
            expected = layout(tree)
            assert result == expected, (options, text[:600], result[:600], expected[:600])
            assert [token for _, token in tokens(result)] == [token for _, token in tokens(text)]
            good.append(expected)
        for expected, (again, _) in zip(good, run(options, good)):
            assert again == expected, ("a second time", options, expected[:300])
    return [tree is not None for tree in trees]


def suite():
    folder = Path(os.environ["JSONTESTSUITE"]) / "test_parsing"
    accepted = {True: [], False: []}
    paths = sorted(folder.glob("*.json"))
    valid = check([path.read_bytes() for path in paths])
    for path, ok in zip(paths, valid):
        assert path.name[0] == "i" or ok == (path.name[0] == "y"), path.name
        if path.name[0] == "i":
            accepted[ok].append(path.stem)
    print(f"JSONTestSuite: {len(paths)} files as expected\n  accepted though implementations may differ: {', '.join(accepted[True])}\n  rejected: {', '.join(accepted[False])}")


CHARACTERS = ["a", "b", "x y", " ", "  ", "\\\"", "\\\\", "\\/", "\\n", "\\u00e9", "\\ud83d\\ude00", "\\uD800", "é", "日", "本", "😀", "e\u0301", "{", "}", "[", "]", ",", ":", "//", "\x7f", "\u2028"]
# Several characters that are shown as one.
JOINED = ["\U0001f469\U0001f3fd\u200d\U0001f4bb", "\u2764\ufe0f", "\U0001f44d\U0001f3fd", "\U0001f1ec\U0001f1e7", "\u0644\u0627", "1\ufe0f\u20e3", "\U0001f468\u200d\U0001f469\u200d\U0001f467", "\u2600"]
NUMBERS = ["0", "-0", "1", "42", "-17", "3.25", "1e5", "-2.5e-7", "123456789012345678901234567890", "0.1", "1000000", "65.61361699999998"]


class Generator:
    def __init__(self, seed, normal):
        self.random = random.Random(seed)
        # For other tools: without numbers that they write in another way and a character that they count in different
        # ways, and with some for which the layout above has no width.
        self.normal = normal
        self.tidy = self.random.random() < 0.3

    def space(self, often=0.3):
        if self.tidy or self.random.random() > often:
            return ""
        return "".join(self.random.choice([" ", "  ", "\n", "\n\n", "\r\n", "\t", "\n   "]) for _ in range(self.random.randint(1, 3)))

    def text(self):
        characters = [c for c in CHARACTERS if c != "\u2028"] + JOINED if self.normal else CHARACTERS
        return '"' + "".join(self.random.choice(characters if self.random.random() < 0.4 else ["word", "a", " "]) for _ in range(self.random.choice([0, 1, 2, 3, 5, 8, 20, 40]))) + '"'

    def number(self):
        return self.random.choice(NUMBERS + ([] if self.normal else ["1.0", "1E+5", "10.0e-05", "1.500", "-0.0", "1E400"]))

    def value(self, depth):
        kind = self.random.random()
        if depth == 0 or kind < 0.35:
            return self.random.choice([self.number, self.text, lambda: self.random.choice(["true", "false", "null"])])()
        count = self.random.choice([0, 1, 1, 2, 2, 3, 4, 6, 12])
        if kind < 0.5:
            items = [self.number() for _ in range(count * 4)]
        elif kind < 0.7:
            items = [self.value(depth - 1) for _ in range(count)]
        else:
            items = [f"{self.text()}{self.space(0.1)}:{self.space(0.1)}{self.value(depth - 1)}" for _ in range(count)]
        inside = ",".join(self.space() + item + self.space(0.1) for item in items) or self.space()
        return f"[{inside}]" if kind < 0.7 else f"{{{inside}}}"


def damage(text, rng):
    at = rng.randrange(len(text) + 1)
    return rng.choice([
        lambda: text[:at],
        lambda: text[:at] + text[at + 1:],
        lambda: text[:at] + rng.choice([b",", b"]", b"}", b"\"", b"\\", b"0", b"-", b".", b"e", b"\0", b"\x1f", b"\xff", b"\xc3", b"\xe2\x82", b"\xed\xa0\x80", b"\xc0\xaf", b"\xf4\x90\x80\x80", b"//", b"\xef\xbb\xbf"]) + text[at:],
    ])()


CASES = [b"0", b" \n[\n]\t", b'"\\u12aF"', b'{"":{"":[]}}', b'{"a":1,"a":2,"b":3,"a":1}', b"[" * DEEPEST + b"]" * DEEPEST, b"[" * (DEEPEST + 1) + b"]" * (DEEPEST + 1),
         b"[" * 100000, b'{"a":' * 5000, b'"' + b"x" * 100000, b'"' + b"\\" * 9999 + b'"', b"[1,]", b'{"a":1,}', b"[1 2]", b"// a\n1", b"/**/1", b"1 1", b"", b" ", b"\xef\xbb\xbf1", b"+1", b".5", b"01", b"-", b"1.e5", b"NaN", b"Infinity", b"'a'", b"{a:1}",
         b"True", b"nulll", b"[1]]", b"tru", b'"\t"', b'"a\nb"', b'["\xf0\x9f\x98"]']
# Around the last column, with everything that can stand before and after.
CASES += [prefix + b'"' + b"x" * n + b'"' + suffix for n in range(60, 80) for prefix, suffix in [(b"[", b"]"), (b'{"k":', b"}"), (b'[[1,', b"],2]"), (b'{"k":[1,', b"]}"), (b'{"k":[1,', b'],"l":1}'), (b'{"k":[', b'],"l":1}')]]
CASES += [b"[" + b",".join([b"1234567"] * n + [b"1" * m]) + b"]" + end for n in range(7, 11) for m in range(1, 12) for end in (b"", b" ")]
# Lengths around the steps in which a scanner may look at a text.
CASES += [b'["' + b"a" * n + part + b"b" * 40 + b'"]' for n in list(range(0, 34)) + [63, 64, 65] for part in (b"\\n", "é".encode(), b"\x01", b"\xff", b'",2,"')]

# The first and last characters of each length, and those next to them that are none, cut off or not, at every place in a
# block of 16 bytes.
EDGES = ["c280", "dfbf", "c1bf", "e0a080", "e09fbf", "ed9fbf", "eda080", "eeba80", "efbfbf", "f0908080", "f08fbfbf", "f48fbfbf", "f4908080", "f5808080", "ff", "80", "e381", "f09f98", "c3"]
CASES += [b'["' + b"a" * n + bytes.fromhex(edge) + rest + b'"]' for n in range(18) for edge in EDGES for rest in (b"", b"b" * 20, "\u3042".encode() * 7)]

# Around the ends of the 64 bytes that are looked at together, and of the 2048 whose places are kept.
WORDS = [b"0", b"-0.5", b"00", b"-", b"1.", b"1.5.2", b"1e5", b"truE", b"nulls", b"false", b"9" * 70, b"1." + b"9" * 63, b'"\\u12aF"', b'"\\u12"', b'"\\\\\\\\"', b'"\\\\\\"', '"é😀"'.encode(), b'"\xe2\x82"', b'"\x1f"']
CASES += [b" " * n + b"[" + word + b"]" + b" " * rest for n in [*range(52, 66), *range(2036, 2050)] for word in WORDS for rest in (0, 70)]


def generated():
    count = int(os.environ.get("CASES", 700))
    rng = random.Random(7)
    texts = [Generator(seed, False).value(5).encode() for seed in range(count)]
    broken = [damage(text, rng) for text in texts]
    assert all(check(texts))
    print(f"generated: {count} valid texts, {check(broken).count(False)} of {len(broken)} damaged ones rejected, {len(check(CASES))} chosen cases, cut {cut} times")


def command():
    """What only the command does: files, standard input, statuses."""
    with tempfile.TemporaryDirectory() as folder:
        good, bad = Path(folder, "good.json"), Path(folder, "bad.json")
        good.write_bytes(b'{"a":[1, 2]}')
        bad.write_bytes(b"[\n1,,2]")
        for arguments, text, status, out, error in [
            ([good], b"", 0, b'{\n  "a": [\n    1,\n    2\n  ]\n}\n', rb""),
            (["--width", "80", good], b"", 0, b'{ "a": [1, 2] }\n', rb""),
            ([], b"[" + b"1," * 100000 + b"1]", 0, b"[\n" + b"  1,\n" * 100000 + b"  1\n]\n", rb""),
            ([bad], b"", 1, b"", rb".*bad\.json: line 2, column 3: expected a value, found `,`\n"),
            ([], b"[1", 1, b"", rb"standard input: line 1, column 3: .*\n"),
            ([folder + "/none.json"], b"", 1, b"", rb"cannot open .*none\.json: No such file or directory\n"),
            (["--what"], b"", 2, b"", rb"usage: .*\n"),
            (["--width"], b"", 2, b"", rb"usage: .*\n"),
            (["--width", "x"], b"", 2, b"", rb"usage: .*\n"),
            ([good, bad], b"", 2, b"", rb"usage: .*\n"),
        ]:
            result = subprocess.run([program, *map(str, arguments)], input=text, capture_output=True, timeout=20)
            assert (result.returncode, result.stdout) == (status, out), (arguments, result)
            assert re.fullmatch(error, result.stderr), (arguments, result.stderr)
        assert good.read_bytes() == b'{"a":[1, 2]}'
        if Path("/dev/full").exists():
            with open("/dev/full", "wb") as full:
                assert subprocess.run([program, good], stdout=full, stderr=subprocess.PIPE).returncode == 1
    print("command: files, standard input and statuses as expected")


def tools():
    """Whether Oxfmt, Biome and Prettier write the same bytes."""
    binaries = Path(os.environ["NODE_TOOLS"]).resolve() / "node_modules/.bin"
    count = int(os.environ.get("CASES", 400))
    commands = {
        "oxfmt": ([binaries / "oxfmt", "."], ("--width", "80")),
        "biome": ([binaries / "biome", "format", "--write", "--indent-style=space", "--indent-width=2", "--line-width=80", "--files-max-size=100000000", "."], ("--biome", "80")),
        "prettier": ([binaries / "prettier", "--parser", "json", "--log-level", "error", "--write", "."], ("--width", "80")),
        "prettier json-stringify": ([binaries / "prettier", "--parser", "json-stringify", "--log-level", "error", "--write", "."], ()),
    }
    texts = [Generator(seed, True).value(5).encode() for seed in range(100000, 100000 + count)]

    def compare(name):
        command, options = commands[name]
        with tempfile.TemporaryDirectory() as folder:
            Path(folder, ".oxfmtrc.json").write_text('{"printWidth": 80}')
            for i, text in enumerate(texts):
                Path(folder, f"{i:04}.json").write_bytes(text)
            result = subprocess.run(list(map(str, command)), cwd=folder, capture_output=True, text=True, timeout=300)
            ours = [result for result, _ in run(options, texts)]
            different = [i for i in range(count) if Path(folder, f"{i:04}.json").read_bytes() != ours[i]]
            lines = [f"{name}: {count - len(different)} of {count} files are the same"]
            for i in different[:int(os.environ.get("SHOW", 2))]:
                lines.append(f"--- {texts[i][:400]!r}\n  it: {Path(folder, f'{i:04}.json').read_bytes()[:400]!r}\n  we: {ours[i][:400]!r}")
            return "\n".join(lines + ([result.stderr[-600:]] if result.returncode else []))

    with ThreadPoolExecutor(4) as pool:
        print("\n".join(pool.map(compare, commands)))


if __name__ == "__main__":
    program, batch = (str(Path(path).resolve()) for path in sys.argv[1:3])
    sys.setrecursionlimit(10000)
    for part in sys.argv[3:]:
        {"suite": suite, "random": generated, "tools": tools, "command": command}[part]()
