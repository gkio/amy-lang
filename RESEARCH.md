# Research

Before each part was written, the source of projects that do it well was read, and doubtful claims were
measured. The notes link to the exact lines and say which numbers were measured here and which were
only reported by others.

| Notes | Question |
| --- | --- |
| [Memory](docs/research/memory.md) | How do Rust, Swift, Koka, Nim, Roc, Hylo, Mojo and others manage memory, and what does it cost? |
| [Code generation](docs/research/codegen.md) | LLVM, Cranelift or C? What makes the output fast? |
| [Closures](docs/research/closures.md) | How can `xs.map(x => x * by)` cost as little as a loop, and which functions may outlive their variables? Built for functions passed as arguments; keeping them comes next. |
| [Errors](docs/research/errors.md) | How do compiled languages lower `throw` and `try`, and what should Amy's look like? Built, except for `finally` and errors that leave arrow functions. |
| [Concurrency and libraries](docs/research/concurrency-and-std.md) | How do the fastest maps, sorts, parsers, number formats and I/O work? |
| [Testing](docs/research/testing.md) | How do AVA, Rust, Go and Bun run tests, and which way of building them suits Amy? |
| [Making programs faster](docs/research/speed.md) | Where do existing programs lose time, what helped, and what did not? |
| [Performance](docs/performance.md) | Which costs grow faster than they should? What was decided, what is still open, and what is not worth trying again? |

## What it changed

- **Ownership, not reference counts.** Projects that remove counts at compile time still leave some in
  hot loops, and whether they do is hard to see in the source.
- **Bounds checks stay on.** Their measured cost was close to nothing. Checking every addition for
  overflow made a sum about eight times slower, so integers wrap.
- **The length and address of an array travel in registers.** If a loop reads them from memory again
  in every round, LLVM often cannot vectorise it.
- **Arrays grow like Rust's `Vec`**: they double, starting at 4 items, or 16 for bytes, which is the least that
  allocators give out anyway.
- **Files are read with plain `read`**, asking for one byte more than the file has. That saves the
  second call that normally finds the end. Memory mapping is unsafe if another program shortens the
  file. Reading in parallel helped only from about 16 MB.

- **Floats are printed with Schubfach**, an algorithm by
  [Raffaello Giulietti](https://drive.google.com/file/d/1IEeATSVnEE6TkrHlCYNY2GjaraBjOT4f). The code follows
  [the implementation by Alexander Bolz](https://github.com/abolz/Drachennest) closely. A newer
  method, used by `yyjson` and `zmij`, needs 6 ns where Schubfach needs 13, but laying out the text takes
  longer than either, and Schubfach handles `f32` and `f64` with the same 40 lines.

## What makes the fastest languages fast

24 languages were compared, from C and Fortran to Java and LuaJIT, by published measurements and by
[our own](BENCHMARKS.md).

- **Native languages tie in plain loops.** With the same algorithm, C, C++, Rust, Zig, D and Nim are mostly
  within 10 % of each other. Making overflow undefined, as C does, brings about nothing
  ([Lopes et al.](https://web.ist.utl.pt/nuno.lopes/pubs/ub-pldi25.pdf)).
- **Bounds checks cost little**: 0.3 % across [Google's servers](https://security.googleblog.com/2024/11/retrofitting-spatial-safety-to-hundreds.html).
  Single loops can lose much more, when a check stops LLVM from vectorising.
- **How memory is grouped matters more than the language.** Building trees takes C 4.2 seconds of processor time
  with a pool and 21.2 with one `malloc` per node
  ([Benchmarks Game](https://benchmarksgame-team.pages.debian.net/benchmarksgame/performance/binarytrees.html)).
- **Libraries decide the rest**: searching, hashing, sorting and JSON.

What follows from it, in this order. None of the gains has been measured in Amy.

1. Tell LLVM that storing an item cannot change the length or address of an array: up to 1.3x on arrays of arrays.
2. Fewer allocations for each string.
3. Closures that are always compiled into the function that gets them.
4. A map that keeps the order of insertion, with random constants in its hash.
5. Pools of nodes, linked by small indices.
6. JSON read straight into structs.
7. A vector type, then parallel loops without data races.

Not worth it: undefined overflow, leaving out bounds checks, a garbage collector or reference counts,
`io_uring`, and reordering float operations by default.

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
