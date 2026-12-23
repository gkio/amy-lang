"""Writes the document traces, and is the oracle for them: it keeps the text as a list of lines of characters and
counts UTF-16 units one character at a time, which is slow and shares nothing with the programs that are measured.

A trace is a list of records. `O n` opens a text of n bytes, which follow. `E line char line char n` replaces a range by n
bytes, which follow. `Q line char offset char` asks for a byte
offset, and which character of the line that is, and says both answers. `C n hash` closes the text and says how
long it has to be and its FNV-1a hash."""
import random
import re
import sys

SEED = 7
WORDS = {
    "ascii": ["const", "answer", "=", "twice(21)", "print", "// note", "return", "n + n", "function", "{", "}"],
    "unicode": ["const", "größe", "=", "\"日本語\"", "print", "// 👩‍💻 note", "e\u0301", "𝒳 + n", "Ωmega", "{", "}"],
}


def units(text):
    return sum(2 if ord(c) > 0xFFFF else 1 for c in text)


def split(text):
    """Lines without their ends, and the ends: \\r\\n, \\n or \\r."""
    parts = re.split("(\r\n|\n|\r)", text)
    return parts[0::2], parts[1::2] + [""]


def offset(text, line, character):
    lines, ends = split(text)
    before = "".join(a + b for a, b in zip(lines[:line], ends[:line]))
    seen, taken = 0, ""
    for c in lines[line]:
        if seen + units(c) > character:
            break
        seen += units(c)
        taken += c
    return len(before) + len(taken), len((before + taken).encode())


def fnv(data):
    h = 0xCBF29CE484222325
    for byte in data:
        h = (h ^ byte) * 0x100000001B3 % 2**64
    return h


def trace(kind, lines, edits, rng):
    end = "\r\n" if kind == "unicode" else "\n"
    make = lambda: " ".join(rng.choice(WORDS[kind]) for _ in range(rng.randint(0, 9)))
    text = end.join(make() for _ in range(lines))
    out = [b"O %d\n%s\n" % (len(text.encode()), text.encode())]

    def place():
        rows, _ = split(text)
        line = rng.randrange(len(rows))
        row = rows[line]
        character = units(row[: rng.randint(0, len(row))])
        # Now and then past the end of the line, which means its end.
        return line, character + (rng.randint(1, 50) if rng.random() < 0.05 and character == units(row) else 0)

    for _ in range(edits):
        a, b = sorted([place(), place()])
        if rng.random() < 0.9:  # mostly typing, sometimes a selection that spans lines
            b = a
        elif b[0] > a[0] + 3:
            b = (a[0], a[1] + 1)
        new = rng.choice([rng.choice("abcdefgh "), make(), end, end + make() + end, ""])
        (from_, _), (to, _) = offset(text, *a), offset(text, *b)
        to = max(from_, to)
        out.append(b"E %d %d %d %d %d\n%s\n" % (*a, *b, len(new.encode()), new.encode()))
        text = text[:from_] + new + text[to:]
        for _ in range(4):
            line, character = place()
            row = split(text)[0][line]
            out.append(b"Q %d %d %d %d\n" % (line, character, offset(text, line, character)[1], min(character, units(row))))
    data = text.encode()
    out.append(b"C %d %x\n" % (len(data), fnv(data)))
    return b"".join(out)


if __name__ == "__main__":
    folder = sys.argv[1]
    for kind in WORDS:
        for size, lines, edits in [("small", 100, 400), ("large", 5000, 60)]:
            rng = random.Random(f"{SEED} {kind} {size}")
            with open(f"{folder}/{kind}-{size}.trace", "wb") as f:
                f.write(trace(kind, lines, edits, rng) + trace(kind, lines // 2, edits, rng))
