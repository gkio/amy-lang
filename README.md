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
    if (line.length > best.line.length) best = { line: line.clone(), number: number }
    start = i + 1
    number++
  }
  return best
}

for (const path of args()) {
  const text = readFile(path)
  if (text == null) { print(`${path}: cannot be read`); continue }
  const best = longest(text)          // text is a string here, not `string | null`
  print(`${path}:${best.number}: ${best.line}`)
}
```

Memory is freed when its owner goes out of scope, and the compiler stops you from using it later:

```ts
let names = ["ann", "bo"]
const first = names[0]
names.push("cy")       // error: cannot change `names` here
print(first)
```

Without that check, `push` could move the array and leave `first` pointing at freed memory. Unlike in
Rust, there are no lifetimes or `&` to write. The price is that borrows cannot be stored in structs.

A web server:

```ts
import { serve } from "http"

let server = serve(8080)
if (server == null) panic("port 8080 is taken")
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
| `amy build file.amy -o out` | make a native binary |
| `amy ir file.amy` | show the generated LLVM IR |

`--sanitize` after the command makes the program report invalid memory accesses and leaks.

## Speed

Processor cycles compared with Amy on an Apple M1 Max: above 1, Amy is faster. Every program uses the same
algorithm in all languages and has to print the same result. [BENCHMARKS.md](BENCHMARKS.md) has the
method, the causes behind the differences, more languages and the raw data.

| | Rust | C++ | Go | Mojo | Bun | Node |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Recursive calls | 1.00 | 1.00 | 1.15 | 1.08 | 1.77 | 3.49 |
| Integer loop | 1.00 | 1.00 | 1.44 | 2.67 | 3.61 | 15.11 |
| Prime sieve | 0.98 | 1.18 | 1.07 | 1.07 | 1.36 | 1.71 |
| Quicksort | 0.98 | 1.00 | 1.10 | 1.06 | 1.87 | 2.13 |
| Matrix multiplication | 9.50 | **0.80** | 12.52 | 10.85 | 7.02 | 8.28 |
| Building strings | 1.52 | 1.17 | 2.50 | **0.78** | 3.21 | 5.92 |
| Searching, replacing, splitting | 1.72 | 1.64 | 1.91 | 1.27 | 1.59 | 3.22 |
| Counting words in 100 MB | 2.86 | 2.99 | 3.77 | 2.18 | 4.52 | 5.55 |
| Memory, prime sieve (Amy 6.4 MB) | 6.6 MB | 6.4 MB | 20 MB | 17 MB | 47 MB | 129 MB |

In most plain calculations Amy is as fast as Rust and C++, since LLVM compiles all three. Loops over arrays of
arrays are fast as they are usually written, where Rust needs a different way of writing them, and then is as fast.
In working with text, Amy has a faster library, and one loop that LLVM vectorises only in Amy's version. It is not
a thousand times faster than Bun, and for code like this nothing can be, since Bun compiles hot loops to
machine code too.

**Cold start.** A program that prints one line takes 4 ms, as in Rust and C++. From source, `amy run` takes 9 ms if
nothing changed since the last run and about 240 ms after a change; Bun takes 11 ms and Node 39 ms.

**Web server.** On one thread, Amy needs as many cycles per request as `hyper` for Rust, 18 % fewer than Bun and
44 % fewer than Node. It uses 1.7 MB of memory, Bun 44 MB. It gives its first answer 4 ms after it is started,
Bun after 12 ms, Hono after 17 ms, Elysia after 42 ms and Node after 57 ms.

## Status

| Works | Partly | Not yet |
| --- | --- | --- |
| numbers, strings, arrays, structs | `fs`: whole files, no reasons for errors | storing and returning functions |
| functions, arrow functions as arguments, generics, methods, `extend` | strings: bytes, no Unicode rules such as upper case | `throw` and `try` |
| ownership, borrows, automatic freeing | | maps, sets, sorting, JSON |
| `T \| null` with narrowing, `??` | | sockets, HTTP requests |
| modules, C functions | `http`: a server, without HTTPS or time limits | threads and async |
| `print`, `fs`, `process` | | formatter, language server, packages |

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
