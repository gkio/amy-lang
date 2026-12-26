# jsparse

Reads JavaScript, TypeScript, JSX and TSX, also `.d.ts` files, and makes a complete syntax tree. It is written in Amy, for
other Amy programs to import. On an M1 Max it reads 500 MB of source code per second on one core, and needs about half as much
memory as the most economical other parser: [measurements](../../BENCHMARKS.md#parsing-javascript-and-typescript).

Copy this folder next to your program:

```ts
import { check } from "./jsparse/check"
import { parse } from "./jsparse/parse"
import { Goal, Language } from "./jsparse/scan"
import { Kind, Tree } from "./jsparse/tree"

/// The names of all functions that a program declares.
function functions(tree: Tree): string[] {
  const names: string[] = []
  for (let node = 0; node < tree.nodes.length; node++) {
    if (tree.kind(node) != Kind.Function) continue
    const first = tree.firstPart(node)
    if (tree.kind(first) == Kind.Name) names.push(tree.source(first))
  }
  return names
}

const tree = parse("export function add(a: number, b: number) { return a + b }", Language.TypeScript, Goal.Module)
const problem = check(tree, Language.TypeScript)
if (problem != null) panic(`${problem.at}: ${problem.message}`)
for (const name of functions(tree)) print(name)              // add
```

| Function | |
| --- | --- |
| `parse(text, language, goal)` | The tree of a text. If it is no program, `tree.problem` has the place and the reason, and the rest of the tree means nothing. |
| `parseAgain(tree, language, goal)` | The same for the text that is in `tree.text` now. It uses the memory of that tree again, which is best for many files. |
| `check(tree, language)` | What else is wrong, or `null`: see [below](#what-is-wrong). It returns `tree.problem` too, so one question is enough. |
| `toJson(tree, typescript, parens)` | The tree as ESTree JSON. With `typescript`, it is as TypeScript-ESLint makes it, otherwise as Acorn does. `parens` keeps parentheses as nodes. |

**Many files** are read on all cores at once, since a parser shares nothing with another:

```ts
import { readFile } from "fs"
import { args } from "process"
import { parse } from "./jsparse/parse"
import { Goal, Language } from "./jsparse/scan"

function size(path: string): i64 throws { return parse(try readFile(path), Language.Tsx, Goal.Either).nodes.length }

let nodes = 0
for (const count of try args().parallelMap(path => try size(path))) nodes += count
print(nodes)
```

On the 8 fast cores of an M1 Max, that is 4 to 5 times as fast as one thread: 65 instead of 275 ms for the 6,203 files of VS Code,
with reading them. One file is always read by one thread, as what a `/` means depends on everything in front of it.

`Language` is `JavaScript`, `Jsx`, `TypeScript`, `Tsx` or `Declarations` (`.d.ts`). `Goal` is `Script`, `Module`, or `Either`:
then a text is a module if it imports or exports something. There is no other setting.

## The tree

All nodes are in one list, `tree.nodes`, each with 12 bytes: its kind, flags, where it starts and how long it is. A node is a
number, its place in that list, and 0 stands for none.

**The parts of a node are in front of it**, each with its own parts in front, and the program is the last. So a loop from
the start meets every part before what it belongs to, and a loop from the end the other way round. Neither calls itself, so no
text is too deep for them.

```text
a + f(b)      1 Name a    2 Name f    3 Name b    4 Call    5 Binary
```

| | |
| --- | --- |
| `tree.root()` | the program |
| `tree.kind(node)`, `tree.flags(node)`, `tree.has(node, flag)` | what it is; the comments at `Kind` in [tree.amy](tree.amy) say for each kind which parts and flags it has |
| `tree.start(node)`, `tree.end(node)`, `tree.source(node)` | where it is, in bytes, and the text there |
| `tree.parts(node)` | its parts, in the order of the text |
| `tree.last(node)`, `tree.before(node, part)`, `tree.firstPart(node)` | the same one by one from the back, without an array |
| `tree.nodes[node].first` | the first node that is anywhere below it: all from there to `node` belong to it |
| `tree.comments` | all comments, in the order of the text |

Names, numbers and texts stay as they were written. `unescaped(source)` from `characters.amy` gives the meaning of `\u0061`.

## What is wrong

It stops at the first mistake. `check` goes through the finished tree and finds what depends on something further away:
strict code, `break` without a loop, `await` where nothing can wait, private names, regular expressions, and where TypeScript
allows its modifiers and declarations. It needs 50 to 70 % of the time of `parse`. Bundlers and others who trust their
programs can leave it out.

**Not covered:** what needs scopes, such as a name that is declared twice, and what needs types. Scopes are in [`jsmodel`](../jsmodel/README.md), which does not look for these mistakes yet. Of the 4,802 wrong programs in
Test262, `check` finds 4,602, and the other 200 all need scopes. Oxc, Yuku and SWC Next have a pass of their own for these as well.

It never crashes and never reads anything that is not its own, whatever the text is: half a million randomly damaged programs
were read with memory checks. Bytes that are not
UTF-8 are an error, except in comments, texts and regular expressions, where they stay as they are.

**How deep it goes:** what is nested in more than 2,000 levels is an error. That many need up to 1.3 MiB of the stack, which every
normal thread has. A [light task](../../SPEC.md) has only 256 KiB, enough for about 400 levels, and stops the program with a
message beyond that. Long chains such as `a + b + c` or `a.b.c` are no levels and can have any length.

## Where it differs from Oxc

Both make the trees of Acorn and TypeScript-ESLint. For the 6,203 files of VS Code 1.105.0, they are the same but for four files:
these have two parameters with the same name in strict code, which Oxc leaves to its second pass.

- `<!--` and `-->` are no comments in TypeScript files, as TypeScript itself sees it. In scripts they are.
- `check` is stricter on regular expressions, labels, `super` and names in strict code, which Oxc finds in its second pass.
- `\u{…}` in names keeps the character behind it. TypeScript's own tree loses it.

## The files

| File | |
| --- | --- |
| `parse.amy` | makes the tree |
| `scan.amy` | the parts of the text, and what both know: `Language`, `Goal`, `Parser` |
| `tree.amy` | the tree and its kinds of nodes |
| `check.amy`, `typescript.amy`, `regex.amy` | what is wrong although there is a tree: in general, in TypeScript, in regular expressions |
| `estree.amy` | writes ESTree JSON |
| `token.amy`, `characters.amy` | kinds of tokens; what single characters mean |
| `tables.amy` | tables for the scanner, made by `make_tables.py` |

`cargo test --test jsparse` checks 141 trees, the messages, damaged and deep programs. `python3 benchmarks/jsparse/conform.py`
compares all 58,160 trees of Test262, TypeScript and acorn-jsx, see [there](../../benchmarks/jsparse/README.md).
