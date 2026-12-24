"""Writes tables.amy: python3 make_tables.py <folder>

The folder has DerivedCoreProperties.txt, PropertyAliases.txt and PropertyValueAliases.txt from
https://www.unicode.org/Public/17.0.0/ucd/. Amy cannot fill a table while it compiles
yet, so this does it. The words and the names of the tokens come from token.amy.
"""
import html.entities
import pathlib
import random
import re
import sys

HERE = pathlib.Path(__file__).parent
UNICODE = pathlib.Path(sys.argv[1])
TOKENS = re.findall(r"\w+", re.sub(r"//.*", "", (HERE / "token.amy").read_text().split("export enum Token {")[1].split("}\n")[0]))
# Tokens whose name is already that of something else.
SPELLING = {"BigIntType": "bigint", "NumberType": "number", "StringType": "string"}
WORDS = [SPELLING.get(name, name.lower()) for name in TOKENS[TOKENS.index("Abstract"):]]
SINGLE = {"{": "OpenBrace", "}": "CloseBrace", "(": "OpenParen", ")": "CloseParen", "[": "OpenBracket", "]": "CloseBracket",
          ";": "Semicolon", ",": "Comma", ":": "Colon", "@": "At", "~": "Tilde"}
POWERS = [["Coalesce"], ["Either"], ["Both"], ["Or"], ["Xor"], ["And"], ["Equal", "NotEqual", "Same", "NotSame"],
          ["Less", "Greater", "LessEqual", "GreaterEqual", "In", "Instanceof", "As", "Satisfies"],
          ["ShiftLeft", "ShiftRight", "ShiftRightZero"], ["Plus", "Minus"], ["Star", "Slash", "Percent"], ["Power"]]


def lines(items, width=118):
    """The items with commas, in lines that are not too long."""
    out, line = [], " "
    for item in items:
        if len(line) + len(item) + 2 > width:
            out.append(line)
            line = " "
        line += f" {item},"
    return "\n".join(out + [line.rstrip(",")])


def halves(word):
    data = word.encode().ljust(12, b"\0")
    return int.from_bytes(data[:8], "little"), int.from_bytes(data[8:], "little") | len(word) << 24


def word_table():
    """A place of its own for every word, found by trying factors."""
    numbers = random.Random(1)
    while True:
        factor = numbers.getrandbits(64) | 1
        table = {}
        for name, word in zip(TOKENS[TOKENS.index("Abstract"):], WORDS):
            low, high = halves(word)
            place = ((low + (high & 0xffffff)) * factor % 2**64) >> 55
            if place in table:
                break
            table[place] = f"{{ low: {low:#x}, high: {high:#x}, token: Token.{name} }}"
        else:
            empty = "{ low: 0, high: 0, token: Token.Name }"
            return factor, [table.get(place, empty) for place in range(512)]


def first(byte):
    char = chr(byte)
    if char in SINGLE:
        return SINGLE[char]
    if char in " \t\n\r\v\f":
        return "Space"
    if char.isdigit() and byte < 128:
        return "Digit"
    if char in "\"'":
        return "Quote"
    return "Name" if byte < 128 and (char.isalpha() or char in "_$") else "Other"


def ranges(path, wanted):
    points = set()
    for line in path.read_text().splitlines():
        match = re.match(r"([0-9A-F]+)(?:\.\.([0-9A-F]+))?\s*; (\w+)", line)
        if match and match[3] == wanted:
            points.update(range(int(match[1], 16), int(match[2] or match[1], 16) + 1))
    return {point for point in points if point > 127}


def joined(points):
    """Where each range starts and the first behind it, one after the other."""
    out = []
    for point in sorted(points):
        if out and out[-1] == point:
            out[-1] = point + 1
        else:
            out += [point, point + 1]
    return [f"{point:#x}" for point in out]


factor, words = word_table()
power = {name: number + 1 for number, names in enumerate(POWERS) for name in names}
start = ranges(UNICODE / "DerivedCoreProperties.txt", "ID_Start")
later = ranges(UNICODE / "DerivedCoreProperties.txt", "ID_Continue") | {0x200c, 0x200d}
# The properties that regular expressions can use, from the specification of JavaScript.
BINARY = """ASCII ASCII_Hex_Digit Alphabetic Any Assigned Bidi_Control Bidi_Mirrored Case_Ignorable Cased Changes_When_Casefolded
Changes_When_Casemapped Changes_When_Lowercased Changes_When_NFKC_Casefolded Changes_When_Titlecased Changes_When_Uppercased Dash
Default_Ignorable_Code_Point Deprecated Diacritic Emoji Emoji_Component Emoji_Modifier Emoji_Modifier_Base Emoji_Presentation
Extended_Pictographic Extender Grapheme_Base Grapheme_Extend Hex_Digit IDS_Binary_Operator IDS_Trinary_Operator ID_Continue
ID_Start Ideographic Join_Control Logical_Order_Exception Lowercase Math Noncharacter_Code_Point Pattern_Syntax
Pattern_White_Space Quotation_Mark Radical Regional_Indicator Sentence_Terminal Soft_Dotted Terminal_Punctuation
Unified_Ideograph Uppercase Variation_Selector White_Space XID_Continue XID_Start""".split()
STRINGS = """Basic_Emoji Emoji_Keycap_Sequence RGI_Emoji RGI_Emoji_Flag_Sequence RGI_Emoji_Modifier_Sequence
RGI_Emoji_Tag_Sequence RGI_Emoji_ZWJ_Sequence""".split()


def aliases(file, property=None):
    """The names of each value of a property, or of each property."""
    rows = [re.split(r"\s*;\s*", line.split("#")[0].strip()) for line in (UNICODE / file).read_text().splitlines()]
    return [row[1:] for row in rows if row[0] == property] if property else [row for row in rows if len(row) > 1]


def names(words):
    return lines([f'"{word}"' for word in sorted(set(words))])


categories = [name for row in aliases("PropertyValueAliases.txt", "gc") for name in row]
scripts = [name for row in aliases("PropertyValueAliases.txt", "sc") for name in row if name != "Katakana_Or_Hiragana" and name != "Hrkt"]
binary = BINARY + [name for row in aliases("PropertyAliases.txt") if row[1] in BINARY for name in row]

(HERE / "tables.amy").write_text(f"""//! Written by make_tables.py. Do not change it by hand.
import {{ Token }} from "./token"

/// A word that means something: its first eight bytes, the next three with its length behind them, and what it is.
export struct Word {{ low: u64, high: u32, token: Token }}

/// The place of a word: `((low + high without the length) * FACTOR) >> 55`.
export const FACTOR: u64 = {factor:#x}
export const words: Word[] = [
{lines(words)}
]

/// What a token that starts with this byte can be.
export const starts: Token[] = [
{lines([f"Token.{first(byte)}" for byte in range(256)])}
]

/// How strongly an operator holds together what is next to it, by token. 0 for all that are none.
export const powers: u8[] = [
{lines([str(power.get(name, 0)) for name in TOKENS])}
]

/// The characters above 127 that can start a name, as ranges: the first of each, and the first behind it.
export const nameStarts: u32[] = [
{lines(joined(start))}
]

/// Those that can only be further inside.
export const nameParts: u32[] = [
{lines(joined(later - start))}
]

/// The characters that text in JSX can name, as in `&lt;`.
export struct Entity {{ name: string, point: u32 }}
export const entities: Entity[] = [
{lines([f'{{ name: "{name}", point: {point} }}' for name, point in sorted(html.entities.name2codepoint.items())] + ['{ name: "apos", point: 39 }'])}
]

/// What can be behind `\\p` in a regular expression.
export const regexCategories: string[] = [
{names(categories)}
]
export const regexScripts: string[] = [
{names(scripts)}
]
export const regexBinary: string[] = [
{names(binary)}
]
/// These have more than one character, and are only for `v`.
export const regexStrings: string[] = [
{names(STRINGS)}
]
""")
print(len(TOKENS), "tokens,", len(WORDS), "words")
