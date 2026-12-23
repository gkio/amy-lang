# Architecture

The compiler is written in Rust. Its only dependency is `serde_json`, for the language server. It turns a
program into LLVM IR as text and hands that to `clang`, which optimises and links it.

```
source → tokens → syntax tree → typed tree → typed tree with explicit drops → LLVM IR → clang → binary
         lex.rs    parse.rs      check/       check/own.rs                     codegen.rs
```

| File | Job |
| --- | --- |
| `build.rs` | loads files and their imports, runs the steps, calls `clang` |
| `cache.rs` | keeps the programs `amy run` has built, until nobody ran them for five days |
| `load.rs` | runs object files from memory on Macs with Apple's processors |
| `watch.rs`, `events.rs` | runs a program again whenever one of its files changes |
| `test.rs` | `amy test`: compiles test files, runs them and starts again after a crash |
| `test/find.rs`, `test/pieces.rs`, `check/part.rs` | which files are tests, how a big one is divided, and what a part of one does |
| `test/orders.rs`, `test/log.rs`, `test/run.rs`, `test/report.rs` | what the process with the tests runs, what it tells, reading and printing that |
| `native.rs`, `native/` | LLVM IR to machine code in memory without `clang`, for `amy test` |
| `memory.rs`, `heap.rs` | what the compiler cannot check: machine code, shared memory, processes; and memory for threads that compile |
| `lex.rs`, `parse.rs`, `ast.rs` | text to syntax tree |
| `check.rs`, `check/body.rs`, `check/call.rs` | names, types, generics, narrowing of `T \| null` |
| `check/fail.rs` | `throw`, `try` and `catch` |
| `check/closure.rs` | arrow functions, and which outer variables they use |
| `check/constant.rs` | tables that functions share, and defaults of fields |
| `check/foreign.rs` | what goes to C and comes back, and the functions for `atEnd` |
| `check/own.rs` | who owns what, which borrows are in the way, where values are dropped |
| `check/inspect.rs` | the names of fields and members, for `inspect` in `std/log.amy` |
| `source.rs`, `excerpt.rs`, `look.rs` | where things are in the source, lines of it with marks, and colours |
| `places.rs` | what a program knows about its source, for reports of failures |
| `check/ask.rs` | what an editor asks: what a name is, and which could stand somewhere |
| `lsp.rs`, `lsp/` | the language server; [docs/language-server.md](docs/language-server.md) says how it works |
| `profile.rs`, `profile/` | `amy profile`; [docs/profiler.md](docs/profiler.md) says how it works. `runtime.c` is the part that runs in the program |
| `debug.rs` | tells LLVM which line code comes from, only for `amy profile` |
| `types.rs`, `layout.rs`, `hir.rs` | types, their memory layout, the typed tree |
| `codegen.rs`, `powers.rs` | typed tree to LLVM IR, and the powers of ten for printing floats |
| `std/*.amy` | the standard library, written in Amy and built into the compiler |
| `std/*/system.*.amy` | what differs between macOS and Linux; the compiler contains the one for its system |

## Decisions

**LLVM through `clang`.** The goal is code as fast as Rust's, and LLVM is how Rust gets there.
Writing text means no bindings, no matching LLVM version to install and output that can be read.
The price is build time: of the 61 ms it takes to build a program that prints one word, 58 are spent in
`clang`, and of the 109 ms for `examples/wc.amy`, 105. So `amy run` builds a program only once: the name of
the executable is a hash of the LLVM IR and of the `clang` command. Everything before `clang` runs every
time, which takes a few milliseconds and leaves no question about which files a program depends on.

**`run` and `watch` need no executable on a Mac.** macOS examines every new executable before its first start, which
takes about 0.2 s, more than compiling most programs. It does not examine what a process writes into its own memory. So
there, `clang` only makes an object file, and a new `amy` process puts it into memory, fills in the addresses and calls
its `main`, as `tcc -run` and LLVM's JITLink do. It knows the few kinds of sections and relocations that Amy programs
have. If there is anything else, it links an executable after all. Programs are as fast as from an executable, since the
machine code is the same.

**`watch` compiles without optimizing.** Someone who has just saved a file waits for the result, and for
`tests/cases/array_methods.amy` `clang` takes 70 ms instead of 210. The program itself can be up to 55 times slower, so
`run` and `build` optimize. The next `clang` is started before there is anything to compile, because starting it takes
as long as compiling a small program.

**A test runs where it is written.** `test(name, body)` calls `body` at once. The other ways were a list of tests that runs at the
end, which would have to keep arrow functions after the variables they use are gone, and code that the compiler collects
into a suite, which would change what a file means. This way, tests need nothing new from the language but the place of a call:
a parameter of the standard library can have `__caller` as its default.

**Tests do not go through `clang`.** Starting it takes 8 ms, and it needs far more time than everything before it. So
`native.rs` turns the LLVM IR into machine code itself: one pass, no optimizing, the last few values in registers, and all else in
memory. That is slower code, but most tests run for microseconds. It reads the IR that `clang` gets from `amy watch`, so there is only one code
generator, which leaves out hints and versions of loops that only help an optimizer. `tests/native.rs` compares what programs print with what `clang` makes of them. It knows arm64 and x86-64, on macOS
and Linux. What it does not know, such as libraries that need a linker, still becomes an executable.

**A trace costs nothing until a program fails.** Every call has a number, and the texts that a trace shows for it, with excerpts of the source,
take as long to make as the code of the call. So a program for tests only gets a list of positions, and calls the compiler, which is in
the same process, for the texts.

**Nothing of a test run stays on the disk.** There was a cache of compiled tests, with parts for each group of functions. Compiling all of it again now takes
less time than finding, reading and loading the old programs did, so the cache went. With it went every question of whether an old
program still fits.

**A program with many entry points.** The files that a thread compiles become one program, in which each has a `main` of its own. What
they share, such as the standard library, is compiled once. Each file still means what it does alone: files that add methods to types, or
import each other, do not get into the same program, and if one has a mistake, the others are compiled without it.

**A big file becomes several programs.** From 32 KB on, each thread compiles a part of the tests, and all run one after another. The
first part makes the constants at the top of the file and shares their addresses. A thread skips the tests of
the others without reading them, but only where a test stands between two others, since anything else could be part of
something larger. If a file has more at its top level than constants, declarations and tests, or if anything is wrong with it, one thread compiles the whole
file, and only that decides what is reported.

**The process that runs the tests starts first.** A copy of a process with little memory takes little time, and tests can run while others are still compiled. The
compiler writes machine code into memory that both share, and then what to run. If a test ends that process, a new copy goes on with the next file.

**Threads share nothing while they compile.** Each has names, types and memory of its own. `heap.rs` gives every thread large pieces and never
gives any back, which is only right for a process that ends soon. With the memory of the system, eight threads were slower than one on a Linux server: it grows the
memory of each thread by 4 KB at a time and stops all others for that. If Linux says that programs wait for processors already, fewer threads
do the work, as more would only wait as well.

**A test program has to say that it got to its end.** The runner believes nothing else: not the status, which `quit(0)` makes 0, and not
the results so far. The compiler adds a call at the end of the file that sends this. Messages go the same way as what tests
print, so both stay in order, and start with a random number that the runner made up. Text of a test that looks like a
message is therefore only text. What ends too early counts as failed.

**LLVM is told what it cannot see.** Every read of the address or length of an array carries a tag, and so does
every access to a number in an array or a struct. LLVM then knows that changing a number cannot change a
length. LLVM also may not look up a row before a loop if a check in front of it can end the program. So a loop that
counts up to a limit is generated twice. Before it, the program checks that all rounds stay inside of the arrays, and
makes room for what they `push`. If that holds, the version runs in which LLVM can leave out the checks, otherwise the plain
one. For other loops over arrays of arrays, only the first round is generated separately, which helps less.
Together this makes a matrix multiplication thirteen times faster. A wrong tag would silently break programs, so
only these two kinds of access have one, and a test compares random programs with and without optimisation.

**One owner per value.** The alternatives were a garbage collector, which costs memory and pauses, and
reference counting, which costs work on every copy and leaks cycles. With owners, freeing is decided
at compile time and costs nothing extra.

**What can be worked out need not be written.** That a function changes an array it is given, or that a text needs
a copy, only shows in the middle of checking, when code depending on it may be done. So the checker notes it and
carries on, and if there are any notes at the end, everything is checked again with them, until there is nothing
new. A note is only made where the program would otherwise be refused. So whoever writes `mut` and `clone` gets the
same code as before, and hidden work can only appear where there was an error. The checker also notes which name stands
for part of which other, so a change at the end of a long chain of calls is known everywhere after the first round.
One repetition is usual: a program of 45,000 lines takes 0.2 s up to the LLVM IR with every `mut` and `clone` written,
and 0.4 s with none.

The rule for what may be hidden: the program has to do what it does in JavaScript. A function can change what is in an
array, and its caller sees that in both languages. It can also give its parameter another value, which the caller sees
only in Amy; so there, `mut` has to be written on both sides. A copy of a text cannot be told from the text. A copy of
an array can, so arrays are never copied without being asked.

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

**A failure finds its way back through LLVM's stack map.** Each call that can lead to a failure carries a number, as an
operand bundle called `deopt`. LLVM keeps such numbers when it moves, copies and inlines code, and it puts the number of
the outer call in front when it inlines a function. In the end it writes a table from return addresses to these numbers.
So a call costs nothing until something fails. A panic or a `throw` walks up the frames on the stack and keeps the
addresses. Only a report looks them up, and the numbers lead to rows of text with the function, the place and the line
of source, which `places.rs` has prepared. The alternatives were debug information, which macOS keeps outside of the
program and which needs a parser for DWARF; a list of calls that every function maintains, which costs instructions in
every call; and labels in the assembly, which nothing keeps in step with an optimiser. Calls that cannot fail have no
number. Such calls are known, because the compiler sees the whole program. What this costs is in
[BENCHMARKS.md](BENCHMARKS.md).

A call in the last step of a function is where this and speed collide: LLVM does not turn a call with a number into a
jump. If a function calls itself and surely gives away no address of its own variables, the compiler says so to LLVM,
which then still makes a loop of it. In a circle of several functions, the last calls have no number. In both cases the
report says that calls may be missing. LLVM also moves rare code out of functions. Its return addresses are in the
table, but those of the functions it came from are not, and nothing is missing if they are skipped.

**Running out of memory is reported without memory.** That message has no list of calls, and nothing it uses can fail
again. Otherwise every `push` and every text would need a number.

**`try` is written in front of calls that can fail.** The compiler knows which ones can, so it could do without. But then
every call might leave the function, and nobody could see where.

**A panic cleans up without unwinding.** `atEnd` puts a node into a list, and a panic goes through that list. Nothing else
is dropped. So functions have no tables for unwinding and calls no second exit, and a program without `atEnd` has not a
single instruction for it. The price is that only what is in the list gets put back. The list belongs to the program and
not to a thread: C can call a function of the program on a thread of its own, and a panic there has to give the terminal
back as well. The memory of a node is never freed while an action may still use it, since a panic frees nothing.

**Only programs that C can call back have locks.** `__threaded()` is known when a program is compiled, and what is under it
is left out of all others. There is one lock for the output and the secrets of maps, and one for the list of `atEnd`. That
one is held for a few instructions at a time, and never while something can wait or panic. Boxes come from `malloc` in such
programs, since the pages for them have no lock.

**A constant table is data in the program.** A `const` of constants outside of functions becomes a read-only global, but
only if a function uses it or it is exported. An array that only the statements around it use stays an ordinary variable,
which can be changed. The code that uses a table sees a borrow of something that nobody owns, so the rules for borrows
already refuse to change it, to move it and to free it. Every value brings its own LLVM type, since two
members of a union look different.

**C gets an address and nothing else.** An arrow function for Amy is a struct of borrows, which C has no place for. So a
function for C may not use anything around it, and what C calls is a small function of its own with the calling
convention of C. It reads a small number from the lower bits of its register only, since not every compiler fills in the
rest.

**Libraries are named in the source and reach the linker in the object file.** macOS has a place for that in every object,
which both the linker and `load.rs` read. On Linux, `clang` gets them as `-l` after the program. Only libraries of functions
that the program can call are named, so `import` alone makes no program larger or slower to start.

**The device never waits for the program.** Sounds reach the mixer through a ring with one writer and one reader, without a
lock. The thread of the device takes no memory, frees none and prints nothing. The samples of a sound stay until the
device is closed, so there is nothing to agree on about when they can go.

**Arrays and strings are ordinary structs** in `std/core.amy`. The compiler knows how to
write their types and literals, and little else: copying, moving and freeing them uses the same code
as any other struct.

**A short text is stored where its variable is.** A string is three numbers: where its bytes are, how many, and how much
room there is. That is 24 bytes, so a text of up to 23 is kept in them instead, with its length in the last one. Most
texts are that short, and then nothing has to be allocated, found or freed. Building three million of them took 2.5 times
the cycles before. A borrow is an address and a length in both cases, so only code that owns a text can tell the
difference. But such a borrow can lead into a variable, so the rules below that are about addresses count the bytes of a
text as a part of it.

**A type that contains itself is boxed, and nothing else is.** In `struct Node { value: i64, next: Node | null }`, a
`Node | null` cannot have a `Node` inside of it, or it would have no end. So it is the address of one, or null. The
compiler finds such structs by going through what every type is made of. Rust asks for a `Box` and Swift for `indirect`.
Swift cannot decide that by itself because its generic code is compiled once for all types
([notes](docs/research/unions.md)). A new value is written straight into its box, and freeing a list is a loop: the last
field that can hold a box is freed by a jump, after the box around it.

**What a variable is known not to be.** For each variable, the checker keeps a list of what it cannot be at this
point: null, or some member of a type like `Circle | Square`. If only one is left, that is its type. Conditions,
`switch` and early exits add to the list, and where two ways meet, only what both know stays. The same list tells what
a `switch` has forgotten. It covers variables only, and ends with everything that could change one: a new value, a
`mut` borrow, or a loop or an arrow function that contains either. Methods are the one thing that can replace a value
without the call showing it. So those of a union may not. In checked programs, every use of a member tests the tag as
well, so a mistake here stops the program.

**A number and the length of an array never share an address**, is what LLVM is told, so that a loop does not read the
length again after each number it writes. In a union they do, and in a box, after another value. So the fields of
values that can be in one are left out of this promise, and so are the bytes of texts.

**Boxes come from pages.** `malloc` has to find a place for each value, and trees have millions of small ones. So
`std/core.amy` divides pages of 64 KiB into boxes of one size, and each page has a list of its free ones, as in
mimalloc. Building, counting and freeing twenty trees of half a million nodes took 604 million cycles with `malloc` and
takes 226 (Rust's `Box`: 665). One list for all pages would be simpler. But after many values were freed in random order,
it hands out places all over the memory, and building a tree in those was 15 times slower than with `malloc`. With a list
for each page it stays faster than `malloc`: 400 million cycles instead of 929, and in the worst case 680 instead of 1,326.
Arrays and texts of up to 1 KiB come from pages as well, and a page without any box in use is free for another size.
A page belongs to one thread, so programs that start threads use `malloc`.

**A borrowed array is an address and a length.** A slice therefore costs nothing, and string literals
and parts of strings need no copy.

**JSON goes straight into values.** `JSON.parse` is written in Amy, in `std/json.amy`, once for each kind of type.
`for...in` repeats its body for every field, so every struct gets a reader of its own. It expects the fields in the order
in which they are declared, and only looks further where that is wrong. A value starts as zeros, which already are an
empty array, text or map, or null. So an error in the middle frees it like any other value.

**Reading JSON guesses, and checks the guess.** Where the next part starts depends on where the last one ends, so a
processor would do one after the other. But it goes on with what it expects while a comparison is still running. So the
reader does not count the spaces in front of a line: it expects as many as its depth calls for, and compares them. The
same goes for names of fields. If a guess is wrong, it counts.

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
  each of them. Four more were planted when closures were added and six with errors, and each was noticed. Of nine
  planted when `mut` became optional, the cases missed one at first, and of fourteen with unions, four. It has also found a real
  one: a borrow that was lost when taking an item of a returned slice.

- **Failures.** `tests/failures.rs` runs one program that fails in many ways, optimised, sanitized and from memory, and
  compares what it says: a call too few, or one that never happened, is a mistake.
- **Terminals, C and panics.** Terminals are tested on pseudo-terminals, which show what a program wrote and in what state it left them, after every way
to end. The numbers for each system are compared with what its C headers say. Panics are tested in processes of their own.
What goes between Amy and C is compared with the same calls made by C, in `tests/foreign`. `sin` and the like are
compared with results that `tests/math/reference.py` computes with 420 digits. No test plays a sound.

Floating-point numbers are checked separately: `tests/floats.rs` prints tens of thousands of them, chosen
around the borders of the algorithm and at random, and compares the digits with Rust's.

This is testing and not a proof. Code in `unsafe` blocks, including the standard library, is trusted.

## Known limits

- A `T | null` takes extra space for a flag even where a spare value such as a null address would do, unless its value
  is boxed.
- Freeing a tree calls a function for each level, other than for the last field. Roc and Koka need no stack for that,
  because they have room for a link in front of every value.
- A closure borrows whole variables. `this.items.forEach(x => { this.sum += x })` is refused, although the two
  fields have nothing to do with each other.
- Functions that take functions are only checked when they are used, like generic ones.
- Plain structs, which own no memory, are copied by `const p = points[0]` and `let p = points[0]`. A later change to
  one is not seen in the other, unlike in JavaScript. Only a `const` that is itself changed stands for the original.
- What one instance of a generic function changes counts as changed in the others whose types could be. That can refuse
  a correct program, which then has to be split.
- Values cannot be moved out of a field; the whole struct has to be taken apart by a method.
- A report of a failure lists 16 different calls, does not know why a caught error led to another one, and can miss calls
  that LLVM turned into a loop. Nothing is reported if the stack is full.
- A `kill`, a crash and C code that calls `_exit` or `abort` skip what `atEnd` should do.
- The check for leaks counts all memory, also what C libraries keep on purpose, such as those for sound. `leaks` on macOS and
  Valgrind on Linux tell them apart.
- Lists of an extern function's extra arguments and the format for them are not compared, as in C.
- The compiler stops at 65,536 generic instances or 32 nested types, instead of running forever.
