# Research

Before each part was written, the source of projects that do it well was read, and doubtful claims were
measured. The notes link to the exact lines and say which numbers were measured here and which were
only reported by others.

| Notes | Question |
| --- | --- |
| [Memory](docs/research/memory.md) | How do Rust, Swift, Koka, Nim, Roc, Hylo, Mojo and others manage memory, and what does it cost? |
| [Code generation](docs/research/codegen.md) | LLVM, Cranelift or C? What makes the output fast? |
| [Concurrency and libraries](docs/research/concurrency-and-std.md) | How do the fastest maps, sorts, parsers, number formats and I/O work? |

## What it changed

- **Ownership, not reference counts.** Projects that remove counts at compile time still leave some in
  hot loops, and whether they do is hard to see in the source.
- **Bounds checks stay on.** Their measured cost was close to nothing. Checking every addition for
  overflow made a sum about eight times slower, so integers wrap.
- **The length and address of an array travel in registers.** If a loop reads them from memory again
  in every round, LLVM often cannot vectorise it.
- **Arrays grow like Rust's `Vec`**: they double, starting at 4 items, or 8 for bytes.
- **Files are read with plain `read`**, asking for one byte more than the file has. That saves the
  second call that normally finds the end. Memory mapping is unsafe if another program shortens the
  file. Reading in parallel helped only from about 16 MB.

- **Floats are printed with Schubfach**, an algorithm by
  [Raffaello Giulietti](https://drive.google.com/file/d/1IEeATSVnEE6TkrHlCYNY2GjaraBjOT4f). The code follows
  [the implementation by Alexander Bolz](https://github.com/abolz/Drachennest) closely. A newer
  method, used by `yyjson` and `zmij`, needs 6 ns where Schubfach needs 13, but laying out the text takes
  longer than either, and Schubfach handles `f32` and `f64` with the same 40 lines.

## Found along the way

- **`ecvt` is not exact on Linux.** The first version printed floats with it. On macOS every test
  passed, and Linux printed the largest `f64` as a number that reads back as infinity.
- **Rust and JavaScript round ties differently.** 1125899906842624.25 lies exactly between two decimals of
  the shortest length. Rust prints the one ending in 3, JavaScript the even one, and so does Amy.
- **Closing a connection can destroy an answer.** If the client is still sending when the server closes, the
  system discards what the client has not read yet. The server now says that it is done, and reads until
  the client closes.
- **`poll` makes idle connections expensive.** On macOS it builds a temporary `kqueue` for every call. With
  1,000 idle connections, a request took the server 81,900 cycles, and 35,700 with a permanent `kqueue`.
- **macOS drops a connection when a program has no room for more open files.** `accept` fails, and the client
  sees its connection reset instead of waiting.
- **A client that leaves can cost a whole processor.** `poll` reports its socket as broken every time, so a
  server that keeps waiting to send the rest of an answer never sleeps again.
- **`cold` spreads.** Marking the function that grows an array as rarely used made LLVM treat every
  function that always calls it the same way, and optimise those for size. Filling an array took twice
  as long. `noinline` was the right word.
- **Unoptimised is better for the sanitizer.** At `-O3`, LLVM removes some invalid accesses before
  AddressSanitizer is added, and a test that should fail passes.

The notes describe other projects in our own words. One function in Amy follows
someone else's code: the one that finds the digits of a float, see [LICENSES](LICENSES).
