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

## Found along the way

- **`cold` spreads.** Marking the function that grows an array as rarely used made LLVM treat every
  function that always calls it the same way, and optimise those for size. Filling an array took twice
  as long. `noinline` was the right word.
- **Unoptimised is better for the sanitizer.** At `-O3`, LLVM removes some invalid accesses before
  AddressSanitizer is added, and a test that should fail passes.

The notes describe other projects in our own words. No code was copied from them.
