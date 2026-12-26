---
name: amy-lang
description: The Amy programming language - compiled, JavaScript syntax, static types, ownership instead of a garbage collector; files end in `.amy`, the command is `amy`. Use when writing, reading, reviewing, testing, debugging, profiling or translating `.amy` code, when an `amy` compiler error needs explaining, or when using `amy run`, `amy test`, `amy tla`, `amy profile` or Amy's standard library.
---

# Amy

Amy has the **syntax** of JavaScript and TypeScript. The rest differs: numbers are `i64` or `f64`, every array and struct
has one owner, errors are part of a function's type, and there is no `async`. It is not in your training data, so take
types, methods and modules from these files. **A method or module that [library.md](references/library.md) does not list
does not exist.**

## How to work

1. Write a small piece and run it: `amy run file.amy [args]`. Compiling takes about 50 ms, so run often.
2. The compiler reports the first mistake of most functions, with the line and often a second place ("it was moved here").
   Fix that one and run again. Look up a message you do not understand in [errors.md](references/errors.md).
3. Not sure about a detail? Ask the compiler, not your memory: `amy -e 'print("a,b".split(",").length)'`.
4. Tests go into `name.test.amy` next to `name.amy`; `amy test` runs all of them. Only the file being run can have
   statements at the top level, so keep logic in a file that tests can import, and `args()`, printing and `quit` in another.
5. To make a program faster or smaller, measure first: `amy profile run file.amy`, see [tools.md](references/tools.md).
6. Code that must not allocate or copy more than now? Say so in a test: `t.within({ allocations: 0, copies: 0 }, () => work())`. For a
   whole program, save a profile and compare with it, see [tools.md](references/tools.md).

## What to write instead

| JavaScript habit | Amy |
| --- | --- |
| `console.log(a, b)`, `console.error(x)` | `print(x)` takes one value: ``print(`${a} ${b}`)``; `printError(x)` |
| `number`, `boolean`, `any`, `undefined` | `i64`, `f64`, `u8` ...; `bool`; no `any`; only `null`, and only in `T \| null` |
| `interface P { x: number }`, `type P = { }`, `class P { constructor }` | `struct P { x: i64, name: string }` with methods inside; no inheritance. An `interface` lists methods, for `<T extends P>` |
| `const p = { x: 1 }` | say which struct: `const p: P = { x: 1 }` or `{ x: 1 } as P` |
| `let x = null`, `let x: i64` | `let x: i64 \| null = null`, `let x = 0`: a type and a value. `const xs = []` is fine if a `push` follows that says what is in it |
| `"a" \| "b"`, `{ kind: "circle" }` | `enum`, or `type Shape = Circle \| Square` with `switch (shape) { case Circle: ... }` |
| `if (text)`, `a \|\| b`, `!list.length` | conditions are `bool`: `text != ""`, `a ?? b`, `list.length == 0` |
| `a?.b` | `if (a != null) print(a.b)`. `a.b != null && a.b.c == 1` works until something may change `a`; for `xs[i].b` and `f().b`, first `const b = xs[i].b` |
| `3 / 2.0`, `n * 1.5` with an integer `n` | `n as f64 * 1.5`; no number converts to a float by itself, except a literal: `const x: f64 = 3` |
| `[...xs, x]`, `{ ...o }`, `const { a = 1 } = o` | no spread, and no defaults in patterns: `push`, name the fields. `const { a, b } = o` and `const [a, b] = pair` work |
| `for (const c of text)`, `text[i]` as text | `for (const c of text.characters())`; `text[i]` is a byte (`u8`), and one character of ASCII text is `text.slice(i, i + 1)` |
| `s.slice(-2)`, `s.slice(0, 99)` | both ends have to be inside: `s.slice(s.length - 2)`; otherwise the program stops |
| `xs.indexOf(x) === -1`, `s.indexOf(x) < 0` | `indexOf` returns `null` if there is none: `xs.indexOf(x) == null` |
| `xs.shift()` | an index of the first item that counts up, or `xs.remove(0)` if there are few |
| `xs.sort()` as a value, `xs.sort()` for numbers | sorts in place, returns nothing: `xs.sort((a, b) => a - b)`; only `string[]` needs no function |
| `m.get(k).push(x)`, `m[k]`, `m.keys()` | keep an index, see [below](#ownership); `m.get(k)`; `for (const [k, v] of m)` |
| `parseInt("80x")` is `80` | it is `null`, as for all text that is not only a number |
| `async`, `await`, `Promise.all` | plain calls; `parallelMap`, `Group` and channels, see [concurrency.md](references/concurrency.md) |
| `throw "text"`, `try { }` around anything, `finally` | `throw new Error(message, code)`; `try` only where something can fail; no `finally` |
| `Math.max`, `Math.floor`, `process.argv` | `import { max, floor } from "math"` for `f64`, `a.max(b)` for whole numbers; `import { args, quit } from "process"` |
| a function inside a function, `function` as a value | `const add = (x: i64) => { sum += x }`; it cannot call itself |
| `let i = 0, j = 0`, `x = i++`, `a ** b`, `>>>`, `var`, `do` | one variable each, `i++` only as a statement; the others do not exist |
| `import x from`, `import * as`, `a as b`, `"./file.amy"` | `import { a } from "./file"`, only this form and without the ending |

## A whole program

```ts
import { readFile } from "fs"
import { args, quit } from "process"

struct Count { name: string, lines: i64 = 0 }

// It can fail, and `try` passes the failure on. An exported function has to say `throws`.
export function countLevels(path: string): Count[] throws {
  const counts: Count[] = []
  const places = new Map<string, i64>()              // name -> index into `counts`
  for (const line of try readFile(path).split("\n")) {
    const end = line.indexOf(" ")
    if (end == null) continue                        // from here on, `end` is an i64
    const name = line.slice(0, end)
    let place = places.get(name) ?? -1
    if (place < 0) {
      place = counts.length
      places.set(name, place)
      counts.push({ name })
    }
    counts[place].lines += 1
  }
  counts.sort((a, b) => a.lines != b.lines ? b.lines - a.lines : a.name < b.name ? -1 : 1)
  return counts
}

const words = args()
if (words.length != 1) {
  printError("usage: levels <file>")
  quit(2)
}
try {
  for (const count of countLevels(words[0])) print(`${count.name} ${count.lines}`)
} catch (e) {
  printError(e)                                      // cannot open x.log: No such file or directory
  quit(1)
}
```

## Ownership

**Numbers, `bool`, enums, structs made of these, and all text can be used freely.** The rules are for arrays, maps,
channels, and structs or types that contain one of them or a `string`: these have one owner and are never copied silently.

| You want to | Write |
| --- | --- |
| read or change what the caller has | a plain parameter: `function add(list: string[])`; `mut list` if the function is exported |
| keep, store or return a parameter | `own list: string[]`; the caller no longer has it |
| give a parameter another value, or change a number or text of the caller | `mut n: i64`, called as `f(mut n)` |
| look at a part | `const row = grid[0]` borrows it; changing `row` changes `grid` |
| have a value of your own | `let b = a` moves it, and `a` is gone |
| return a part without copying | `: ref string[]` as the type of the result |
| copy anything | `x.clone()`: arrays, structs and texts, with all that is in them |
| share state between functions | a `let` at the top level of the file, which its functions can use and change |
| take something out of an array | `xs.remove(i)`, `xs.keep(x => !x.done)` or `pop()`; `xs.insert(i, x)` puts one in |
| change a value in a map | `m.getOrInsert(key, 0) += 1`, or change what `m.get(key)` returned |

While a borrow is still used later, its source cannot be changed:

```ts
const grid = [[1, 2], [3, 4]]
const first = grid[0]
grid.push([5, 6])                // error: cannot change `grid` here
print(first)
```

Use `first` for the last time before the `push`, or keep the index `0` instead of the row.

Borrows cannot be stored in structs or arrays: store an index, or a copy of the text. Only a `ref struct` holds borrows, see
[language.md](references/language.md#newer-parts). Functions see only constants from
outside: pass everything else as a parameter, or make it a field of a struct with methods.

## Does not exist

- **In the language**: spread, `finally`, classes, closures that change what they keep, `Shape[]` for an interface.
- **In the library**: sets (use `Map<string, bool>`), regular expressions, upper and lower case beyond ASCII, random numbers,
  time of day, environment variables, starting other programs, HTTP requests to others, HTTPS, appending to files.
  [library.md](references/library.md#not-there) has short replacements for most of these.
- **As a tool**: formatter, package manager, Windows.

## Read when you need it

| File | Read it |
| --- | --- |
| [language.md](references/language.md) | before the first larger program, and for unions, `null`, closures, generics, methods, errors |
| [library.md](references/library.md) | before you call anything not shown here: strings, arrays, maps, JSON, files, log, math, time, terminal, sound |
| [ui.md](references/ui.md) | for desktop programs with a window |
| [html.md](references/html.md) | for windows written with tags, as in HTML, and for motion |
| [concurrency.md](references/concurrency.md) | for threads, tasks, channels, TCP, and any web server |
| [errors.md](references/errors.md) | when a message of the compiler or a stopped program does not explain itself |
| [tools.md](references/tools.md) | for tests, checking every state with `amy tla`, the profiler, `--sanitize`, `build`, editors and scripts that call `amy` |
| [unsafe.md](references/unsafe.md) | to call C, and to make a library for C |
