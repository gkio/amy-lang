# Where Amy stands today on efficiency (audit of the code, 26 December 2026)

How to read this:

- **State:** `main` at `adeb68f` (26 Dec, 01:07). `main` moved from `b303ced` to `adeb68f` during the audit and fixed four things found on the way (excerpts #144, layered types #146, `sort` #148, constant lists #149). Everything was counted again at `adeb68f`, except what is marked "(b303ced)". `756a7ee`, which came later, only changes `CLAUDE.md`.
- **Marks:** [ran] = I ran it. [read] = I read it in the code or the docs. [concluded] = my conclusion.
- **How the compiler was counted:** an unchanged copy of the compiler, built with line tables and frame pointers, and a library in front of `malloc`, `realloc`, `free`, `memcpy` and `memmove` that sums by call stack. It ran `amy ir FILE`, so `clang` is not in any count. "Realloc bytes" are the new sizes, summed. Counts repeat; times are from a computer in use (M1 Max, macOS 27.3, load 14 to 40) and only say the order of size.
- **How programs were counted:** `amy profile run --collect memory` with n = 1,000 and 4,000.
- **Four programs:** *one* is `print("hello")`, *jsonfmt* `apps/jsonfmt/main.amy` (20 files), *amybuild* `apps/amybuild/amybuild.amy` (66 files, 845 KB of source), *amybrew* `apps/amybrew/main.amy` (111 files, 1,359 KB), the largest that I found.
- "M instr" = million retired instructions of the whole process, from `/usr/bin/time -l`.

## A1. How are tokens, trees, types, scopes, ownership facts and the IR stored?

### Takeaway

The front end up to the AST is already lean: 20-byte tokens, interned names, flat pools with 4-byte ids, a fast hasher. Behind the parser it is classic Rust: a tree of 80-byte boxes, an owned `String` for each name in the IR, cloned lists of facts, and all of it made again in each round of checking.

### Cited Findings

Sizes are from `-Zprint-type-sizes` (ran, b303ced).

**Text, tokens, names**

- Tokens are a `Vec<Token>` of 20 bytes each (`Tok` 8, `Span` 8, newline flag), numbers apart in a `Vec<u64>`. Room is guessed as `text.len() / 4 + 1`. [read: `amy_parser/src/lex.rs`, `Lexer::new`, line 115]
- Each number literal makes a `String`, as `replace('_', "")` always allocates: 11,471 allocations in amybuild. [read: `lex.rs:315`; ran, b303ced]
- Names are `Name(u32)`, interned for each thread; the source text is leaked, so names borrow from it. [read: `amy_ast/src/intern.rs`]
- `Map` and `Set` are the standard `HashMap` and `HashSet` with an own hasher like rustc's FxHasher. SipHash is left in the loader's maps, `Rows.numbers: HashMap<String, usize>` (`amy_codegen/src/places.rs`) and the key of the run cache, which goes over the whole IR (`amy_driver/src/cache.rs`). `BTreeMap` only in `phases.rs` and one place of the checker. [read]

**AST: flat**

- `amy_common/src/pool.rs`: `Id<T>` 4 bytes with a niche, `List<T>` 8 bytes. `Expr` 24, `TyExpr` 24, `Stmt` 32, `Param` 56, `Func` 120, `Struct` 88, `Module` 432 bytes. One module for each file in an `Arc`. [read; ran]
- The pools start empty and double (`pool.rs:58`, `:64`). `Func.params` and `Arm.cases` are own `Vec`s. [read]

**Typed tree (HIR): boxes**

- `E` has **80 bytes, aligned to 16** because of `K::Int(i128)`; `K` has 64, its largest variant `Call` 56 (`Callee` 32 and a `Vec` 24). Children are `Box<E>` and `Vec<E>`. `E: Clone` copies deeply. No arena. `Function` 144, `Local` 20. [read: `amy_hir/src/lib.rs:22`; ran]

**Types**

- `Ty(u32)` is an index into `Types.infos: Vec<Info>` (56 bytes) and there is an `index: Map<T, Ty>`. `T` has 48 bytes and owns a `Vec<Ty>` for its arguments. Each type is stored twice, with a `kind.clone()`. Each inference variable is a type as well, so it costs an `Info`, a map entry and a `Var`. [read: `amy_hir/src/types.rs`, `add` at 150, `var`]

**Scopes and functions**

- Each module has a `Map<Name, Named>`. Locals are a `Vec<Local>`, visible ones a `Vec` that is searched from the end. [read: `amy_checker/src/body.rs`]
- Large values that move: `Frame` 440 bytes (moved twice for each function, `amy_checker/src/lib.rs:1269`, `:1272`), `Closure` 704, `Outer` 480, `Pass` 600, `Gen` 1,288, `Checker` 2,144. [ran]

**Facts and ownership**

- What is known from conditions is `Known = Vec<(Spot, usize)>`, 32 bytes for each fact, copied at each branch and compared all with all where ways meet: `a.iter().filter(|fact| b.contains(fact))`. [read: `body.rs:2144` `both`; `:649` `test`; `:758`–`:761` `split`; `:801` `switch`; `:896` `arm`; `follow.rs:139` `forget`]
- `Flow` has five `Vec`s (128 bytes) and is cloned for branches and loops. `Path` is a root and a `Vec<Step>`, so naming `a.b` allocates. Loans and moved values are searched one by one. [read: `own.rs:342`, `:945`, `:1790`]

**IR**

- The IR is one `String` (`Gen.module`). Each function is written into `Code.body` and `Code.slots` and then copied behind it. No room is guessed. [read: `amy_codegen/src/lib.rs:2416`]
- Each SSA value, label and slot (`%v123`) is an own `String` (`numbered`, `lib.rs:1843`). Names of functions (`@"name:id"`) are put together at each use. [read]

### Inferences

- The step from the parser to the checker is where Amy leaves the data-oriented design it already has. `pool.rs` could hold the HIR as well. [concluded]
- `i128` alone costs 8 or more bytes and the alignment of 16 in each node. Large numbers in a table, as the lexer does with its `Vec<u64>`, would fix that. [concluded]

### Gaps

- `amy_native` (the code generator of `amy test`) and the LSP were not audited.

## A2. What does the global allocator in `crates/amy_cli/src/main.rs` do?

### Takeaway

It is a bump allocator with a free list for each thread, but it is off for `amy run`, `build` and `ir`. Only the test runner switches it on. All other commands pay macOS `malloc` for each of up to 9.8 million allocations.

### Cited Findings

- `main.rs:21` sets `Heap` from `amy_system/src/heap.rs`. Until `heap::start()` is called it passes everything on to the system. [read]
- `heap::start()` has one caller: `amy_test_runner/src/lib.rs:54`. [ran: `grep -rn "heap::start" crates`]
- Once on: 64 GB of addresses, 2 MB pieces for each thread, 128 size classes (steps of 16 bytes up to 128, then four for each doubling), a free list for each class and thread. Nothing goes back to the system. [read: `heap.rs`]

### Inferences

- Calling `heap::start()` for `ir`, `build`, `run` and the LSP's one-shot workers is a change of one line that is worth measuring first. The risk is the peak: growing by `realloc` leaves the old blocks in their size classes, and amybrew has 409 MB of realloc bytes. So fix `Gen.module` first (A5, place 7). [concluded]

### Gaps

- Not measured: instructions and peak of `amy ir` with this heap on.

## A3. Which phases run on more than one thread, and which could?

### Takeaway

The compiler itself uses one thread for one program. Only `clang` runs several times at once, and only for `amy run`. The compiler's own work is 2 to 6 % of an `-O3` build, but nearly all of `amy ir`, of an answer in the editor and of `amy test`.

### Cited Findings

- `on_big_stack` runs the whole compiler on one thread with 256 MB of stack. [read: `amy_common/src/stack.rs:8`]
- Other threads exist only in the LSP (workers are processes), the profiler, `amy tla` and the test runner. [ran: grep for `thread::scope`, `spawn`, `Builder`]
- `units.rs` cuts the IR into up to 8 units for `clang`, only for `amy run` and from 16,000 lines of IR. `amy build` uses one `clang`. Draft PR #202 does it for `amy build` from 100,000 lines: AmyBrew 73.6 → 25.5 s, AmyBuild 15.5 → 5.3 s (its own numbers). [read]

CPU milliseconds from `amy profile build` (ran, computer in use):

| | one | jsonfmt | amybuild | amybrew |
| --- | ---: | ---: | ---: | ---: |
| load (read, lex, parse) | 2.1 | 4.5 | 16.8 | 26.6 |
| check | 3.9 | 18.6 | 210 | 865 |
| of which ownership (`own`) | 1.1 | 4.7 | 46 | 256 |
| rounds of checking | 1 | 2 | 3 | 6 |
| stack, again, look up | 0.6 | 1.4 | 11.5 | 35.8 |
| generate IR | 1.8 | 6.9 | 70 | 196 |
| **Amy together** | **8.4** | **31** | **308** | **1,124** |
| clang | 74 | 968 | 16,264 | 60,249 |
| link | 68 | 71 | 79 | 124 |

### Inferences

- Easy: "generate a function" reads a finished `Program` and appends text. The shared parts are the tables of places, texts and declarations. It is 17 to 23 % of Amy's own time. [concluded]
- Possible: read, lex and parse each file on its own. It needs shared names instead of an interner for each thread, for 25 % (one line) down to 2 % (amybrew) of Amy's own time. [concluded]
- Hard: checking. It has one mutable `Checker` with all types and instances. Fewer rounds (A5, place 1) bring more than threads would. [concluded]

### Gaps

- `clang`'s time for amybrew was measured with the profiler's flags. Homebrew clang 23 needed 47 s of processor time for the same IR.

## A4. What does the compiler allocate, by phase, for programs of different size?

### Takeaway

Allocations grow faster than the IR: 48,000 for one line, 2.05 million for amybuild, 9.85 million for amybrew. Checking makes 59 to 82 % of them, mostly because it runs 2, 3 and 6 times. At the peak, the text of the IR is the largest part, and half of its room is empty.

### Cited Findings

Totals of `amy ir` (ran):

| | Allocations | Bytes | Realloc bytes | Copies | Copied bytes | Peak of live bytes | Peak footprint | M instr |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| one | 48,124 | 4.54 M | 2.94 M | 89,609 | 2.21 M | 3.20 M | 6.6 MB | 101 |
| jsonfmt | 206,529 | 17.5 M | 11.7 M | 329,563 | 8.72 M | 8.49 M | 13.4 MB | 330 |
| amybuild | 2,054,149 | 203 M | 241 M | 3,600,095 | 182 M | 63.7 M | 47.7 MB | 3,453 |
| amybrew | 9,848,040 | 799 M | 409 M | 11,766,059 | 312 M | 181 M | 104.7 MB | 11,558 |

The footprint is smaller than the live bytes because pages behind the end of a grown `String` are never touched. [concluded]

By phase, allocations / bytes / realloc bytes / live at the peak (ran):

| Phase | one | jsonfmt | amybuild | amybrew |
| --- | --- | --- | --- | --- |
| lex | 1,713 / 0.92 M / 0.05 M / 0.08 M | 5,040 / 1.84 M / 0.26 M / 0.13 M | 13,478 / 6.7 M / 3.0 M / 0.4 M | 11,095 / 9.3 M / 3.4 M / 0.7 M |
| parse | 3,240 / 0.42 M / 1.44 M / 0.79 M | 6,175 / 0.80 M / 2.92 M / 1.57 M | 22,264 / 2.7 M / 12.3 M / 6.4 M | 39,284 / 4.4 M / 16.2 M / 8.6 M |
| check: bodies | 15,770 / 1.87 M / 0.45 M / 1.80 M | 76,184 / 9.7 M / 4.1 M / 4.9 M | 868,166 / 135 M / 159 M / 28.6 M | 4,518,904 / 485 M / 144 M / 67.3 M |
| check: ownership | 6,104 / 0.53 M / 0.03 M / 0.03 M | 23,955 / 2.1 M / 0.1 M / 0.1 M | 353,455 / 31.9 M / 2.5 M / 1.2 M | 2,255,101 / 220 M / 22.4 M / 9.2 M |
| check: other | 6,592 / 0.37 M / 0.19 M / 0.08 M | 34,318 / 1.3 M / 0.8 M / 0.2 M | 206,488 / 7.9 M / 5.1 M / 0.9 M | 1,304,001 / 33.9 M / 10.1 M / 1.3 M |
| again, join, stops, texts | 799 / 0.14 M / 0.04 M / 0.05 M | 1,757 / 0.33 M / 0.11 M / 0.11 M | 29,225 / 3.9 M / 1.5 M / 1.3 M | 55,943 / 9.1 M / 8.0 M / 6.3 M |
| generate functions | 13,053 / 0.24 M / 0.64 M / 0.17 M | 50,283 / 0.91 M / 3.1 M / 1.3 M | 477,402 / 10.6 M / 51.9 M / 22.0 M | 1,524,561 / 29.2 M / 192 M / 81.1 M |
| generate other, places | 853 / 0.06 M / 0.11 M / 0.03 M | 8,817 / 0.47 M / 0.37 M / 0.15 M | 83,671 / 4.5 M / 6.5 M / 1.9 M | 139,151 / 8.2 M / 12.3 M / 1.7 M |

The largest things at the peak (during generate):

- amybuild, 62.7 MB: `Gen.module` 21.3 MB (34 %, for 11.9 MB of text), statements `Vec<E>` 4.8 MB, AST pools 3.2 + 2.2 MB, arguments 2.9 + 2.0 MB, boxes of operators 2.4 MB, types 1.9 + 1.8 MB, sources 0.8 MB. [ran]
- amybrew, 176 MB: `Gen.module` **79.6 MB (45 %, for 42.8 MB of text)**, statements 9.7 MB, arguments 6.9 + 6.4 MB, `borrow` boxes 5.6 MB, AST pools 4.6 + 2.5 MB. [ran]

**What the merges of this night brought**, same programs, b303ced → adeb68f (ran): amybuild 2,856,209 → 2,054,149 allocations, 331 → 241 MB realloc, 3,780 → 3,453 M instr. amybrew 12,305,029 → 9,848,040, 691 → 409 MB, 12,350 → 11,558 M instr. Nearly all of it is one function, `excerpt` in `amy_common/src/excerpt.rs`, which made a `String` for each character of a source line.

**How one construct grows** (`amy ir`, M instr; an empty program takes 102) (ran):

| | 64 | 128 | 256 |
| --- | ---: | ---: | ---: |
| `switch` over an enum, each case returns | 105 | 110 | 121 |
| `switch` over an enum, cases meet again (`break`) | 108 | 122 | **211** |
| `switch` over a union | 108 | 119 | refused, 255 at most |
| `if (s.a1 == null) return` for each field | 109 | 119 | 143 |
| types in layers: 32, 64, 128 layers | 117 | 140 | 211 (512 layers: **1,306**) |
| 256, 512, 1,024 checked reads on one line | 135 | 205 | 452 (on lines of their own: 150) |

- The same long line with one `é` in it takes **16,573 M instr** instead of 452. The fast way of #144 only works if the whole line is printable ASCII; `wide_excerpt` still makes a `String` for each character, for three widths. [ran; read: `excerpt.rs`]

### Inferences

- With only one round of checking, amybuild would save about 46 % of its allocations, amybrew 68 %, jsonfmt 33 %. [concluded from the shares of checking: 69.5, 82 and 65 %]
- A one-line program costs 48,000 allocations because 281 functions of the library are checked and 124 are generated each time. [ran: `amy profile build`; concluded]

### Gaps

- The LSP and `amy test` go through the same checker but were not counted.

## A5. Which ten places in the compiler allocate or copy most, why, and what would help?

### Takeaway

One cause is above all others: the whole program is checked again for a handful of new facts. In amybrew rounds 3 to 6 exist for 32 facts. After that come names as `String`s, boxes of 80 bytes, cloned lists of facts, and a text that doubles to 80 MB.

### Cited Findings

Line numbers are of adeb68f. Counts are amybuild / amybrew (ran); causes are read in the code.

1. **Everything is checked again in rounds.** `check` in `amy_checker/src/lib.rs:301`: a loop makes a new `Checker` and checks all functions, those of `std/` too, until no new `Implied` fact shows (a parameter that is changed, a text that has to be copied, ...). What each round found (ran, with a print in a scratch copy):

   | Program | New facts after round 1, 2, 3, ... | Where | Functions checked in all |
   | --- | --- | --- | ---: |
   | jsonfmt | 17 | 4 files | 1,198 |
   | amybuild | 150, 2 | 28 files, 2 files | 8,153 |
   | amybrew | 1,168, 24, 6, 1, 1 | 91, 18, 6, 1, 1 files | 32,142 |

   No fact was ever about a file of `std/`. All facts after the first round were "this text has to be copied". Checking is 69.5 % and 82 % of all allocations.
   *Idea:* keep functions whose facts did not change. (a) Smallest: let a late `Copied` fact be put into the finished function, since it only turns one use into a copy. (b) Note for each instance which `Implied` spans it asked for, and check again only those and whoever depends on their signature. (c) Keep all of `std/` after the first round.

2. **A `String` for each name in the IR.** `numbered`, `amy_codegen/src/lib.rs:1843`: 323,991 (15.8 %) / 1,038,613 (10.5 %) allocations. *Idea:* a value that can be copied, such as `enum Value { Local(u32), Const(..) }`, written straight into the body.

3. **Boxes of one `E`.** `operate`, `borrow`, `place_of`, `stmt_node`, `field`, `expr_kind`, `test` in `body.rs` (2054, 1768, 1756, 134, 1742, 1647, 630): 341,957 (16.6 %), 27 MB / the five largest 1,265,820 (12.9 %), 101 MB. *Idea:* an arena or pool with 4-byte ids for each function, and `E` at 48 to 56 bytes without the `i128`.

4. **`Vec<E>` with room for four.** `add_statement` (`body.rs:2152`), `apply` (`call.rs:578`, `:599`), `written` (`call.rs:766`): 119,024, 32 MB (16 %) / 584,918, 161 MB (20 %). A `Vec` of 80-byte items starts with 320 bytes, most calls have one or two arguments. *Idea:* `with_capacity(args.len())` in `apply`, an iterator instead of the `Vec<Arg>` in `written`, lists in a pool.

5. **Lists of facts.** `split`, `forget`, `both`, `test`, `arm`, `switch`, `excluded` (`body.rs:760`, `follow.rs:139`, `body.rs:2145`, `:649`, `:896`, `:801`, `follow.rs:86`): in amybuild 128 MB (**53 %**) of the realloc bytes and 102 MB (**56 %**) of the copied bytes. Not among the 16 largest places in amybrew. *Cause:* each case of a `switch` adds "not A, not B, ..." as facts of their own, and each branch clones and filters the list. *Idea:* one bit set of excluded cases for each `Spot`, and an undo log instead of clones.

6. **A path for each use of a place.** `Path::of`, `own.rs:342`: 133,999 (6.5 %), 8.6 MB / 539,745 (5.5 %), 34.5 MB. `path.steps.push` starts with room for four steps. *Idea:* up to three steps inside of the value, or interned paths, which are then also compared as one number.

7. **The text of the IR doubles.** `Gen::function`, `lib.rs:2416`: 42 MB / 159 MB of realloc bytes (18 % / 39 %) and 34 % / 45 % of the peak. *Idea:* reserve from the size of the source or of the HIR, or a list of pieces, one for each function. That would also let functions be generated in parallel, and units be written without cutting the text again.

8. **`complete` asks with a new `Vec`.** `amy_checker/src/lib.rs:1773`, `vec![t]`: 109,586 (5.3 %) / 832,659 (**8.5 %, the most frequent single place**) allocations of 4 bytes. A lone type such as `i64` leaves the function before `completed` is set, so it allocates each time. *Idea:* set `completed` for those too, or look before the `Vec` is made.

9. **Types stored twice, and in each round.** `Types::add`, `var`, `bind` (`amy_hir/src/types.rs`): 11.2 MB for the second copy and 14.9 MB of growth / 44.8 MB and 59.8 MB. *Idea:* a hash table of `u32` that looks into `infos`, arguments in one shared pool, inference variables outside of the table, and room as large as in the round before.

10. **Loans and scopes in ownership.** `split_off` in `call` (`own.rs:1107`: 37,573 / 249,584 allocations, 21 MB copied in amybrew) and `close` (`own.rs:1424`: 161,323 in amybrew), the lists of `drops` (`:1513`), `Flow` cloned for each loop (`:1790`). *Idea:* `drain(outer..)` into a buffer that is used again. The same goes for `Closure` (704 bytes, `closure.rs:338`, 17.3 MB of growth in amybrew): box it.

Smaller: pools without a guess of their size (`pool.rs`; 49 % of the realloc bytes of a one-line program are made while parsing), `Frame` moved with 440 bytes (28 MB copied in amybrew), names of functions put together at each use.

### Inferences

- 2, 4, 6 (inline steps), 8 and `split_off` are local changes. Together these places make about 35 % of all allocations, in amybuild and in amybrew. The IR can be compared byte by byte (`amy ir`), so each is easy to prove. [concluded]
- 1 and 3 are changes of the design. 1 has by far the best ratio. [concluded]

### Gaps

- None of the ideas was tried. Shares of allocations are not shares of time.

## A6. How much of the IR is repeated or not needed by LLVM (task P7 of #170)?

### Takeaway

Functions that are equal apart from names are 1 % of the IR in small programs, 7 % in amybuild and 14 % in amybrew. Merging them before `clang -O3` saves 0, 2 and 11 % of its instructions, so it pays only for large programs. A larger share of the text, 38 to 48 % of the lines, is jumps, labels and loads of stack slots.

### Cited Findings

Equal = the same text once own names, numbers of constants and equal callees are treated as equal (ran, own script):

| | IR bytes | Functions | Equal copies too many | Bytes of those | Also without numbers of places |
| --- | ---: | ---: | ---: | ---: | ---: |
| one | 294,379 | 168 | 2 (1.2 %) | 759 (0.3 %) | the same |
| jsonfmt | 1,064,042 | 484 | 22 (4.5 %) | 27,043 (2.5 %) | the same |
| amybuild | 11,855,739 | 2,964 | 616 (20.8 %) | 847,277 (7.1 %) | 634, 930,919 (7.9 %) |
| amybrew | 42,805,174 | 6,794 | 2,203 (32.4 %) | 6,076,960 (14.2 %) | 2,684 (39.5 %), 7,732,500 (18.1 %) |

What it brings (ran, Homebrew clang 23.1.8, `opt -passes=mergefunc`, then `clang -O3 -c`; one run each, instructions count):

| | Functions | clang, billion instr | Machine code | clang footprint |
| --- | --- | --- | --- | --- |
| jsonfmt | 484 → 471 | 5.2 → 5.2 | 106,239 → 106,239 | 43 → 45 MB |
| amybuild | 2,964 → 2,576 | 88.8 → 87.0 | 1,890,737 → 1,873,269 | 361 → 395 MB |
| amybrew | 6,794 → 4,833 | 356.0 → 316.6 | 6,889,919 → 6,481,110 | 1,473 → 1,348 MB |

- **Where they come from in amybrew:** 68 equal copies of each part of `sort` (`sort4`, `orderedUntil`, `mergeHalves`, `median`, `insertFrom`, `sortShort`, `merge`), 197 equal `findIndex`. In all 584 instances of `findIndex` (1.3 MB), 546 of `some`, 94 of `sort`, 1,335 arrow functions. Each arrow function is a type of its own (`T::Closure(id, ..)`, `closure.rs:337`), so `xs.sort((a, b) => a - b)` in two places makes two sets of functions. [ran; read]
- **In amybuild:** 80 instances of `grow` (354 KB), `Array._grow`, `_dropItems`, `drop`. They differ only in the size of an item. [ran]
- **Lines of functions** (ran), jsonfmt / amybuild / amybrew: jumps and labels 32.0 / 32.4 / 27.0 %, loads of a stack slot 16.3 / 14.5 / 10.7 %, `getelementptr` - / 8.3 / 8.9 %, calls 6.4 / 6.9 / 7.7 %.
- **Slots:** 34,421 of 45,662 loads in amybuild read a slot that is stored only once, 72,233 of 111,887 in amybrew. Those could be SSA values, without `alloca`, `store` and `load`. (ran, b303ced)
- **Empty blocks:** 4,238 of 53,783 blocks in amybuild and 12,026 of 146,977 in amybrew are dead (`deadN`) and empty. 11,169 and 19,193 hold only a `br`. (ran, b303ced)
- **Texts for reports:** the tables of places, with an excerpt of the source for each call that can fail, are the largest constants. In amybrew one alone has 1,095,573 bytes. (ran)
- **The floor:** `print("hello")` makes 294 KB of IR with 124 functions, of which 3,792 bytes of machine code are left. (ran)

### Inferences

- Sharing instances in the checker saves more than merging in LLVM, since the functions are then also not checked, not owned and not written: key an arrow function that captures nothing by its body and its types instead of its place. In amybrew that would save up to 2,203 of 6,794 functions in each of six rounds. [concluded]
- `grow` could take the size of an item as an argument for all plain types. It is called seldom, so the call costs nothing that matters. [concluded]
- Values that are assigned once should not get a slot. In amybuild that is 10 % of the lines, in amybrew 7 %, with their `alloca` and `store` on top, and `SROA` has less to do. [concluded]

### Gaps

- The gain of fewer slots and blocks for `clang` was not measured. #170 says that P2 and P5, two other ways to make LLVM's work smaller, were measured and would not pay.

## B1. Which everyday lines copy, allocate or repeat work without the author seeing it?

### Takeaway

Of 82 small programs, 37 are as good as possible: no allocation for each round, no hidden copy, no growth above linear. 21 copy a text that the author does not see, and nearly all have one cause: a text of more than 23 bytes gets an owner of its own although it is only read. Seven grow with the square; in five of them the line looks harmless. An ordinary build says nothing about any of this.

### Cited Findings

Counts are of the marked lines only (ran). Marks: **C** hidden copy, **A** allocates in each round, **G** grows above linear. The last column is what `amy profile run --collect waste` says about the line. In row 31 the growth comes from the length of the texts, not from the line. A block that grows counts once as an allocation and with each new size in the allocated bytes; what `realloc` moves is not in the copied bytes. The programs are in `/private/tmp/claude-501/s/301537859722/scratchpad/audit/p/NN.amy`, where the marked lines end with `//!`.

| # | Line | Allocations, n = 1,000 → 4,000 | Allocated bytes | Copied bytes | Least in principle | Marks | `--collect waste` says |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 01 | build a text with += | 1 → 1 | 12,240 → 49,104 | 23 → 23 | 1 block that doubles; bytes copied ~2x of the result | - | nothing |
| 02 | build a text with a template that starts with itself | 1 → 1 | 12,240 → 49,104 | 23 → 23 | as 01 | - | nothing |
| 03 | text = part + text (prepend) | 989 → 3,989 | 1,896,954 → 36,074,454 | 1,893,033 → 36,055,533 | n appends and one reversal | AG | only-grows |
| 04 | separator with a condition: out = out + (cond ? "," : "") + x | 1 → 1 | 12,240 → 49,104 | 23 → 23 | as 01 | - | nothing |
| 05 | out = f(out, x): a function that takes a text and returns it longer | 989 → 3,989 | 5,678,964 → 108,166,464 | 1,893,056 → 36,055,556 | as 01 | AG | nothing |
| 06 | this.out = this.out + x in a method | 1 → 1 | 24,528 → 98,256 | 0 → 0 | as 01 | - | nothing |
| 07 | lines.push(...) then join | 1,004 → 4,004 | 186,977 → 747,905 | 50,890 → 206,890 | n small blocks if longer than 23 bytes, 1 result | A | nothing |
| 08 | reduce to a text | 996 → 3,996 | 7,492,398 → 119,969,898 | 2,497,490 → 39,989,990 | as 01 | AG | nothing |
| 10 | a method that returns a text field | 1,000 → 4,000 | 28,000 → 112,000 | 28,000 → 112,000 | 0: the caller only reads | CA | nothing |
| 11 | a function that returns p.name | 1,000 → 4,000 | 28,000 → 112,000 | 28,000 → 112,000 | 0 | CA | nothing |
| 12 | a function that returns one of its texts, or a default | 1,000 → 4,000 | 32,000 → 128,000 | 32,000 → 128,000 | 0 | CA | needless-copies |
| 13 | a function that returns text.trim() | 1,000 → 4,000 | 34,000 → 136,000 | 34,000 → 136,000 | 0 | CA | nothing |
| 15 | the same with ref | 0 → 0 | 0 → 0 | 0 → 0 | 0 | - | nothing |
| 20 | count words: counts.set(w, (counts.get(w) ?? 0) + 1) | 7 → 7 | 10,080 → 10,080 | 0 → 0 | one entry for each different word; 2 lookups instead of 1 | - | nothing |
| 21 | count long words of a split text | 8 → 8 | 59,136 → 206,592 | 16,830 → 62,730 | one entry for each different word | - | nothing |
| 22 | map of lists: get, push, set | 14 → 14 | 21,280 → 82,720 | 0 → 0 | amortised growth of the lists | - | nothing |
| 23 | map of lists: getOrInsert(k, []).push | 14 → 14 | 21,280 → 82,720 | 0 → 0 | as 22 | - | nothing |
| 24 | map of texts: m.set(k, (m.get(k) ?? "") + x) | 984 → 3,984 | 2,836,396 → 54,068,896 | 945,506 → 18,023,006 | amortised growth | AG | nothing |
| 25 | key made of two values as a template: `${a}:${b}` | 1,100 → 4,100 | 39,600 → 147,600 | 23,100 → 86,100 | 0 for a lookup (hash the parts) | A | nothing |
| 26 | key made of two values as a tuple | 0 → 0 | 0 → 0 | 0 → 0 | 0 for a lookup | - | nothing |
| 27 | collect the keys of a map and sort them | 903 → 3,903 | 95,065 → 389,521 | 94,021 → 127,141 | 1 array; texts could be borrowed | CA | needless-copies |
| 30 | filter records with texts (filter is refused, so by hand) | 501 → 2,001 | 47,085 → 190,389 | 14,445 → 59,445 | n/2 borrows or indexes; Amy: is it refused? | CA | nothing |
| 31 | filter texts | 91 → 3,091 | 8,568 → 289,032 | 2,520 → 92,520 | borrows would be enough: 1 array | A | nothing |
| 32 | people.map(p => p.name) | 1,001 → 4,001 | 52,890 → 214,890 | 28,890 → 118,890 | 1 array of borrows | CA | needless-copies |
| 33 | people.map(p => p.name).join(", ") | 1,003 → 4,003 | 139,487 → 561,263 | 57,780 → 237,780 | 1 result | CA | needless-copies |
| 34 | filter, map, sort, join of numbers | 5 → 5 | 18,416 → 73,424 | 12,326 → 59,670 | 1 array and 1 text | - | nothing |
| 35 | sort records by a text field | 1 → 1 | 32,512 → 128,512 | 112,128 → 613,888 | a buffer of n/2 items or none | - | nothing |
| 36b | find in a loop, without ?. | 0 → 0 | 0 → 0 | 0 → 0 | n lookups in a map | - | nothing |
| 37 | for (const p of people): p.age += 1 and reading p.name | 0 → 0 | 0 → 0 | 0 → 0 | 0 | - | nothing |
| 38 | let best = people[0]: keep the best record | 30 → 30 | 840 → 840 | 840 → 840 | refused; an index | C | nothing |
| 39 | longest text so far: longest = word | 69 → 129 | 3,812 → 8,192 | 3,812 → 8,192 | 0: an index | C | nothing |
| 40 | T \| null result of a function: string \| null | 1,000 → 4,000 | 30,000 → 120,000 | 30,000 → 120,000 | 0: a part of the argument | CA | nothing |
| 41 | union of structs in an array | 1 → 1 | 80,000 → 320,000 | 0 → 0 | n items of the largest size | - | nothing |
| 42 | closure that captures a text and is kept | 3,001 → 12,001 | 132,890 → 534,890 | 54,890 → 222,890 | 1 block for each | CA | needless-copies |
| 43 | closure passed as an argument that captures | 0 → 0 | 0 → 0 | 0 → 0 | 0 | - | nothing |
| 50 | read a file, split it into lines, sum them | 1,002 → 4,002 | 121,853 → 494,309 | 35,890 → 146,890 | 1 block for the file | A | nothing |
| 51 | line.split(",") for each line, one field used | 2,000 → 8,000 | 124,000 → 496,000 | 28,000 → 112,000 | 0 | A | nothing |
| 52 | for (const part of text.split(" ")) | 1 → 1 | 49,056 → 196,512 | 0 → 0 | 0 | - | nothing |
| 53 | JSON.parse of a list of records | 2,001 → 8,001 | 258,811 → 1,036,028 | 155 → 156 | 1 array and 1 block for each long text | A | nothing |
| 54 | JSON.stringify of a list of records | 3 → 3 | 261,664 → 1,048,096 | 0 → 0 | 1 block that doubles | - | nothing |
| 55 | text of many replaceAll | 3 → 3 | 115,208 → 461,120 | 17,043 → 68,043 | 1 block for each step | - | nothing |
| 60 | pass an array to a function that reads | 0 → 0 | 0 → 0 | 0 → 0 | 0 | - | nothing |
| 61 | options struct with defaults | 0 → 0 | 0 → 0 | 0 → 0 | 0 | - | nothing |
| 62 | array literal argument | 0 → 0 | 0 → 0 | 0 → 0 | 0: stays on the stack | - | nothing |
| 63 | list of constant texts in a function | 0 → 0 | 0 → 0 | 0 → 0 | 0: data in the program | - | nothing |
| 63b | list of 200 constant numbers in a function | 0 → 0 | 0 → 0 | 0 → 0 | 0 | - | nothing |
| 64 | update a record in an array: users[i] = { name: users[i].name, age: users[i].age + 1 } | 1,000 → 4,000 | 26,890 → 110,890 | 26,890 → 110,890 | 0 | CA | movable-copies |
| 65 | copy a struct: { name: u.name, age: u.age } | 1,000 → 4,000 | 26,890 → 110,890 | 26,890 → 110,890 | 1 for each text | CA | needless-copies |
| 66 | nested struct: user.address.city in a loop | 0 → 0 | 0 → 0 | 0 → 0 | 0 | - | nothing |
| 67 | a method that reads a name, then changes the struct | 0 → 0 | 0 → 0 | 0 → 0 | 0 | - | nothing |
| 68 | this.rest = this.rest.slice(...) in a method | 976 → 3,976 | 499,224 → 7,997,724 | 499,364 → 7,997,864 | 0 | CAG | nothing |
| 69 | early returns with a text built before | 1,000 → 4,000 | 40,000 → 160,000 | 28,000 → 112,000 | 0 for the way that does not need it | A | nothing |
| 70 | queue: take from the front with slice/shift by hand | 1,000 → 4,000 | 4,004,048 → 64,016,048 | 0 → 0 | amortised 0 | AG | nothing |
| 71 | matrix of rows: new row in each round | 1,001 → 4,001 | 177,056 → 708,512 | 0 → 0 | 1 block for each row, or 1 in all | A | nothing |
| 72 | try/catch around a call that fails | 1,500 → 6,000 | 199,500 → 798,000 | 11,000 → 44,000 | 1 error | A | nothing |
| 73 | print a template for each line | 1 → 1 | 131,056 → 262,128 | 0 → 0 | 0: written straight into the output | - | nothing |
| 74 | text comparison after making it small: word == other.trim() | 0 → 0 | 0 → 0 | 0 → 0 | 0 | - | nothing |
| 75 | tree of nodes: insert by value | 1,000 → 4,000 | 24,000 → 96,000 | 0 → 0 | 1 box for each node | A | nothing |
| 76 | state update: const next = [...old, x] by a loop / concat | 1,000 → 4,000 | 11,987,984 → 191,951,984 | 3,995,976 → 63,983,976 | amortised 0 | AG | nothing |
| 77 | text of a struct with format/toString in a template | 1,000 → 4,000 | 43,000 → 172,000 | 0 → 0 | 1 result | A | nothing |
| 78 | a text argument stored in a struct by a function that returns it | 2,000 → 8,000 | 56,890 → 230,890 | 50,890 → 206,890 | 1 for each | CA | needless-copies |
| 79 | the same with own | 1,000 → 4,000 | 30,000 → 120,000 | 24,000 → 96,000 | the text itself only | A | nothing |
| 80 | let name = p.name, only read | 1,000 → 4,000 | 28,890 → 118,890 | 28,890 → 118,890 | 0 | CA | needless-copies |
| 81 | let word = words[i]; if (...) word = "other" | 0 → 0 | 0 → 0 | 0 → 0 | 0: a borrow or a constant | - | nothing |
| 82 | names[i] = names[i].trim() | 1,000 → 4,000 | 28,890 → 118,890 | 28,890 → 118,890 | 0: shorten in place | CA | nothing |
| 83 | names[i] = names[i] + "x" | 0 → 0 | 0 → 0 | 0 → 0 | 0 to 1: append in place | - | nothing |
| 84 | seen set with a text key of two numbers: seen.has(key), seen.set(key, true) | 8 → 8 | 20,320 → 20,320 | 0 → 0 | 1 key for each new place | - | nothing |
| 85 | text letter by letter: out += text.slice(i, i + 1) | 1 → 1 | 3,024 → 12,240 | 23 → 23 | 1 block that doubles | - | nothing |
| 86 | counts.getOrInsert(word, 0) += 1 with long words | 1,010 → 4,012 | 113,650 → 458,410 | 31,890 → 130,890 | 1 for each different word | A | needless-copies |
| 87 | parse a line into a struct: const parts = line.split(","); return { name: parts[0], age: ... } | 4,000 → 16,000 | 176,000 → 704,000 | 80,000 → 320,000 | 1 for the name | CA | movable-copies |
| 88 | const [a, b] = or const { name, age } = p | 0 → 0 | 0 → 0 | 0 → 0 | 0 | - | nothing |
| 89 | text.split(NL).map(trim).filter(not empty) | 2,002 → 8,002 | 161,892 → 654,804 | 63,780 → 261,780 | borrows: 1 array | CA | nothing |
| 90 | text.split(NL).map(parseInt).reduce(sum) | 1 → 1 | 49,056 → 196,512 | 0 → 0 | 0 | - | nothing |
| 91 | state = state.filter(x => x != i) in a loop | 1,000 → 4,000 | 3,801,856 → 15,993,856 | 0 → 0 | 0: filter in place | A | nothing |
| 92 | return a new array from a function | 1,000 → 4,000 | 32,000 → 128,000 | 0 → 0 | 1 for each | A | nothing |
| 93 | names.map(x => x + "!") on a kept array | 1,001 → 4,001 | 119,670 → 488,670 | 31,890 → 130,890 | 1 for each | A | nothing |
| 94 | a text default for a parameter, passed on | 0 → 0 | 0 → 0 | 0 → 0 | 0 | - | nothing |
| 95 | m.get(k) ?? "default", read only | 0 → 0 | 0 → 0 | 0 → 0 | 0 | - | nothing |
| 96 | method that builds and returns a text of the fields | 1,000 → 4,000 | 48,000 → 192,000 | 41,000 → 164,000 | 1 for each: the result | A | nothing |
| 97 | pass a text to a method that stores it: list.add(name) | 2,001 → 8,001 | 109,946 → 443,402 | 54,890 → 222,890 | 1 for each, or 0 if moved | CA | movable-copies |
| 98 | struct with a union field, copied by a switch | 0 → 0 | 0 → 0 | 0 → 0 | 0 | - | nothing |
| 99 | a helper that builds a text letter by letter | 1,000 → 4,000 | 48,000 → 192,000 | 23,000 → 92,000 | 1 for each | A | nothing |

**Variants of "a text that is only read"**, for 1,000 records with names of about 29 bytes (ran):

| Line | Copies |
| --- | ---: |
| `const name = p.name` | 0 |
| **`let name = p.name`, never changed** | 1,000 |
| `let name = p.name; if (...) name = "nobody"` | **0** |
| `let name = p.name; if (rare) name += "x"` | 1,000 |
| `const name = empty ? "nobody" : p.name` | 0 |
| `function nameOf(p): ref string` | 0 |
| `function nameOf(p): string`, or without a type, or `const nameOf = (p) => p.name` | 1,000 |
| `people.map(p => p.name).map(x => x.length).reduce(...)`, also with `values()` | 1,000 |
| `people.map(p => p.name).forEach(...)` | 1,000 |
| **passing `p.name` to a parameter `string \| null`**, or to a union `i64 \| string` | 1,000 |
| `return [p.name, p.age]`, then taken apart | 1,000 |
| `{ title: p.name }` that ends in the same round | 1,000 |
| `for (const x of [p.name, "x"])` | 1,000 |
| `[p.name, "x"].join(" ")` | 1,000, and 1,000 results |
| `switch (p.name)`, `p.name.trim() == "x"`, `slice(0, indexOf(..))` | 0 |
| `p.name.replaceAll("<", "&lt;")` without a match | 1,000 results |
| `p.name.split(",")[0]` | 2,000 allocations |

**Why**

- *A `let` that never changes:* `Shrinking::find` notes only variables that are the target of an `Assign` (`own.rs:2063`), and a `let` borrows only if it was found there (`own.rs:1358`). So a `let` without any assignment copies, and one with `= "nobody"` does not. Not in `docs/performance.md`, and I found no issue. [read; ran]
- *Results of functions:* `: string` promises a text of its own. Item 7 of the open list; open PR #199 makes a second version that lends. [read]
- *`T | null` and unions:* the argument is a new value that owns its text, so the text is copied. [concluded]
- *Growth with the square:* only `t += x`, `t = t + x`, a template that starts with the target, and the same for fields and items append in place (rows 01, 02, 04, 06, 83). Not `t = x + t` (03), not through a function (05), not `reduce` (08), not `m.set(k, (m.get(k) ?? "") + x)` (24), not `s.note = (s.note ?? "") + x`, not `this.rest = this.rest.slice(..)` (68). [ran; `docs/performance.md` names all but 05]
- *05 also with `own`:* `function add(own text: string, x: i64): string { return text + ... }` copies as much (989 allocations, 5.7 MB for n = 1,000), although `text` ends there. [ran]

**What to write instead** (ran, n = 1,000): `function add(mut text: string, x: i64) { text += ... }` 1 allocation; `texts.getOrInsert(k, "") += x` 4; `const` instead of `let` 0; `: ref string` 0; a tuple as the key instead of a template 0 (rows 25, 26).

**What the compiler says**

- `amy build` and `amy run` print nothing for any of these lines, and `amy profile build` has no finding. [ran for 05, 08, 10, 27, 63b, 68]
- The checker does know: `Checker.copied` keeps for each copied place the reason, what is to blame, and whether the author could borrow (`Why`, `lib.rs:438`). Only the profiler reads it. [read: `amy_profiler/src/collect.rs:249`]
- `--collect waste` names 11 of the 21 hidden copies and says whether to borrow or to move. **Corrected later:** what it misses are copies whose original is a literal or a part of another text, whoever makes the copy (#212). For rows 10, 11, 13 and 40 it says "no line has room or copies that are worth a change". Of the seven lines that grow with the square, it names one (03, `only-grows`). [ran]
- `--collect memory` shows each of them as `implicit-copy` with its line, if one asks. [ran]
- Where a chain needs an array in between, only `amy profile show latest --focus between` says so, with the reason. [ran]

**Work that is repeated without an allocation** (ran, a million steps on a map with 1,000 numbers as keys, instructions of the whole program): `m.set(k, (m.get(k) ?? 0) + 1)` 70 to 72 M, `m.getOrInsert(k, 0) += 1` 44 M, `has`, `get` and `set` 83 M. The compiler does not join the lookups.

### Inferences

- Three fixes would remove most of the C rows: (1) a `let` without assignments counts as `const` (a few lines); (2) lend results (PR #199), also through arrow functions of `map` and `forEach`; (3) lend a text to a parameter that is `T | null` or a union and only read. [concluded]
- For growth with the square: append in place where the text on the left has its last use, whoever owns it. That covers `own` parameters, `reduce`, and with a way to take a value out of a map or a field also 24 and `??`. [concluded]
- A hint in the ordinary build for "copied in a loop, could borrow" needs no new analysis, since `Why.can_borrow` exists. [concluded]

### Gaps

- Texts of up to 23 bytes cost nothing in all these rows. How many texts of real programs are longer was not counted.
- Threads, UI code and `server.answer` are not in the table.

## B2. How large are the basic types, and how do arrays and maps grow?

### Takeaway

The layouts are as tight as in Rust, partly tighter: `string | null` and `i64[] | null` take no extra room, and fields are sorted by size. What stands out are unions (as large as the largest member plus 8 bytes), an `Error` with 264 bytes on the heap for each `throw`, and maps that double 10 times on the way to 1,000 keys.

### Cited Findings

Sizes in bytes (ran, `__size<T>()`):

| Type | Size | | Type | Size |
| --- | ---: | --- | --- | ---: |
| `string`, `string \| null` | 24 | | `i64 \| null`, `f64 \| null` | 16 |
| `T[]`, `T[] \| null` | 24 | | `i32 \| null` | 8 |
| `Map<K, V>` | 64 | | `u8 \| null` | 2 |
| `Error` | 88 | | `bool`, `bool \| null`, enum, enum`\| null` | 1 |
| kept function, also `\| null` | 8 | | `i64[4]` | 32 |
| `{ x: i64, y: i64 }`, with `\| null` | 16, 24 | | `i64 \| string` | **32** |
| `{ name: string, age: i64, note: string \| null }` | 56 | | `Ping \| Text` (8 and 72) | 80 |
| `{ a: bool, b: i64, c: bool }` | 16 | | `Tree \| null` in itself | 8 (a box) |

- **Texts:** up to 23 bytes in place. A longer one that is made by appending starts at 48 bytes and doubles. [read: `std/core.amy:164`, `_outside`; ran]
- **Arrays:** double, at least 4 items (16 bytes for bytes, 1 item above 1 KiB). Boxes up to 1 KiB come from Amy's own pages of 64 KiB for each thread, in steps of 8 bytes up to 128. [read: `core.amy`, `grow`, `takeBox`]
- A loop such as `for (let i = 0; i < n; i++) xs.push(i)` asks for the room once: exactly n items, 1 allocation. The same with texts or records that are made in the loop (rows 30, 32, 41). [ran]
- **Maps:** an empty one has no memory. First 4 entries, then doubling; places are twice the entries, 4 bytes each. `Map<i64, i64>` with 1,000 keys: 10 allocations, 49,056 bytes asked for, 24,512 at the peak, so 24.5 bytes for each key at best and 49 right after growing. `Map<string, i64>` 41 to 82. There is no `reserve` or `withRoom` for maps, and the counted loop does not help them. Memory comes from `realloc` and `calloc`, not from Amy's pages (open PR #179 changes that). [ran; read: `core.amy`, `_rebuild`]
- **A `throw`** that is caught at once: 2 allocations, 360 bytes, 264 live. [ran]
- **A kept arrow** that captures one number: 24 bytes on the heap and 8 where it is stored. One that captures nothing allocates nothing. [ran; `SPEC.md`]
- **A light task** that sleeps: 1,000 take 20.6 MB, 11,000 195.9 MB, 100,000 1,752 MB, so **17.5 to 19.5 KB each**, of 256 KiB of addresses. [ran: `group.task(() => { try sleep(300) })`]
- **Borrowed parameters:** an array or text is an address and a length. A function passed as an argument is a struct of borrows. [read: `ARCHITECTURE.md`, `SPEC.md`]

### Inferences

- `i64 | string` could be 24 bytes: the last byte of a text is free for a tag, as `null` already uses it. A union could put its tag into such a niche of the largest member. `Ping | Text` would be 72. [concluded]
- `Map.withRoom(n)`, and room from the counted loop, would save 9 of 10 allocations and half of the bytes. [concluded]
- One page of 16 KB is the floor for a task with a stack of its own on Apple's processors. Below that, only tasks without a stack help. [concluded]

### Gaps

- Sizes on Linux were not measured. The pages there have 4 KB, so a light task should take less.

## B3. Which items of the open list in `docs/performance.md` can be shown again today?

### Takeaway

At adeb68f the list has 8 numbered items: 7, 8, 11, 12, 13, 14, 15 and 16. I could show 7, 11, 12 and 15 again; 13 follows from the numbers in A3. Items 1, 6, 9, 10 and 17 were fixed while I measured, and I saw 1, 6, 10 and 17 change. Item 12 is out of date in the file.

### Cited Findings

| # | What | b303ced | adeb68f | Now |
| ---: | --- | --- | --- | --- |
| 1 | `parallelMap` in a light task | 0.12 to 0.21 s, outside 0.03 | 0.02 s, the same as outside | fixed (#176) |
| 6 | `sort`, comparisons for each of 100,000 items: falling / two sorted halves / random | 18.7 / 25.1 / 17.8 | 1.0 / 2.0 / 17.8 | fixed at the start of an array (#148) |
| 7 | method returns a text of 64 KB, 64,000 calls | 904 M instr, `ref` 11 | 903, `ref` 11 | **still there**, open PR #199 |
| 10 | `JSON.stringify`, every second byte an escape, 50 times 1.6 MB | 2,755 M instr, without escapes 124 | 271, without 123 | fixed (#132) |
| 11 | read behind a condition, 10,000 items, 2,000 rounds | 47 M cycles, read first 22 | 47, read first 19 | **still there** |
| 12 | types in layers, 128 layers | 557 M instr | 211; 512 layers 1,306 | better (#146), still above linear |
| 12 | 1,024 reads on one line | 16,446 M instr | 452; with one `é` 16,573 | better (#144), **open for lines that are not ASCII** |
| 13 | `amy run` after an edit | - | `clang` is 90 % of a build of jsonfmt, 98 % of amybuild and amybrew | **still there** |
| 15 | 100,000 `Ping` in an array of a union with a large member | 21.2 MB, as `Ping[]` 2.0 | the same | **still there** |
| 15 | `print(text)` of 32 MB, `writeOutput` | 65.2 MB, 33.2 | not run again | still there (b303ced) |
| 17 | list of 200 constants in a function, a million calls | 1,300 M instr, outside 17 | 17, outside 17 | fixed (#149) |

(all ran; times of item 1 are elapsed seconds on a computer in use)

- Not run: 8 (hover, open PR #181), 14 (one key in a long text), 16 (`amy test` with one thread, open PR #207). [read]
- Open pull requests that change something named here: #199 lend results, #202 units for `amy build` (draft), #179 maps from own pages, #198 large blocks on macOS, #200 random numbers of the hash, #187 deleted entries of a map, #188 `amy watch` without clang, #207 tests in parallel. [ran: `gh pr list`, 26 December]

### Inferences

- In `docs/performance.md`, item 12 still describes the state before #146 ("5.0 s for 512") and does not mention lines that are not ASCII. [read; ran]

### Gaps

- 13 was not timed as a whole edit-and-run cycle.

## C1. Which known techniques does Amy have, lack, or has it rejected?

### Takeaway

Programs: Amy has most of what is known, and the gaps are about owners of texts, not about layout or loops. Compiler: the largest gaps are reuse of what was already checked, an arena for the typed tree, and sharing of equal instances.

### Cited Findings

**In programs, Amy has** (seen in the counts above or read in `docs/performance.md`, `ARCHITECTURE.md`, `BENCHMARKS.md`):

- texts of 23 bytes in place; null in spare values; fields sorted by size; borrowed slices of texts and arrays; moves at the last use; appending in place
- arrays that do not leave a function on the stack; tables of constants as part of the program, now also inside of functions (row 63, 63b)
- `map`, `filter`, `reduce`, `join`, `some` joined to one loop, if nobody can tell the difference; generators without an object; arrow functions built into the loop (rows 43, 60)
- `reserve` before counted loops with `push`; checks of bounds moved in front of loops; `noalias` for parameters; tail calls
- its own boxes up to 1 KiB for each thread; output collected in 64 KiB; `JSON.parse` straight into structs; search for 64 bytes at once
- `amy build --recorded` (profile-guided) and `--cpu=native`

**In programs, Amy lacks** (ran, or read as open):

- lending the result of a function (#199); lending a text to `T | null` or a union; a `let` without changes as a borrow
- appending in place through an `own` parameter, `reduce`, `??` and map entries
- one lookup for `get` and `set` of the same key; room for maps; a tag inside of a spare value of a union's member
- changing an array in place for `state = state.filter(..)` (row 91: 4 MB for 1,000 steps on 100 numbers)
- parts of `split` on demand: each part longer than 23 bytes is copied (rows 50, 51, 87, 89). A file of 15.9 MB with 400,000 lines: 44.5 MB with `split`, 17.1 MB with `indexOf` and positions (ran)
- `insert` for arrays, and sets (`SPEC.md`, "Not implemented")

**In the compiler, Amy has:** interned names, flat AST with 4-byte ids, a fast hasher, the source text without copies, units of IR for `amy run`, a cache of finished programs, an own code generator for `amy test`.

**In the compiler, Amy lacks:** reuse between rounds and between runs (all of `std/` that is used is checked each time), an arena for the HIR, names of IR values as numbers, equal instances made once, a fast allocator outside of `amy test`, more than one thread, a guess of sizes for large buffers.

**Rejected, with the reason given in `docs/performance.md`, "Tried and dropped"** [read]:

| Idea | Why not |
| --- | --- |
| Proofs that remove checks of bounds | leaving out all of them gains at most 5 % |
| Reusing the memory of `xs = xs.map(f)` | the same time, only the peak falls |
| Swiss tables, guessed targets of indirect calls, small structs as fields, columns instead of rows | no gain that repeats |
| `clang -O1`, `llvm-split` for `amy run` | 3.8 instead of 7.6 s, or code 2.8 times slower |
| Each `bool` in a struct as a byte | a loop became ten times slower |
| Aligning functions and loops to 64 bytes | 5 % slower on Intel |
| More threads than processors, larger reads, `mmap` | rarely a gain |
| Units for `amy build` | "its programs run often"; draft PR #202 asks again |

### Inferences

- "Reuse the memory" was rejected for time. If the aim is lean memory by default, the reason given (only the peak falls) speaks for it. That decision deserves a second look with the goal named. [concluded]

### Gaps

- `noalias`, tail calls and `--recorded` were read, not measured here.

## C2. Bugs found

### Takeaway

No wrong result and no crash. One correct program is refused, one line can block a program for a long time without a message, and one known problem with hashes showed up by chance.

### Cited Findings

**1. More than 198 `else if` in a row are refused** (ran; no issue found with "nested too deeply" and "else if chain").

```ts
function f(x: i64): i64 {
  if (x == 0) return 0
  else if (x == 1) return 1
  // ... 199 conditions in all
  return 0
}
print(f(3))     // error: code is nested too deeply
```

198 conditions work, 199 do not. Each `else if` counts as one level against `MAX_DEPTH = 200` (`amy_parser/src/parse.rs:11`, `:307`). Generated code and long tables of commands meet it. `SPEC.md` does not name the limit.

**2. `sleep` of `"clock"` in a light task blocks its thread** (ran; allowed by `SPEC.md`: "Everything else keeps the thread"; no issue found).

```ts
import { Group } from "tasks"
import { sleep } from "clock"
const group = new Group()
for (let i = 0; i < 1000; i++) group.task(() => { sleep(300) })
```

This was not done after 10 s, and with 11,000 tasks not after 160 s, when I stopped it. With `sleep` of `"tasks"` it takes 0.31 s. Two functions with one name and one meaning, and no message. It is a trap, not a wrong result.

**3. A map with the numbers 0 to 999 as keys took 193 instead of 83 to 87 M instr in one of three runs of the same program** (ran). Known: open PR #200, "3 to 10 % of runs had maps up to 50 times slower".

**4. `--collect waste` says that nothing is worth a change** for a method that returns a text field and is only read (row 10: 1,000 copies in 1,000 calls), while `--collect memory` names it. (ran; no issue found)

### Inferences

- 1 can be fixed by reading `else if` in a loop instead of by recursion. The later passes over the tree have to take that depth as well. [concluded]

### Gaps

- I did not search for wrong results. The small programs only checked costs.
