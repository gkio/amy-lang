# Which decisions of a language make ordinary programs small and fast by default

State: 26 December 2026. No benchmark was run for these notes. Numbers called "own" are from `docs/performance.md`, `BENCHMARKS.md` and `docs/research/`.
**Cited Findings** say only what a source says. **Inferences** are conclusions of these notes. "Summary only" marks numbers seen in a search summary or abstract, not in the source itself.

What Amy has already, and what is therefore not proposed again: texts of 23 bytes in place, spare values for `T | null`, fields sorted by alignment, boxes only for types that contain themselves, short read-only lists on the stack, fused `map`/`filter`/`reduce`, loops versioned for index checks, `t = t + x` and `a[i] = a[i] + x` in place, a second version of a function that lends its result for changing (`Implied::Lent`), `implicit-copy` in the profiler.

**The ranked list is [at the end](#ranked-list).**

## 1. Ownership and borrowing by inference: what prevents a hidden copy, and who tells the user?

### Takeaway

Every language without a collector prevents hidden copies in one of three ways: it forbids them (Rust, Mojo for large types, Austral), it makes them cheap with a reference count (Swift, Lean, Koka, Roc, Mojo's `String`), or it picks another version of the function at the call (Hylo). Only the third fits a language that has neither counts nor written lifetimes, and there the copy can stay as a legal fallback.

### Cited Findings

**Rust**
- Polonius Alpha was switched on in nightly in August 2026. It follows loans by place in the program and accepts `get_mut_or_default` (look up, return if found, else insert), which was rejected for years. Among the top 10,000 crates few compile more than 1 % slower, the worst seen 2 to 3 times. A loop over a linked list with a cursor is still rejected. [Rust blog](https://blog.rust-lang.org/2026/08/04/enabling-polonius-alpha-on-nightly)
- It is **not** stable yet: the pull request is from 21 December 2026 and open. It says that several soundness-critical issues were found since August and fixed, seemingly all in artificial code. [rust#167995](https://github.com/rust-lang/rust/pull/167995)

**Swift**
- `borrow` and `mutate` accessors (SE-0507, Swift 6.4) expose a stored value without a copy and without a coroutine. `get` must copy or construct. They return only storage that outlives the accessor, no temporaries. A type may not offer `borrow` and `get` for the same thing, since that "creates confusion in the caller". Changing a `get` to a `borrow` can break callers that compiled before. Functions that return a borrow are a future direction. [SE-0507](https://github.com/swiftlang/swift-evolution/blob/main/proposals/0507-borrow-accessors.md)
- Appending through a property with only `get` and `set` in a loop "would end up being quadratic". Wrapping the value in an optional brings the copy back. [SE-0474](https://github.com/swiftlang/swift-evolution/blob/main/proposals/0474-yielding-accessors.md)
- A parameter marked `borrowing` or `consuming` is not copied implicitly inside of the function: a needed copy is an error. The proposal's example `"hello ".plus("cruel ").plus("world")` with a consuming `self` "is amortized O(n) instead of O(n^2)". [SE-0377](https://github.com/swiftlang/swift-evolution/blob/main/proposals/0377-parameter-ownership-modifiers.md)

**Mojo**
- Since 0.25.6 types are copied only explicitly by default. `ImplicitlyCopyable` is opt-in and signals that a copy is inexpensive. [Mojo 0.25.6](https://github.com/modular/modular/blob/main/Mojo/docs/site/releases/v0.25.6.md)
- 1.0 (August 2026): `[1, 2, 3]` makes an `Array[Int, 3]` in place instead of a `List` on the heap, "eliminating implicit heap allocations", and `Array` is no longer copied implicitly. [Mojo 1.0](https://github.com/modular/modular/blob/main/Mojo/docs/site/releases/v1.0.0.md)
- `String` holds 23 bytes in place. Longer ones carry an atomic reference count and are copied on write. [string.mojo](https://github.com/modular/modular/blob/main/Mojo/stdlib/std/collections/string/string.mojo)

**Hylo**
- A method can have the variants `let`, `inout` and `sink` under one name. The compiler picks one at the call: `sink` if the receiver is not used afterwards. Missing ones are made from the others. [Functions and methods](https://docs.hylo-lang.org/language-tour/functions-and-methods)
- A subscript yields a part instead of returning it. Its `sink` variant is used at the last use and can always be made from `let`. [Subscripts](https://docs.hylo-lang.org/language-tour/subscripts)

**Counting languages, after inference**
- Nim: `lent T` is a hidden pointer that the compiler proves not to outlive its source. `let v = tab["key"]` becomes a cursor without a copy if neither side is changed afterwards: "a compile-time copy-on-write analysis". [destructors.md](https://github.com/nim-lang/Nim/blob/devel/doc/destructors.md)
- Lean changes arrays and texts in place if they are unique and copies them otherwise. "Ensuring that arrays and strings are uniquely referenced is key to writing fast code." A copy is silent; `dbgTraceIfShared` shows it at run time. [Lean reference](https://lean-lang.org/doc/reference/latest/Run-Time-Code/Reference-Counting)
- Erlang/OTP 27 updates records in place where its compiler proves that there is no other reference; this extends the passes that OTP 26 got for appending to a binary. [Erlang blog](https://www.erlang.org/blog/optimizations/)
- Borrows with lifetimes inferred for a pure functional language (OOPSLA 2026): 1.48 times faster than Perceus (geometric mean), 75 to 100 % fewer increments, with a few counts left as a fallback. Summary only. [Princeton](https://collaborate.princeton.edu/en/publications/fully-automatic-type-inference-for-borrows-with-lifetimes/)
- Perceus: a red-black tree within 10 % of C++ `std::map`; Java needs about 10 times the memory (1.7 GiB against 170 MiB). Reuse can also hold memory: without it `cfold` needed 11 % less. [Perceus](https://xnning.github.io/papers/perceus.pdf)

**Others**
- OxCaml: local allocation in `ocamldep` removed more than 90 % of the heap allocation. Alone that was not faster; inside a larger program with long-lived data it was about 9 %. After about a year 2,648 of 187,765 interface files used `local` or `global`. [ICFP 2024](https://homepages.inf.ed.ac.uk/slindley/papers/mode-inference.pdf)
- Inko counts borrows at run time and panics if a value goes while it is borrowed. Its author: "the presence of a borrow checker at some point is inevitable". [Inko's author](https://yorickpeterse.com/articles/the-inevitability-of-the-borrow-checker)
- Vale checks a generation at each access through a reference that does not own, and removes the checks where a region cannot change. [Vale](https://verdagon.dev/blog/zero-cost-memory-safety-regions-part-1-immutable-borrowing)
- Austral: linear types, borrows only in `borrow ... do` statements or in expressions that cannot escape their statement. [Austral spec](https://austral-lang.org/spec/spec.html)
- Zig: "no hidden control flow, no hidden memory allocations". [Zig](https://ziglang.org/learn/overview/)
- Study of value semantics: Swift was slower than C++ only if more than 90 % of the operations change something. C++ lost where much is read, since it copies there. [JOT 2022](https://www.jot.fm/issues/issue_2022_02/article2.pdf)

### Inferences

- The table shows who decides and what happens when the proof fails:

| Language | Decided from | If the proof fails |
| --- | --- | --- |
| Rust, Austral | signature | error |
| Swift | signature | silent copy or count; an error only for `borrowing`, `consuming` and types that cannot be copied |
| Mojo | signature, and the type says whether a copy is cheap | error for large types |
| Hylo | use at the call | the variant that changes less |
| Nim, Lean, Koka, Roc | body, by inference | a count, and a silent copy if shared |
| Go, Java | body (escape analysis) | heap, silent |

- "The proof fails, so it copies" is safe for a language only if the copy means the same. That holds for texts and plain data. It does not hold for things with a `drop` the user wrote.
- Nobody found here combines inference with a **visible** remaining copy in ordinary compiler output. Swift comes closest, but its hints are off by default (section 8).

### Gaps

- The full OOPSLA 2026 paper could not be read. How it treats code compiled separately is unknown here.
- No measurement was found of how often the hidden copies of any language matter in real programs.

## 2. The open problem: a method that returns a text, and `(old ?? "") + x`

### Takeaway

All solutions that work without a count use one of two facts: the left side is not used again, so its buffer can be taken; or the caller only reads, so a borrow is enough. Both are visible at the call. So the copy can go without a word from the user, and without making a signature fragile.

### Cited Findings

**Returning a part of `this`**
- Swift decides in the declaration, and the change from `get` to `borrow` can break callers. [SE-0507](https://github.com/swiftlang/swift-evolution/blob/main/proposals/0507-borrow-accessors.md)
- Hylo decides at the use, between variants under one name. [Hylo](https://docs.hylo-lang.org/language-tour/functions-and-methods)
- Roc's compiler has procedures whose result is a borrow of named parameters, worked out from all `return`s once the modes of the parameters are fixed. [roc design.md](https://github.com/roc-lang/roc/blob/main/design.md) (`docs/research/memory.md` has the details, also which procedures are left out)

**Adding to the left side**
- Rust: `String + &str` "consumes the `String` on the left-hand side and re-uses its buffer (growing it if necessary)" to avoid O(n²). [String](https://doc.rust-lang.org/std/string/struct.String.html)
- CPython appends in place if the left text is not shared and its kind of characters is wide enough. [unicodeobject.c](https://github.com/python/cpython/blob/main/Objects/unicodeobject.c)
- Erlang: appending to a binary in a loop avoids the copy, since the runtime leaves room behind it (twice the size, at least 256 bytes). Prepending is not efficient. [Binaries](https://www.erlang.org/doc/system/binaryhandling.html)
- V8 makes a tree of two pointers (`ConsString`) from 13 characters on and joins it later. [string.h](https://github.com/v8/v8/blob/main/src/objects/string.h)

**`reduce`**
- Swift accepted a `reduce` whose start and whose `partialResult` are `consuming`. `array.reduce([]) { $0 + [$1] }` "is still accidentally quadratic, because `+` borrows its arguments". It says that optimizer "heroics" break down for slightly harder examples, "leading to performance cliffs". [SE-0515](https://github.com/swiftlang/swift-evolution/blob/main/proposals/0515-noncopyable-reduce.md)

**Read, change and write the same entry of a map**
- Go compiles `m[k] = append(m[k], ...)` to one lookup if both sides are the same safe expression. For `m[k] op= r` it takes care that a panic, such as a division by zero, comes before the entry is made. [order.go](https://github.com/golang/go/blob/master/src/cmd/compile/internal/walk/order.go)
- Swift has a word for it: `d[key, default: ""] += x` looks once, inserts the default if needed, and lends the place. [Dictionary.swift](https://github.com/swiftlang/swift/blob/main/stdlib/public/core/Dictionary.swift)
- Rust has `entry`. Clippy's `map_entry`, in the group `perf`, reports `contains_key` followed by `insert`. [entry.rs](https://github.com/rust-lang/rust-clippy/blob/master/clippy_lints/src/entry.rs)

### Inferences

- **A borrowed result can be chosen by use without becoming fragile, as long as a copy is the fallback.** In Swift and Rust the signature must promise the borrow, because the caller is an error without it. In Amy the caller compiles either way. A change of the body changes the cost only. That cost has to be visible, or the cliff that SE-0515 warns of is back.
- Conditions for the borrowed version of `source(): string { return this.text }`:
  1. Each `return` gives a part of a parameter that the caller still owns, or a constant.
  2. At the call the result is only read, and nothing changes the lender while it lives. The existing check of borrows answers this; "no" means a copy, not an error.
  3. The target is known. Through an interface, a function value or C it copies as today.
- **`a + b` that takes `a` at its last use is the more basic fix.** It needs no pattern: `t = (t ?? "") + x` is "take `t`, append, put back", since `t` is overwritten anyway. In `reduce` it works once `result` is owned by the callback.
- A map is the exception. `m.get(k)` lends from inside of the map, so nothing may be taken there; this needs the pattern of Go.
- Ropes and counts solve the same cases for more programs, but each text then costs a branch when it is read, or a count. The four open cases do not need that.
- `t = x + t` stays quadratic everywhere except with ropes. Room in front of the text would be needed. A hint is enough.

### Gaps

- No language was found that already does all three: chosen by use, copy as the fallback, no counts. So there is no measurement of it. The own number for the method is 0.18 against 0.002 s (64,000 calls, 64 KB).
- How often the condition "nothing changes the lender" fails in real code is unknown. It can be counted in the existing Amy programs before building anything.

## 3. Representation by default

### Takeaway

Smaller layouts lower memory reliably and time only sometimes. Spare values are nearly free. Boxing one much too large member of a union pays; compressed references and columns have mixed results.

### Cited Findings

**Unions and spare values**
- Virgil, variants without boxes: 1.2 to 5 times faster in small benchmarks, one 1.7 times slower. Memory was never higher and at times less than half. In whole programs up to 4 % (an engine) and up to 1 % (the compiler). [Virgil 2024](https://arxiv.org/html/2410.11094v1)
- rustc made its own types smaller by boxing rare large parts. `FnAbi` 248 to 80 bytes and `ArgAbi` 208 to 56: peak memory up to 7 % lower. `Attribute` 152 to 32: 5.1 % lower in rustdoc. Many others had no effect; the author calls it "a few minor wins". [Nethercote 2022](https://nnethercote.github.io/2022/10/27/how-to-speed-up-the-rust-compiler-in-october-2022.html)
- The Rust performance book advises a box for one outsized member, and says that types above 128 bytes are copied with `memcpy`. [Type sizes](https://nnethercote.github.io/perf-book/type-sizes.html)
- Swift boxes a value behind `any Protocol` by itself if it is larger than three words. [TypeLayout.rst](https://github.com/swiftlang/swift/blob/main/docs/ABI/TypeLayout.rst)
- C# 15 unions hold one reference, so value types are boxed by default. A layout without boxes is opt-in. [.NET blog](https://devblogs.microsoft.com/dotnet/csharp-15-union-types/)
- Arrow's dense union has 5 bytes on top of each value and one packed array for each type. [Arrow](https://arrow.apache.org/docs/format/Columnar.html)
- Julia keeps the tags of an array of small unions apart, one byte for each item, so `Union{Nothing, Float64}` takes 9 bytes instead of 16. [Julia](https://github.com/JuliaLang/julia/blob/master/doc/src/devdocs/isbitsunionarrays.md) Zig's `MultiArrayList` also stores tags apart. [multi_array_list.zig](https://github.com/ziglang/zig/blob/master/lib/std/multi_array_list.zig)
- Mojo 1.3 (December 2026) made `Optional[T]` as small as `T` for lists, texts, spans and owned pointers. [Mojo 1.3](https://github.com/modular/modular/blob/main/Mojo/docs/site/releases/v1.3.0.md)

**A null inside of a float**
- JavaScriptCore keeps other values in NaN patterns. It relies on this: on all hardware it cares about, computing never gives a NaN with those bits. Where a pattern may come from outside, `purifyNaN` replaces it. [PureNaN.h](https://github.com/WebKit/WebKit/blob/main/Source/JavaScriptCore/runtime/PureNaN.h)
- R stores a missing number as a NaN whose low word is 1954. [arithmetic.c](https://github.com/wch/r-source/blob/trunk/src/main/arithmetic.c) Its manual warns that computing **with** such a value may lose the difference to an ordinary NaN. [NA](https://stat.ethz.ch/R-manual/R-devel/library/base/html/NA.html)

**Small texts and small lists**
- 16-byte texts with four bytes of prefix: ClickBench text queries 20 to 200 % faster in DataFusion. Very short and often repeated texts need more memory. [DataFusion](https://datafusion.apache.org/blog/2024/09/13/string-view-german-style-strings-part-1/)
- For columns with few different values a dictionary needs 75 % less memory than such texts. [Polar Signals](https://www.polarsignals.com/blog/posts/2025/08/26/das-problem-mit-german-strings)
- `SmallVec` can be slightly slower than `Vec` for ordinary work, since each access checks where the items are. [Heap allocations](https://nnethercote.github.io/perf-book/heap-allocations.html)

**Smaller references and headers**
- V8 with 32-bit references: heap up to 43 % smaller, Chrome's renderer up to 20 %. The first version was about 35 % slower in Octane; many steps won that back. [V8](https://v8.dev/blog/pointer-compression)
- HotSpot's compact headers, on by default since JDK 27: 22 % less heap and 8 % less processor time in SPECjbb2015. [JEP 534](https://openjdk.org/jeps/534)
- JetBrains, same feature in IntelliJ: heap 6 to 8 % smaller, but the memory of the process between 1.3 % less and 3.2 % **more**. [JetBrains, November 2026](https://blog.jetbrains.com/idea/2026/11/where-did-the-saved-bytes-go-compact-object-headers-in-intellij-idea/)

**Columns instead of rows**
- Jai removed SOA from the language and replaced it with "a more generalized metaprogramming system". [Jai community wiki](https://github.com/Jai-Community/Jai-Community-Library/wiki/Overview) Odin has `#soa` for arrays, slices and pointers. [Odin](https://odin-lang.org/docs/overview/)

### Inferences

- The JetBrains result is a warning for every item about layout: **count resident memory, not the bytes of the types.**
- For Amy the union case is extreme (own: 191 MB instead of at most 10 for a million small messages), while rustc's gains came from already tuned types. So a box should help more here, but only in arrays of such unions.
- Boxing has a cost for the large member: one allocation and one more step to read it. If most items are the large member, it loses. A rule by size alone cannot see that; 'much larger' therefore needs a high threshold.
- One packed array for each type (Arrow) uses the least memory, but an item is then no longer one place that can be lent, changed to another member or sorted in place. That breaks `ref` items. Rejected for a default.
- `f64 | null` is `f64` plus a tag today, 16 bytes. Amy can avoid R's problem, since the types forbid computing with a null. Only bits from outside have to be cleaned.
- The prefix of 16-byte texts helps filters in databases. Amy would lose room in place (12 instead of 23 bytes) or the capacity. Not worth it.

### Gaps

- No official statement by Jonathan Blow on why SOA was removed; only the community page.
- No measurement of `f64 | null` in 8 instead of 16 bytes was found, nor of an automatic box chosen by size.

## 4. Where values live

### Takeaway

The gains come from three things that need no word from the user: constants in the program itself, a small first buffer on the stack, and one allocation with the exact size when a list leaves its function. Inferred regions are not stable enough, and freeing earlier brings little.

### Cited Findings

- **Go 1.25 and 1.26:** `make` with an unknown size and `append` first use a store of 32 bytes on the stack. If the slice leaves the function, it moves to the heap at the `return`: exactly one allocation of exactly the right size. No numbers are given. [Go blog](https://go.dev/blog/allocation-optimizations)
- Go 1.27: `malloc` specialised by size below 80 bytes, about 1 % in real programs that allocate much. [Go 1.27](https://go.dev/doc/go1.27)
- Go still copies the constants of a slice literal from read-only data into a new array. [complit.go](https://github.com/golang/go/blob/master/src/cmd/compile/internal/walk/complit.go)
- **Swift** turns an array literal of constants inside of a function into a global that needs no initialisation at run time. [ObjectOutliner](https://github.com/swiftlang/swift/blob/main/SwiftCompilerSources/Sources/Optimizer/FunctionPasses/ObjectOutliner.swift)
- **Rust** promotes a borrowed constant expression to `'static` if it has no interior mutability and nothing to drop. [Constant promotion](https://doc.rust-lang.org/reference/destructors.html#constant-promotion)
- **Inko 0.20** (April 2026) looks at the whole program for what escapes and puts about 50 % of its allocation sites on the stack (47 to 58 % in five projects). It cites 10 to 20 % for others. [Inko 0.20](https://inko-lang.org/news/inko-0-20-0-reducing-heap-allocations-by-50/)
- **MLKit, inferred regions:** between 8 % and more than 3,000 % of the space of SML/NJ. Making programs suit the regions was "time consuming and required intimate understanding"; a small change of the source moves values elsewhere. 90 to 99 % of the allocations were of a known size, and putting those on the stack made programs about 3 times faster. [Retrospective](https://elsman.com/pdf/retro.pdf)
- **GoFree** adds calls of `free` to Go programs: 14 % of the heap freed early, 4 % less heap, 2 % less time. [CGO 2025](https://homes.cs.washington.edu/~mernst/pubs/explicit-free-cgo2025.pdf)
- **Free at the last use, with an oracle:** at most 15 % less footprint than freeing when unreachable. A collector needs 5 times the memory to be as fast as `free`; with 3 times it is 17 % slower, with twice about 70 %. [Hertz and Berger](https://people.cs.umass.edu/~emery/pubs/gcvsmalloc.pdf)
- **Not freeing at the end:** clang's `-disable-free` saved about 3 % of a compilation in 2016. Summary only. [llvm-dev](https://lists.llvm.org/pipermail/llvm-dev/2016-March/096462.html)

### Inferences

- Constants: Go still pays the copy, Swift and Rust do not. Amy already has the table (`constant.rs`) and the proof that a list is only read (`stack.rs`). This is the cheapest item of all.
- Exact size at `return` is worth more to memory than the stack store is to time: lists that grew by doubling are on average a quarter empty (if their final sizes are spread evenly). It costs one copy of the items at the end, so it only pays for lists that are kept long.
- Amy's 1 KiB of read-only lists on the stack goes further than Go here. What is missing is the list that **grows** and never leaves the function.
- Inko's 50 % starts from a language that puts every object on the heap. Amy does not, so the same analysis would find far less.
- Own measurement of freeing at the end, 14 to 57 %, is far above clang's 3 %, as those programs only build data. Real programs will be nearer to clang.

### Gaps

- No measurement was found for Go's stack stores, not even from the Go team.
- Cyclone and Java's escape analysis were not looked at in primary sources.

## 5. Joining loops, and iterators

### Takeaway

Joining at compile time, as Amy does, is the right end of this question. What is left are makers of arrays that are not `map` or `filter`, first of all `split` in a loop.

### Cited Findings

- Java 8 streams were more than 10 times slower than loops by hand for a cartesian product. Fusion in stages reached the loops. [Kiselyov et al.](https://arxiv.org/pdf/1612.06668)
- In Java each `map` and `filter` still builds stream objects of its own. [2026 paper](https://arxiv.org/abs/2605.02691)
- Rust's iterators remove nearly all index checks. [C to Rust 2026](https://arxiv.org/pdf/2611.33490)
- Go 1.24 added `SplitSeq`, which gives the same parts as `Split` "but without constructing the slice". [iter.go](https://github.com/golang/go/blob/master/src/strings/iter.go) Its analyzer `stringsseq` rewrites loops over `strings.Split(...)` to it, and `stringsbuilder` rewrites `+=` in loops. [modernize](https://pkg.go.dev/golang.org/x/tools/go/analysis/passes/modernize)
- Swift 6.4 lets `for` borrow its items instead of copying them (SE-0516). [Swift changelog](https://github.com/swiftlang/swift/blob/main/CHANGELOG.md)

### Inferences

- `for (const line of text.split("\n"))` is how nearly everyone reads a text, and it stands in Amy's own `SPEC.md`. Today it makes an array with 24 bytes for each part, and one allocation for each part above 23 bytes. Go needed a second function and a tool that rewrites programs. Amy can join the loop with the `split`, as it does with `map`.
- The parts then become borrows of the text. If the loop changes the text or keeps a part, that part is copied, or everything stays as today.

### Gaps

- Go gives no number for `SplitSeq`. Haskell's `foldr`/`build` was not looked at again.

## 6. Generics

### Takeaway

One copy for each type gives the fastest code. Sharing instances with the same layout is safe for speed and saves build time; merging similar functions saves 2 to 4 % of the size. Dictionaries cost more than they save.

### Cited Findings

- Go shares one instance for all pointers and passes a dictionary: 5.06 µs with a copy for each type, 7.18 for the generic one with a pointer, 9.68 and 17.6 if an interface is passed. Go 1.18, one benchmark. [PlanetScale](https://planetscale.com/blog/generics-can-make-your-go-code-slower)
- Rust's goal for 2026 keys instances by layout, so `foo::<&u32>` and `foo::<&String>` share one. Expected, **not measured**: up to half of the instances gone, and 30 % to 2 times faster work after that step. [Project goal](https://goals.rust-lang.org/2026/polymorphization.html) An earlier try only removed unused parameters and was taken out again. [Internals](https://internals.rust-lang.org/t/add-back-polymorphization/22879)
- Merging functions that differ only in constants: 2.1 to 3.5 % smaller iOS apps across all modules, 0.4 to 1.2 % within one module, 0.1 % with LLVM's own pass. [LLVM meeting 2023](https://llvm.org/devmtg/2023-05/slides/TechnicalTalks-May10/03-Lee-PracticalGlobalMergeFunction-with-ThinLTO.pdf), [paper](https://arxiv.org/pdf/2312.03214)

### Inferences

- In a language of values fewer types have the same layout than in one of pointers. Boxes, borrows and enums do.
- Nothing here lowers the memory of a running program noticeably. It belongs to build time.

### Gaps

- Carbon and the cost of Swift's witness tables were not found as measurements.

## 7. Checks

### Takeaway

Index checks cost near zero in most programs and much in a few loops, mostly because they stop other optimizations. Amy's versioned loops are what newer work arrives at, too.

### Cited Findings

- Google switched on checks in libc++ everywhere: 0.30 % on average, 30 % fewer segmentation faults, a few hot paths opted out. [Google](https://security.googleblog.com/2024/11/retrofitting-spatial-safety-to-hundreds.html)
- 203 benchmarks of seven Rust libraries with all checks put back: 64.5 % changed by less than 1 %, 23.6 % were slower, 11.8 % **faster**. [NADER](https://www.cs.princeton.edu/~npopescu/papers/nader.pdf)
- C translated to Rust (2026): a pass that writes each loop twice, with one guard in front, took selection sort from 2.95 to 1.00 times C and merge sort from 1.43 to 0.91. [Paper](https://arxiv.org/pdf/2611.33490)
- Overflow checks: Rust 3.5 % (geometric mean, worst 10.7), C and C++ with UBSan 14.9 % on SPEC 2017. More than half of the latter, 8.4 points, are optimizations that no longer happen. [USENIX Security 2026](https://www.usenix.org/conference/usenixsecurity26/presentation/zhang-zheng)

### Inferences

- This confirms the own result (removing all checks gains at most 5 %) and that further proofs are not worth it.
- Integers wrap in Amy. Checked arithmetic by default would cost a few percent by these numbers. That is a question of meaning, not of memory, and outside of this list.

### Gaps

- None that matter for a decision.

## 8. Telling the user the cost

### Takeaway

Several compilers can say where a copy or an allocation is, nearly all only when asked. No study was found that shows whether this makes programs better. For agents there is some evidence that measured feedback in a loop helps, and that a profile alone does not.

### Cited Findings

**Languages**
- Swift's `PerformanceHints` name returned arrays that are copied, existential types and more. They are off by default. [Performance hints](https://github.com/swiftlang/swift/blob/main/userdocs/diagnostics/performance-hints.md)
- OxCaml's `[@zero_alloc]` is checked while compiling, through all calls. Calls through values count as allocating; paths that end in an error can be left out. [zero_alloc](https://github.com/oxcaml/oxcaml/blob/main/jane/doc/extensions/_11-miscellaneous-extensions/zero_alloc_check.md)
- GoLand 2026.2 shows the results of Go's escape analysis in the editor. [GoLand](https://blog.jetbrains.com/go/2026/07/20/escape-analysis/)

**What models write**
- 492 Python snippets by models: 34 % had an inefficiency; 18.7 % in memory, 18.5 % in complexity. [Taxonomy](https://arxiv.org/html/2503.06327v3)
- EffiBench: the worst case of GPT-4 took 13.9 times the time and 43.9 times the memory over time of the reference. [EffiBench](https://arxiv.org/pdf/2402.02037v6) A later version: the best model reaches about 62 % of human efficiency. [EffiBench-X](https://arxiv.org/html/2505.13004v1)
- 1,262 performance issues fixed by six agents: repeated computation (27 %) and going over data more than needed (17 %) were the most common causes. Only 11 % of the fixes brought a benchmark. Of 30 merged fixes that were run again, 18 delivered, 9 did nothing or made it worse, and 14 changed behaviour on inputs without a test. [Merged, Not Measured](https://arxiv.org/pdf/2609.37985)

**Does feedback help?**
- Controlled, 20 Python functions, 7,200 calls, open models: a profile given once did not measurably help. Updated profiles in a loop made code with hidden hot spots 1.20 times faster (1.08 to 1.33). [December 2026](https://arxiv.org/pdf/2612.06881)
- EffiLearner reports 87 % less time for one model after feedback of a profile. Its own numbers, summary only. [EffiLearner](https://arxiv.org/pdf/2405.15189)

### Inferences

- Of the two top causes in agents' fixes, the compiler can remove only a part: a second lookup, a copy, an array in between. Most repeated computation needs a cache or another algorithm, which stays the task of the writer.
- For that part **a default beats a hint**, since it also works in programs that nobody profiles.
- Where a copy stays, the message should name the line, why it could not be avoided, and the change that avoids it. The compiler knows all three when it chooses the fallback.
- A warning for each copy would be noise. Useful is only a copy **inside a loop** of something whose size is not known.

### Gaps

- No study of hidden copies or needless `clone()` in compiled languages written by agents. No study that Clippy's `perf` lints make programs faster.

## 9. What comparisons of whole languages show

### Takeaway

Comparisons mostly measure who wrote the program and with how many threads. What survives the criticism: native code without a large runtime needs clearly less memory, and layout and allocation decide more than the choice of the language.

### Cited Findings

- Energy follows time, whatever the language. Earlier rankings mixed in the number of cores, libraries in C and vector code. TypeScript came out far behind JavaScript although both run on the same Node.js. [van Kempen, Berger et al.](https://arxiv.org/html/2410.05460v4)
- Rosetta Code, 7,087 programs in 8 languages (2014): C and Go use the least memory, Go on average 1.8 times that of C although it has a collector; the others 2.5 to 14.2 times. Functional languages cause clearly more page faults. [Nanz and Furia](https://arxiv.org/abs/1409.0252)
- The TypeScript compiler in Go is about 10 times faster; according to its team half comes from native code and half from threads that share memory. [The Register](https://www.theregister.com/devops/speedier-type-checks-in-typescript-70-as-first-stable-go-release-ships/5268828)

### Inferences

- Go's result fits the rest: values inside of values, and few boxes. The collector matters less than the number of objects.
- Own table: Amy already has the lowest peak, or is level with the lowest, in 8 of 9 programs. These are tuned programs, though. The gap to look for is in **ordinary** ones, where the four quadratic copies, `split` and wide unions appear.

### Gaps

- No comparison was found that takes idiomatic programs as models or beginners write them, in compiled languages, and measures peak memory. A small set of such Amy programs would be the best test for the list below.

## Ranked list

Order: how often ordinary programs meet it, times how much it saves, against the work. Effects marked "own" were measured on Amy; none of the others was measured on it.

| | Idea | Effect that is known | New words or errors | Work in the compiler |
| --- | --- | --- | --- | --- |
| 1 | `a + b` takes `a` at its last use | quadratic to linear | none | small to medium |
| 2 | A borrowed version of a function that returns a text | 0.18 to 0.002 s (own) | none | medium |
| 3 | Constant lists of any size in the program | 1.13 to 0.015 s (own) | none | small |
| 4 | One lookup for "read, change, write" in a map | quadratic to linear, half the lookups | none | medium |
| 5 | A loop over `split` without the array | 24 bytes a part, and its allocations | none | medium |
| 6 | A box for a much too large member of a union | 191 to at most about 20 MB (from the layout) | none | medium |
| 7 | `f64 \| null` in 8 bytes | half, from the layout | none | small |
| 8 | Exact size when a list is returned, first items on the stack | none published | none | medium |
| 9 | No freeing of plain memory at the end of the program | 14 to 57 % (own), clang about 3 % | none | small |
| 10 | Say which copy stays, and why | not shown by any study | one message | small |

### 1. `a + b` takes `a` at its last use

- **Mechanism:** if the left side is a text or array that the function owns and does not use again, append to its buffer instead of a new one. A variable that the statement overwrites counts as "not used again". In `reduce`, `result` becomes `own`, so that the callback may take it.

```ts
let t: string | null = null
for (const x of xs) t = (t ?? "") + x             // takes t, appends, puts it back
const all = xs.reduce((out, x) => out + x, "")    // `out` is owned, so it grows in place
```

- **Evidence:** Rust's `+` does it to avoid O(n²) ([String](https://doc.rust-lang.org/std/string/struct.String.html)); Swift changed `reduce` for it and says that both parts are needed ([SE-0515](https://github.com/swiftlang/swift-evolution/blob/main/proposals/0515-noncopyable-reduce.md)); CPython tests the count at run time ([source](https://github.com/python/cpython/blob/main/Objects/unicodeobject.c)).
- **For the user:** nothing to write. A named function given to `reduce` that borrows its first parameter must still work, so it needs a small wrapper.
- **For the compiler:** last uses are needed in `concat` (`body.rs`), which starts with an empty text today. If the right side throws, `t` must keep its old value: compute `x` first, then take `t`. If the right side reads `t`, copy as today.

### 2. A borrowed version of a function that returns a text

- **Mechanism:** if each `return` gives a part of a parameter, compile a second version that returns a borrow, as `Implied::Lent` does for changing. The caller takes it if it only reads the result and the lender does not change meanwhile. Otherwise it copies.

```ts
struct Lexer { text: string
  source(): string { return this.text } }
if (lexer.source().startsWith("#!")) skip()       // borrowed
const kept = lexer.source(); lexer.text = ""      // copied, as today
```

- **Evidence:** own numbers above. Hylo picks variants by use ([tour](https://docs.hylo-lang.org/language-tour/functions-and-methods)), Nim does it for `let` ([destructors](https://github.com/nim-lang/Nim/blob/devel/doc/destructors.md)), Roc infers borrowed results ([design](https://github.com/roc-lang/roc/blob/main/design.md)).
- **Why it stays stable:** the signature still says `string`, and no caller stops compiling when the body changes. That is the trouble Swift describes for its version ([SE-0507](https://github.com/swiftlang/swift-evolution/blob/main/proposals/0507-borrow-accessors.md)).
- **For the user:** nothing. The cost can change when a body changes, so item 10 belongs to it.
- **For the compiler:** a second copy of such functions, mostly very short ones. Calls through interfaces and function values keep the copy.

### 3. Constant lists of any size in the program

- **Mechanism:** a list of constants that is only read becomes a table in the program, wherever it stands.

```ts
function days(month: i64): i64 { const table = [31, 28, 31, 30 /* ... */]; return table[month] }
```

- **Evidence:** own numbers above. Swift ([ObjectOutliner](https://github.com/swiftlang/swift/blob/main/SwiftCompilerSources/Sources/Optimizer/FunctionPasses/ObjectOutliner.swift)) and Rust ([promotion](https://doc.rust-lang.org/reference/destructors.html#constant-promotion)) do it.
- **For the user:** nothing. **For the compiler:** `stack.rs` knows what is only read, `constant.rs` makes the table. Below 1 KiB it also removes the filling at each call.

### 4. One lookup for "read, change, write" in a map

- **Mechanism:** `m.set(K, (m.get(K) ?? D) op X)` becomes `getOrInsert(K, D) op= X`.

```ts
counts.set(word, (counts.get(word) ?? 0) + 1)      // one lookup instead of two
groups.set(key, (groups.get(key) ?? "") + line)    // also no copy of the text
```

- **Conditions:** both `m` and both `K` are the same expression without effects; `X` does not touch `m`. `X` is computed **first**, so that nothing is inserted if it throws. A division that can panic also has to come before the insertion, as Go notes ([order.go](https://github.com/golang/go/blob/master/src/cmd/compile/internal/walk/order.go)).
- **Evidence:** Go does it for `append`; Swift and Rust have words for it. No published number was found for this rewrite.
- **For the user:** nothing. This is the usual way to count in TypeScript, so nearly every program gains.
- **For the compiler:** one pattern after the check. It breaks for small variations, such as `const old = m.get(k)` on a line before. Take that form, too, or report it with item 10.

### 5. A loop over `split` without the array

- **Mechanism:** `split` becomes a third kind of `Maker` in `join.rs`. Its parts are borrows of the text; one that is kept is copied there.

```ts
for (const line of text.split("\n")) if (line.startsWith("E")) errors++    // no array, no copies
const names = text.split(",").map(p => p.trim().clone())                   // only the last array
```

- **Evidence:** Go added `SplitSeq` and a tool that rewrites loops to it ([modernize](https://pkg.go.dev/golang.org/x/tools/go/analysis/passes/modernize)). No numbers. The skill of Amy already tells people to avoid `split` for large files.
- **For the user:** nothing. **For the compiler:** `split` ends differently from `map` (the last part comes after the loop), and the text must not change inside of the loop; if it does, leave it as it is.

### 6. A box for a much too large member of a union

- **Mechanism:** if one member is much larger than the next, only that one lives in a box. Decided once for each type, so that every place agrees.

```ts
struct Ping { at: i64 }
struct User { /* 184 bytes */ }
const log: (Ping | User)[] = []      // 16 bytes an item instead of 192
```

- **Evidence:** own case. rustc's peak fell by 5 to 7 % after doing it by hand ([Nethercote](https://nnethercote.github.io/2022/10/27/how-to-speed-up-the-rust-compiler-in-october-2022.html)); Swift boxes above 24 bytes ([layout](https://github.com/swiftlang/swift/blob/main/docs/ABI/TypeLayout.rst)).
- **Cost:** one allocation for each large item. Programs with mostly large items get slower. Start high, for example only if it saves at least 64 bytes and three quarters of the size, and measure both mixes. That threshold is a guess, not from a source.
- **For the compiler:** boxes for types that contain themselves exist already (`shapes.is_boxed`), so this is a second reason to set the same flag. Types for C stay as they are.

### 7. `f64 | null` in 8 bytes

- **Mechanism:** one NaN pattern that computing never gives stands for `null`.

```ts
const temperatures: (f64 | null)[] = []      // 8 instead of 16 bytes an item
```

- **Evidence:** JavaScriptCore relies on such patterns on all its hardware ([PureNaN.h](https://github.com/WebKit/WebKit/blob/main/Source/JavaScriptCore/runtime/PureNaN.h)); R stores its missing values so ([arithmetic.c](https://github.com/wch/r-source/blob/trunk/src/main/arithmetic.c)). No measurement of the gain.
- **For the user:** nothing. **For the compiler:** `free` in `layout.rs` knows one byte with a spare value; this needs a comparison of all 8. Numbers made from bits, read from files as bytes or given by C have to be cleaned if they are that pattern. `i64 | null` cannot do this, since every pattern is a number.

### 8. Exact size when a list is returned, first items on the stack

- **Mechanism:** a list or text that grows in a function starts in a small store on the stack. If it is returned, it is allocated once, with exactly its size.

```ts
function evens(xs: i64[]): i64[] { let out: i64[] = []; for (const x of xs) if (x % 2 == 0) out.push(x); return out }
```

- **Evidence:** Go 1.26 does this and gives no numbers ([blog](https://go.dev/blog/allocation-optimizations)).
- **Cost:** for long lists one more copy at the end. Appending then needs to know whether the store is on the stack. If that needs a branch in each `push`, drop the idea: that is the cost named for `SmallVec`.
- **First step:** count in the example programs how much of the kept memory is empty room. If it is little, skip this.

### 9. No freeing of plain memory at the end of the program

- **Mechanism:** what lives until `main` ends and only gives memory back is left to the system. A `drop` that the user wrote still runs.
- **Evidence:** own 14 to 57 % for programs that only build data; clang about 3 % ([llvm-dev](https://lists.llvm.org/pipermail/llvm-dev/2016-March/096462.html)).
- **Cost:** tools that look for leaks see these blocks, so the tests need a switch. The peak does not change.

### 10. Say which copy stays, and why

- **Mechanism:** each time the compiler takes the fallback of items 1, 2, 4 or 5 inside of a loop, `amy profile build` lists it, in a form a program can read: the line, the reason, the change that avoids it.

```
app.amy:14  copies `text` in each round, since `lexer` changes before `source` is last used. Read `source` first, or `clone()` it once.
```

- **Evidence:** weak. Swift ([hints](https://github.com/swiftlang/swift/blob/main/userdocs/diagnostics/performance-hints.md)) and Go have it, without a study. In one controlled test updated profiles in a loop gave 1.20 times ([paper](https://arxiv.org/pdf/2612.06881)).
- **Cost:** little, since the profiler knows `implicit-copy` already and the build reports loops that were not joined.

### Lower, or only after a measurement

| Idea | Why it is not in the list |
| --- | --- |
| 32-bit references for boxes | halves the references in trees, but V8 was 35 % slower at first ([V8](https://v8.dev/blog/pointer-compression)), and less heap did not mean a smaller process at [JetBrains](https://blog.jetbrains.com/idea/2026/11/where-did-the-saved-bytes-go-compact-object-headers-in-intellij-idea/). Limits the memory of a program, too |
| Tags of `(i64 \| null)[]` in an array of their own | 9 instead of 16 bytes ([Julia](https://github.com/JuliaLang/julia/blob/master/doc/src/devdocs/isbitsunionarrays.md)), but an item is then not one place that can be lent for changing |
| Escape analysis for boxes and closures of the whole program | half of the sites in [Inko](https://inko-lang.org/news/inko-0-20-0-reducing-heap-allocations-by-50/), which boxes everything. Few are left in Amy |
| Sharing instances with the same layout | helps the build, not the program; Rust has only [estimates](https://goals.rust-lang.org/2026/polymorphization.html) |

### Not worth taking over

- **Small lists in place by default:** a branch at each access ([Nethercote](https://nnethercote.github.io/perf-book/heap-allocations.html)).
- **16-byte texts with a prefix:** gains in filters of databases, less room in place.
- **Columns chosen by the compiler:** Jai took them out, and the own test showed no gain that repeats.
- **One packed array for each member of a union:** items can no longer be lent.
- **Inferred regions:** 8 to more than 3,000 % of the memory, and a small change of the program moves it ([MLKit](https://elsman.com/pdf/retro.pdf)).
- **More proofs against index checks:** the new results agree with the own 5 %.

### Is there strong new evidence against a rejection?

No.

| Rejected | What was found |
| --- | --- |
| Collection, counts | Counts remove hidden copies where values are shared and only read. Borrows cover that. A collector needs 5 times the memory to keep up, and is 17 % slower with 3 times ([Hertz and Berger](https://people.cs.umass.edu/~emery/pubs/gcvsmalloc.pdf)) |
| Freeing at the last use | even a perfect oracle saves at most 15 % (same source); automatic `free` in Go saved 4 % of the heap ([GoFree](https://homes.cs.washington.edu/~mernst/pubs/explicit-free-cgo2025.pdf)). Item 1 takes the one case that matters, a buffer that can be used again |
| Written lifetimes and modes | 1.4 % of OxCaml's interface files used them after about a year ([ICFP 2024](https://homepages.inf.ed.ac.uk/slindley/papers/mode-inference.pdf)). Better inference (Polonius, OOPSLA 2026) points the other way |
| Reuse of boxes | reuse without a collector gave 1.65 to 2.95 times for finger trees, 1.00 to 1.91 for red-black trees and 0.81 to 1.35 for quicksort, against versions that allocate anew ([StaFip](https://tomasp.net/academic/papers/stafip/tfp26.pdf)). That is against functional code that copies; Amy changes such trees in place already |
| Switching off checks, vector types, laziness, macros, effect handlers, allocator parameters | nothing found that speaks for them here |

### Suggested order of work

1. Items 3 and 1: little work, and they remove whole classes of slow programs.
2. Then 4 and 2, together with 10, as all three share the question "may this be a borrow here?".
3. Before 6, 7 and 8: count in the existing programs how often they occur, and measure **resident** memory.
4. Write 10 to 20 programs as a model writes them without hints, and keep them as the test for "by default". No such set was found elsewhere.
