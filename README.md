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
| `amy watch file.amy [args]` | run, and again whenever a file of the program changes; compiled without optimizing, to start sooner |
| `amy build file.amy -o out` | make a native binary |
| `amy ir file.amy` | show the generated LLVM IR |

`--sanitize` after the command makes the program report invalid memory accesses and leaks.

## Speed

Processor cycles compared with Amy on an Apple M1 Max: above 1, Amy is faster. Every program uses the same
algorithm in all languages and has to print the same result. [BENCHMARKS.md](BENCHMARKS.md) has the
method, the causes behind the differences, more languages and the raw data.

| | Rust | C++ | Go | Mojo | Bun | Node |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Recursive calls | 1.00 | 1.00 | 1.14 | 1.09 | 1.78 | 3.49 |
| Integer loop | 1.00 | 1.00 | 1.44 | 2.67 | 3.67 | 15.13 |
| Prime sieve | 0.98 | 1.18 | 1.07 | 1.07 | 1.35 | 1.72 |
| Quicksort | 0.98 | 1.00 | 1.11 | 1.06 | 1.89 | 2.14 |
| Matrix multiplication | 9.56 | **0.82** | 12.66 | 10.97 | 7.28 | 8.44 |
| Building strings | 2.49 | 1.97 | 4.21 | 1.34 | 5.26 | 10.82 |
| Printing 2 million lines | 27.97 | 13.60 | 28.10 | 26.68 | 33.05 | 48.61 |
| Searching, replacing, splitting | 1.69 | 1.58 | 1.73 | 1.15 | 1.59 | 3.08 |
| Counting words in 100 MB | 2.88 | 2.99 | 3.84 | 2.25 | 4.65 | 5.53 |
| Memory, prime sieve (Amy 6.4 MB) | 6.6 MB | 6.4 MB | 20 MB | 17 MB | 37 MB | 129 MB |

In most plain calculations Amy is as fast as Rust and C++, since LLVM compiles all three. Loops over arrays of
arrays and printing are fast as they are usually written. Rust needs a different way of writing them; tuned by hand, it
is faster than Amy in matrix multiplication and counting words. In working with text, Amy has a faster library. It is
not a thousand times faster than Bun, and for code like this nothing can be, since Bun compiles hot loops to machine code
too.

**A larger program.** [What does a function use?](examples/calls/README.md) reads the 4,821 files of VS Code and
connects their functions in 0.48 s with 72 MB, on one core. TypeScript 7 in Go takes as long only to read and parse
them, on several cores and with 964 MB.

**Cold start.** A program that prints one line takes 3 ms, as in Rust and C++. From source, `amy run` takes 8 ms if
nothing changed since the last run and about 50 ms after a change; Bun takes 14 ms and Node 36 ms.

**JSON.** Amy reads JSON straight into structs at 0.9 to 1.5 GB a second on one core. simdjson for
C++ is up to 64 % faster on two of three files, and sonic-rs up to 9 %; on the one full of numbers, Amy is the fastest.
Bun is 4 to 30 % slower than Amy, and Go's own library needs 9 to 10 times as long.

**Web server.** On one thread, Amy answers 96,512 requests a second, `hyper` for Rust 89,424, Bun 75,872 and Node 54,064.
It uses 1.8 MB of memory, Bun 31 MB, and gives its first answer 4 ms after it is started, Bun after 15 ms.

## Status

| Works | Partly | Not yet |
| --- | --- | --- |
| numbers, strings, arrays, structs, enums | `fs`: whole files, folders | storing and returning functions |
| functions, arrow functions as arguments, generics, methods, `extend` | strings: bytes, no Unicode rules such as upper case | sets, regular expressions |
| `Map`, sorting, constants | `Map`: what `get` returns cannot be changed in place | copying, comparing and printing whole structs |
| ownership, borrows, automatic freeing | `throw`, `try`, `catch`: no `finally` yet, and not out of arrow functions | sockets, HTTP requests |
| `T \| null` with narrowing, `??`, `type Shape = Circle \| Square`, `switch` | `http`: a server, without HTTPS or time limits | threads and async |
| modules, C functions, `print`, `process` | `JSON`: into and out of known types, not enums or `A \| B` | formatter, language server, packages |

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
