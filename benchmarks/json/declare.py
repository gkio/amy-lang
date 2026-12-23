"""Works out the types in a JSON file and writes them down for each language: `declare.py <file.json> <language>`.

So every language reads the same fields into the same kinds of values."""
import json
import sys

WORDS = {"rust": {"type", "ref", "move"}, "cpp": {"protected", "default", "new"}, "zig": {"type", "protected"}}


class Struct:
    """An object. `fields` are in the order of the first time they were seen."""
    def __init__(self, name):
        self.name, self.fields, self.count, self.seen = name, {}, 0, {}


def merge(old, value, name, structs):
    """What the type `old` becomes if it also has to hold `value`."""
    kind, inner, nullable = old or (None, None, False)
    if value is None:
        return kind, inner, True
    if isinstance(value, dict):
        if value and all(key.isdigit() for key in value):
            for item in value.values():
                inner = merge(inner, item, name, structs)
            return "map", inner, nullable
        if inner is None:
            inner = Struct(name)
            structs.append(inner)
        inner.count += 1
        for key, item in value.items():
            inner.fields[key] = merge(inner.fields.get(key), item, name + "".join(map(str.capitalize, key.split("_"))), structs)
            inner.seen[key] = inner.seen.get(key, 0) + 1
        return "struct", inner, nullable
    if isinstance(value, list):
        for item in value:
            inner = merge(inner, item, name + "Item", structs)
        return "list", inner, nullable
    new = {bool: "bool", int: "int", float: "float", str: "text"}[type(value)]
    return "float" if {kind, new} == {"int", "float"} else new, None, nullable


def show(kind, language):
    """A type as it is written in a language."""
    name, inner, nullable = kind or ("int", None, False)
    name = name or "int"
    plain = {"amy": ("bool", "i64", "f64", "string"), "rust": ("bool", "i64", "f64", "String"), "go": ("bool", "int64", "float64", "string"),
             "zig": ("bool", "i64", "f64", "[]const u8"), "cpp": ("bool", "int64_t", "double", "std::string")}[language]
    if name in ("bool", "int", "float", "text"):
        text = plain[["bool", "int", "float", "text"].index(name)]
    elif name == "struct":
        text = inner.name
    else:
        item = show(inner, language)
        text = {"list": {"amy": f"({item})[]" if "|" in item else f"{item}[]", "rust": f"Vec<{item}>", "go": f"[]{item}", "zig": f"[]const {item}", "cpp": f"std::vector<{item}>"},
                "map": {"amy": f"Map<string, {item}>", "rust": f"std::collections::HashMap<String, {item}>", "go": f"map[string]{item}",
                        "zig": f"std.json.ArrayHashMap({item})", "cpp": f"std::unordered_map<std::string, {item}>"}}[name][language]
    if not nullable:
        return text
    return {"amy": f"{text} | null", "rust": f"Option<{text}>", "go": f"*{text}", "zig": f"?{text}", "cpp": f"std::optional<{text}>"}[language]


def field(key, language):
    if key not in WORDS.get(language, ()):
        return key
    return {"rust": f"r#{key}", "cpp": f"{key}_", "zig": f'@"{key}"'}[language]


def declare(struct, language):
    fields = [(key, (kind, inner, nullable or struct.seen[key] < struct.count)) for key, (kind, inner, nullable) in struct.fields.items()]
    lines = [(key, field(key, language), show(kind, language)) for key, kind in fields]
    if language == "amy":
        return f"struct {struct.name} {{\n" + "".join(f"  {name}: {kind}\n" for _, name, kind in lines) + "}\n"
    if language == "rust":
        body = "".join(f"    pub {name}: {kind},\n" for _, name, kind in lines)
        return f"#[derive(serde::Serialize, serde::Deserialize)]\npub struct {struct.name} {{\n{body}}}\n"
    if language == "go":
        body = "".join(f'\t{key.title().replace("_", "")} {kind} `json:"{key}"`\n' for key, _, kind in lines)
        return f"type {struct.name} struct {{\n{body}}}\n"
    if language == "zig":
        body = "".join(f"    {name}: {kind}{' = null' if kind.startswith('?') else ''},\n" for _, name, kind in lines)
        return f"const {struct.name} = struct {{\n{body}}};\n"
    body = "".join(f"  {kind} {name}{{}};\n" for _, name, kind in lines)
    read = "".join(f'    if (key == "{key}") {{ read(field.value(), to.{name}); continue; }}\n' for key, name, _ in lines)
    write = "".join(f'  printf("{"," if n else ""}\\"{key}\\":"); show(value.{name});\n' for n, (key, name, _) in enumerate(lines))
    return (f"struct {struct.name} {{\n{body}}};\ninline void read(auto&& value, {struct.name}& to) {{\n"
            f"  for (auto field : value.get_object()) {{\n    std::string_view key = field.escaped_key();\n{read}  }}\n}}\n"
            f"inline void show(const {struct.name}& value) {{\n  putchar('{{');\n{write}  putchar('}}');\n}}\n")


structs = []
root = merge(None, json.load(open(sys.argv[1])), "Root", structs)
language = sys.argv[2]
# In C++, a type has to come before those that use it.
print("\n".join(declare(struct, language) for struct in (reversed(structs) if language == "cpp" else structs)))
