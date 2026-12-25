# Gaps in the language: decisions and measurements

One section for each finished item of the list in issue 27. Baseline: `e8b87e0`.

**Memory** is the peak that Linux reports for a process. It counts that of the parent before `exec` too, so a small C program
starts the others, and not Python, whose 11 MiB would be the answer for all of them.

**[C]** = counted exactly with `amy profile run --collect counts`, so the load of the machine does not matter.

## 1. Functions that are stored and returned

Done in its own branch (#22). [closures.md](closures.md) has the decisions, the cases and the experiments. Together with the rest of
this list, three things are added:

- A kept function cannot take a `ref struct` (section 3) that is around it. Each of the two branches was right alone; together,
  `() => view.item[0]` could outlive the array it reads. Three programs that did are now cases.
- Functions can be the values of a map and the items of an array of a fixed length. They cannot be compared, so a struct with one
  has no `==` and cannot be a key.
- A method of an interface can take a function.

## 2. Changing values in a map

**Decision.** What a function returns with `ref` can be changed if what it was called with can. The compiler makes a
second version of the function for that, so `get`, `getOrInsert`, `last` and `find` need no twins. The use decides, as in
[Hylo's subscripts](https://github.com/hylo-lang/hylo-lang.github.io/blob/f0ed03be3748a7feb03a3223373e5cea338cf51c/src/content/docs/docs/user/language-tour/subscripts.mdx?plain=1).

- `for (const [key, value] of map)` allows changing `value`. A key never changes: its place depends on it.
- `map.getOrInsert(key, value)` is named as in
  [JavaScript](https://github.com/tc39/proposal-upsert/blob/351528e4a6f47c557d141b8086fa4b9391cbef03/README.md?plain=1). `value` is
  always computed; one that is not needed is freed at once.
- `map.getOrInsert(word, 0) += 1` works, though JavaScript refuses a call on the left of `=`. What is returned is a place,
  like `counts[word]` would be.

**Not done.**

- A special case for `Map`: it would have left out `find`, `last` and every function that a program declares.
- `ref mut` as a return type: whoever writes the function would have to know what callers want.
- `m.get(k) ?? other` cannot be changed. As before, the program has to say which one it means.
- Uses are counted in the order of the text. So `if (done) { rows.pop(); return }` is refused while a borrow of `rows` is
  used further down, though that way never gets there. It was like this before, for all borrows, and is safe.

**Lookups [C].** 2,000,000 operations on 5,000 keys, and 1,000,000 on 5,000 players. 8,188 of the searches are from growing.

| | `_first`: searches for a key |
| --- | ---: |
| `counts.set(w, (counts.get(w) ?? 0) + 1)` | 4,008,187 |
| `counts.getOrInsert(w, 0) += 1` | 2,008,188 |
| `get`, a new player, `set` | 2,013,188 |
| `get`, then `player.health -= 1` | 1,013,188 |

So `getOrInsert` looks once, both for the 5,000 words that were missing and for the others.

**Programs without it.** Of 55 programs, those without a map have the same LLVM IR as before, except for the line numbers of
the library in the table for failures.

**Checked.** Ordinary and sanitized cases, 8 generated programs of 400 functions, four of them with threads and the race
detector, and the whole suite. `json.amy` and three tests of the profiler ran out of time next to other work on the same
computer and pass alone. `threads_can_end` fails there also with the baseline.

## 3. Structs that borrow

**Decision.** `ref struct`, as in [C#](https://learn.microsoft.com/dotnet/csharp/language-reference/builtin-types/ref-struct):
its fields borrow, and it can only be a `const`, a parameter, a result or a field of another one. So a value of it is
followed like any borrow, and no lifetimes have to be written.

- It has the loans of everything it was made from. A function that returns one lends all that it borrowed.
- Numbers in it are copied and can be changed. What it borrows cannot be exchanged: through a `mut` parameter, a function
  could put a borrow into a variable of its caller, who would not notice.
- No `T` stands for one. That alone keeps it out of arrays, maps, tasks and generic functions.
- A text is never copied to make a field work. The copy would have no owner.

**Not done.**

- Lifetimes as in Rust. They would allow arrays of tokens, at the price of a second kind of parameter for every type.
- `ref` in front of single fields of an ordinary struct. Every struct would then need the rules above, or not, depending on
  its fields, and adding a field could break a program elsewhere.
- Loans for each field. `pair.left` keeps the source of `pair.right` borrowed too.

**A scanner** that looks up each of its tokens, 60 times over 1 MB: `python3 benchmarks/borrow/run.py`. The counts are for one
time over it with `amy profile run --collect memory`. The times are from a computer with other work (load 46 on 16 cores),
15 runs of each in turn, so only the order means something. Nine more runs of each had the same order.

| Token | Allocations | Copied | User time: least | median | Memory | Program |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| `ref struct` with the text | 7 | 3.14 MB | 97 ms | 151 ms | 3.0 MiB | 44,088 B |
| two offsets | 7 | 3.14 MB | 135 ms | 235 ms | 3.0 MiB | 44,088 B |
| struct with a copy | 20,007 | 4.17 MB | 154 ms | 328 ms | 3.1 MiB | 44,048 B |

The 3.14 MB are from making the source. Offsets have to be checked against the source again each time. In a first version
that only looked at the length and the first byte of a token, LLVM removed the copies altogether.

**Checked.** 25 cases, 8 generated programs of 400 functions with new traps, four of them with threads and the race
detector.

## 4. Arrays of a fixed length

**Decision.** `T[4]`, stored in place, as in [Zig](https://github.com/ziglang/zig/blob/18ce961fca33704095d3d09ddbc34703164812d0/doc/langref.html.in#L2006)
and [Swift](https://github.com/swiftlang/swift-evolution/blob/d0aae69cad105358714847c79c2d4be5f16019fb/proposals/0453-vector.md?plain=1#L60-L90).

- **Without a value: zeros**, for numbers and `bool`. Tracking which items were filled is not possible with an index that is
  only known when the program runs, and LLVM leaves out zeros that are overwritten.
- **At most 64 KiB**, wherever it is. A light task has 256 KiB. The rule is the same for variables and fields, since a struct
  can become a variable.
- **Stack probes** for functions with more than 4 KiB of variables. The guard of a light task is 16 KiB, so a frame of 64 KiB
  could reach beyond. Clang 23 makes them for x86-64 and arm64 Linux and for arm64 macOS; the last two were only looked at,
  not run. A light task with 5 frames of 56,000 bytes ends with SIGSEGV, both with clang and in `amy test`.

**Not done.** Methods that change it, such as `sort`: they work on the address, length and room of an array, and here there
is no such record. Functions that are generic over a length. `for (mut x of cells)`: use an index.

**A buffer of 24 bytes** for each of the numbers: `benchmarks/fixed`. Counted for 20,000 numbers with
`amy profile run --collect memory`:

| | Allocations | Bytes |
| --- | ---: | ---: |
| `u8[24]` | 2 | 32 |
| `u8[]` | 20,002 | 480,032 |

Three million numbers, ten runs of each in turn, on a computer with other work (load 10 to 45 on 16 cores). The least time is
the one that other programs disturbed least.

| | CPU time: least | median | Memory |
| --- | ---: | ---: | ---: |
| Rust, `[u8; 24]` | 105 ms | 172 ms | 1.8 MiB |
| Amy, `u8[24]` | 116 ms | 269 ms | 1.0 MiB |
| Go, `[24]byte` | 153 ms | 286 ms | 1.9 MiB |
| Amy, `u8[]` | 202 ms | 329 ms | 1.0 MiB |
| Bun, `Uint8Array` | 3,181 ms | 4,332 ms | 33.2 MiB |

Rust, Go and Amy with `u8[24]` are too close for this computer to put them in order. With 30 million numbers, Amy had the least
time (1,143 ms, Rust 1,575, Go 1,626; five runs). The numbers do not fit in 32 bits, so Bun divides floating-point numbers, and makes
an object for each buffer.

**Checked.** 19 cases, the whole suite, and the LLVM IR of 102 older programs: 101 are the same as before, and `math_reference`
has the attribute for stack probes, because its top level has more than 4 KiB of variables.

## 5. Comparing whole values, and using them as keys

**Decision.** `==` compares structs, arrays, unions and `T | null` by what is in them, if everything in them can be compared,
as [Go does for structs](https://github.com/golang/go/blob/e4ef5a2941fbe65c5157153d13fd6fcc334d6ed0/doc/go_spec.html#L5275-L5280).
Nobody has to ask for it. In JavaScript, `==` of objects asks whether it is the same object. Amy has no names for that:
every value has one owner.

- **Floats** compare as always, so a struct with `NaN` is not equal to itself, and `0.0` equals `-0.0`. They cannot be in a
  key, which would never be found again.
- **Keys** are whole numbers, `bool`, texts, enums, and structs, arrays, unions and `T | null` made of these. A map keeps
  a copy, as it does of texts. So a struct with `drop` cannot be one, and arrays of a fixed length only with numbers.
- **Library types** such as `Map` cannot be compared: what is in them does not say it. Neither can a `ref struct`.
- **The hash** goes from part to part. That of a text or an array has its length in it, so `"ab", "c"` and `"a", "bc"` differ. The
  bytes between fields are never read.
- `includes`, `indexOf` and `t.is` use `==`, and needed no change for this. A failed `t.is` shows the values like `inspect`.

The compiler only goes through the parts of a type (`whole.rs`); arrays and `null` are three methods each in `core.amy`.

**Not done.** `<` for structs, as nothing says which field counts first. An own `equals` or `hash` for a type. A fast way
for arrays of numbers: it compares one after the other.

**A map with places on a grid as keys**, 4,000,000 times `getOrInsert`: `benchmarks/keys`. Five runs of each in turn, load 25 to 39
on 16 cores.

| | CPU time: least | median | Memory |
| --- | ---: | ---: | ---: |
| Amy, `struct Place { x, y }` | 100 ms | 121 ms | 2.5 MiB |
| Go, `struct` | 436 ms | 958 ms | 5.6 MiB |
| Rust, `HashMap` as it comes | 591 ms | 679 ms | 4.2 MiB |
| Amy, `${x},${y}` as a text | 732 ms | 807 ms | 2.7 MiB |
| Bun, `${x},${y}` as a text | 5,394 ms | 6,706 ms | 44.4 MiB |

Rust's own hash is SipHash, which is slower and harder to attack than Amy's; other crates are faster. JavaScript finds an object only
by that same object, so a text is the usual way there. A number, `x * 200 + y`, would be faster in all of them.

## 6. Iterators

**Decision.** Generators as in JavaScript, which work as [Go's iterators](https://github.com/golang/go/issues/61405): the body of the loop
becomes a function that the generator calls with each value, and `false` from it means "no more". And lazy chains,
`xs.values().map(f).filter(g)`, with the names and the order of
[JavaScript's iterator helpers](https://github.com/tc39/proposal-iterator-helpers).

- **Not a value.** A chain that can be kept needs a type for each step, or an allocation. Nothing here needs one. The compiler writes the
  steps into the loop instead.
- **Errors go around the generator**, not through it. In the first version, they went through it. A `try` around a `yield` then
  took the errors of the loop, which JavaScript and Go do not allow. Now they are kept outside of it, like the value of a `return`.
  This also made the generators simpler: none of them has a version for loops that can fail.
- **Eager chains stay eager.** `xs.map(f).filter(g)` runs all of `f` first. Whoever prints in `f`, or changes something that `g`
  reads, would see another order. That the functions have no effects is not proven anywhere, so nothing is rewritten. *(Since
  2026-12-25 it is, and they become one loop where nobody can tell: see `facts.rs` and `join.rs`.)*

**Not done.**

- A generator in a variable, with `next()`: two of them at once, as for merging, need a stack or a state machine each.
- A generator that goes through itself and changes the values on the way. Each depth would be a function of its own. It is refused with
  a message that says so.
- `yield` in an interface, and `for (const x of either.walk())` where `either` is a union.
- `flatMap`, `drop`, `some`, `find` and others of the helpers: a loop with `break` does the same. *(`find`, `some` and `every` are there
  since 2026-12-25. No program here has a use for `drop`, `takeWhile` or `flatMap`.)*

**What it costs.** Three operations (`map`, `filter`, `reduce`) on numbers. Load 6 to 11, five runs of each in turn, CPU time in ms.
`benchmarks/chains` has the programs.

| | 10,000,000 items, 5 rounds: least | median | peak | 100 items, 1,000,000 rounds: least | median |
| --- | ---: | ---: | ---: | ---: | ---: |
| Amy, loop written by hand | 247 | 329 | 77.2 MiB | 81 | 144 |
| Amy, `xs.values().map(f)…` | 212 | 226 | 77.2 MiB | 102 | 138 |
| Amy, `function*` through `function*` | 219 | 263 | 77.2 MiB | 100 | 119 |
| Amy, `xs.map(f)…`, as before | 1184 | 1323 | 191.9 MiB | 257 | 294 |
| Rust, iterators | 228 | 436 | 78.1 MiB | 85 | 212 |
| Go, `iter.Seq` | 641 | 840 | 78.5 MiB | 197 | 253 |
| Bun, arrays | 2219 | 6839 | 522.3 MiB | 5636 | 8549 |
| Bun, iterator helpers | 3436 | 8178 | 263.1 MiB | 6582 | 7847 |

The first three are the same within what the load of the machine makes of them. The loop by hand and the two generators, one through the
other, have the same machine code, and the chain differs only in which registers it uses. In 1,000 rounds of 100 items, all three make
3 allocations of 832 bytes together, and the eager chain 2,003 of 1,792,832 bytes **[C]**. Go had iterators that were slower when
[a function returned them](https://github.com/golang/go/issues/69411). Here, `function*` is that function, and is
compiled for each loop.

**Checked.** 17 cases, also with the sanitizers and in `amy test`. The generated programs loop over generators and chains with `break`,
`return`, errors, groups of tasks and nested loops in them, and are compared with the same programs with ordinary loops. This found
that the second `return` in a body crashed the compiler.

## 7. Interfaces

**Decision.** The first two of the three steps in the issue.

1. **A method that all members of a union have** can be called on the union. The compiler writes the `switch`. The results have to
   have one type. `own` methods are refused: they would leave a union whose content is gone.
2. **`T extends Shape`**, met by having the methods, [as in Go](https://github.com/golang/go/blob/e4ef5a2941fbe65c5157153d13fd6fcc334d6ed0/doc/go_spec.html#L1607).
   The body is checked where it is written, as in Rust and Swift. Then it is compiled for each type, as before.
3. **`Shape[]` for any types at all: not done.** It needs a table of functions for each value. No program here has types that
   `type Either = A | B` cannot list. Plugins would.

**Which bodies are checked where they are written.** Those whose type parameters all have `extends`. With `<T extends Shape, N>`,
nothing says what an `N` can do, and refusing `n + n` would take away what generics can do today. So these are checked for each use
as before, and only the call is compared with the interface. The same goes for functions that take a function. A kept function could
stand for any other there, but it cannot go to other threads, where one that is passed can.

**Not done:** interfaces with type parameters or fields, one interface that extends another, `extends` with a union, and `this` as a
type, which `compare(other: this)` needs. Nothing in the library or the examples needs them yet.

**What it costs.** Nothing while running. `total` with `T extends Shape` and one written for `Square[]` give the same machine code
instruction by instruction, 33,400 bytes both, and so do a method called on a union and one called in a `switch`. 86 older programs give the
same functions in LLVM IR as before.

**Checked.** 26 cases, also with the sanitizers and in `amy test`. Comparing the older programs found a mistake of the first
version: with an enum as key, the map kept a number of 8 bytes in a place for 1. `whole_keys.amy` does not compile with it. A case of section 5 had it, and now compiles again.

## 8. Functions that run while compiling

**Decision.** The small version: a top-level `const` that functions use can be made by functions. No keyword, no types as values, no
code that makes code. The measurement in the issue comes first, and says that more would not pay:

| Worked out by `clang` at | `-O0` | `-O3` |
| --- | --- | --- |
| a sum in a loop | no | yes |
| `fib(20)` | no | no, the calls are still there |
| the table of squares, or of CRC-32 | no | no, the function is inlined and still fills memory from `grow` |

**What the table brings.** CRC-32 of 64 bytes, 3,000,000 times, 25 runs of each in turn at a load of 5:

| | CPU least | median | allocated | reallocations | executable |
| --- | ---: | ---: | ---: | ---: | ---: |
| made at the start and passed along | 465 ms | 565 ms | 2,128 bytes | 6 | 20,920 bytes |
| made while compiling | 483 ms | 551 ms | 96 bytes | 0 | 20,888 bytes |
| written out by hand | 468 ms | 549 ms | | | 20,888 bytes |

The time is the same within the noise, and compiling takes about 10 ms longer. So the gain is not time. It is that a function can use
a table without having it passed through all its callers. 159 older programs give the same LLVM IR as before, byte by byte.

**How others do it.** Rust runs [its own middle representation in Miri](https://github.com/rust-lang/rust/blob/5425a60cff296e5b267f700a2349fb5c56bf2816/compiler/rustc_const_eval/src/interpret/step.rs), Zig
[its typed tree in Sema](https://github.com/ziglang/zig/blob/18ce961fca33704095d3d09ddbc34703164812d0/src/Sema.zig), with a [quota of backward branches](https://ziglang.org/documentation/master/#setEvalBranchQuota).
Both have the memory of the compiled program byte by byte, for casts between pointers. Here, values are trees, which refuses
such casts, needs no layout, and takes 630 lines. Machine code from `amy_native` would be faster, but it would run in the
language server while somebody types.

**What was tried.**

| | Before | After |
| --- | ---: | ---: |
| 16 constants in one function, compile time: each found in a round of its own, or all in one | 3.5 s | 0.35 s |
| a function without an end, longest time to say so: limit on rounds and calls, or on nodes | 0.5 to 5.0 s | 0.5 to 1.1 s |
| 2,000,000 rounds with 20 operations: `K` or a small `Number` for arithmetic | 4.8 s | 4.1 s |
| numbers as tables of one value, or written where they are used | `amy test` needs `clang` | does not |

Counting calls instead of nodes also let 200 calls of deeply nested code overflow the stack of the compiler.

**Not done.** `Map` and texts that are put together: both work on bytes. Mathematics from C: the compiler would need the results of the
system that the program is for. Types that contain themselves. A keyword that forces it: use from a function does.

**Checked.** `crates/amy_cli/tests/constants.rs` makes 240 functions with random arithmetic on all ten kinds of numbers, runs each in the compiler and in
the program, and compares. 1,680 more with other seeds agreed. The first version of this test compared a program with itself and would have
passed anything. Two mistakes that were put into the compiler on purpose (shifts, `f32`) now make it fail. It also looks for the four squares in the
LLVM IR.

## 9. Taking values apart, tuples and patterns

**Decision.** `const { name, at: [x, y] } = user`, tuples as types, and the same patterns in a `case`, with conditions.

- **Borrowing or moving** is said by the word in front: `const` borrows every part, `let` moves it, `mut` changes it in place. Rust decides
  that from the type of what is matched ([binding modes](https://doc.rust-lang.org/reference/patterns.html#binding-modes)), which has to be learned. In
  JavaScript nothing moves.
- **What is left of a value** can still be used and is dropped with its variable, as with the
  [move paths](https://github.com/rust-lang/rust/blob/5425a60cff296e5b267f700a2349fb5c56bf2816/compiler/rustc_mir_dataflow/src/move_paths/mod.rs) of Rust. Before this, moving one field ended all.
  Where a part may be gone on one way and there on another, the drop moves to the way on which it is there. So there are no flags.
- **Tuples** are structs with the fields `0`, `1` and so on, in the compiler and in `core.amy`. The type says `[string, i64]`, since `[1, 2]`
  alone stays an array. Swift and Rust write `( )`, which in JavaScript means something else.
- **Complete or not** is decided as by [Maranget](http://moscova.inria.fr/~maranget/papers/warn/index.html), like in
  [Rust](https://github.com/rust-lang/rust/blob/5425a60cff296e5b267f700a2349fb5c56bf2816/compiler/rustc_pattern_analysis/src/usefulness.rs) and OCaml. A `case` with a condition counts for nothing.
- **A condition cannot change what is looked at.** The names of its `case` borrow from there. Rust has the same rule
  ([fake borrows](https://github.com/rust-lang/rust/blob/5425a60cff296e5b267f700a2349fb5c56bf2816/compiler/rustc_mir_build/src/builder/matches/mod.rs)); OCaml allows it, and
  [compiled it wrongly](https://github.com/ocaml/ocaml/issues/7241) for years.

**What it costs.** Nothing while running, against the same program without patterns. At a load of 7 to 17 on 16 cores, in turns:

| | CPU time: least | median | Allocated |
| --- | ---: | ---: | ---: |
| 100,000,000 values, one of three types, patterns with a condition | 268 ms | 413 ms | 65,440 bytes |
| the same with `if` in every `case` | 279 ms | 422 ms | 65,440 bytes |
| 2,000,000 values, `let { name, list } = make(i)` | 120 ms | 178 ms | 328 MB, 4,000,002 times |
| the same with `let name = made.name` | 205 ms | 273 ms | 429 MB, 6,000,002 times |
| 200,000,000 pairs returned as `[i64, i64]` | 1,851 ms | 3,124 ms | |
| the same as a struct | 2,276 ms | 2,731 ms | |

The second pair differs because `made.name` copies the text: `made` could still be used. A pattern has nothing else to use it from. The
machine code of the last pair has the same size, and which one is ahead changes from run to run. 150 older programs give the same functions in
LLVM IR as before, except `move_field.amy`, which now drops the rest of a value later.

**What was tried.** The first version asked for the tag of the last possible type as well, and lost 50 ms of 320 in the first program. One
drop flag for each part, as Rust does it, was not needed: the check already knows all ways on which a part is gone.

**Not done.** Defaults (`{ a = 1 }`) need a value that can be missing, which only `T | null` has. `...others` needs a type without a name.
Patterns as parameters are one line more in the body. `a | b` inside a pattern: two cases do. Ranges: a condition does.

**Checked.** 14 cases, most of them of what is refused. The random programs of `ownership_fuzz.rs` take structs, tuples and unions apart in
all three ways, move and refill single parts, and use conditions. On the way, `p.tags = f(p)` was found to read freed memory, also before
this work. It is refused now (`fail_assign_moved.amy`).

## 10. Vectors and a choice of processor

**Decision.** No vector type. `amy build --cpu=...`, and `fma` by name.

The issue asks to measure four loops with vectors in LLVM IR first, and to build the type if two become twice as fast. Against the loop
as anyone writes it, all four do. But a loop over a fixed array (section 4) does as well. LLVM makes the same vectors of it,
and the results are the same bit by bit. CPU time in ms, least and median, load 9:

| | one by one | lanes in `T[N]` | vectors in IR | lanes, `x86-64-v3` | vectors, `x86-64-v3` |
| --- | ---: | ---: | ---: | ---: | ---: |
| product of 1,024 pairs of `f64`, 300,000 times | 318 / 391 | 90 / 128 | 86 / 120 | 56 / 88 | 57 / 72 |
| sum of 4,096 `f32`, 100,000 times | 461 / 602 | 33 / 59 | 32 / 43 | 30 / 38 | 32 / 48 |
| a byte in 65,536, 10,000 times | 261 / 382 | 28 / 44 | 29 / 33 | 21 / 43 | 17 / 23 |
| Mandelbrot, 1,200 x 800 | 116 / 253 | 39 / 79 | 44 / 129 | 33 / 62 | 35 / 48 |

So a type would bring nothing that can be measured, and cost one in the checker, the layout and both ways to machine code. It is worth
another look when a program needs what such a loop cannot say, such as moving bytes around by a table.

The same loops in other languages (`benchmarks/lanes`), all with equal results, load 12 to 17:

| CPU ms, least / median | Amy | Rust | Go | Bun |
| --- | ---: | ---: | ---: | ---: |
| product, one by one | 333 / 407 | 492 / 611 | 446 / 655 | 423 / 528 |
| product, lanes | 81 / 89 | 104 / 122 | 488 / 554 | 801 / 1,011 |
| sum, one by one | 574 / 616 | 443 / 773 | 577 / 1,011 | 591 / 796 |
| sum, lanes | 32 / 36 | 36 / 55 | 329 / 643 | 881 / 1,015 |
| byte, one by one | 235 / 433 | 402 / 436 | 1,219 / 1,787 | 762 / 1,439 |
| byte, lanes | 27 / 38 | 34 / 40 | 1,246 / 1,952 | 1,639 / 2,624 |
| Mandelbrot, one by one | 115 / 214 | 137 / 221 | 141 / 248 | 275 / 438 |
| Mandelbrot, lanes | 44 / 104 | 37 / 62 | 101 / 217 | 220 / 482 |
| memory, most of all | 1.2 MiB | 2.0 MiB | 2.5 MiB | 28.5 MiB |

Amy and Rust use the same LLVM, so differences between them are noise. Bun's time has 20 to 30 ms for its start in it.

**`--cpu`** is only for `amy build`. `amy run` keeps programs in a folder that can be shared with a machine that has another processor. Without
it, programs run on every processor of the kind, as before: older programs are built with the same command.

**The same floats everywhere.** LLVM joins `a * b + c` only where it is allowed to, and Amy never allows it. A test builds one program for the
oldest processor, for this one and without a word, and compares (`are_the_same_on_every_processor`). All 621 cases give the same output with
`x86-64-v3`, and the ARM code of `lanes.amy` has 34 lines with vectors and none that joins. Go does join them on ARM,
[unless there is a conversion](https://go.dev/ref/spec#Floating_point_operators) around the product.

**Not tried on a real ARM processor**: there was none.

## 11. Integers that check, stop at the end, and their bits

**Decision.** `checkedAdd`, `saturatingAdd` and the same for `Sub` and `Mul`, `countOnes`, `rotateLeft` and `rotateRight`, on all eight types of
whole numbers. The names are [Rust's](https://github.com/rust-lang/rust/blob/9431e4e320dee2ca9b1ddc393113a8d41d673ad5/library/core/src/num/int_macros.rs#L666). `+` wraps around, as before.

They are 50 lines of Amy in `std/core.amy`, written once for all types (`extend<Integer> Integer`, which only the library can say). LLVM
knows the usual forms of a rotation, of counting bits and of the addition that stops at the end: `ror`, `popcnt` with `--cpu=x86-64-v3`, and
`paddusb` for 16 bytes at once.

**What was tried** for `checkedMul` and `checkedAdd` with 64 bits, 4,096 products added up, 100,000 times (CPU ms, least / median, load 8 to 12):

| | Amy | Rust |
| --- | ---: | ---: |
| division for the product, `(a ^ sum) & (b ^ sum) < 0` for the sum | 1,127 / 1,604 | 650 / 853 |
| the flag of the processor (`llvm.smul.with.overflow`) | 522 / 575 | 603 / 771 |
| without a check | 432 / 554 | 418 / 677 |

LLVM turned the division into the flag as well, but the guards for 0 and -1 stayed. Up to 32 bits, calculating with 64 and comparing is enough.
Others: 1,000,000 times a saturating blend of 4,096 bytes 187 ms (Rust 239), 204,800,000 rounds of a hash with a rotation and a count
801 ms (Rust 848), with `x86-64-v3` 400 (399).

**What it costs others.** Nothing in the program: 163 older ones give the same LLVM IR, but for the numbers of lines in the library. Four more that import `math` also declare `fma`. The library is 50 lines longer, which takes less than can
be measured (34 against 35 ms for a program that prints one word). The compiler grows by 15 KB.

**Checked.** `crates/amy_cli/tests/integers.rs` compares ten results for eight types with Rust: all 65,536 pairs of 8 bits, all pairs near the ends of every type, and
20,000 random ones. `integers.amy` does the same for `amy test`, which has no LLVM, and for constants that are made while compiling.

**Not done.** Division: it only fails for 0 and for the smallest number by -1, which a condition says as well. Leading and trailing zeros: nothing
needed them.

## 12. Structs to and from C, and libraries for C

**Decision.** `extern struct` has the layout of C, as [in Zig](https://github.com/ziglang/zig/blob/18ce961fca33704095d3d09ddbc34703164812d0/doc/langref.html.in#L2363). An
`extern function` that has a body is one that C can call by its name, and `amy build --library` makes a shared library of them. `extern` already meant "C knows this".

LLVM does not know C's rules for passing structs, so `crates/amy_codegen/src/abi.rs` has them: 150 lines for x86-64 (System V) and ARM (AAPCS64, and what
Apple does with the stack). It says for each struct which registers it takes, or that it goes on the stack, or by address. Declarations, calls, functions that C gets the
address of and those with a name all ask it. Rust does the same in
[x86_64.rs](https://github.com/rust-lang/rust/blob/9431e4e320dee2ca9b1ddc393113a8d41d673ad5/compiler/rustc_target/src/callconv/x86_64.rs#L50) and
[aarch64.rs](https://github.com/rust-lang/rust/blob/9431e4e320dee2ca9b1ddc393113a8d41d673ad5/compiler/rustc_target/src/callconv/aarch64.rs#L20-L79).

**Found on the way.**

- Before, calling a C function with a struct ended the compiler with `no entry found for key`. Such a function is now known to its callers although its declaration
  is wrong, so there is one message, at the type.
- An enum has one byte in Amy and usually four in C, so it cannot be a field.
- Constant tables were written without the gaps of C, which gave wrong numbers.
- What can fail, and what other threads may see, was worked out from the statements of the program. A library has none, so functions with a name count too.
- `amy test` without LLVM took both halves of `{ f64, f64 }` from the wrong registers. It leaves such programs to `clang`.
- The table that says where a failure was has addresses in it. In a library, the system adjusts them when it loads it (`-z notext`).

**What it costs.** 100,000,000 rounds of three calls, of 16, 32 and 16 bytes, to functions that `clang` compiled (CPU ms, least / median):

| | |
| --- | ---: |
| structs, from Amy | 1,566 / 1,702 |
| structs, from C | 1,556 / 1,654 |
| the way around it: their addresses | 1,222 / 1,353 |

So it costs what it costs in C. Amy asks before each call of C whether something printed has to be written first. The writing itself was copied to each call as well; now
it is a function, which took 1,603 to 1,435 ms here, and 45 benchmarks from 2,339,840 to 2,312,816 bytes. Except for that, 169 older programs give the same LLVM IR.

**Checked.** 240 structs of 1 to 40 bytes with mixed fields, arrays and structs inside, on x86-64 Linux against `clang`: arguments, also with no registers left, results,
callbacks, functions with a name, pointers and arrays of them; optimised and with the sanitizer. For x86-64 and ARM, on Linux and macOS, the types are compared with those
that `clang` gives LLVM. CI runs `structs.rs` on macOS with an ARM processor
too. Its first run there found two mistakes: a program did not find a library that it was linked with, and what a library printed was lost when the program ended. **Not run:** Linux on ARM.

**Not done.** Headers, in either direction: nobody has asked for bindings yet, and a wrong one would be worse than none. Static libraries, `union`, bit fields, packed structs. Windows.

## 13. A mutex and atomics

**Decision.** `new Mutex(value)` owns what it protects, as [in Rust](https://github.com/rust-lang/rust/blob/9431e4e320dee2ca9b1ddc393113a8d41d673ad5/library/std/src/sync/poison/mutex.rs#L14),
and `use(work)` lends it to a function, as `withLock` does [in Swift](https://github.com/swiftlang/swift-evolution/blob/d0aae69cad105358714847c79c2d4be5f16019fb/proposals/0433-mutex.md?plain=1#L102-L123).
No new rule keeps the value inside: what a function borrows cannot leave it already, not as a result, in a variable, as a `ref struct` or with a task. Both are in `std/shared.amy`, 190 lines of Amy.

- **Not poisoned after an error.** In Rust, a mutex is poisoned when a thread panics with it. A panic ends an Amy program, and an error is an ordinary result.
- **Not for `run` and `parallelMap`.** A thread that waits for a task helps out with other tasks meanwhile. If it holds a mutex and one of those wants it, both wait for ever. That
  [happens with Rayon](https://github.com/rayon-rs/rayon/issues/592). Channels have the same rule here. An `Atomic` never waits, so it is allowed.
- **Not first come, first served.** After a millisecond it is, as in [Go](https://github.com/golang/go/blob/e4ef5a2941fbe65c5157153d13fd6fcc334d6ed0/src/internal/sync/mutex.go#L44-L66).
- **No `Arc`.** Tasks end with their group, so they can borrow it.
- **Atomics have one order,** the strictest. On x86-64, `load` costs what an ordinary one does.

**Two gaps in the language showed up.** `new Mutex(1)` needed `<i64>`, although a call of a function would not have; now its arguments say it. And a function without a result could not be
passed where a type parameter stands for the result. It can if that is only passed on, as `use` does. For `map` it stays a mistake.

**A lone light task paid for others that were not there.** After 128 turns, a task lets others go on. If there was none, the count did not begin again, so from then on it looked for others each time. One line
in `takeTurn` fixes it, for channels and connections too. Sending and receiving a value in one task: 76.5 / 81.1 → 19.9 / 35.1 ns (least / median). A mutex nobody else wants: 43.7 / 50.8 → 18.0 / 21.7 ns.

**What it costs.** ns for each use, least / median of the time that passes. `lock` adds 1 to a number; `cache` counts texts in a map with 1,000 keys. The computer was busy with other work, which the medians show.

| | Amy, light task | Amy, thread | Rust | Go | Bun |
| --- | ---: | ---: | ---: | ---: | ---: |
| `lock`, 1 task | 17.3 / 23.3 | 15.8 / 23.9 | 14.4 / 19.8 | 15.3 / 26.1 | 34.0 / 61.0 |
| `lock`, 4 tasks | 22.3 / 36.6 | 22.6 / 35.6 | 21.6 / 37.7 | 30.3 / 45.4 | 77.0 / 158.3 |
| `lock`, 16 tasks | 25.6 / 55.3 | 32.1 / 54.3 | 34.7 / 62.1 | 37.9 / 65.1 | 149.0 / 1,293.5 |
| `lock`, 2,000 tasks | 39.2 / 80.3 | | | 51.0 / 99.6 | |
| `Atomic`, 1 task | | 7.3 / 9.3 | 7.4 / 10.2 | 8.2 / 12.8 | 15.7 / 25.7 |
| `Atomic`, 4 tasks | | 12.5 / 16.4 | 11.6 / 19.0 | 13.9 / 19.1 | 33.7 / 86.1 |

| | Amy | `ask` | Rust | Go |
| --- | ---: | ---: | ---: | ---: |
| `cache`, 1 task | 69.3 / 115.6 | 234.0 / 313.9 | 165.4 / 222.5 | 188.7 / 402.5 |
| `cache`, 8 tasks | 89.5 / 127.5 | 311.4 / 495.7 | 204.2 / 275.8 | 285.7 / 729.1 |

These are whole programs, so with few uses the start of Bun counts. A mutex that nobody else wants takes 1 to 3 ns longer than in Rust: each use first asks which task this is, which is how it finds out about a
second use in the same one.

`ask` is the way without a mutex: a task that owns the map, and a channel for each answer. Bun cannot share a map between threads, only numbers. Executables: `cache` 84 KB, `ask` 101 KB. Memory: 1.4 to 1.6 MiB in Amy, 2.1 in Rust, 2.0 to 7.4 in Go, 28 to 47 in Bun; with 2,000 tasks 9.6 in Amy and 7.0 in Go.
The mutex itself is one allocation.

**Checked.** `tests/threads/shared.amy` in 180 schedules, ordinary, with the memory sanitizer and with the thread sanitizer: 13 tasks at one mutex that also wait while they have it, errors, a cancelled group,
two tasks that always want it again, and that of two that each store and then load, one sees the other. The generator of `ownership_fuzz.rs` makes mutexes too.

**Not done.** `tryUse`, locks for many readers, conditions, atomics of other types: nothing needed them. A mutex for the whole program: it would have to be made before the program runs.

## 14. Time limits, several channels, restarts

**Time limits: `group.limit(milliseconds)`.** As [in Trio](https://github.com/python-trio/trio/blob/057924cee1e93bab18d2a1fb0ccb635d77611633/src/trio/_timeouts.py#L31-L60), one limit is for a whole block, and
not for each connection. Trio has `move_on_after`, which goes on after the block, and `fail_after`, which throws. Here it always throws: whoever wants to go on writes a `catch`. The error is made where the block ends,
from a `CANCELLED` that nobody caught, and has the calls that led to it. The first reason counts: a group that was cancelled before stays `CANCELLED`, and one whose time was over stays `TIMEOUT`.

**Several channels: nothing is missing.** One channel with `type Event = Line | Tick | Failed` was enough for `channel_events.amy`, in which three tasks send different things. If a source cannot send the
union, a light task in between does. Whoever waits to send is next in line, so a source that always has something does not keep others out: this is tested, and what Go's `select` needs chance for. So there is no `select`.

**Restarts: `restart(work, most, within)`,** 12 lines of Amy. It counts [as in Erlang](https://github.com/erlang/otp/blob/297479a5012a973030594a3118fa7289b26c5e33/lib/stdlib/src/supervisor.erl#L104-L113): after `most` restarts within
a time, the error comes out. Erlang also has rules for which others begin again. Here that is a group in `work`. It is only for errors, since a panic ends the program.

**What it costs.** CPU time, least / median:

| | |
| --- | ---: |
| a group with a task, before and after this | 38 / 77 ns, 35 / 90 ns |
| with a limit too | 319 / 441 ns |
| the way without `limit`: a task that sleeps, then `cancel` | 177 / 233 µs |
| Go: `context.WithTimeout` and a goroutine | 14.0 / 21.4 µs |
| an event from two sources, through one channel | 88 / 106 ns |
| the same with a channel for each and two light tasks in between | 155 / 189 ns |
| the same in Go, with `select` | 383 / 420 ns |

Half of the 319 ns are threads that look for the task. No limit allocates anything. Programs without limits have the same size: 45,656 bytes for one with a group.

**Checked.** `tests/threads/limits.amy` in 180 schedules with both sanitizers: 60 groups at once whose work takes about as long as their limit, limits inside of others, `cancel` at the same moment, an error of a task, a
channel that nobody sends to, work that calculates, limits that are replaced at once, and restarts with a limit each.

**Not done.** `select`, limits for single operations, and pauses between restarts: `sleep` in `work` does that.

## 15. Files and the system

Only what a program in this repository lacks was built. Two did:

| Program | What it lacked | What was added |
| --- | --- | --- |
| `apps/jsonfmt` | all of standard input, and an error at once if the output cannot be written. It declared C's `read` and `write` for that | `readInput()`, `writeOutput(text)` |
| `examples/wc.amy` | files larger than the memory: 211 MB for one of 220 MB | `openFile(path)`, `file.read(mut text)` |

- **`readInput` begins where the program before stopped.** `readFile` goes to the start of a file first, which would be wrong for `(read line; amyjsonfmt) < file`.
- **`file.read` is like `socket.read`:** it adds to a text. So there is one way to read in pieces, and one text serves for all of them.
- **64 KiB for a piece.** 128 and 256 KiB were not faster: 130, 135 and 131 ms.
- **The error names the file,** also when a folder is opened, which only shows when it is read.

CPU time, least / median, and the most memory:

| | before | after |
| --- | ---: | ---: |
| `wc`, 220 MB | 574 / 800 ms, 210.8 MB | 135 / 189 ms, 1.1 MB |
| `wc` of the system, for comparison | 1631 / 1836 ms, 1.8 MB | |
| `wc`, 20 KB | 1 / 4 ms, 1.2 MB | 1 / 3 ms, 1.2 MB |
| `jsonfmt`, one thread | 50 / 93 ms, 16.6 MB | 51 / 96 ms, 16.6 MB |

Most of what `wc` won is memory that the system no longer has to hand out page by page.

**Not done, since no program here needs it:** appending, writing in pieces, making folders, renaming, reading by lines, environment variables, starting other programs, the time of day, safe random numbers, upper and lower case,
`toFixed` and `toString(16)`. The dungeon has random numbers of its own on purpose: the same seed has to give the same world. Three benchmarks declare a clock of C. `"clock"` would do for two, and the third wants processor time.

## 16. Network

**The server lets go of silent clients.** `examples/busy-server.amy`, allowed 64 open files, stopped answering for good once 80 clients had connected and sent half a request. Now `answer(handler, patience = 60000)` closes the connection of a client
that takes longer than that for its next request, or for 64 KiB of a longer one, or to take as much of an answer. What the handler needs does not count. It is a group with a [limit](#14-time-limits-several-channels-restarts)
around each wait.

- **For a piece, not for a whole request.** Otherwise the limit would have to be long enough for 16 MiB over a slow line, and so for silent clients too. Whoever sends a byte now and then is still closed, unlike with a limit for each `read`.
- **On by default.** Go's `http.Server` has none unless told to, which [its documentation](https://pkg.go.dev/net/http#Server) leaves to the program.
- **`next` has none.** It waits for all connections at once and would need a time for each. `answer` is the one for clients that nobody knows.

What it costs: 130 / 155 ns for each wait, in a request that takes about 50 µs of processor time here, and 7,950 instead of 7,620 bytes for a connection that waits. A server with `answer` has 134,360 instead of 121,840 bytes, because
time limits are in it now. To compile it takes 70 / 107 instead of 109 / 134 ms, since a group that can fail no longer needs a second round of checking, unless something
leaves its block further up. The number of requests per second did not differ beyond noise, which was 30 % on this computer.

`busy-server.amy` counted with a channel and a task, since nothing else could be shared. It has a `Mutex` now, and 9 lines less.

**Not done, since no program here makes requests:** names (DNS), IPv6, TLS, an HTTP client and UDP. The order of the issue stands: names first, then TLS with a library that somebody maintains. Bodies in chunks and more headers in answers wait for a program
that needs them. A chunked body is refused with the status 501, as before. Several threads are there already: `answer` uses all of them.

## 17. Collections

**Nothing was built.** No program here has a queue, a heap or a sorted map, or a map that is used as a set:

- `apps/calls` is the largest one, with 10 files. Over 994 files of npm, with 20,648 lines as its result, 2.4 % of its time is in `Map`. Its two searches through arrays, `searched.includes(place)` and `items.findIndex(…)`, did not show in 382 samples.
- `apps/jsonfmt` has stacks, for which `push` and `pop` are enough. The dungeon sorts all it draws, every time.
- The light tasks have a heap for their time limits. It has to know where each task is in it, to take one out of the middle. A `Heap<T>` for everybody would not have that.
- Light tasks whose wait is over are linked to each other, so a `Deque<T>` would add memory.

So there is nothing to compare with Rust, Go and Bun either. Regular expressions: no program looks for a pattern that is not fixed.

## 18. Formatter, packages, other systems, debugger

**Nothing was built.**

- **Formatter.** No program or test went wrong for want of one. The parser drops comments, so it would need a second way to read a file, which has to be kept in step with the first. That is the largest part of the work.
- **Packages.** No program imports one from elsewhere, and there is none to import.
- **Linux from macOS.** What is missing are the files of the other system. This work was done on Linux, where that direction cannot be tried, and a build that nobody ran proves nothing.
- **Debugger.** A panic and an error say the line and all calls that led there, and `amy profile` uses the line information. No program here needed more so far.

## All of it together

Three compilers on the same sources and in turns: the baseline `e8b87e0`, `main` as it was at the end (`4c1041c`), and `main` with this work. CPU time in ms, least / median. The computer was shared, with a load of 4 to 23, so
differences of less than a third say nothing here. No program that existed before is slower beyond that, and none needs more memory.

| | baseline | `main` | with this |
| --- | ---: | ---: | ---: |
| `fib` | 189 / 230 | 253 / 307 | 160 / 212 |
| `collatz` | 208 / 256 | 190 / 208 | 188 / 223 |
| `sieve` | 505 / 592 | 474 / 584 | 432 / 485 |
| `sort` | 758 / 1167 | 841 / 979 | 798 / 1699 |
| `matrix` | 194 / 276 | 181 / 206 | 188 / 272 |
| `strings` | 214 / 282 | 181 / 267 | 175 / 249 |
| `lines` | 181 / 314 | 229 / 293 | 212 / 413 |
| `text` | 461 / 626 | 460 / 553 | 455 / 530 |
| `wc`, whole file | 174 / 214 | 152 / 209 | 175 / 205 |
| `apps/calls`, npm | 186 / 395 | 194 / 328 | 169 / 244 |
| light tasks: 1,000,000 messages | 159 / 276 | 156 / 250 | 153 / 199 |
| light tasks: start 200,000 | 901 / 1421 | 438 / 593 | 470 / 510 |
| tasks: `fib 27` | 26 / 105 | 24 / 55 | 27 / 90 |

**Size of programs** that use nothing new, in bytes: `hello` 16,528 → 16,656, `sort` 31,552 → 31,648, `text` 44,160 → 44,256, `tasks` 67,112 → 67,192, `calls` 286,320 → 298,984. `main` alone has 298,944 for the last one.
Light tasks: 131,176 → 147,792 (`main`: 143,696), since time limits are part of how they wait.

**The compiler** has 5,224,560 → 6,253,432 bytes (`main`: 5,738,312). To check a program and write its IR, it needs about 0.5 MiB more than `main`: 12.8 → 13.3 MiB and 128 → 140 ms for `apps/calls`, 7.3 → 8.0 MiB and 36 → 38 ms for `hello`.

**On a quiet computer.** `benchmarks/compare.py` ran in CI (AMD EPYC, 15 runs in turns) with `0cfd03f` and `71089cd`, which has this work and some more of `main`. On
average, programs are 1.01× slower: `lines` is 1.08× faster, `sieve` 1.10×, `strings` 1.09× and `matrix` 1.03× slower, and the other five have no clear change. The LLVM IR
of `sieve` and `strings` themselves is the same as before, and only library functions around them changed. The reason is not known, see [#42](https://github.com/gkio/amy-lang/issues/42).

**macOS.** CI runs all tests on an ARM processor there, and all pass since `71089cd`. **Not run:** Linux on ARM.
