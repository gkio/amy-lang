# Architecture

The compiler is written in Rust. Its only dependency is `serde_json`, for the language server and the profiler. It turns a
program into LLVM IR as text and hands that to `clang`, which optimises and links it.

```
source → tokens → syntax tree → typed tree → typed tree with explicit drops → LLVM IR → clang → binary
           amy_parser           amy_checker  own.rs in amy_checker            amy_codegen
```

## Where things are

| Folder | |
| --- | --- |
| `crates/` | the compiler and its tools, in the crates below |
| `std/` | the standard library, written in Amy. It is a crate too, `amy_std`, so that the compiler has it built in |
| `editors/` | the extension for VS Code |
| `apps/` | programs in Amy that people use, or that others import: `jsonfmt`, a formatter for JSON, `calls`, which shows what a function uses, `usage`, which adds up what coding agents cost, `jsparse`, a parser for JavaScript and TypeScript, `sass`, a compiler for style sheets, `amyrepo`, which says what a change means in a repository with many projects, `git`, which answers `git status` and `git log`, and `rm`, which deletes folders on several threads |
| `examples/` | short programs that show the language |
| `benchmarks/` | Amy against other languages, with the results that [BENCHMARKS.md](BENCHMARKS.md) shows |
| `docs/` | the language server, the profiler, `amy tla`, and what was learned from others |

A crate uses only crates from lines below its own, which `cargo` makes sure of:

| Crate | Job |
| --- | --- |
| `amy_cli` | the command `amy`, `amy watch`, and in `crates/amy_cli/tests/` all tests that run the command |
| `amy_lsp`, `amy_profiler`, `amy_test_runner`, `amy_tla` | what `amy lsp`, `amy profile` with `amy bench`, `amy test` and `amy tla` do. They do not know each other |
| `amy_native` | LLVM IR to machine code in memory without `clang`, for `amy test` and `amy watch` |
| `amy_driver` | reads files and their imports, runs the steps, calls `clang`, keeps built programs |
| `amy_codegen` | typed tree to LLVM IR |
| `amy_checker` | syntax tree to typed tree: names, types, ownership |
| `amy_parser`, `amy_hir` | text to syntax tree; the typed tree and its types |
| `amy_ast` | the syntax tree, names, and the words and signs of the language |
| `amy_common` | places in the source, reports, storage for trees, clocks for the steps |
| `amy_system`, `amy_std` | what the compiler asks the system for; the standard library |

So the checker knows nothing of files, the code generator nothing of `clang`, and both can be tested without them. Something
new belongs into the lowest crate that has all it needs. Of each crate, `lib.rs` says what others can use.

| File | Job |
| --- | --- |
| **`amy_driver`** `loader.rs`, `clang.rs` | loads files and their imports; calls `clang` |
| `cache.rs` | keeps the programs `amy run` has built, until nobody ran them for five days, and notes what each was made of |
| `build.rs` | a hash of the compiler's own source, so that no compiler takes what another one noted |
| `web.rs` | makes WebAssembly with `clang` and `wasm-ld`, writes the page around it, or runs it in Node |
| `recorded.rs` | keeps what programs did with `amy record`, for `amy build --recorded` |
| `object.rs` | runs object files from memory on Macs with Apple's processors |
| **`amy_cli`** `watch.rs`, `events.rs` | runs a program again whenever one of its files changes |
| **`amy_test_runner`** `lib.rs` | compiles test files, runs them and starts again after a crash |
| `find.rs`, `pieces.rs`, and `part.rs` in `amy_checker` | which files are tests, how a big one is divided, and what a part of one does |
| `processes.rs`, `orders.rs` | the processes with the tests, and what each of them runs |
| `log.rs`, `run.rs`, `report.rs` | what they tell, reading and printing that |
| **`amy_system`** `memory.rs`, `heap.rs`, `usage.rs` | what Rust's compiler cannot check: machine code, shared memory, processes; memory for threads that compile; clocks |
| **`amy_checker`** `lib.rs`, `body.rs`, `call.rs` | names, types, generics, narrowing of `T \| null` |
| `fail.rs` | `throw`, `try` and `catch` |
| `follow.rs` | what a check has said about a variable or a field, until something seen here changes it |
| `closure.rs` | arrow functions, and which outer variables they use |
| `constant.rs` | tables that functions share, and defaults of fields |
| `evaluate.rs` | runs functions while compiling, for tables that they make |
| `foreign.rs` | what goes to C and comes back, functions with a name for C, and the functions for `atEnd` |
| `group.rs`, `send.rs` | groups of tasks: where they end and what stays borrowed until then; what can go to another thread |
| `pattern.rs` | patterns in a `case`: what they test and name, and which values no `case` is for |
| `iterate.rs` | loops over generators, and chains such as `xs.values().map(f)` |
| `again.rs` | a loop for each function that calls itself last |
| `stack.rs` | short arrays that need no memory of their own |
| `end.rs` | leaves out what would only free memory at the end of the program |
| `facts.rs` | what a function can do besides returning a value |
| `reach.rs` | which test files nothing outside of their program notices, so that they can run next to others |
| `join.rs` | one loop for array calls that follow each other, such as `xs.map(f).filter(g)` |
| `whole.rs` | equality, hashes and copies of whole values |
| `limit.rs` | interfaces, and the check of functions where they are written |
| `layout.rs` | where fields are in memory |
| `own.rs` | who owns what, which borrows are in the way, where values are dropped |
| `own/confirm.rs` | whether a checked field is still what the check said, wherever `follow.rs` relied on it |
| `change.rs` | which part of a struct a function changes, so that a text in another part needs no copy |
| `lend.rs` | versions of functions that lend the text they return, for callers that only look at it |
| `inspect.rs` | the names of fields and members, for `inspect` in `std/log.amy` |
| `ask.rs` | what an editor asks: what a name is, and which could stand somewhere |
| `keep.rs` | keeps imports checked while someone edits the file that uses them |
| **`amy_common`** `source.rs`, `excerpt.rs`, `look.rs` | where things are in the source, lines of it with marks, and colours |
| `target.rs` | the system and the processor that a program is made for. `Loader` and `Program` have one; nothing after them asks what the compiler itself was built for |
| `phases.rs` | how long each step of the compiler takes, for `amy profile build` |
| **`amy_codegen`** `lib.rs`, `flat.rs`, `powers.rs` | typed tree to LLVM IR, loops without jumps, and the powers of ten for printing floats |
| `abi.rs` | how C passes structs on each processor |
| `web.rs` | what WebAssembly lacks: memory from the page, functions that C has elsewhere |
| `places.rs` | what a program knows about its source, for reports of failures |
| `units.rs` | cuts a large program into units, so that several `clang` compile it at the same time, and only what changed after an edit |
| `debug.rs` | tells LLVM which line code comes from, only for `amy profile` |
| **`amy_lsp`** | the language server; [docs/language-server.md](docs/language-server.md) says how it works |
| **`amy_profiler`** | `amy profile`; [docs/profiler.md](docs/profiler.md) says how it works. `runtime.c` is the part that runs in the program |
| `xctrace.rs`, `perf.rs` | what watches a program from outside, on macOS and Linux: counters of the processor and the inside of the kernel |
| **`amy_tla`** | `amy tla`; [docs/tla.md](docs/tla.md) says how it works |
| **`std`** `threads/pool.amy`, `threads/light.amy` | the threads that share the work, and the light tasks; `parallelMap`, groups, channels, `net` and `shared.amy` with its mutex are built on them |
| `*/system.*.amy` | what differs between macOS, Linux and the web; `std/lib.rs` says which file is for which, and what the web has none for |
| `web/host.js`, `web/node.mjs`, `web/index.html` | what a page needs besides the program, and what runs it in Node instead |
| `web/window.js` | what the frameworks of the system do elsewhere: events, the hidden text field, screen readers, letters and WebGL. Only programs with a window have it |
| `web/threads.js` | starts workers, puts what they print in order, and gives the program memory of its own kind if a page may not share any. Only programs with tasks have it |

## Decisions

What was decided for speed and memory after the search of December 2026, with what was rejected and what is still open, is in [docs/performance.md](docs/performance.md).

**LLVM through `clang`.** The goal is code as fast as Rust's, and LLVM is how Rust gets there.
Writing text means no bindings, no matching LLVM version to install and output that can be read.
The price is build time: of the 61 ms it takes to build a program that prints one word, 58 are spent in
`clang`, and of the 109 ms for `examples/wc.amy`, 105. So `amy run` builds a program only once: the name of
the executable is a hash of the LLVM IR, of the `clang` command and of the libraries that are not part of the system.

**Without a change, `amy run` parses nothing.** Making the IR only to get that hash took most of the time of a start. Now a
note says which files the program was read from, with a hash of each text, and the hash of the IR that came out. If all
texts are still the same, so is the program. That leaves no question about which files it depends on:

- An import names one path. If no file is there, that is an error, and nothing is looked for elsewhere. So no new file can
  take the place of another, and the same texts at the same paths import the same files.
- Texts are compared, not times: every file is read and hashed again. The hashes in the note are of the texts that were compiled, not of
  what is on the disk a moment later.
- Two paths to one file are one module, and two files with the same text are two. The note has that as well.
- What else the IR depends on is in the name of the note: the path as it was given or the text after `-e`, the current folder and the
  home folder, since reports show paths from there, and the compiler. That is a hash of its source and of the standard library, which `build.rs` makes,
  and what the system says of the executable: its number, its size and its times.
- `clang`, its options and the libraries are looked at on each start, as they are after compiling.

A damaged note does not fit its own hash, and whatever is wrong with one, the answer is to compile. Pipes and `/dev/stdin` are never
read for this, since nothing would be left for the compiler. With `--sanitize`, everything is built again each time.
A program with files from `embedText` or `embedBytes` gets no note, since it also matters where its project begins. Any other way of finding
files, or of reading them while compiling, has to be in the note or prevent it.

**`run` and `watch` need no executable on a Mac.** macOS examines every new executable before its first start, which
takes about 0.2 s, more than compiling most programs. It does not examine what a process writes into its own memory. So
there, `clang` only makes an object file, and a new `amy` process puts it into memory, fills in the addresses and calls
its `main`, as `tcc -run` and LLVM's JITLink do. If nothing was compiled, that is the same process. It knows the few kinds of sections and relocations that Amy programs
have. If there is anything else, it links an executable after all. Small programs are as fast as from an executable, since the
machine code is the same.

**`run` and `build --quick` compile a large program in units.** One `clang` uses one processor, and that took nearly all of the seconds between a
change of a large program and its start. So `units.rs` cuts the finished IR into modules of about 2,000 lines or more, 100 at most, which
are compiled at the same time and put together. LLVM cannot build a function into another module, so what makes programs fast has
to be there: functions of up to 100 lines are in each unit that calls them, marked `available_externally`, so that only one unit has
their code. A function with one caller is in the unit of that caller, and variables that only one unit uses stay unknown to the others. That is
how [rustc](https://rustc-dev-guide.rust-lang.org/backend/monomorph.html) and [ThinLTO](https://clang.llvm.org/docs/ThinLTO.html) do it. Each unit has its own
table of calls for reports, and `amy_units` says how many there are. It works on the text and not in the generator, so nothing else has to know
about it.

**The object file of each unit is kept, so an edit compiles only the units that it changed**, one or two for most edits. `units.rs` of
`amy_driver` finds it by a hash of the text of the unit and of what `clang -###` answers: its version and every option for the
compiler inside of it. For that, the text of a unit may not change with the rest of the program. In the finished IR it would, since
functions, texts and places of calls are numbered from the start. So in units, functions have a hash of what they do in place of the number, if several
have the same name, and all that no other unit knows has a number of its own there. The places of calls do too, and `places.rs` replaces these numbers in the
table that LLVM writes into the object file. What is about the whole program is in a small last unit. The program is cut before functions
whose name says so by its hash, as rsync cuts files, so all other cuts stay where they are after an edit. Each file ends with a hash of its contents, and one that is not
whole is made again. If anything goes wrong with units, the program is compiled in one piece. What it costs is in [docs/performance.md](docs/performance.md#a-large-program-is-compiled-in-units-6). `build` keeps one
module unless it is asked for `--quick`, since its programs are compiled once and run often.

**`watch` compiles without optimizing, and without `clang` where it can.** Someone who has just saved a file waits for the result. So `amy_native`
makes the program, as for tests (see below), and writes it into a file as if it was at address 0, with a list of where addresses
are missing (`pack.rs`). A new `amy` process reads that and fills them in. The program itself can be over 55 times slower, so
`run` and `build` optimize. If a program has something that `amy_native` does not know, such as a library that is not of the system,
`clang -O0` compiles it, from then on until `amy watch` ends. The next `clang` is then started before there is anything to compile, because
starting it takes as long as compiling a small program. The process that compiles looks up every C function before it
hands a program over, so the new one never finds out that something is missing.

**A test runs where it is written.** `test(name, body)` calls `body` at once. The other ways were a list of tests that runs at the
end, which would have to keep arrow functions after the variables they use are gone, and code that the compiler collects
into a suite, which would change what a file means. This way, tests need nothing new from the language but the place of a call:
a parameter of the standard library can have `__caller` as its default.

**Tests do not go through `clang`.** Starting it takes 8 ms, and it needs far more time than everything before it. So
`amy_native` turns the LLVM IR into machine code itself: one pass, no optimizing, the last few values in registers, and all else in
memory. That is slower code, but most tests run for microseconds. It reads the IR that `clang -O0` gets, so there is only one code
generator, which leaves out hints and versions of loops that only help an optimizer. `crates/amy_cli/tests/native.rs` compares what programs print with what `clang` makes of them. It knows arm64 and x86-64, on macOS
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

**A budget is counted by the program itself, and only if it has one.** `t.within` in `std/test.amy` calls `amy_counts`, which does nothing.
But where the checker sees this call, the code generator puts a call of `spend` in front of every `malloc`, `realloc`, `memcpy` and the
like, and gives each small value memory of its own instead of a share of a page. `within` has a type parameter, so
without a use it is not there, and neither is the call: all other programs stay the same, byte for byte. With a limit, the
counter starts that far below a fixed number. So one atomic addition both counts and tells exactly one thread that it was the first
over the limit, and that thread notes its calls. The report finds the line in the same way as for a failure.

**LLVM is told what it cannot see.** Every read of the address or length of an array carries a tag, and so does
every access to a number in an array or a struct. LLVM then knows that changing a number cannot change a
length. LLVM also may not look up a row before a loop if a check in front of it can end the program. So a loop that
counts up to a limit is generated twice. Before it, the program checks that all rounds stay inside of the arrays, and
makes room for what they `push`. If that holds, the version runs in which LLVM can leave out the checks, otherwise the plain
one. For other loops over arrays of arrays, only the first round is generated separately, which helps less.
Together this makes a matrix multiplication thirteen times faster. A wrong tag would silently break programs, so
only these two kinds of access have one, and a test compares random programs with and without optimisation.

**A `bool` in an array is a byte for LLVM.** It reads and writes many bytes at once, but single bits one by one, so with `i1`, no loop
over a `bool[]` could use SIMD. Variables and fields stay `i1`, which means the same bytes in memory. LLVM follows a variable of one
bit best, and if it saw a byte in a field, `if (man.active) sum += man.pay` would become a jump for each item.

**A loop without jumps where the compiler knows more than LLVM** (`flat.rs`). In `if (on[i]) sum += xs[i]`, LLVM may not read `xs[i]` before it
knows `on[i]`, so it cannot do several rounds at once. In loops that only add up, a round reads such items first, each after a look
whether it is there, and `select` says what is added. If one is missing, the ordinary loop goes on from that round. LLVM
leaves these looks out, since the limits were compared before the loop.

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

**Structs travel by address, and are copied once at most.** A caller makes room for the result and for a copy of each
struct it passes, which then belongs to the function. A variable that every `return` returns is that room from the
start. The other side of it: a function that is not inlined knows the address of what it fills in, so LLVM keeps that in
memory, in the caller too. Where such a call is rare and the same variable usually gets its value in another way, as with
the digits of a float, the call gets a variable of its own.

**A function changes only the part that it changes.** After `const text = this.text`, a call of `this.skip()`, which does
`this.at += 1`, borrows all of `this` to change it. That alone would copy the text, so a lexer would copy its whole source for
each token. `own.rs` cannot look into `skip` yet, because it may not have been checked. It notes the text as spared and goes on.
At the end of a round, `change.rs` looks in the finished code of `skip`, and of all that it passes that part on to, for something
that changes it. If there is, the text gets its copy in the next round. An unknown function, one that is kept, a method of an
array and unsafe code count as changing everything. This is only for texts, because a copy is a way out if it goes wrong: an array
in the same place is an error with or without a look into `skip`, so what a function does inside never decides whether its
callers compile.

**A text that only gets shorter borrows.** A `let` owns its value, so `rest = rest.slice(end, rest.length)` would copy all that is
left in each round, and a loop over the words of a long text would take the square of its length. If a `let` text
only ever becomes a part of itself, `own.rs` lets it borrow as a `const` does (`Shrinking`). What it borrows at first has all
that it will ever be, so nothing new has to be checked. Whoever gets it to keep gets a copy of what is left. A new text, as in
`let rest = read()`, stays whole in a variable of its own until `rest` ends, but only if `rest` gets shorter in a loop and nobody
gets it to keep: otherwise one copy is cheaper. Where the borrow is in the way of anything, the variable owns its text as before.

**A function that returns a part of what it reads has two versions.** `source(): string { return this.text }` promises a text of its own,
so it copies. For callers that only look at the result, `lend.rs` makes a version that returns a borrow. That is a step of its own, after the
whole program was found to be right, so it cannot be the reason for a mistake. Functions with such calls go through the ownership pass once
more, as they were before it: what the call returns is a borrow of all its arguments, like any other. Whatever that is in the way of
gets the version that copies, in that call only. `lend.rs` never decides that something is safe. It only turns `return x` into `return &x` and
a call into `*call`, as the check of the types does for `: ref string`, so a mistake in it gives a program that the ownership pass refuses.

**No lifetime annotations.** Borrows live in local variables only, and a returned borrow counts as
borrowed from every borrowed argument. This rejects some correct programs that Rust accepts with
annotations. It keeps the rules short, and every function can be checked on its own.

**A function that returns a borrow exists twice if need be.** `players.get("Ann")` borrows the map for looking, and
nothing in it can be changed. If the program then changes the player, the call becomes one of another version of `get`,
which is checked as if it said `mut` for `this`. Nobody writes it, as nobody writes that a parameter is changed. Rust has
`get` and `get_mut` for this, and every library writes both. What is borrowed `mut` in the second version depends on
types: a parameter that cannot contain what is returned, such as the key, stays as it is. `Implied::Lent` keeps what is
only true in that version apart, so a program that changes nothing gets the same code as before. An error in there names
the call that wanted to change something.

**A check of a field is confirmed by the ownership pass.** After `if (user.city != null)`, TypeScript goes on believing it when a call
sets the field to null, and Kotlin and Dart refuse to believe it if anybody could change the field. Neither knows what a call does. Amy
does, but only once the types are known, and the types need the answer. So the check of the types assumes that a field stays as
it is until something it sees changes it, and notes where it relied on that (`follow.rs`). The ownership pass then knows all changes, also through
calls, other names and closures, and confirms each place (`own/confirm.rs`). If it cannot, `Implied::Unsure` has the function checked again
without the assumption there. That gives the ordinary error and names the change, and nothing that was accepted before is refused.

**A struct that borrows is a borrow.** The language has no lifetimes, so nothing could say how long an array of borrows
lasts. C# has the same problem and solves it with `ref struct`, which may hold borrows and can be stored nowhere. In
Amy, `own.rs` treats a value of such a struct like a borrow: the local that holds it has the loans of everything it was
made from. No type variable stands for one, which keeps it out of arrays and generic code. It cannot be assigned
either, since a function could then put a borrow into a variable of its caller, who would not know.

**An array of a fixed length is a struct of equal fields.** `T::Fixed` has a single field in `Shapes`, which stands for
every item, so everything that asks what a type is made of needs no case for it. Whatever only reads gets a view of it,
an address and a length, like a slice. So `core.amy` knows nothing of these arrays.

**A short array that is only read becomes one of these** (`stack.rs`), so `for (const x of [a, b])` and `const xs = [a, b, c]` need no
memory of their own, and LLVM can keep the items in registers. Go and HotSpot do the same for what never leaves a function, and have to
prove that. Here the ownership check has already said who takes a value over, lets it grow or drops it early, and any of these keeps the
array as it is. One function gives at most 1 KiB of its frame to them. `amy tla` gets the program without this step.

If all items are constants and nothing changes one, the same step makes the array a table, like that of a constant outside of functions,
however long it is. What changes an item is an assignment, a `mut` borrow or an address of a part of it, also through
a borrow of the list or in an arrow function that uses it. A struct with a `drop` of its own
is no constant, since a table never goes away.

**A large frame touches each of its pages.** The page that guards a stack only helps if it is hit, and an array of 64 KiB
could reach over it. Functions with more than a page of variables have LLVM's `probe-stack`, which costs nothing if the
frame turns out small. The code for `amy test` does the same.

**Equality and hashes are methods in Amy.** `core.amy` has `_same`, `_hash` and `_keep` for arrays, for `T | null` and for all other
types. The body of the last ones is made in `whole.rs`, which calls the same methods for each part. So they are ordinary
functions, compiled for each type that needs them, and only a type that contains itself makes one call itself.

**A generator is a function that calls the loop.** The parser gives `function*` one more parameter, and `yield x` becomes a call of it,
after which the generator returns if nobody wants more. The body of the loop is a closure for that parameter (`iterate.rs`), as in
[Go](https://github.com/golang/go/blob/e4ef5a2941fbe65c5157153d13fd6fcc334d6ed0/src/cmd/compile/internal/rangefunc/rewrite.go). `return`
and errors in it are stored in variables around the loop, which goes on with them once the generator is back. Borrows, drops and
captured variables need no rules of their own. A chain is not a value: its steps are written into the body of the loop.

**Array calls that follow each other become one loop** (`join.rs`). This works on the finished tree, after the ownership check, so it
cannot make a program wrong that was right, and an editor never waits for it. The methods of arrays are ordinary functions of `core.amy`
with one loop through `this`. For `xs.filter(f).reduce(g, 0)`, a new function is made from `reduce`, whose loop does what `filter` does
with an item before its own work; then the call before that one is taken into it as well. It is not done if `facts.rs` says that more than
one of the functions does more than compute. That works out from the code of each function, and of all it calls, whether it changes
something of its caller, prints or waits, can end the program, may not end, or cannot be known. Flix has the same in its types.

**The parts of a text are no array if nobody keeps them.** `for (const part of text.split(x))`, `text.split(x)[i]` and `text.split(x).length`
become calls that go through the text (`split_apart`). This happens before the ownership check, which then sees a part as what it is, a borrow
of the text, and copies whatever has to outlive that. It needs no rules of its own, except that a task that uses a part asks for a copy too.

**Interfaces only exist while checking.** An interface is a struct whose methods have no bodies. A function that only has type
parameters with `extends` is checked like for any other type, with that struct in the place of each, once everything else is done
(`limit.rs`). What this makes is thrown away. For the types it is called with, it is checked and compiled as if nothing had
been said, so a mistake in the first check could hide an error, but not make a program unsafe.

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

It holds one pointer for each variable, and the ownership pass one loan for each part of it that the body uses. So
`this.items.forEach(x => { this.sum += x })` works, and the struct does not grow. A pointer needs no permission; only
the loan does.

A number that the body only reads is in the struct itself, but the ownership pass still sees a borrow. Nothing can change
the number while that lasts, so nobody can tell. With a pointer, LLVM has to assume that every write to memory changes the number, loads it again
for each item and makes one result at a time: `xs.map(x => x * 3 + round)` took twice as long.

**A function that is kept is one pointer to a block `[call, drop, captures…]`.** It is the same struct with values instead
of borrows, behind two addresses: a small function `@kept.N` that hands that struct to the code of the arrow, and one that
drops it. One that captures nothing is a constant with an empty `drop`, so storing it allocates nothing. The second way, a
pair of code and environment, saves a load in each call and costs 8 bytes for each value;
[closures.md](docs/research/closures.md) has the measurements. Its type says only how it is called. What a call may reach
and what a drop may free is therefore known for all functions of a type together, which `stops` in `amy_codegen` uses. A
kept function never changes what it took, so a call needs no more than a shared borrow.

**After a function took a variable, that variable no longer changes.** JavaScript would show the change in the function. The
ownership pass keeps a list of these variables as part of the flow, next to those that were moved, so branches and loops
need no rules of their own.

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

**A full stack is found by the page below it, and not by a check in each call.** No program may use that page, so the
system sends a signal, and `faulted` in `core.amy` compares the address with the stack pointer. If they are close, the
thread goes on with the report, and otherwise the signal does what it always does. All that needs a stack and memory of
its own, since the thread has no room left and is mostly inside of `malloc` at that moment. Each thread has 128 KB of
addresses for it, which take no memory before. The handler itself only prepares the report and returns into it. So its
own stack is free again if what `atEnd` was told to do fills the other one, and the message still comes. Rust does the
same with a page and a signal, but only names the thread. Go looks at the stack in each function, because its stacks
grow. To say where, the calls in a circle of functions have numbers as well, also if they cannot fail otherwise. Those
that lead to the circle do not, because that made programs up to 45 % larger. A program in which no function leads to
itself, and that has no light tasks, has none of this.

**A function that calls itself last is a loop before any code is generated** (`again.rs`). LLVM would only do it when it optimizes,
not for a call with a number, and not if a text has to be freed after it. So a program that ran could fill the stack in `amy test`. Now
the typed tree says it: the arguments go into new variables, what the function has is freed, the parameters get their new values, and
`K::Again` goes back to the start. Every code generator gets the same tree, and one jump is all that they have to know. The order of
frees changes, which nobody may notice: `facts.rs` says whether freeing something does more than that, and an argument may borrow only
what the caller lent. As in Scheme and OCaml this is a promise and not an optimization, but only for a function and itself.

Other calls in the last step of a function are where numbers and speed collide: LLVM does not turn a call with a number into a
jump. In a circle of several functions, the last calls therefore have none. In both cases the
report says that calls may be missing. LLVM also moves rare code out of functions. Its return addresses are in the
table, but those of the functions it came from are not, and nothing is missing if they are skipped.

`return { value: n, next: count(n + 1) }` is left to LLVM, and so a loop only in optimized builds: the address of a new box is stored before the box is filled, so the call
that fills its last field is the last thing that happens. OCaml calls this tail modulo constructor. A list is then made as fast as by
a loop (5.4 instead of 11.3 ns an item) and can have any length. Not yet if the rest of another list is given away in that call, as
that lies in the frame of the function (#63).

**Running out of memory is reported without memory.** That message has no list of calls, and nothing it uses can fail
again. Otherwise every `push` and every text would need a number.

**`try` is written in front of calls that can fail.** The compiler knows which ones can, so it could do without. But then
every call might leave the function, and nobody could see where.

**A panic cleans up without unwinding.** `atEnd` puts a node into a list, and a panic goes through that list. Nothing else
is dropped. So functions have no tables for unwinding and calls no second exit, and a program without `atEnd` has not a
single instruction for it. The price is that only what is in the list gets put back. The list belongs to the program and
not to a thread, since a panic on any thread has to give the terminal back, also on one of a C library. The memory of a node is never freed while an action may still use it, since a panic frees nothing.

**Only programs with more threads have locks.** `__threaded()` is known when a program is compiled, and what is under it is
left out of all others. There is one lock for the output and the secrets of maps, and one for the list of `atEnd`. That one
is held for a few instructions at a time, and never while something can wait or panic. Whoever has the first one may be
writing, which lasts until somebody reads. So the others sleep after some tries, and the one that is done wakes one of them.
They ask the system for that directly (`amy_sleepWhile`, a futex, which macOS has since 14.4; before that, they go on
trying), because a panic and a full stack come here as well, in the middle of anything, where a `pthread_mutex_t` must not
be used. To sleep a little and ask again would not do: next to a thread that prints without a pause, the output is only free
for moments, and a sleeper misses them. For the same reason, one that was woken in vain is given the output the next time.
Boxes need no lock, since each thread has pages of its own.

**Tasks belong to a block.** A task that could outlive its caller could not borrow anything, which is why Go needs a garbage
collector there and `tokio::spawn` asks for `'static`. Here the block that made a group cannot end before the group does.
The compiler puts that on every way out of the block, so there is nothing to forget. For the ownership pass, an arrow
that a task runs is a borrow as always. It only lasts longer: to `join`, or to the end of the group.

**Sharing the work costs almost nothing if nobody takes it.** Each thread has a queue of its own. It adds tasks at the end
and takes them back from there. Threads without work take from the front of other queues, where the largest tasks are. So a
task that nobody takes is a function call with 24 cycles around it, without a lock and without `malloc`: what the
threads need to know of it is in a variable of the function that starts it. The first version had one queue behind one lock
and two `malloc` for each task. With 8 threads, 92 % of the time went to waiting for that lock, and the program got
slower with each thread. `std/threads/pool.amy` explains the details. What they rest on:

- *Who runs a task.* A place in the queue holds the address of a task or 0. Whoever changes it from the address to 0,
  in one atomic step, runs the task, so it runs once, also if it is the last one. Nothing else decides this. The two
  numbers that say where the queue begins and ends are hints for others. If they are wrong, a task is found late, and
  at the latest by the thread that joins it.
- *What the other thread sees.* The owner writes the task first and its place after a release fence. A thief reads the
  place, and claims it with an acquire. The other way round, the thief writes the result and then the state of the task,
  and `join` reads the state first.
- *When memory can be used again.* A task is freed by `join` or the end of its group, when its state says that it is over,
  so never while someone runs it. A thief can still look at a place, or at a list of places that has been replaced by a
  larger one. So the old lists stay until the threads stop.
- *Where a thread looks.* In a list of stands, each with a worker or empty. A thread keeps its stand. A light task takes one with its first
  task for others, and gives it back when it stops running with nothing left to take. So thousands of them can wait and nobody goes past
  them. Workers stay until the program ends, so whoever still looks at one that left finds nothing there, or a new task that it may take.
- *Waiting.* A thread that waits for a task runs others meanwhile, but only from the thread that took it. Those belong to what it
  waits for, so the wait cannot get longer through something unrelated. It works with one thread as well, since a
  task that nobody took is run by whoever joins it. For the same reason, a thread that waits for a part of an array takes other parts
  of that array from anyone: the array needs them all. Nobody may read a task before it has taken it, so the place says which array a
  part is of, in 15 bits that no address uses.
- *Sleeping.* A thread looks for work for 0.1 to 0.2 ms before it sleeps. It says that it is going to and looks once more
  before it does, and who adds a task looks at that after adding it, so one of the two sees the other.
  Before that, it writes out what was printed. That can take as long as nobody reads it, so a thread for light tasks does it
  while it counts neither as looking for work nor as asleep: nobody hands it a task then, and it does not wait for the sockets.
  A thread that waits for a task sleeps for 50 µs first, then twice as long each time, and looks in between whether the thread that has
  the task gives something away by now. Nobody says so, and when it slept until the task was over, a `parallelMap` with nearly
  all the work at the end took 1.2 times as long. For a long wait, these are a few looks: each time as long as all before together.

**`parallelMap` splits when someone asks.** It is a loop. After each block of items it looks whether its queue is empty, and only
then gives away half of what is left, first from the outermost of the arrays it is in the middle of. Splitting everything
beforehand would need a guess at how long an item takes. The first thread works alone for 5 µs before it calls the
others, because waking one takes about as long. But if the first item takes long, all others would wait for it: ten items of
200 ms took 650 ms on ten processors. So all others are offered before the first one, which costs a short array more than its
items. If the first item was over within 5 µs, it was in vain, and does not happen again for 20 ms, a hundred times as long as
those that were called look for work. Whoever takes something calls the next thread if there is more, as in Go, so that a
thread that is busy with a long item does not have to.

**A light task that waits has no stack, if the compiler knows all that it calls.** A function that waits needs its variables afterwards, and
other tasks may have borrowed them, so they must not move. That rules out stacks that grow by moving, as in Go. So the compiler generates each function
between the task and `park` of `threads/light` a second time, as one that returns when it has to wait: it leaves what it needs in a frame, and goes on there when it is
called again. That is what Rust does for `async`, but nobody writes it: which functions these are follows from who calls `park`, and all other callers use the ordinary one.
`tasks.rs` of `amy_codegen` finds them, and `steps.rs` makes them of their LLVM code.

- *Who runs it.* The first stack of each thread, `root`. When the task waits, all of its functions return to there, so nothing of it is left on that stack.
- *What is in a frame.* A number for the wait, the values that somebody reads after it, all variables that somebody has the address of, and one frame for whatever it calls.
  The compiler knows the size, so a task is one small block that never moves.
- *When a task keeps a stack.* If a function that waits calls itself, or can be between the task and its wait although only its address is known: a function that is kept, one of C,
  or the end of a value. The same if the task gives work to other threads by `run` or `parallelMap`, since whoever waits for that work does some of it.
- *A stack for a moment.* `onStack` lends a task one of its thread for a call of something unknown. That takes no lock and no queue. `serve` does so for its handlers.
- *`__hasStack()`* is false in the functions for such tasks, so a library can leave out there what needs a stack.
- *Why not LLVM's coroutines.* It has two kinds. Those of C++ can keep the address of a variable that is on a stack which is gone, see
  [llvm#236815](https://github.com/llvm/llvm-project/issues/236815): a reduced program printed wrong results with Apple's clang 21. Those of Swift copy the task for each wait.

**Other light tasks have a stack each.** Such a task gets 256 KiB of addresses and a page that nobody may touch
below them. Changing the task means saving 6 registers on x86-64 or 20 on arm64 and loading others. A thread keeps 64
stacks for the next tasks. It gets them from the system 64 at a time, opens 16 at once while no other thread does, and those it does not keep only lose their memory,
not their addresses. They go to a list from which every thread takes, since a task often ends on another thread than it began on.
Asking for each and returning it cost twice as much for 80,000 tasks on four threads, because all threads of a program share one
list of what addresses are for.

- *Who wakes a task.* Each wait has a number. A sender, the clock, the system and whoever cancels can all try to end it.
  They exchange the number for a reason in one atomic step, which only one can do, and only that one makes the task ready.
  What comes late, such as news about a socket that is closed by now, finds another number and changes nothing.
- *What a cancelled group has to wake.* Whoever cancels a group looks at every light task of the program and ends the waits below a
  cancelled group. With 16,000 tasks that takes 1 ms, so it is left out where another look does it too, or none is needed. If a block
  ends early and all its tasks are over, only its own thread could wait in it. If a group around it was cancelled, whoever did
  that ends the waits in both. And limits that run out together need one look for all. So a group of n tasks that have a
  group each ends with one look instead of n. A list for each group would make every look short, but with one, Skynet took 2 % more instructions.
- *Where it goes on.* On the thread that woke it, next after the task that runs there. Both use the same data, and often
  the one that woke it waits right after that. If there are more, idle threads take them. So a task can change its thread.
  Its stack may still be in use on the old one for a few instructions, and `away` says when it is not.
- *Which one comes first.* A thread begins with the newest of the tasks it started, and others take its oldest. That is
  the order in which a program without tasks would do the work, so a tree of tasks needs as many stacks as it is deep, not
  as it is wide. After 61 changes a thread looks at the clock and the sockets, and after 16 such rounds it begins with its
  oldest task, so nothing waits for ever.
- *Who waits for the sockets.* One thread for all of them, as in Go and Tokio: the first that has nothing else to do. The others
  sleep apart from it until there is a task for them, and threads that work look in between if nobody waits there. An earlier version had sockets of
  its own for each thread. Then most news woke one, and 64 connections on eight threads needed a quarter more processor time.
- *Who looks when a thread is busy.* The thread that waited for the sockets may get a task that calculates. Then nobody waits for
  them, although others sleep. So one more thread, the watcher, asks each millisecond whether somebody has looked since the last time. If
  not, it wakes another one, which waits for the sockets from then on. Once it has found something, it asks every 0.1 ms, until nothing was
  wrong for a while. Go does the same. Short requests next to three that calculate for 3 ms each wait for 0.5 ms at most in 99 of 100 cases.
  With sockets for each thread, that was 3 ms, since a request had to wait if it belonged to a busy one. The watcher also looks at the clocks of
  busy threads, and hands the task that a calculating one has woken to a free thread. While all threads sleep, so does this one, until
  one of them wakes up or a new one is started: that one may calculate without ever having slept. A
  request that comes then has to wake it as well, which takes 3 to 7 µs of processor time.
- *Sleeping.* A thread without tasks looks 40 times if the last thing it took from another was a new task, since more often
  follow, and else twice. Then it says that it sleeps, looks once more, and waits in `epoll` or
  `kqueue`, for the sockets if nobody does so yet. Looking longer cost a web server on eight threads 3 µs more for each request, and idle threads took tasks that were
  just woken, which would have gone on sooner where they were. Whoever starts a task first puts it where others look, and
  then asks whether somebody sleeps. So one of the two sees the other, if a fence is between the two steps on both sides. Asking
  with an addition of 0 instead of a fence and a read did the same, but took that number away from all other processors for each
  task: that was 71 % of the processor time of Skynet on eight threads. An earlier version looked before it said so. With one
  thread and sanitizers, that hung.
- *Taking tasks from others.* A thread without tasks takes the oldest of another, and up to half of the rest for later, 32 at most.
  All tasks from outside go to the first thread. When each got one after the other, all were awake for a little: with eight threads,
  starting a task took three times as long. In a program without sockets, no thread asks the system for news of any.
- *Locks.* Channels and lists of tasks have locks of one number. They are held for a few instructions, and never while
  a task changes. With those of the system, eight tasks on one thread that send to one took 1.4 times as long. Whoever waits for
  one asks after twice as long each time. When they asked without a break, the lock went to another processor for almost every
  value, and with four threads each took 440 ns instead of 50.
- *One direction at a time.* On macOS, a socket is registered for reading when a task first waits to read from it, and for writing once
  a write did not fit. When both were registered at once, as Tokio does it, the system also said after every answer that the client had got it:
  two events for each request instead of one. A thread that has no others also does not look before it sleeps, since a sleeping one hears at
  once of what is ready. Both together save a web server on one thread a sixth of its processor time. `epoll` only says that
  writing goes on if it did not before, so on Linux both directions are registered together.
- *`sleep` of `"clock"`* knows nothing of light tasks, or each program that waits would contain them. The compiler puts a call there that is empty
  in a program without them, and otherwise goes to a function that they leave in `amy.light`. A task counts how many calls from C and
  actions of `atEnd` it is in, if they can sleep. In these it sleeps on its thread, as in Go and Java: a lock of C belongs to the thread that took it.
- *`kqueue` without waiting.* `kevent` with a time of 0 sleeps for about 50 µs on macOS. `kevent64` has a flag that means now, and
  takes 0.2 µs.
- *Sanitizers.* They are told of each change of stacks, or they would report valid accesses. They are also told that a change by itself
  orders nothing. A race between two tasks on one thread would be hidden otherwise.

**The web server is written twice only where it waits.** `Server.answer` waits for all connections at once and keeps the state of
each in a list. `serve` has a light task for each, so its state is in ordinary variables. Reading a request, writing an
answer and refusing what is malformed are the same functions. `serve` sends all answers that are ready together, before it
waits for more requests. A connection begins with room for 2 KiB, which doubles whenever a read fills it.

- *Why the routes run for each request.* Express, Hono and Go keep a table of functions. In Amy, functions that are kept cannot fail or go to another thread, and take what they
  use along, so they could not share a store. So `app.get` keeps nothing: it compares the path and calls the handler at once. LLVM builds it in, and it can use all that is
  around it. The price is that a request goes past each route before its own, see [performance](docs/performance.md).
- *Why pieces are written by the handler.* For the same reason: `reply` is lent to it for as long as it runs. Whoever does not want it leaves out the parameter.
- *Chunks* are checked as they arrive and put together where they are once the last one is there. What is refused in the middle of a body closes the connection, since nobody
  knows where the next request would begin.

**A connection has a stack only while there is a request.** Its task waits for the client without one, since the compiler knows all that happens until then. A handler can call
anything, so `attend` borrows a stack of its thread for it with `onStack`, answers all requests that are there, and gives it back. An idle connection takes about 2 KB that way, from the
first moment on.

- *Who ends silence.* One task looks through all connections, sixteen times within `patience`, as long as there are any. If one is in the same wait for longer than that, the wait
  is ended with `LATE`. A time limit for each connection would cost something for each request, and one that runs out looks at every light task of the program.
- *What stays with the connection* are its socket and the text of the date. All else is made for each stay on a stack.

**The ends of channels go first.** A block waits for its tasks, and a task may wait for a channel whose other end belongs to the
block. So the ownership pass drops those that nobody can use any more before that wait, although everything else in the block has to
outlive the tasks.

**A mutex belongs to a task, not to a thread.** It is one number: the address of the task that has it, or 0, and 1 more if others wait. Taking
it when it is free and giving it back are one instruction each. So it stays with a light task that goes on elsewhere, and a task that asks for what
it has already is found out. Those who wait are in a list whose parts are on their stacks, and wait like those at a channel. Whoever comes while it is free takes it at
once, because waking the next one takes longer than most need it for; one that has waited for a millisecond gets it handed over, as in Go. `run` tasks may not use it: a
thread that waits for such a task helps out with others, and one of those could want what this thread has.

**A time limit is one more moment that a thread looks after,** next to those of tasks that sleep. The group knows where in that list it is, so it takes it out when it ends, and a
server with limits does not collect those of requests that are long over. When the moment comes, the group is marked under the same lock, so it cannot end in between. A group with a limit counts as if
one of its tasks were over. That way the end of all others does not have to ask whether there is a limit.

**No threads, no cost.** The runtime is compiled only into programs that reach it. There is no generated thread-local storage on
macOS, because programs that are run from memory cannot have any; there, each thread finds its own data with
`pthread_getspecific`, or, in optimized programs on Apple's processors, with the two instructions that this consists of.

**A constant table is data in the program.** A `const` of constants outside of functions becomes a read-only global, but
only if a function uses it or it is exported. An array that only the statements around it use stays an ordinary variable,
which can be changed. The code that uses a table sees a borrow of something that nobody owns, so the rules for borrows
already refuse to change it, to move it and to free it. Every value brings its own LLVM type, since two
members of a union look different.

**Functions run on the tree while compiling, not as machine code.** `evaluate.rs` walks through the tree that code is generated from,
after the ownership check. Memory is a list of values there, not of bytes, so wrong unsafe code ends in a message, not in the memory of the
compiler. That matters since the language server checks files that nobody has decided to run. Arithmetic is that of `constant.rs`, the same for
all constants. Only three functions of the library are done by hand, those that ask the system for memory or end the program. Steps, items and
depth have a limit. A constant that is made this way is known only once a function has asked for it, so the check starts again then,
as for everything else that is only implied.

**C gets an address and nothing else.** An arrow function for Amy is a struct of borrows, which C has no place for. So a
function for C may not use anything around it, and what C calls is a small function of its own with the calling
convention of C. It reads a small number from the lower bits of its register only, since not every compiler fills in the
rest.

**Libraries are named in the source and reach the linker in the object file.** macOS has a place for that in every object,
which both the linker and `object.rs` read. On Linux, `clang` gets them as `-l` after the program. Only libraries of functions
that the program can call are named, so `import` alone makes no program larger or slower to start.

**`Security`, `CoreFoundation` and `AudioToolbox` wait for the first call.** Loading them takes longer than everything else in the start of a small
program. So `amy build` has the linker put a check in front of each such call (`-delay_framework`). The system still looks at the start
whether they and all that is called in them are there, so what is missing is reported as before. A constant found with `dlsym` is not
ready yet, so if a name is missing, `@amy.dlsym` loads both and asks again.
Every doubt means loading at the start, with the same code as without all this: `can_wait` trusts a program only if it names no other
library, no Objective-C and no function that finds things by their names. `clang::loads_late` then reads the finished program. Without the
checks, or for a macOS before 15, it is built again the usual way. The linker needs the option from clang: if the object file says it, the
framework is marked, but there are no checks, and the first call runs into a library that was never prepared.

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

**Null needs no room if the value has some to spare** (`layout.rs`), which Rust calls a niche. The last byte of a text or an array,
a `bool`, an enum with up to 160 members and the address of a function never are 255, so that is null, and a struct has the spare
byte of its first field with one. A null around a null is 254. Storing a value then writes no tag at all. Gaps between fields are not
used, as storing the struct may write to them, nor is anything that C can write. `__zero` makes everything null or empty, so it
writes these bytes too. 3,000,000 short optional texts take 25 % less memory, and going over them 16 % fewer cycles.

**What a variable is known not to be.** For each variable, the checker keeps a list of what it cannot be at this
point: null, or some member of a type like `Circle | Square`. If only one is left, that is its type. Conditions,
`switch` and early exits add to the list, and where two ways meet, only what both know stays. The same list tells what
a `switch` has forgotten. It covers variables only, and ends with everything that could change one: a new value, a
`mut` borrow, or a loop or an arrow function that contains either. Methods are the one thing that can replace a value
without the call showing it. So those of a union may not. In checked programs, every use of a member tests the tag as
well, so a mistake here stops the program.

**Taking values apart is made of declarations.** `const { a, b: [c] } = f()` becomes a hidden variable for what `f` returns and one
ordinary declaration for each name. So `const`, `let` and `mut` need no rules of their own. What is new is in `own.rs`: a variable
can have lost some of its parts. The flow keeps the paths that were moved away, as Rust does with its move paths. At the end of
the variable, the parts that are left are dropped one by one, without a flag that is looked at while the program runs.

**A pattern in a `case` is one condition and the declarations of its names.** Whether a `case` is missing or can never run is decided
on a table of all patterns, column by column, as [Maranget](http://moscova.inria.fr/~maranget/papers/warn/index.html)
describes and Rust and OCaml do. It names an example of what is missing. That table can grow with the product of the cases,
so it ends after 20,000 steps with an error that asks to look at fewer parts at once. The tests themselves run from top to bottom. LLVM joins those
that ask for the same tag. The last possible tag is not asked for: it cost 50 of 320 ms in a loop that does little else.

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
It never goes back to `malloc`, which rarely finds a use for such a block: reading a file full of numbers again and again
took 14 MiB that way and 11 without. Of more than 256 empty pages, the system gets the memory back, but not the addresses.
If such a page is needed again after all, one more may stay from then on: a program that frees and takes 50 MB again and again
spent half of its time on asking for the same memory.

**Large blocks on macOS come from one range of addresses**, 64 MiB for each of 2 MiB or more, because the system uses a freed one
again only for exactly the same size. Up to 64 MiB of freed ones keep their memory for the next. Whether a block is one of them,
only its address says. See `largeOf` in `std/core.amy`.

**Each thread has pages of its own**, as in mimalloc, so that no thread waits for another one to get or free a box. Whoever frees
a box of another thread puts it into a list of that thread, which takes the whole list at once when a page is used up. A list for
each thread without owners, as in Zig's `SmpAllocator`, would need no such list. But then boxes that one thread makes and
another frees pile up at the second one, and boxes from everywhere mix, with the cost described above.

- *Threads that end or sleep* leave their pages to the next one that needs some, and others empty them meanwhile. Without
  that, a program whose threads make 50 MB that the first thread frees needed 97 MB instead of 53, and with `malloc` 69.
- *Empty pages* belong to nobody, so memory that one thread needed once serves all others later.
- *Finding the pages of this thread* is assembly: a register and a load. LLVM would keep the address of a variable of a
  thread across a call, and a light task can be on another thread by then. The system calls a function when a thread ends,
  also for those that C started.

On an M1 Max, 40 trees of half a million nodes next to an unrelated `parallelMap` took 1,215 million cycles with `malloc` and
take 509, as many as without threads. Eight tasks that make trees, some for others, went from 128 to 48 ms. A service that
answers with JSON needs 13 % fewer instructions for each request, and 1.2 MB more memory for its ten threads. Intel Macs,
libraries, and programs that check themselves use `malloc` if they have threads.

**A borrowed array is an address and a length.** A slice therefore costs nothing, and string literals
and parts of strings need no copy.

**The web is one more system.** `Target` has it beside macOS and Linux, so the checker, the code generator and the library ask the same
question as always, and a program needs no change. Its parts:

- *No Emscripten and no C library.* `clang` makes the object, `wasm-ld` links it, and `std/web/host.js` gives it what a page has: a clock, random numbers, a place to
  write. What C does elsewhere, such as `malloc` and `memcpy`, is Amy (`std/core/memory.web.amy`) or an instruction of WebAssembly. A program that prints one
  word is 5 KB that way.
- *32 bits, with fields as wide as elsewhere.* 64-bit WebAssembly checks each access by hand, because it cannot leave that to the memory of the processor: loops over arrays took up to
  twice as long, and Safari has none of it. So addresses have 4 bytes, but in a struct they get 8, as `layout.rs` places them. That wastes some memory, and in return all of the
  library that counts on `__size` works as it is. LLVM does not know about it: a table of `ptr` has half the size that the program uses, so tables are `i64` there.
- *Threads are workers with the same memory.* The pool is the one of all systems. What it needs of C, such as `pthread_mutex_lock` and `pthread_create`, is atomic
  instructions (`web::THREADS`), so the script only starts the workers. Each then waits in the memory of the program for work, and never goes back to JavaScript. All are there before
  `main` begins, since a page that is busy cannot start any. The thread of the page may not sleep: it is put aside, or looks again and again.
- *The same file without threads.* A page only has shared memory if the server sends two headers. The program says in one byte that it wants it, and `web/threads.js` changes that byte
  if there is none. Then the pool has one thread, and nothing else differs.
- *Tasks have no stack of their own.* `threads/light.web.amy` lets a thread that waits run another task on top of the one that waits, but leaves it to other threads first. For tasks that
  wait for each other in turns, that needs a thread each. If all threads wait, the program ends and says so instead of standing still. `WebAssembly.promising` could give each task a stack, but only
  where JavaScript is running, so workers would have to go back to it for each wait.
- *A bug of LLVM.* Up to version 22, it puts the 64 answers of a comparison of 64 bytes into a number in the wrong order ([#190358](https://github.com/llvm/llvm-project/issues/190358)).
  `web::masks` does it in four parts, which is right with all versions.

**A window in a page is drawn, and not translated into HTML.** Translated controls would look and behave differently in each browser, and `std/ui` would exist twice. So a page is a
system like macOS, with the same four files, and `std/web/window.js` is what the frameworks of the system are there:

- *Drawing.* The shader is a port of the one in `gpu.macos.amy`, and both have to be changed together: a test compares their pictures point by point. WebGL 2 has no buffers that a
  shader can read, so the quads are in a texture of whole numbers. The browser draws each letter once into another texture. WebGPU would have no use here: one call draws everything.
- *Waiting.* A page cannot wait, as nothing would arrive meanwhile. `WebAssembly.Suspending` puts the program aside in the middle of `window`. Browsers without it leave `main` by an
  error that nobody in the program sees: its stack stays where it is, so the body keeps its variables. Events then call into the program.
- *When to draw.* Presses and keys are handled at once, because only then a page may use the clipboard or keep the browser from doing something of its own. Movements and the
  wheel wait for the next picture. `requestAnimationFrame` is only asked for if something changed or moves.
- *Typing.* Phones and input methods only work with a real text field, so there is one that nobody sees, with the text around the cursor. What was typed is found by comparing it with
  what the program knows, and not from the keys: corrections, dictation and Android have none.
- *Screen readers.* An element that nobody sees lies over each control, with its role, name and value. They are brought up to date a tenth of a second after the last change.
- *Size.* People wait for each byte, so functions of `std/ui` are compiled to be small there, which saves a fifth of the todo app, and the program's own to be fast. The table of the
  powers of ten that printing fractions needs is worked out when it is first used.

**There are no global variables.** `share.rs` gives each function that uses a `let` of the top level one more parameter for it, and passes that on in each call, before anything is
checked. Functions that are given others hand them the variables too. So the ownership pass sees all of it, and nothing after the parser knows of it.

**Tags are calls.** `markup.rs` splits them into tokens, `element.rs` turns them into calls of `std/html.amy` under names that no program can write, and the checker sorts named arguments, so
there is no second tree and nothing is compared. A handler follows its element as `if (hit()) { ...; leave(n); return }`: the pass ends there, marked as `cut`, and the next one describes everything.
So a handler can remove the item that its loop is at. `css/motion.amy` moves elements, also with springs, and `leaving.amy` puts those with an `exit` back into the tree before the
layout until they are where they go. A window without them pays one comparison.

**Windows are described anew after each event.** `std/ui` is written in Amy, down to the calls of the system. `state.amy`
runs the body of the window, which fills a flat list of nodes, and compares nothing: a pass over the settings panel takes
3.5 µs on an M1 Max (`benchmarks/ui/pass.amy`), of 8,300 between two pictures at 120 Hz. `layout.amy` gives each node a place in four walks over the list,
without knowing anything about fonts or screens. `paint.amy` turns nodes into quads of 80 bytes: boxes, letters, lines
and shadows are all the same to the graphics processor, so one call draws them. If the quads are the same as before, no
picture is made. What has to survive a pass, such as how far something is scrolled, is in slots that are found by the
place in the source (`__caller`), the blocks around it, and `key`. `fonts`, `gpu`, `system` and `tray` are the only files that differ
between systems. On macOS they call Core Text, Metal and AppKit through `objc_msgSend`, so there is no C or Objective-C
to build, and a program without `window` links none of it.

**Nobody signs up for a key.** Other libraries keep a list of shortcuts, and have to notice when one is gone. Here the body asks
`shortcut("main+w")` in each pass, which only looks at a `bool` while no key is pressed. When one is, all that fit are noted in
one pass, and the best of them hears of it in a second: the one next to what has the keyboard, or the last, since what is drawn
last lies on top. Dear ImGui decides it like this too. So a dialog needs no scope, and `system` knows after these passes whether
anybody wanted the key. Only then the menu gets it, which is why ⌘W can close a tab. The menu "Edit" still comes first, because
macOS asks people before a program reads the clipboard in any other way. `ui/keys` does not know that there are windows.

**A window and its picture change size in the same moment.** The layer hands its picture over within the transaction of AppKit
(`presentsWithTransaction`), but only while the size changes, because it costs time in all others. If a picture is late all the same,
the old one stays at the upper left corner instead of being stretched, and what is uncovered has the color of the theme and not
black. What Zed does, a view that draws in `displayLayer:`, was worse here. Of the pictures of a screen recording while a program
changed the size of its window, 24 to 39 % showed something wrong before, and 11 to 20 % do now; for a window of AppKit alone it is
5 to 12 %. The computer was very busy during these, and both ran in turns. A window with `fits` asks for the height of its content
in each pass, which is a second layout, and gets it together with the picture. A `fold` is laid out as if it were open, and then only
a part of its height counts. So nothing in it moves or wraps while it opens.

**Styles are kept by what they are made of, and only by that.** With a sheet, `css/engine.amy` computes a style once for nodes that
have the same rules, the same style around them and the same fields. A field that changes with every step makes a new one
every time. So the place of what is on a canvas is not part of the key: the program says where that is, and its style does
not depend on it. Before, each step of the cursor in `apps/edit` left 2.4 KB behind, 21.8 MB after 9,600 steps instead of 3.2.
Sizes that a program animates do belong to a style. For those there is a limit, 256 styles and two for each node, after which all
are computed anew; it used to be 4,096, which is 10 MB. A test in `css.test.amy` moves something and allows no allocation.

**A box is asked few different questions, and an answer that a pass needs is kept.** To find out how large a box is,
`css/flow.amy` asks all that is in it: how narrow it can be, how wide it would like to be, and how high it is then. If only one
answer is forgotten and asked for again, each level costs a multiple of the one inside of it. There were 18 different questions
for a box in rows and columns, and room for 6 answers. So `plain` first takes out of a question what does not matter for this
box, as [Taffy](https://github.com/DioxusLabs/taffy/blob/main/src/tree/cache.rs) does: the room where the size is given, and the
height if only the width is asked for, unless something inside has an `aspect-ratio` or wraps downwards. That leaves 2 to 6, and
10 in grids with baselines. The answers of all boxes are in one list, so a text that needs two has room for two, and a box can have
up to 100. `screen.boxes()` counts how many boxes were laid out.

**JSON goes straight into values.** `JSON.parse` is written in Amy, in `std/json.amy`, once for each kind of type.
`for...in` repeats its body for every field, so every struct gets a reader of its own. It expects the fields in the order
in which they are declared, and only looks further where that is wrong. A value starts as zeros, which already are an
empty array, text or map, or null. So an error in the middle frees it like any other value.

**JSON is read where it is, except for its end.** No JSON contains a zero, so with zeros behind a text, whatever is looked for
stops there and nothing has to ask whether the text goes on. But a borrowed text has something else behind it. So the reader
goes over to a copy for the last 128 bytes, with 32 zeros after them. That is more than what one step reads: some space, the
name of a field, a number, and 16 bytes at once. So it only looks once for each part of an object or array whether it is time
to change over, and again in what can be of any length: texts, digits, spaces and comments. Nothing outside of the text is
ever read. simdjson and sonic-rs copy the whole text, or read behind its end as long as that is in the same page of memory.

Whoever changes the reader: the number of instructions says little about its speed there. With the call that changes over
inside of the loop for texts, the position went through memory in each round, and 10 KB took 1.6 times as long with 1 % fewer
instructions. Now loops keep it in a variable, and `turn` is `__apart()`. A call of its own for numbers with many digits,
which `canada` never makes, cost 4 to 7 % there. Taking the last digits of a number at once instead of one by one cost it 20 to
40 %, since the next position then has to wait for their number, which a loop lets the processor guess.

**Reading JSON guesses, and checks the guess.** Where the next part starts depends on where the last one ends, so a
processor would do one after the other. But it goes on with what it expects while a comparison is still running. So the
reader does not count the spaces in front of a line: it expects as many as its depth calls for, and compares them. The
same goes for names of fields. If a guess is wrong, it counts.

The end of a text cannot be compared like that, it has to be found: load 16 bytes, compare them, move the result to an
ordinary register, count. `amy_foresee(n)` gives back `n`, but through a jump to one of 17 places, one for each number up
to 16. The processor guesses the jump and goes on with that number at once, as it does with a condition. Formatting
`twitter` took 1.4 instead of 2.4 cycles for a byte with it. Where lengths are random, the guess is wrong most of the time
and costs up to 13 %.

**With random lengths, it is better not to guess at all.** `amy_same`, `amy_marks` and `amy_between` ask 64 bytes at once
whether they are some byte, one of four or in a range, and answer with a bit for each. From those,
[`index.amy`](apps/jsonfmt/index.amy) computes where every part of a text starts, without a branch that depends on the
text. simdjson does the same. On arm64, LLVM needs 27 instructions to turn 64 answers into one number, and Amy's own
sequence 8. One of four is found with a lookup in a table, which needs less than four comparisons. `amy_words` finds all
bytes that a name can have, with two lookups; [`jsparse`](apps/jsparse) reads names with it.

**Writing a text into JSON goes on by 16 bytes, however many of them need an escape.** It used to go on behind the first of those,
so each step had to wait until the one before knew where that was, and a text of JSON inside of JSON took 5.7 cycles for a byte. Now
`amy_escapes` says with a bit for each which of the 16 need one. On ARM, `amy_widen` puts all backslashes between them at once:
it looks up where each byte goes, 8 at a time, in a table with a row for each of the 256 ways. That has no branch that depends on the
text and takes 0.5 cycles. Every x86-64 has to do, and the older ones cannot move bytes by a table, so there the writer goes through
the bits and looks up what each such byte becomes. That is also the way on ARM for the few bytes that become `\u0001`. Texts
without an escape never get there: they are copied and looked at in one go.

**What is seldom needed stands apart.** `__apart()` as the first statement keeps a function out of its callers and lets it
save nearly all registers itself (`preserve_mostcc`), so that a loop with such a call in it does not have to. A condition in
front of such a call counts as seldom true, and what it leads to is put out of the way. `push` grows an array like this. The
function is not `cold` for LLVM: the first `push` to a new array always calls it, and then all code around that would be cold
too, which cost a sieve 15 %. `__rare()` does make a function `cold`, for what is hardly ever called at all, such as making the
error of a wrong JSON text: LLVM then takes every way to it for a rare one, wherever the call stands. `__inline()` always builds a function in, and `__noInline()` never does. Only `std/` and
programs that have measured a gain should say any of these.

**Whole programs.** Only functions the program can reach are compiled, together, so LLVM can inline
anything.

## What keeps it correct

The ownership rules carry the promise of memory safety, so most of the testing is aimed at them.

- **The rewrite is explicit.** `own.rs` turns every drop into a visible operation, and the code
  generator adds none of its own.
- **Cases.** `crates/amy_cli/tests/cases` has a program for each rule, including one that has to be rejected for each
  way to break it. Accepted programs also run with AddressSanitizer and a leak check, unoptimised,
  because LLVM deletes some invalid accesses before the sanitizer can see them.
- **Random programs.** `crates/amy_cli/tests/ownership_fuzz.rs` writes functions that move, borrow, replace and free
  values at random, and call others that fail at times. Whatever the compiler accepts has to run without an invalid access or a leak, and
  has to print the same when optimised. This matters because the rules are also passed to LLVM as
  `noalias` and `readonly`, and a wrong promise there breaks only optimised programs. Two more kinds of programs exist twice, once as
  written and once with a `.clone()` at each text that may be borrowed, and both have to print the same: one names texts in structs while
  methods change things around them, the other makes texts shorter in loops.
- **Planted bugs.** To check that the random programs can find mistakes at all, 22 bugs were put into
  the compiler one at a time. Some went unnoticed at first; the generator was extended until it found
  each of them. Four more were planted when closures were added and six with errors, and each was noticed. Of nine
  planted when `mut` became optional, the cases missed one at first, and of fourteen with unions, four. It has also found a real
  one: a borrow that was lost when taking an item of a returned slice.

- **Schedules.** `crates/amy_cli/tests/threads.rs` runs programs with 1, 2, 4 and more threads than processors, and with random pauses at each
  step where threads could get in each other's way. A seed decides the pauses, so a failure can be repeated. They run with
  AddressSanitizer, ThreadSanitizer and optimised, and programs with a race have to be reported.
- **Failures.** `crates/amy_cli/tests/failures.rs` runs one program that fails in many ways, optimised, sanitized and from memory, and
  compares what it says: a call too few, or one that never happened, is a mistake.
- **Terminals, C and panics.** Terminals are tested on pseudo-terminals, which show what a program wrote and in what state it left them, after every way
to end. The numbers for each system are compared with what its C headers say. Panics are tested in processes of their own.
What goes between Amy and C is compared with the same calls made by C, in `crates/amy_cli/tests/foreign`. `structs.rs` makes six structs
of every size from 1 to 40 bytes and sends them both ways: as arguments and results, in functions that C calls, and through pointers. For
the systems where the tests do not run, it compares the types in `abi.rs` with those in the LLVM IR of `clang`. `sin` and the like are
compared with results that `crates/amy_cli/tests/math/reference.py` computes with 420 digits. No test plays a sound.

Floating-point numbers are checked separately: `crates/amy_cli/tests/floats.rs` prints tens of thousands of them, chosen
around the borders of the algorithm and at random, and compares the digits with Rust's.

This is testing and not a proof. Code in `unsafe` blocks, including the standard library, is trusted.

## Known limits

- A `T | null` of a number, or of a struct of numbers only, takes extra space for a flag.
- Freeing a tree calls a function for each level, other than for the last field. Roc and Koka need no stack for that,
  because they have room for a link in front of every value.
- A function that is kept takes whole variables. For one field of a struct, write `const port = config.port` first.
- Functions that take functions are only checked when they are used, like generic ones.
- Plain structs, which own no memory, are copied by `const p = points[0]` and `let p = points[0]`. A later change to
  one is not seen in the other, unlike in JavaScript. Only a `const` that is itself changed stands for the original.
- What one instance of a generic function changes counts as changed in the others whose types could be. That can refuse
  a correct program, which then has to be split.
- Values cannot be moved out of a field; the whole struct has to be taken apart by a method.
- A report of a failure lists 16 different calls, does not know why a caught error led to another one, and can miss calls
  that LLVM turned into a loop. If the stack is full, it can also miss what called the functions that lead to themselves.
- A stack of a light task has a fixed size. Nothing says in advance that a function needs more.
- Tasks that wait for each other hang without a message.
- A `kill`, a crash and C code that calls `_exit` or `abort` skip what `atEnd` should do.
- The check for leaks counts all memory, also what C libraries keep on purpose, such as those for sound. `leaks` on macOS and
  Valgrind on Linux tell them apart.
- Lists of an extern function's extra arguments and the format for them are not compared, as in C.
- The compiler stops at 65,536 generic instances or 32 nested types, instead of running forever.
