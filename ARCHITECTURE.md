# Architecture

The compiler is written in Rust and has no dependencies. It turns a program into LLVM IR as text and
hands that to `clang`, which optimises and links it.

```
source → tokens → syntax tree → typed tree → typed tree with explicit drops → LLVM IR → clang → binary
         lex.rs    parse.rs      check/       check/own.rs                     codegen.rs
```

| File | Job |
| --- | --- |
| `build.rs` | loads files and their imports, runs the steps, calls `clang` |
| `cache.rs` | keeps the programs `amy run` has built, until nobody ran them for five days |
| `watch.rs` | runs a program again whenever one of its files changes |
| `lex.rs`, `parse.rs`, `ast.rs` | text to syntax tree |
| `check.rs`, `check/body.rs`, `check/call.rs` | names, types, generics, narrowing of `T \| null` |
| `check/fail.rs` | `throw`, `try` and `catch` |
| `check/closure.rs` | arrow functions, and which outer variables they use |
| `check/own.rs` | who owns what, which borrows are in the way, where values are dropped |
| `types.rs`, `layout.rs`, `hir.rs` | types, their memory layout, the typed tree |
| `codegen.rs`, `powers.rs` | typed tree to LLVM IR, and the powers of ten for printing floats |
| `std/*.amy` | the standard library, written in Amy and built into the compiler |
| `std/http/system.*.amy` | what differs between macOS and Linux; the compiler contains the one for its system |

## Decisions

**LLVM through `clang`.** The goal is code as fast as Rust's, and LLVM is how Rust gets there.
Writing text means no bindings, no matching LLVM version to install and output that can be read.
The price is build time: of the 61 ms it takes to build a program that prints one word, 58 are spent in
`clang`, and of the 109 ms for `examples/wc.amy`, 105. So `amy run` builds a program only once: the name of
the executable is a hash of the LLVM IR and of the `clang` command. Everything before `clang` runs every
time, which takes a few milliseconds and leaves no question about which files a program depends on.

**LLVM is told what it cannot see.** Every read of the address or length of an array carries a tag, and so does
every access to a number in an array or a struct. LLVM then knows that changing a number cannot change a
length. For the inner loops over arrays of arrays, the first round is generated separately, because LLVM may not
look up a row before the loop if a check in front of it can end the program. Such a loop is generated twice.
Together this makes a matrix multiplication ten times faster. A wrong tag would silently break programs, so
only these two kinds of access have one, and a test compares random programs with and without optimisation.

**One owner per value.** The alternatives were a garbage collector, which costs memory and pauses, and
reference counting, which costs work on every copy and leaks cycles. With owners, freeing is decided
at compile time and costs nothing extra.

**No lifetime annotations.** Borrows live in local variables only, and a returned borrow counts as
borrowed from every borrowed argument. This rejects some correct programs that Rust accepts with
annotations. It keeps the rules short, and every function can be checked on its own.

**No drop flags.** If a value is moved in one branch, the compiler drops it at the end of the other. So
at every point it is known whether a variable holds a value, and nothing has to be remembered while
the program runs.

**Generics are compiled per type**, as in Rust and C++. Generic code is as fast as if written by hand.
Its body is checked once for each type it is used with. An error in it therefore shows up only where
it is used, and the message names the type.

**An arrow function is a struct of borrows.** Its fields are the outer variables it uses, and its body becomes a
function that gets this struct as an extra argument. The ownership pass then needs no rules of its own for
closures: making one borrows its fields, and passing one twice is passing a `mut` borrow twice. Every arrow has
its own type, and a parameter that is a function is a hidden type parameter. So the code calling it is
compiled for that one arrow, and LLVM builds it in. The price is more code: each `map` in a program is compiled
separately.

**An error is a second result.** A function that can fail returns the address of an error in a register next to its
value, or null, and every call of it is followed by one branch. The alternative, unwinding the stack as C++ does, costs
nothing until something fails and then over 100 times more ([sources](docs/research/errors.md)). It also needs tables
and a runtime. Here a parser needs as
many cycles as the same one that ends the program instead (577 and 578 million; Rust 593 for both). In the worst case, a
function that does nothing but call itself, the branches take 40 % more, and Rust's `Result` 30 %.

**`try` is written in front of calls that can fail.** The compiler knows which ones can, so it could do without. But then
every call might leave the function, and nobody could see where.

**Arrays, strings and `T | null` are ordinary structs** in `std/core.amy`. The compiler knows how to
write their types and literals, and little else: copying, moving and freeing them uses the same code
as any other struct.

**A borrowed array is an address and a length.** A slice therefore costs nothing, and string literals
and parts of strings need no copy.

**Whole programs.** Only functions the program can reach are compiled, together, so LLVM can inline
anything.

## What keeps it correct

The ownership rules carry the promise of memory safety, so most of the testing is aimed at them.

- **The rewrite is explicit.** `own.rs` turns every drop into a visible operation, and the code
  generator adds none of its own.
- **Cases.** `tests/cases` has a program for each rule, including one that has to be rejected for each
  way to break it. Accepted programs also run with AddressSanitizer and a leak check, unoptimised,
  because LLVM deletes some invalid accesses before the sanitizer can see them.
- **Random programs.** `tests/ownership_fuzz.rs` writes functions that move, borrow, replace and free
  values at random, and call others that fail at times. Whatever the compiler accepts has to run without an invalid access or a leak, and
  has to print the same when optimised. This matters because the rules are also passed to LLVM as
  `noalias` and `readonly`, and a wrong promise there breaks only optimised programs.
- **Planted bugs.** To check that the random programs can find mistakes at all, 22 bugs were put into
  the compiler one at a time. Some went unnoticed at first; the generator was extended until it found
  each of them. Four more were planted when closures were added and six with errors, and each was noticed. It has also found a real
  one: a borrow that was lost when taking an item of a returned slice.

Floating-point numbers are checked separately: `tests/floats.rs` prints tens of thousands of them, chosen
around the borders of the algorithm and at random, and compares the digits with Rust's.

This is testing and not a proof. Code in `unsafe` blocks, including the standard library, is trusted.

## Known limits

- A `T | null` always takes extra space for a flag, even where a spare value such as a null address
  would do.
- A closure borrows whole variables. `this.items.forEach(x => { this.sum += x })` is refused, although the two
  fields have nothing to do with each other.
- Functions that take functions are only checked when they are used, like generic ones.
- Values cannot be moved out of a field; the whole struct has to be taken apart by a method.
- The compiler stops at 65,536 generic instances or 32 nested types, instead of running forever.
