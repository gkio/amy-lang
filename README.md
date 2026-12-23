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
| `amy run file.amy [args]` | compile and run |
| `amy build file.amy -o out` | make a native binary |
| `amy ir file.amy` | show the generated LLVM IR |

`--sanitize` after the command makes the program report invalid memory accesses and leaks.

## Speed

Fastest of 6 runs on an Apple M1 Max. Every program is written the same way in all three
languages and has to print the same result. [BENCHMARKS.md](BENCHMARKS.md) has the method, the causes
behind the differences and the raw data.

| | Amy | Rust | Bun | Amy memory | Bun memory |
| --- | ---: | ---: | ---: | ---: | ---: |
| Recursive calls | 119 ms | 120 ms | 211 ms | 1.6 MB | 24 MB |
| Integer loop | 135 ms | 135 ms | 482 ms | 1.6 MB | 25 MB |
| Prime sieve | 273 ms | 221 ms | 309 ms | 6.4 MB | 47 MB |
| Quicksort | 390 ms | 381 ms | 723 ms | 42 MB | 114 MB |
| Building strings | 155 ms | 233 ms | 278 ms | 118 MB | 616 MB |
| Searching, replacing, splitting | 151 ms | 252 ms | 212 ms | 297 MB | 319 MB |
| Counting words in 100 MB | 58 ms | 175 ms | 285 ms | 97 MB | 120 MB |

As a web server on one thread, Amy needs 10.7 µs of processor time per request, `hyper` for Rust 8.9 µs
and Bun 12.5 µs, with 1.8, 3.6 and 47 MB of memory.

Amy is about as fast as Rust, which is the goal: both use LLVM. It is not a thousand times faster than
Bun, and for code like this nothing can be, since Bun compiles hot loops to machine code too.

## Status

| Works | Partly | Not yet |
| --- | --- | --- |
| numbers, strings, arrays, structs | `fs`: whole files, no reasons for errors | closures, `map` and `filter` |
| functions, generics, methods, `extend` | strings: bytes, no Unicode rules such as upper case | `throw` and `try` |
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
