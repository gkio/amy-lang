# Amy

A small language with the syntax of JavaScript and TypeScript that compiles to native machine code.
It has static types, no garbage collector and no runtime to install, and it catches memory mistakes
when you compile.

**Amy is an early experiment.** It runs real programs, but a lot is [still missing](#status) and
anything may change.

```ts
import { readFile } from "fs"
import { args } from "process"

struct Longest { line: string, number: i64 }

function longest(text: string): Longest {
  let best: Longest = { line: "", number: 0 }
  let start = 0
  let number = 1
  for (let i = 0; i < text.length; i++) {
    if (text[i] != "\n") continue
    const line = text.slice(start, i)
    if (line.length > best.line.length) best = { line: line, number: number }
    start = i + 1
    number++
  }
  return best
}

for (const path of args()) {
  try {
    const best = longest(readFile(path))
    print(`${path}:${best.number}: ${best.line}`)
  } catch (e) { print(e) }             // cannot open notes.txt: No such file or directory
}
```

Memory is freed when its owner goes out of scope, without a garbage collector. Text can be used wherever you
like. For arrays and structs, the compiler stops you from using what may be gone:

```ts
const rows = [["ann"], ["bo"]]
const first = rows[0]
rows.push(["cy"])      // error: cannot change `rows` here
print(first)
```

Without that check, `push` could move the array and leave `first` pointing at freed memory. Unlike in
Rust, there are no lifetimes, `&` or `&mut` to write. The price is that borrows cannot be stored in structs.

A web server:

```ts
import { serve } from "http"

let server = try serve(8080)
while (true) {
  const request = server.next()
  server.respond(request, `You asked for ${request.path()}`)
}
```

## Try it

You need [Rust](https://rustup.rs) 1.88 or later and `clang`. macOS and Linux are tested.

```sh
git clone https://github.com/gkio/amy-lang && cd amy-lang
cargo build --release
./target/release/amy run examples/wc.amy README.md
```

| Command | |
| --- | --- |
| `amy run file.amy [args]` | compile if anything changed, and run |
| `amy watch file.amy [args]` | the same, and again whenever a file of the program changes |
| `amy build file.amy -o out` | make a native binary |
| `amy ir file.amy` | show the generated LLVM IR |

`--sanitize` after the command makes the program report invalid memory accesses and leaks.

## Speed

Processor cycles compared with Amy on an Apple M1 Max: above 1, Amy is faster. Every program uses the same
algorithm in all languages and has to print the same result. [BENCHMARKS.md](BENCHMARKS.md) has the
method, the causes behind the differences, more languages and the raw data.

| | Rust | C++ | Go | Mojo | Bun | Node |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Recursive calls | 1.00 | 1.00 | 1.14 | 1.09 | 1.78 | 3.48 |
| Integer loop | 1.00 | 1.01 | 1.45 | 2.67 | 3.69 | 15.09 |
| Prime sieve | 0.99 | 1.18 | 1.08 | 1.08 | 1.38 | 1.72 |
| Quicksort | 0.98 | 1.00 | 1.12 | 1.07 | 1.88 | 2.14 |
| Matrix multiplication | 9.61 | **0.81** | 12.73 | 10.97 | 7.31 | 8.45 |
| Building strings | 1.53 | 1.18 | 2.74 | **0.79** | 2.91 | 6.12 |
| Searching, replacing, splitting | 1.70 | 1.57 | 1.78 | 1.13 | 1.64 | 3.11 |
| Counting words in 100 MB | 2.99 | 3.06 | 4.00 | 2.17 | 4.81 | 5.87 |
| Memory, prime sieve (Amy 6.4 MB) | 6.6 MB | 6.4 MB | 20 MB | 17 MB | 37 MB | 129 MB |

In most plain calculations Amy is as fast as Rust and C++, since LLVM compiles all three. Loops over arrays of
arrays are fast as they are usually written, where Rust needs a different way of writing them, and then is as fast.
In working with text, Amy has a faster library, and one loop that LLVM vectorises only in Amy's version. It is not
a thousand times faster than Bun, and for code like this nothing can be, since Bun compiles hot loops to
machine code too.

**Cold start.** A program that prints one line takes 5 ms, as in Rust and C++. From source, `amy run` takes 11 ms if
nothing changed since the last run and about 240 ms after a change; Bun takes 19 ms and Node 48 ms.

**Web server.** On one thread, Amy needs somewhat fewer cycles per request than `hyper` for Rust, 22 % fewer than Bun and
50 % fewer than Node. It uses 1.7 MB of memory, Bun 28 MB. It gives its first answer 5 ms after it is started,
Bun after 18 ms, Hono after 23 ms, Elysia after 52 ms and Node after 63 ms.

## Status

| Works | Partly | Not yet |
| --- | --- | --- |
| numbers, strings, arrays, structs | `fs`: whole files | storing and returning functions |
| functions, arrow functions as arguments, generics, methods, `extend` | strings: bytes, no Unicode rules such as upper case | maps, sets, sorting, JSON |
| ownership, borrows, automatic freeing | `throw`, `try`, `catch`: no `finally` yet, and not out of arrow functions | sockets, HTTP requests |
| `T \| null` with narrowing, `??` | `http`: a server, without HTTPS or time limits | threads and async |
| modules, C functions, `print`, `process` | | formatter, language server, packages |

## Documentation

- [SPEC.md](SPEC.md): the language
- [ARCHITECTURE.md](ARCHITECTURE.md): how the compiler works, and why
- [RESEARCH.md](RESEARCH.md): what was learned from other compilers and libraries
- [BENCHMARKS.md](BENCHMARKS.md): measurements

## Tests

`cargo test` compiles and runs the programs in `tests/cases`, most of them a second time with memory
checks. It talks to a web server over plain sockets, with split, malformed, oversized and randomly damaged requests. It also
runs hundreds of random programs that move, borrow and free values, compares the
printing and reading of floats with Rust, and compiles the code blocks in this file and the spec.

MIT licensed. The function that finds the digits of a float follows code under the
[Boost Software License](LICENSES/Drachennest.txt).
