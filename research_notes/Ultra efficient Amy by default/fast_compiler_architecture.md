# Fast and memory-lean compiler architecture, and short edit-to-run times next to -O3 releases

State: 26 December 2026. Source files were read on the main branches that day. Nothing was measured on this computer.
"Local" means `docs/performance.md` or `docs/research/codegen.md`. Calculations of mine are marked **(calc)**. Findings I only saw as a search summary, without opening the page, are marked **(snippet)**.

## In which order should a small team build this?

### Takeaway
The gap to 14 ms is architecture, not tuning: `clang` needs about 13 ms for an empty module, while everything before it takes 3 to 4 ms for a small program. So take `clang` out of the path after an edit. Run the project's own code generator for what changed, keep `-O3` objects for what did not, and build the new `-O3` objects in the background.

### Cited Findings
- **The floor of the current design.** `clang` on an empty module takes 13.1 to 13.6 ms, Apple `ld` 26 to 29 ms (M1 Max, macOS 27, noisy machine) — local, [codegen.md, 3a](../../docs/research/codegen.md)
- **The front end is not the problem.** Of 61 ms to build a program that prints one word, 58 are spent in `clang`, and of 109 ms for `wc.amy`, 105. A program of 45,000 lines takes 0.2 s up to the LLVM IR, or 0.4 s if `mut` and `clone` have to be found (computer not stated) — local, [ARCHITECTURE.md](../../ARCHITECTURE.md)
- On a Mac, `amy run` already skips `ld` and the scan of new executables: it loads the object file into its own memory — local, [ARCHITECTURE.md](../../ARCHITECTURE.md)
- The project's own code generator compiles `jsonfmt` and `calls` in 40 to 100 ms, where `amy run` needs 400 to 800 ms. Its code can be up to 55 times slower — local, [performance.md, 13](../../docs/performance.md)
- **What the real work costs elsewhere.** In a 37 ms incremental Zig update of a real app, analysis took 1.2 ms, code generation 0.24 ms and linking 0.17 ms. About 31 ms went into finding out that the reference graph had not changed (the author's machine, Linux x86-64, July 2026) — [mlugg](https://mlugg.co.uk/posts/incremental-compilation-internals/)
- **Starting with fast code pays.** Umbra's one-pass back end compiles 108 times faster than LLVM -O3, and queries run only 1.2 times slower. The authors conclude it is always safe to start with it and switch later (i9-7900X, TPC-H, about 2020) — [Kersten et al.](https://db.in.tum.de/~kersten/Tidy%20Tuples%20and%20Flying%20Start%20Fast%20Compilation%20and%20Fast%20Execution%20of%20Relational%20Queries%20in%20Umbra.pdf)

### Inferences
Proposed order. Each step is useful alone. Gains are guesses until measured.

| # | Step | Follows | Why here | Cost and risk |
| ---: | --- | --- | --- | --- |
| 0 | Count time, instructions and peak memory per phase, for a fixed set of programs | rustc-perf, Carbon | everything below needs it | small |
| 1 | After an edit, start with the own code generator and build `-O3` units in the background for the next start | Umbra, .NET | removes `clang` from the path at once; the parts exist | long calculations suffer once, see step 4 |
| 2 | Names and numbers in the IR that do not move | Cranelift, Swift, rustc | needed for steps 3 and 5 | touches the generator, reports and traces |
| 3 | Cache of `-O3` objects per unit, keyed by the text of its IR | Swift, LDC, ThinLTO | `clang` then runs for one unit, not eight | inlined copies must be part of the key |
| 4 | Mix: `-O3` objects for unchanged units, fast code only for the changed functions | rustc's TPDE goal names it as its future | limits the "55 times slower" to what was edited | both must agree on calls, layouts and ownership |
| 5 | Make the fast code better: registers across blocks, small functions inlined before | Umbra, TPDE, rustc | lowers the price of step 1 for everybody | most work of the list |
| 6 | Keep results per file: tokens and tree keyed by content; other files depend on a hash of the declarations, not of the text | Zig, Go | only when steps 1 to 4 show the front end | medium |
| 7 | 32-bit ids, flat arrays, interned types | Zig, Carbon, Sorbet | also fixes the cubic type walk (Open, 12) | large rewrite, do it per data structure |
| 8 | A process that stays (`watch`) and replaces single functions in memory | Zig | the only published design that reaches single milliseconds of work | highest, bugs are wrong programs |

- **Not worth building:** a general query system, a linker, a writer for Mach-O files (code already goes straight into memory), or libLLVM in the process. Reasons are in the sections below.
- **Release builds stay as they are:** one module, `-O3`. What helps them is less IR, not another pipeline.

### Gaps
- I found nobody who mixes cached `-O3` objects with fast code for edited functions in an ahead-of-time compiler. Rust lists it only as a [wish](https://goals.rust-lang.org/2026/tpde.html). Step 4 is my conclusion, so try it by hand first with one edited function.
- Unknown and decisive: how the 40 to 100 ms of the own generator split into front end, writing IR, reading IR and machine code. Also unknown is the time for a one-word program with it. From the 3 ms before `clang`, I would expect it to be under 14 ms already.

## Data-oriented front ends: sizes, speed per phase, storage of types, names and scopes

### Takeaway
The fast ones store tokens in 5 to 8 bytes, tree nodes in 8 to 13 and typed instructions in 16, in flat arrays with 32-bit indexes. Lexing and parsing reach about 10 million lines per second and core. Checking is 10 to 40 times slower, so that is where design matters.

### Cited Findings

**Sizes**

| Compiler | Token | Tree node | Later IR | Source |
| --- | --- | --- | --- | --- |
| Zig | 5 B (1 tag, 4 offset; the end is found by lexing again) | 13 B (1 tag, 4 token, two 4 B children) plus `extra_data` for rare fields | ZIR data 8 B plus tag | [0.8.0 notes](https://ziglang.org/download/0.8.0/release-notes.html), [Ast.zig](https://codeberg.org/ziglang/zig/src/branch/master/lib/std/zig/Ast.zig), [Zir.zig](https://codeberg.org/ziglang/zig/src/branch/master/lib/std/zig/Zir.zig) |
| Carbon | not checked | 8 B, enforced by a static assert (12 B in a [2024 talk](https://llvm.org/devmtg/2024-04/slides/LightningTalks/Smith-Carbons-high-level-semanticIR.pdf) (snippet)) | SemIR instruction 16 B; 12 B was judged a marginal gain | [tree.h](https://github.com/carbon-language/carbon-lang/blob/trunk/toolchain/parse/tree.h), [inst.h](https://github.com/carbon-language/carbon-lang/blob/trunk/toolchain/sem_ir/inst.h) |

**What the change of layout gained**
- Zig, tokens and tree: 22 % less wall time, 26 % fewer cycles, 15 % fewer cache misses. It took 176 commits — [Zig 0.8.0](https://ziglang.org/download/0.8.0/release-notes.html), 2021, a laptop
- Zig, ZIR: 0.93 to 0.57 s and 645 to 386 MiB for one million equal calls, an artificial case — [same](https://ziglang.org/download/0.8.0/release-notes.html)
- oxc (Rust): tree in an arena about 20 %, boxed enum variants about 10 %, 32-bit spans up to 5 % — [oxc](https://oxc.rs/docs/learn/performance.html)
- oxc: a global table for strings cost about 30 % of parallel parsing because of its lock. They store short strings inline instead — [same](https://oxc.rs/docs/learn/performance.html)

**Lines per second**
- **Carbon's goals:** 10 million lines/s for lexing, 1 million for checking on an Apple M4. A summary of a 2026 talk says the goals are reached — [summary of the NDC Toronto talk](https://daily.dev/posts/benchmarking-and-optimizing-the-carbon-compiler---chandler-carruth---ndc-toronto-2026-i4ljgsvpo) (not by the speaker). For lowering, the 2023 goal was about 0.1 million (snippet).
- **Carbon measured**, 25 December 2026, GitHub's Arm runner, generated API files with 16,384 against 256 lines, slope per line **(calc)**: lexing 89 ns (11.2 million lines/s), parsing 107 ns (9.3 million), checking 3.6 µs (0.28 million). On the x86 runner 102 ns, 121 ns and 4.0 µs — [report](https://api.bencher.dev/v0/projects/carbon-lang/reports/01a2ad2a-c186-71f3-98ca-f2b15eefea4a), [benchmark source](https://github.com/carbon-language/carbon-lang/blob/trunk/toolchain/benchmarking/compile_benchmark.cpp)
  - So checking on this shared runner is 3.6 times above the goal, which was set for an M4. The two do not contradict each other, but the claim is not confirmed by public data.
  - Each run also pays 57 to 66 ms for checking the prelude. So a file of 256 lines takes 2.8 to 3.1 times as long as with Clang, one of 16,384 lines 1.3 to 1.4 times — [same report](https://api.bencher.dev/v0/projects/carbon-lang/reports/01a2ad2a-c186-71f3-98ca-f2b15eefea4a)
- **Zig:** parsing and AstGen of the compiler's whole `src/` takes 920 ms on one thread of a laptop (2026) — [mlugg](https://mlugg.co.uk/posts/incremental-compilation-internals/)
- **TypeScript 7** (Go, July 2026): VS Code in 10.6 s with 4 checkers, 7.5 s with 8 — [Microsoft](https://devblogs.microsoft.com/typescript/announcing-typescript-7-0/). With the [1.5 million lines of 2025](https://devblogs.microsoft.com/typescript/typescript-native-port/) that is about 140,000 and 200,000 lines/s **(calc)**.
- **Sorbet:** about 100,000 lines/s and core for type checking — [Elhage](https://blog.nelhage.com/post/why-sorbet-is-fast/)
- **JavaScript parsers** (M3 Max, November 2026): `typescript.js` in 14.5 ms with SWC Next, 17.5 with oxc, 48.8 with SWC. Peak memory 35.6, 53.3 and 92 MB — [benchmark](https://github.com/oxc-project/bench-javascript-parser-written-in-rust)
- **tcc:** 859,000 lines/s with code and linking, on a Pentium 4 — [Bellard](https://bellard.org/tcc/). **V** claims 110,000 through clang and 500,000 natively on an i5-7500 — [README](https://github.com/vlang/v)
- **Go:** about 44,000 lines/s on one thread in 2021 — [wiki](https://wiki.alopex.li/LanguageCompilationSpeed) (snippet)

**Types, names, scopes**
- Sorbet keeps symbols and names in flat arrays with 32-bit refs. Names are compared as integers, and well-known ones are constants at compile time. Error texts are only made if someone will see them — [Elhage](https://blog.nelhage.com/post/why-sorbet-is-fast/)
- Sorbet does not parse its standard library at start. It is a binary image in the executable: a whole run of `-e 1` takes under 30 ms — [same](https://blog.nelhage.com/post/why-sorbet-is-fast/)
- Carbon links each id type to one `ValueStore`, a typed 32-bit index into an array — [idioms.md](https://github.com/carbon-language/carbon-lang/blob/trunk/toolchain/docs/idioms.md)

### Inferences
- **The project's front end is already in the range of the fast ones.** 45,000 lines in 0.2 s are about 225,000 lines/s, or 4.4 µs per line, up to and including the IR **(calc)**. Carbon's checker alone needs 3.6 µs. The machines and languages differ, so this only shows the order of magnitude.
- At that rate 1,000 lines cost about 4 ms, so 14 ms is possible without incremental checking. At 3,000 lines the front end alone fills the budget. Only from there do steps 6 and 7 pay.
- **The prelude is no trap here.** Carbon pays 57 ms for its own, but this project needs 3 to 4 ms for a small program with its library. Keep it so with a test, and load `std/` as an image (Sorbet) if it grows.
- In Rust without crates: `struct Id(u32)`, one `Vec` per field that is read alone, and `extra: Vec<u32>`. The borrow checker gets easier, since ids are no references. The price is lost type checks for payloads.

### Gaps
- No trustworthy lines per second for Jai and Odin. A [benchmark](https://github.com/MariuzM/bench) of one program (Odin 1.66 s, C 0.24 s) measures LLVM more than the front end.
- No sizes for tokens or types in Go, TypeScript-Go or Sorbet.
- No measurement of scopes alone.

## Interning of types and values

### Takeaway
Interning turns type equality into an integer or pointer comparison and stores each type once. All large compilers do it. A sharded table with one writer lock per shard is enough for threads, but one global lock is not.

### Cited Findings
- **Zig, `InternPool`:** types and values share one pool. The table is split into shards by hash. Readers do not lock, writers take the mutex of the shard. The top bits of an index hold the thread that made it, so each thread appends to its own arrays — [InternPool.zig](https://codeberg.org/ziglang/zig/src/branch/master/src/InternPool.zig)
- The same structure holds the dependency lists for incremental work: source hash, type, value, layout, names in a namespace — [same file](https://codeberg.org/ziglang/zig/src/branch/master/src/InternPool.zig)
- **rustc:** types live in an arena and are interned, so `==` compares pointers — [dev guide, memory](https://rustc-dev-guide.rust-lang.org/memory.html), [ty](https://rustc-dev-guide.rust-lang.org/ty.html)
- With threads, rustc uses 32 shards. A comment says that was enough for 8 cores and should be tested on more — [sharded.rs](https://github.com/rust-lang/rust/blob/main/compiler/rustc_data_structures/src/sharded.rs)
- **Carbon:** one body per generic function in memory. A specific one is the pair (function id, specific id), and only what differs is stored — [coalesce_generic_lowering.md](https://github.com/carbon-language/carbon-lang/blob/trunk/toolchain/docs/coalesce_generic_lowering.md)

### Inferences
- With interned types, facts such as "contains itself", "needs a drop" and "size" are computed once per type and kept in an array beside it. That removes the cubic walk in Open 12 more thoroughly than a local fix. Tarjan is still needed for cycles.
- Indexes with thread bits depend on scheduling. Never let them reach output, names or sort orders.

### Gaps
- Nobody publishes what interning alone saves.

## Parallel front ends

### Takeaway
Parsing per file and code generation per function are easy and scale. Checking does not: rustc gets 1.8 times from 8 threads, TypeScript 1.4 times from doubling its checkers. For small programs, threads are not the way to 14 ms.

### Cited Findings

| Who | How the work is split | Measured | Determinism |
| --- | --- | --- | --- |
| Zig | files in parallel; **one** thread for analysis; N for code generation; one for linking | 13.8 to 10.0 s for the compiler, hello world 355 to 244 ms; peak memory 1.08 to 1.35 GB ([devlog, June 2025](https://ziglang.org/devlog/2025/)) | the new ELF linker is "mostly reproducible" ([0.17.0](https://ziglang.org/download/0.17.0/release-notes.html)) |
| rustc | queries on shared state | `check` from scratch: -22 % with 2 threads, -38 % with 4, -44 % with 8; rebuilds only 3 to 5 %; whole `cargo` graph 36.7 to 30.8 s on 8 cores ([November 2026](https://blog.rust-lang.org/2026/11/16/enabling-parallel-frontend-on-nightly/)) | order of messages may vary; binaries sometimes do too, which counts as a bug |
| TypeScript 7 | a fixed number of checkers, each with its own view, some work done twice | VS Code 10.6 s with 4, 7.5 s with 8 ([July 2026](https://devblogs.microsoft.com/typescript/announcing-typescript-7-0/)) | files are always divided the same way |
| Sorbet | signatures are explicit, so bodies are checked over a read-only table | "almost trivially" parallel ([Elhage](https://blog.nelhage.com/post/why-sorbet-is-fast/)) | not stated |
| Go | functions in the back end, longest first; as many workers as processors | no number found ([compile.go](https://github.com/golang/go/blob/master/src/cmd/compile/internal/gc/compile.go), [flag.go](https://github.com/golang/go/blob/master/src/cmd/compile/internal/base/flag.go)) | race builds shuffle the order to find mistakes |
| Swift | one process per file or batch; each parses **all** files | parsing is quadratic: 100 files are 10,000 parses, or 400 in batches on 4 CPUs ([docs](https://github.com/swiftlang/swift/blob/main/docs/CompilerPerformance.md)) | not stated |

- rustc's parallel front end was planned for 2024, became the default on nightly in November 2026 with 2 threads, and is still not stable — [Rust blog](https://blog.rust-lang.org/2026/11/16/enabling-parallel-frontend-on-nightly/)

### Inferences
- **Copy Sorbet's shape.** If all functions have explicit signatures, collect declarations on one thread, freeze them, then check bodies in parallel. Each body returns messages and new types; merge them in source order.
- Retrofitting threads into shared mutable state took rustc years. TypeScript's copies per worker were cheaper to build but cost memory.

### Gaps
- mold and wild split by input section and symbol. I did not read their design in detail, and no scaling curve was found.

## Incremental compilation: which granularity pays, and what fails

### Takeaway
Cache files up to the tree, and units or functions after checking. Between them, split "signature" from "body", so that a changed body stops there. A general query system pays only for large programs, and several projects lost the gain again to bookkeeping.

### Cited Findings

**Zig** (best documented for this goal)
- **Granularity:** files up to ZIR, then four kinds of units: layout of a type, type of a declaration, value of a constant, body of a function. Nothing can depend on a body, so most edits stop at once — [mlugg](https://mlugg.co.uk/posts/incremental-compilation-internals/)
- **Change detection:** ZIR holds a hash of the source of each declaration. Old and new are matched by name. If a new value equals the old, work stops there — [same](https://mlugg.co.uk/posts/incremental-compilation-internals/)
- **Linking:** each function is a node in a memory-mapped file with room to grow, so moves are rare — [same](https://mlugg.co.uk/posts/incremental-compilation-internals/)
- **Numbers:** one-line change of the Zig compiler 14 s to 65 ms, and 62 ms without linking ([0.16.0](https://ziglang.org/download/0.16.0/release-notes.html)). 230 to 290 ms when it links LLVM, 30 ms for a Tetris ([May 2026](https://ziglang.org/devlog/2026/)). Machines not stated.
- **State:** works for most projects on x86-64 Linux only, with `--watch`, off by default, "probably" with some miscompilations ([mlugg](https://mlugg.co.uk/posts/incremental-compilation-internals/)). A new Mach-O linker and the aarch64 back end are planned ([0.17.0](https://ziglang.org/download/0.17.0/release-notes.html)). A fork passes all 59 incremental tests on arm64 macOS, but one-line edits of a real app still relink in 0.75 s instead of 1.9 s ([pull request](https://github.com/canassa/zorg/pull/4)).

**Others**
- **rustc:** results get fingerprints. A node is green if all its inputs are, or if running it again gives the same fingerprint — [dev guide](https://rustc-dev-guide.rust-lang.org/queries/incremental-compilation-in-detail.html)
- **Go:** per package. A build ID has a hash of the inputs, one of the export data and one of the object file. Dependents use the content hashes — [buildid.go](https://github.com/golang/go/blob/master/src/cmd/go/internal/work/buildid.go)
- **Swift:** per file, with lists of what a file provides and uses. If a dependency outside the module changes, the whole module is rebuilt — [DependencyAnalysis.md](https://github.com/swiftlang/swift/blob/main/docs/DependencyAnalysis.md). The [request evaluator](https://github.com/swiftlang/swift/blob/main/docs/RequestEvaluator.md) adds caching and finds cycles.
- **Roslyn:** the "green" tree has widths instead of positions and no parents, so an edit replaces O(log n) nodes — [Lippert](https://ericlippert.com/2012/06/08/red-green-trees/)

**Where bookkeeping cost more than it saved**
- Zig: 31 of 37 ms to learn that a graph did not change — [mlugg](https://mlugg.co.uk/posts/incremental-compilation-internals/)
- Zig before 0.16: dependencies with cycles recompiled almost the whole compiler for some edits. Fixed by a change of 30,000 lines that made the graph acyclic — [0.16.0](https://ziglang.org/download/0.16.0/release-notes.html), [devlog, March 2026](https://ziglang.org/devlog/2026/)
- rust-analyzer: about 300 ms after each edit just to confirm queries about the standard library. "Durability" levels skip them — [rust-analyzer](https://rust-analyzer.github.io/blog/2023/07/24/durable-incrementality.html)
- rustc: fingerprints are "quite costly", so some queries go without, and not everything is written to disk — [dev guide](https://rustc-dev-guide.rust-lang.org/queries/incremental-compilation-in-detail.html)
- Cranelift's cache per function: after one changed function, loading the others still took 10 to 50 % of a full compile — [PR 4551](https://github.com/bytecodealliance/wasmtime/pull/4551)
- This project: the cache of compiled tests was dropped, since compiling again was faster than finding and loading — local, [ARCHITECTURE.md](../../ARCHITECTURE.md)

### Inferences
- **The rule behind these:** cache only what costs much more than hashing and reading it back. That is true for `-O3` objects, and false for output of the project's own generator.
- Leave positions out of whatever is hashed, or use positions relative to the function. Otherwise a new line at the top invalidates everything below.
- `std/` gets one hash for all of it, never one check per item.
- Test it as Zig does: apply edits in sequence, and compare with a clean build each time.

### Gaps
- No source compares file, function and declaration granularity on the same compiler.

## Stable names and numbering, so that an edit does not change other object files

### Takeaway
Two techniques work: name things after their path in the source instead of a counter, and move everything that still shifts (names, positions, call numbers) out of the hashed part into a table that is filled in later.

### Cited Findings
- **Cranelift** is the closest model. A function is split into a "stencil" that is hashed and parameters that are not. Names of callees and the base position belong to the parameters and are patched into the cached code. It gave 20 % on one large module, since equal functions share a result, and hit rates up to 70 % across related modules — [incremental_cache.rs](https://github.com/bytecodealliance/wasmtime/blob/main/cranelift/codegen/src/incremental_cache.rs), [PR 4551](https://github.com/bytecodealliance/wasmtime/pull/4551)
- **Swift** stores a hash of the LLVM IR in a section of the object file. If the new IR has the same hash, LLVM does not run — [IRGen.cpp, `needsRecompile`](https://github.com/swiftlang/swift/blob/main/lib/IRGen/IRGen.cpp)
- **LDC** does the same as a cache folder: `<hash of IR, options and compiler>.o` — [cache.cpp](https://github.com/ldc-developers/ldc/blob/master/driver/cache.cpp)
- **ThinLTO's key:** compiler version, options, hash of the module, sorted exports, hash of every module it imports from with the imported functions, and resolved linkage. The order is by content, not by name or position — [LTO.cpp, `computeLTOCacheKey`](https://github.com/llvm/llvm-project/blob/main/llvm/lib/LTO/LTO.cpp)
- **rustc:** two units per source module, one for ordinary and one for generic code, so that a new use of a generic does not invalidate the rest. Units are named after their modules and sorted by name — [partitioning.rs](https://github.com/rust-lang/rust/blob/main/compiler/rustc_monomorphize/src/partitioning.rs)
- rustc allows up to 256 units in incremental builds and 16 otherwise, and accepts slower code for it — [Nethercote, 2023](https://nnethercote.github.io/2023/07/11/back-end-parallelism-in-the-rust-compiler.html)
- An edited body invalidates **every unit that holds an inlined copy** — [partitioning.rs](https://github.com/rust-lang/rust/blob/main/compiler/rustc_monomorphize/src/partitioning.rs)

### Inferences
For this project (`format:448`, and the numbers of calls and texts, move today):
1. Name a function after module, path and type arguments, and closures after their parent plus a number within it.
2. Name a text after a hash of its content.
3. Number calls within a function. Let the report use (function, number), with a table outside the hashed code, as Cranelift does with positions.
4. Assign functions to units by source module, not by balancing sizes, or one edit reshuffles all units. Balance once and keep the assignment.
5. Hash the text of each unit, copies included, plus the `clang` options. Early cutoff then comes for free, as in Swift.

A cheap test before any cache: change one constant in AmyBuild and count how many of the eight unit texts differ, before and after steps 1 to 3.

### Gaps
- No measurement of the hit rate after typical edits in any of these compilers.

## Fast code generators for "run now"

### Takeaway
One-pass generators are 10 to 20 times faster than `clang -O0` with similar code. None of the published ones fits here today (TPDE is ELF only, Zig's arm64 back end is unfinished, Cranelift is a large dependency), so improving the project's own is the sound choice.

### Cited Findings

| Generator | Compile speed | Code quality | Measured on | State in December 2026 |
| --- | --- | --- | --- | --- |
| TPDE-LLVM | 12.2x faster than LLVM -O0 on x86-64, 19.0x on AArch64 | within ±9 % of -O0; with -O1 IR as input 1.54x (x86) and 1.77x (Arm) slower than -O1 code | Xeon 6430; Apple M1 with Linux ([paper, 2025](https://ar5iv.labs.arxiv.org/html/2505.22610)) | ELF only ([README](https://github.com/tpde2/tpde)) |
| Copy-and-patch for LLVM IR | 18.6x faster than -O0 | 2.38x slower than -O0, code 4.4x larger | same paper, x86-64 | the original paper reports better code from its own language: 14 % faster than -O0 ([Xu, Kjolstad](https://arxiv.org/abs/2011.13127)) |
| Umbra Flying Start | 108x faster than -O3 | 1.2x slower than -O3 on queries | i9-7900X ([paper](https://db.in.tum.de/~kersten/Tidy%20Tuples%20and%20Flying%20Start%20Fast%20Compilation%20and%20Fast%20Execution%20of%20Relational%20Queries%20in%20Umbra.pdf)) | closed source |
| Cranelift | only 20 to 35 % faster than tuned LLVM -O0; a one-pass generator is 16x faster than it | like -O0 | Xeon 6338 ([CGO 2024](https://home.cit.tum.de/~engelke/pubs/2403-cgo.pdf)) | Zed incrementally 5 % faster than LLVM, 12 % with line tables ([February 2026](https://goals.rust-lang.org/2026/improve-cg_clif-performance.html)) |
| Zig x86-64 | hello world 918 to 275 ms, Zig itself 75 to 20 s, against LLVM | "inferior" to LLVM, no number | June 2025 ([devlog](https://ziglang.org/devlog/2025/)) | default for debug builds ([0.16.0](https://ziglang.org/download/0.16.0/release-notes.html)) |
| Zig aarch64 | 65 % fewer cycles than the x86 back end for hello world | none | July 2025 ([devlog](https://ziglang.org/devlog/2025/)) | crashed on the behavior tests in [0.16](https://ziglang.org/download/0.16.0/release-notes.html), "blocked on linker" in [0.17](https://ziglang.org/download/0.17.0/release-notes.html) |
| QBE | no number | aims at 70 % of the big ones in 10 % of the code | goal, not measured ([QBE](https://c9x.me/compile/)) | |

- **TPDE's state:** a pull request that prepares macOS on Arm is [open](https://github.com/tpde2/tpde/pull/55) since November 2026. Line information is [open](https://github.com/tpde2/tpde/pull/41) too and costs about 20 %, and so are [failures with Rust code](https://github.com/tpde2/tpde/issues/49). A wrong branch on AArch64 was [fixed](https://github.com/tpde2/tpde/issues/60) this month. rustc has an [experimental goal](https://goals.rust-lang.org/2026/tpde.html) for it.
- **How TPDE works:** three passes. One prepares the IR, one finds loops and lifetimes, one selects, allocates registers and encodes at once — [authors](https://discourse.llvm.org/t/tpde-llvm-10-20x-faster-llvm-o0-back-end/86664)
- **Reading IR can dominate at this speed:** about 90 % (77 to 95 %) of the time of `tpde-llc` is parsing *bitcode* — [same](https://discourse.llvm.org/t/tpde-llvm-10-20x-faster-llvm-o0-back-end/86664)
- **What makes one-pass code good:** in Flying Start, assigning registers saved the most, 32 % of execution time. Finding the lifetimes for it adds 45 % to compile time. Linear scan gave 1 % more speed for 14 % more compile time — [Umbra paper](https://db.in.tum.de/~kersten/Tidy%20Tuples%20and%20Flying%20Start%20Fast%20Compilation%20and%20Fast%20Execution%20of%20Relational%20Queries%20in%20Umbra.pdf)
- **Inlining before the back end matters for a weak one:** with rustc's MIR inliner, a compiler built by Cranelift builds the standard library in 8 instead of 22 minutes — [Nethercote, 2022](https://nnethercote.github.io/2022/07/20/how-to-speed-up-the-rust-compiler-in-july-2022.html)
- **GlobalISel makes `-O0` slow on Arm:** 2.7 times slower than FastISel, 52 % more total time (Apple M1, Linux, LLVM of 2023) — [CGO 2024](https://home.cit.tum.de/~engelke/pubs/2403-cgo.pdf). It is still the reason for slower `-O0` on AArch64 — [Popov, January 2026](https://www.npopov.com/2026/01/31/This-year-in-LLVM-2025.html)
- Zig's arm64 back end walks a function backwards and creates code in the same pass as liveness, so unused values never get code. It encodes on the worker threads — [devlog, July 2025](https://ziglang.org/devlog/2025/)

### Inferences
- **The project's text IR is probably its largest cost now.** `amy_native` reads LLVM IR as text (`read.rs` is 1,510 of its 3,788 lines). TPDE spends 90 % on a format that is faster to read. Measure the share first; if it is large, hand the same data over in memory and write text only for `clang`.
- **55 times slower is far from what one pass can do** (1.2 to 2 times on the sources above, on other programs). "The last few values in registers and all else in memory" is the likely cause. Next: keep loop variables in registers across blocks, compare and branch as one, offsets inside loads, and inline small functions in the front end.
- For `amy watch`, one experiment: `clang -O0` with FastISel instead of GlobalISel. The switch exists in [AArch64TargetMachine.cpp](https://github.com/llvm/llvm-project/blob/main/llvm/lib/Target/AArch64/AArch64TargetMachine.cpp), but I did not verify its name on the command line or in Apple's clang.
- ORC and JITLink bring nothing: they need libLLVM, and the project already loads objects itself.

### Gaps
- No comparison of any fast generator with -O3 on ordinary programs with bounds checks, and none on macOS.

## Tiering for native programs: fast code first, -O3 later

### Takeaway
Well proven at run time in databases, .NET and browsers. For ahead-of-time compilers I found no shipped example, so the evidence carries over only partly.

### Cited Findings
- **Umbra:** starts with Flying Start and moves to LLVM -O3 if a query runs long. With only 1.2 times between them, a wrong choice costs little. HyPer had three back ends (91x faster compile and 4.1x slower code, 6x and 1.3x) and choosing wrong was expensive — [paper](https://db.in.tum.de/~kersten/Tidy%20Tuples%20and%20Flying%20Start%20Fast%20Compilation%20and%20Fast%20Execution%20of%20Relational%20Queries%20in%20Umbra.pdf)
- **.NET:** first code is precompiled or quick, a counter of calls picks what is optimized in the background, then versions are swapped. Time in the JIT often fell by about 35 % — [Microsoft, 2018](https://devblogs.microsoft.com/dotnet/tiered-compilation-preview-in-net-core-2-1/)
- **Julia** (draft, 2026): interpreter first, a method is queued after 10 calls or if it has a loop, and running loops are replaced (OSR). A maintainer objects that speed becomes hard to predict. It did not speed up precompiling a large package — [PR 61888](https://github.com/JuliaLang/julia/pull/61888)
- **Replacing code while it runs, natively:** Subsecond (Rust) sends calls through a jump table and compiles only what changed. The program must cooperate — [docs](https://docs.rs/subsecond/latest/subsecond/)

### Inferences
Three levels, from cheap to dear:
1. **Swap at the next start.** Run fast code now, build `-O3` in the background, use it next time. No new mechanism; the cache exists.
2. **Mix by unit.** Only edited functions run as fast code. Calls between units already go through relocations that the project fills in itself.
3. **Swap while running.** Calls go through a slot that is replaced atomically. A long loop in `main` never returns, so it would need OSR. Avoid that: if a function has nested loops and its `-O3` object is missing, waiting may be better.
- Say in the output of a benchmark or profile which tier ran. `amy build`, `amy profile` and benchmarks must never use fast code.
- A background `clang` takes processors from the running program. Start it with low priority.

### Gaps
- No numbers for how often a developer's next run is of unchanged code, which decides what level 1 is worth. The project could count it.

## The cost of LLVM

### Takeaway
Most of the time is spread over optimizer and machine code generation, with no single pass to remove. What helps reliably is giving LLVM less IR, and giving it to several threads with copies for inlining. Changing the format or linking libLLVM saves little.

### Cited Findings

**Where time goes**
- Optimizer 43 %, machine code 55 %, instruction selection 17.5 %, InstCombine 12.9 % at `-O3` for 20,000 lines; loop and SLP vectorization together about 1 % — local, [codegen.md, 3a](../../docs/research/codegen.md)
- Same picture elsewhere: SelectionDAG about 30 % of an optimized JIT build. The back end has 146 passes when optimizing and 67 when not — [CGO 2024](https://home.cit.tum.de/~engelke/pubs/2403-cgo.pdf)
- AArch64 compiles 10 to 20 % slower than x86. For optimized builds, alias analysis during code generation is a significant part — [Popov, 2026](https://www.npopov.com/2026/01/31/This-year-in-LLVM-2025.html)
- LLVM is improving slowly: 5 to 7 % for optimized builds in 2024 ([Popov](https://www.npopov.com/2025/01/05/This-year-in-LLVM-2024.html)), little in 2025 ([Popov](https://www.npopov.com/2026/01/31/This-year-in-LLVM-2025.html)). His view: "still isn't fast, it's just less slow" ([January 2026](https://www.npopov.com/2026/01/11/LLVM-The-bad-parts.html))

**Less IR**
- rustc's MIR inlining: up to 10 % on main benchmarks, 8.8 % for building rustc — [Nethercote, 2022](https://nnethercote.github.io/2022/07/20/how-to-speed-up-the-rust-compiler-in-july-2022.html)
- Mojo moved SROA, Mem2Reg, SCCP and dead code removal before LLVM. LLVM is 60 to 80 % of its compile time. Its unoptimized IR is 5 to 10 times larger, so `-O0` can be slower than `-O3` (for GPUs) — [Modular, 2024](https://llvm.org/devmtg/2024-10/slides/techtalk/Weiwei-What-We-Learned-Building-Mojo-OptimizationPipeline.pdf)
- Passing `{i64, i64}` as two values instead of a struct made optimized builds about 7 % faster — [CGO 2024](https://home.cit.tum.de/~engelke/pubs/2403-cgo.pdf)
- **Merging equal generic functions:** Carbon compares fingerprints and handles recursion with sets of equivalent functions. The effect on compile time is not measured — [document](https://github.com/carbon-language/carbon-lang/blob/trunk/toolchain/docs/coalesce_generic_lowering.md)
- **Polymorphization failed in rustc:** all its infrastructure was removed at the end of 2024 — [PR 133883](https://github.com/rust-lang/rust/pull/133883). A new experiment is listed but has no funding — [goals 2026](https://goals.rust-lang.org/2026/roadmap-fast-builds.html)

**Splitting a module**
- An LLVM proposal of 2026 does what this project's `units.rs` does: parts along the call graph, one owner per function, `available_externally` copies elsewhere. 58 to 73 % less time for large files, 33 % for a whole application. The authors saw no change in speed and 10 to 15 % more code. A reply says Julia has kept something "exactly like this" for years, and that ORC has a copy of the logic too — [RFC](https://discourse.llvm.org/t/rfc-thinlto-multi-thread-parallel-compilation-for-large-modules/90877)
- **The trap:** Mojo's split changed the linkage of symbols. Compile time fell from 36.4 to 34.4 s, but the program went from 26.8 to 39.0 s. Restoring the linkage fixed that (2.9 GHz, no turbo) — [Modular, 2025](https://www.llvm.org/devmtg/2025-04/slides/technical_talk/chen_parallelizing.pdf)
- One rustc crate: 9.7 s with one unit, 4.5 s with sixteen, for more total work and memory — [Nethercote, 2023](https://nnethercote.github.io/2023/07/11/back-end-parallelism-in-the-rust-compiler.html)

**Process, library, format**
- `clang` starts in about 13 ms. Reading 20,000 lines as text costs 8 ms more than bitcode — local, [codegen.md](../../docs/research/codegen.md)
- Zig goes the opposite way of linking libLLVM: from a library to a `clang` *process* — [0.16.0](https://ziglang.org/download/0.16.0/release-notes.html)
- Inside a process, caching the `TargetMachine` per thread is needed for speed — [CGO 2024](https://home.cit.tum.de/~engelke/pubs/2403-cgo.pdf)

### Inferences
- The current split into units is confirmed by the RFC. Its weak point is the same as Mojo's, so check linkage and hidden visibility whenever `units.rs` changes.
- For release builds: inline trivial functions and drop code before writing IR, call one shared drop function per type instead of repeating it, and merge functions whose IR text is equal except for the name. The last one is easy with stable names, because the hash already exists.
- `amy build` could use units plus copies when a program is large, at 0 to 4 % slower code (local number). Offer it as an option, not as the default.
- To try once: `clang -O3` without alias analysis in code generation. Popov names it as a large share, but I have no number for what it costs in speed.

### Gaps
- No measured gain found for outlining drop code. Nothing useful found for tuned `-O1` pipelines beyond the local result (3.8 instead of 7.6 s).
- ThinLTO over several machines (DTLTO) [exists](https://llvm.org/docs/DTLTO.html), but it is for build farms and I did not look further. Julia's and Roc's use of LLVM: no comparable numbers found.

## Linking, and writing executables directly

### Takeaway
On Apple silicon the system linker is already good, and a new executable has a second cost: the malware scan at its first start. Loading into memory, as `amy run` does, avoids both. Do not build a linker.

### Cited Findings
- **Small programs:** Apple `ld` 26 to 29 ms, `lld` 42 to 46 ms, nearly independent of size up to 778 KB (M1 Max) — local, [codegen.md, 3a](../../docs/research/codegen.md)
- **Mac, larger programs** (M4 mini, wild 0.11): Apple's linker takes 2.1 to 2.6 times as long as wild, `lld` 3.0 to 4.2 times, mold 3.0 1.2 to 1.35 times. The authors call it very preliminary, since debug information was removed — [wild](https://github.com/wild-linker/wild/blob/main/benchmarks/mac-mini-m4.md)
- **Linux, large programs:** mold says it is 1.9 times faster than wild and 4.9 times faster than `lld` at the median (Threadripper 7980X and M1 Ultra, August 2026) — [mold](https://github.com/rui314/mold). Both projects measure themselves, and they disagree on who is first.
- mold supports macOS in beta — [mold](https://github.com/rui314/mold). Wild lists Mach-O and incremental linking as future work — [wild](https://github.com/wild-linker/wild)
- Chromium sees 4 to 6 times faster links with Apple's linker than with `lld` in some local configurations — [docs](https://chromium.googlesource.com/chromium/src/+/main/docs/apple_platform_linkers.md)
- **Signing:** arm64 macOS runs only signed executables; an ad-hoc signature is enough — [Apple](https://developer.apple.com/documentation/macos-release-notes/macos-big-sur-11_0_1-universal-apps-release-notes). Go writes it itself in one small file: a SHA-256 for each 4 KB page and a header — [codesign.go](https://github.com/golang/go/blob/master/src/cmd/internal/codesign/codesign.go)
- **The scan:** without XProtect, a test suite with almost 4,000 small executables took 3m33 instead of 9m42 — [Nethercote, 2025](https://nnethercote.github.io/2025/09/04/faster-rust-builds-on-mac.html)

### Inferences
- An own Mach-O writer would save about 26 ms per `amy build` of a small program, and nothing for `amy run` on a Mac. On Linux, `amy run` still links as far as I can tell from the documents, so check that before leaving the topic. Low priority.
- Zig's idea of nodes with room to grow works in memory too, for `watch`: give each function some spare bytes, write a larger version elsewhere and patch the callers.

### Gaps
- Apple has published no numbers for small programs and no source of its new linker.

## Memory

### Takeaway
Peak memory comes from keeping all IR alive at once. Produce, compile and free per function, and limit the queue between the stages. Freeing trees one node at a time is wasted work in a process that ends soon.

### Cited Findings

| Compiler | Peak | Per line |
| --- | --- | --- |
| TypeScript 7, VS Code, 4 checkers | 4.2 GB, 18 % less than TypeScript 6 ([July 2026](https://devblogs.microsoft.com/typescript/announcing-typescript-7-0/)) | about 2.8 KB **(calc**, with the line count of 2025) |
| Zig, compiling itself | 1.35 GB ([June 2025](https://ziglang.org/devlog/2025/)) | lines not stated |
| Zig, hello world on Linux | 137 MB, with LLVM 214 ([June 2025](https://ziglang.org/devlog/2025/)) | |
| Carbon, prelude | 10.9 MB, of which SemIR 10.2 ([December 2026](https://api.bencher.dev/v0/projects/carbon-lang/reports/01a2ad2a-c186-71f3-98ca-f2b15eefea4a)) | lines not stated |

- **Zig** frees the AIR of a function as soon as its code exists, and MIR as soon as it is linked. It limits the queue, because AIR piles up when code generation falls behind — [mlugg](https://mlugg.co.uk/posts/incremental-compilation-internals/)
- **rustc** keeps tight control over which LLVM modules are in memory and for how long — [dev guide](https://rustc-dev-guide.rust-lang.org/queries/incremental-compilation-in-detail.html)
- **Mojo:** releasing LLVM data before the final emission lowered the peak from 2.54 to 1.72 GB — [Modular, 2025](https://www.llvm.org/devmtg/2025-04/slides/technical_talk/chen_parallelizing.pdf) (read from slide text, the labels are slightly ambiguous)
- **Cost of freeing:** SWC takes 48.8 ms with dropping the tree and 39.8 without. For oxc's arena there is no difference beyond noise (M3 Max, November 2026) — [benchmark](https://github.com/oxc-project/bench-javascript-parser-written-in-rust)
- LLVM's gain of 0.5 % from a bump allocator cost more peak memory, and Popov doubted the trade — [Popov, 2025](https://www.npopov.com/2025/01/05/This-year-in-LLVM-2024.html)

### Inferences
- **Tree:** one arena per file, freed as a whole once HIR exists. Texts of names stay in the interner.
- **HIR to IR:** write each function as it is finished into the pipe of its unit's `clang`, instead of building one large text. This needs the assignment to units before the IR, which also makes assignments stable.
- **At the end:** leave with `_exit` once the output is written. In a language server or `watch`, use arenas per revision instead of leaking.
- The larger part is outside: up to eight `clang` with 40 to 120 MB each (local). Fewer units after an edit lower the peak more than any change in the compiler itself.

### Gaps
- No published peak memory per line for Go, Swift, rustc or Carbon that can be compared.

## How projects keep compile time from getting worse

### Takeaway
Count instructions on a fixed set of programs for each change, and keep wall time and peak memory beside it. Projects without this lost speed unnoticed.

### Cited Findings
- **LLVM's tracker** measures CTMark for `-O3`, both kinds of LTO and `-O0 -g`, since 2025 also AArch64, on commits and on request for pull requests — [about](https://llvm-compile-time-tracker.com/about.php)
- **rustc:** results are reported as instruction counts, cycles, wall time, peak memory and binary size. The update to LLVM 21 shows why one is not enough: 1.70 % fewer instructions, 0.90 % fewer cycles, but 0.26 % more wall time — [Nethercote, December 2025](https://nnethercote.github.io/2025/12/05/how-to-speed-up-the-rust-compiler-in-december-2025.html)
- "In the absence of active performance work the natural tendency for a compiler is to get slower" — [same](https://nnethercote.github.io/2025/12/05/how-to-speed-up-the-rust-compiler-in-december-2025.html)
- **Carbon** generates sources of 256 to 256,000 lines in realistic shapes, measures each phase and memory per table, and compares with Clang on the same shape — [compile_benchmark.cpp](https://github.com/carbon-language/carbon-lang/blob/trunk/toolchain/benchmarking/compile_benchmark.cpp), [public results](https://api.bencher.dev/v0/projects/carbon-lang)
- **Go** has a tool that compares two compilers — [compilebench](https://pkg.go.dev/golang.org/x/tools/cmd/compilebench)
- **Sorbet** never set this up, and its author is sure they lost speed for it. Slow checks in CI made the team notice regressions anyway — [Elhage](https://blog.nelhage.com/post/why-sorbet-is-fast/)

### Inferences
- A small team needs five programs (hello world, one file of 1,000 lines, `jsonfmt`, AmyBuild, one generated with 100,000 lines) and four numbers for each: instructions of the front end, bytes of IR, peak memory, and time from edit to first output.
- **IR bytes per source line** is the cheapest warning: it does not vary, and LLVM's time is linear in it (16.5 µs per line at `-O3`, local).
- Generated sources of two sizes show the slope and the fixed cost apart. That is how the cost of Carbon's prelude became visible above, and it finds quadratic passes such as Open 12.

### Gaps
- No source gives a threshold that works for small projects.
