# Make Ordinary Amy Programs Lean by Default

**Amy's loops are already close to C. What ordinary programs still pay for is work that nobody sees in the line.** An audit of 82 small programs found 37 that are as good as possible, 21 that copy a text without saying so, and 7 whose cost grows with the square of the input ([audit, B1](../research_notes/Ultra%20efficient%20Amy%20by%20default/amy_today.md)). The compiler has the same illness: it checks the whole program again, up to six times, because of a few facts that it finds late ([audit, A5](../research_notes/Ultra%20efficient%20Amy%20by%20default/amy_today.md)). So the plan starts with the text that a function lends to its caller, which is in review as #199. Then come three changes in the checker that remove hidden copies and square growth without a new word in the language. Then the compiler should check again only what a new fact touches. Layout, hints for LLVM and a faster start after an edit come later. The best evidence from Rust, from other compilers and from other languages says the same in this order: do not do the work, do not store the byte, and only then make the rest fast. **The losses named here were mostly measured on Amy. The gains of the open steps were not**, since none of them has been built.

**State.** The plan refers to `origin/main` at `33f8545`, checked on 26 December 2026 at 01:43 (EET), and to the pull requests as they stood then. The audit was made at `adeb68f`. Between the two, only the code for `bool[]` changed in the compiler, so the counts of the audit still hold. Where a note says something else about Amy than the audit, the audit is right. This is out of date elsewhere: item 12 in `docs/performance.md` (types in layers, fixed by #146); the notes that call lists of constants, `sort`, `parallelMap` or the 45 µs for a task open; and the note that says Amy has no PGO for programs. One note says that the front end is not the problem of the compiler. That is true for `amy build`, but not for `amy ir` of a large program, where Amy itself works for 1.1 s.

**How sure is a number?** Each one has one of these marks, in words:

- *Measured on Amy*: counted or timed with Amy, in the audit, in `docs/performance.md` or in a pull request.
- *Measured elsewhere*: by somebody else, on another program. Who it was is named. Many authors measured their own work.
- *Compile check*: a small LLVM file was compiled and the result was read. Nothing was timed.
- *Calculated* and *conclusion*: worked out from other numbers, or an opinion. Never a measured gain.

## The plan: stop hidden copies first, then repeated checking

### Ten findings are already fixed on `main`

Do not plan these again. All were merged on 25 and 26 December 2026, and all numbers are measured on Amy ([performance.md](https://github.com/gkio/amy-lang/blob/33f854510890074d7141de57ee866c78937a1ea3/docs/performance.md)).

| Done | Before → after |
| --- | --- |
| `parallelMap` inside of a light task (#176) | 123 to 158 → 27 to 34 ms for the first call |
| Waiting tasks leave no trace (#176) | 16,000 idle tasks, 3 s: 0.33 to 0.52 → 0.08 to 0.11 s of processor time |
| Stacks of light tasks (#203) | 20 to 29 → 14 to 16 µs for each task that waits |
| Every task wakes a thread (#201) | two tasks of 10 ms: up to 20 → 10 to 14 ms |
| `sort` uses parts that are in order (#148) | falling numbers: 18.7 → 1.0 comparisons for an item |
| Escapes in JSON (#132) | source code: 1.05 → 0.19 ns for a byte |
| Lists of constants in a function (#149) | 200 numbers: 62.8 → 0.16 ns for a call |
| Idle connections (#94) | 1,000 of them after 1 MB each: 968 → 12 MiB |
| `bool[]` as bytes (#98, #164) | `xs[i] = !xs[i]` on x86-64: 0.36 → 0.02 ns for an item |
| Compiler: types in layers (#146), excerpts of source lines (#144) | AmyBrew: 12.3 → 9.8 million allocations with all merges of that night, nearly all from the excerpts ([audit, A4](../research_notes/Ultra%20efficient%20Amy%20by%20default/amy_today.md)) |

### Fourteen of the open pull requests matter here, #199 most

Numbers are from the pull requests, measured on Amy by their authors. Since #204, CI does not run for pull requests, so start a run by hand before a merge.

| Pull request | What it gains | State and what to know |
| --- | --- | --- |
| [#199](https://github.com/gkio/amy-lang/pull/199) lend the text that a function returns | 4,096 calls on 64 KB: 268.5 MB → 65.5 KB copied, 4,101 → 5 allocations | conflicts with `main`. #190, the other way to do it, is closed. Left out: arrow functions, results of `string \| null`, functions that can fail or have a `mut` parameter |
| [#179](https://github.com/gkio/amy-lang/pull/179) small maps in Amy's own pages | 3 million maps with one number: 308 → 144 M cycles | no conflicts. #187 changes `Map` too |
| [#200](https://github.com/gkio/amy-lang/pull/200) random numbers of hashes | slow runs 10.0 → 0.2 % of 400 | no conflicts. Until it is merged, chance decides in some measurements of maps |
| [#198](https://github.com/gkio/amy-lang/pull/198) large blocks on macOS | 40 files, one at a time: 822 → 44 MB | conflicts with `main` |
| [#187](https://github.com/gkio/amy-lang/pull/187) deleted entries of a map | a cache with one entry in use, 64,000 kept: 42,982 → 97 cycles a step | conflicts with `main` |
| [#188](https://github.com/gkio/amy-lang/pull/188) `amy watch` without `clang` | `jsonfmt` 131 → 45 ms, AmyBrew 7.1 → 2.7 s, on a very busy computer | no conflicts. Step 11 builds on it |
| [#202](https://github.com/gkio/amy-lang/pull/202) units for `amy build` | AmyBrew 73.6 → 25.5 s | a draft, since the owner has to decide: the programs get up to about 3 % slower |
| [#207](https://github.com/gkio/amy-lang/pull/207) test files side by side | 96 files that calculate: 1.38 → 0.34 s | no conflicts |
| [#181](https://github.com/gkio/amy-lang/pull/181) hover without layout | the box around 400 cards: 17.9 → 4.4 M instructions | conflicts with `main` |
| [#196](https://github.com/gkio/amy-lang/pull/196) frameworks at the first call | `amybrew --version`: 5.4 → 3.0 ms | conflicts with `main` |
| [#185](https://github.com/gkio/amy-lang/pull/185) brackets in `calls` | 22 levels: 11,892 → 12 M instructions | no conflicts |
| [#189](https://github.com/gkio/amy-lang/pull/189), [#195](https://github.com/gkio/amy-lang/pull/195) language server | a key in `amybrew/install.amy`: 1,106 → 2 ms (#189) | both conflict with `main` |
| [#99](https://github.com/gkio/amy-lang/pull/99) cancelled groups | no look at all tasks when a group ends | the risk is not decided. [#165](https://github.com/gkio/amy-lang/issues/165) asks for that first |

### What is left, ranked

The order is: how many ordinary programs meet it, times what it saves, against work and risk. "Size" is the size of the change, not a time.

| # | Step | Who meets it | What is known | Size | Risk |
| ---: | --- | --- | --- | --- | --- |
| 1 | A `let` text that never changes borrows, as a `const` does (#213) | whoever writes `let name = p.name` | loss measured on Amy | small | low |
| 2 | `a + b` takes over `a` if nobody uses it again (#215) | `reduce`, `(t ?? "") + x`, helpers that return a text longer | loss measured on Amy | small to medium | medium |
| 3 | One lookup for "read, change, write" in a map (#214) | everyone who counts or groups | loss measured on Amy | medium | low to medium |
| 4 | Check again only what a new fact touches (#216) | whoever works on a large program | shares measured on Amy, gain is a conclusion | medium to large | medium |
| 5 | Six small changes in the compiler (#217) | the same | counts measured on Amy, gain is a conclusion | small each | low |
| 6 | Read items ahead of the `if`, and tell LLVM more (#218, #219) | loops with a condition, functions that return structs | one part measured by hand, the rest compile checks | small to medium | medium |
| 7 | A loop over `split` without the array (#220) | everyone who reads lines | loss measured on Amy | medium | medium |
| 8 | Lend a text to `T \| null`, to a union, and out of an arrow function (#221) | calls with optional parameters, `map(p => p.name)` | loss measured on Amy | medium to large | medium |
| 9 | Say which copy stays in a loop (#212) | whoever still has one | no study shows an effect | small | low |
| 10 | A box for one member that is much larger than the others | lists of messages and events | loss measured on Amy | medium | medium |
| 11 | Start with Amy's own machine code after an edit, `-O3` behind it (#151) | everyone who uses `amy run` | both speeds measured on Amy, the mix elsewhere | large | high |
| 12 | Room for maps at once, and a fuller index | programs with large maps | counts measured on Amy, gain calculated | small to medium | low to medium |
| 13 | A profile for the compiler's own release build (PGO) | nobody yet, see below | measured elsewhere | small to medium | low |

**Before step 1: keep the yardstick.** The 82 programs of the audit are in [research_notes](../research_notes/Ultra%20efficient%20Amy%20by%20default/audit_programs), which is not committed. They are what "by default" means here. Put the useful ones into the repository with a budget each, such as `t.within({ allocations: 1, copies: 0 }, …)`. Then each step below has its test already.

#### 1. A `let` text that never changes borrows

`const name = p.name` copies nothing. `let name = p.name` copies the text, also if `name` is never changed: 1,000 records with names of about 29 bytes made 1,000 copies. Oddly, `let name = p.name; if (…) name = "nobody"` copies nothing ([audit, B1](../research_notes/Ultra%20efficient%20Amy%20by%20default/amy_today.md)). The cause is in `own.rs`: a `let` borrows only if it is a `const` or if `Shrinking` found an assignment that makes it shorter. No assignment at all is not found. The project has no issue for this, and `docs/performance.md` does not name it.

```ts
for (const p of people) { let name = p.name; total += name.length }     // 1,000 copies today
for (const p of people) { const name = p.name; total += name.length }   // none
```

Count a `let` without an assignment, without `mut` and without a raw address as a `const`. Do it only for texts: there a copy is always a way out, so no program stops compiling, as with #95 ([ARCHITECTURE.md](https://github.com/gkio/amy-lang/blob/33f854510890074d7141de57ee866c78937a1ea3/ARCHITECTURE.md)). **Proof:** row 80 of the audit goes from 1,000 allocations and 28,890 copied bytes to 0 and 0. Programs without such a `let` keep the same `amy ir`.

#### 2. `a + b` takes over `a` if nobody uses it again

Only `t += x`, `t = t + x`, and templates that start with the target append in place today. Other ways to write the same copy all that was built so far. With 4,000 words, `reduce` asked for 120 MB and copied 40 MB, where `+=` asked for 49 KB and copied 23 bytes ([audit, rows 01 and 08](../research_notes/Ultra%20efficient%20Amy%20by%20default/amy_today.md)).

```ts
const all = words.reduce((out, w) => out + w + " ", "")                    // 3,996 allocations for 4,000 words
function add(own text: string, x: i64): string { return text + `${x},` }   // copies too, although `text` ends here
t = (t ?? "") + x                                                          // the same
```

One rule covers all three: if the left side is owned here and this is its last use, `+` takes its buffer and appends. In `reduce`, the callback has to own `out`. Rust's `+` works this way to avoid square growth ([String](https://doc.rust-lang.org/std/string/struct.String.html)), and Swift changed its `reduce` for the same reason ([SE-0515](https://github.com/swiftlang/swift-evolution/blob/main/proposals/0515-noncopyable-reduce.md)). Two things to get right: work out `x` before `t` is taken, or an error in `x` loses the text; and if `x` reads `t`, copy as today. `out = add(out, x)` without `own` stays a copy, since `add` only borrows. **Proof:** row 08 needs 1 allocation and 23 copied bytes, as row 01 does, at 1,000 and at 4,000 words.

#### 3. One lookup for "read, change, write" in a map

```ts
counts.set(word, (counts.get(word) ?? 0) + 1)       // two lookups
texts.set(key, (texts.get(key) ?? "") + line)       // two lookups, and a copy of the whole text
texts.getOrInsert(key, "") += line                  // one lookup, appends in place
```

A million steps of the first form take 70 to 72 M instructions, and 44 M with `getOrInsert` (whole program). The second form copied 18 MB for 4,000 short pieces ([audit, B1](../research_notes/Ultra%20efficient%20Amy%20by%20default/amy_today.md)). The compiler can turn the first two into the third if both maps and both keys are the same expression without effects, and `line` does not touch the map. The new value has to be worked out first, so that nothing is inserted if it fails. Go does this for `m[k] = append(m[k], …)` and notes the same trap for a division by zero ([order.go](https://github.com/golang/go/blob/master/src/cmd/compile/internal/walk/order.go)). Take `const old = m.get(k)` on the line before as well, since people write that too. **Proof:** row 24 copies no more than row 06, and a million steps cost what `getOrInsert` costs.

#### 4. Check again only what a new fact touches

The checker finds out late that a text needs a copy. Then it throws everything away and checks the whole program again, with all of `std/` ([audit, A5](../research_notes/Ultra%20efficient%20Amy%20by%20default/amy_today.md); [ARCHITECTURE.md](https://github.com/gkio/amy-lang/blob/33f854510890074d7141de57ee866c78937a1ea3/ARCHITECTURE.md)).

| | Rounds | New facts after each round | Functions checked in all | Share of all allocations that further rounds make |
| --- | ---: | --- | ---: | ---: |
| `jsonfmt` | 2 | 17 | 1,198 | 33 % |
| AmyBuild | 3 | 150, 2 | 8,153 | 46 % |
| AmyBrew | 6 | 1,168, 24, 6, 1, 1 | 32,142 | 68 % |

Rounds and facts are measured on Amy. The last column is a conclusion from shares, not tried. If each round takes the same time, one round instead of six saves about 720 of the 1,124 ms that Amy itself needs for AmyBrew (calculated). `ARCHITECTURE.md` has a measured hint in the same direction: 45,000 lines take 0.2 s with every `mut` and `clone` written, and 0.4 s with none ([ARCHITECTURE.md](https://github.com/gkio/amy-lang/blob/33f854510890074d7141de57ee866c78937a1ea3/ARCHITECTURE.md)).

All late facts in these programs were "this text has to be copied", and none was about a file of `std/`. That gives three ways, from small to large: put a late copy into the finished function, since it changes only one use; keep all of `std/` after the first round; or note for each function which facts it asked for, and check only those again. Try the first one first. Part 2.1 of the guide has the general form.

In `amy build` this is 2 to 6 % of the time, since `clang` is nearly all of it. It matters for `amy ir`, `amy test`, the editor, and for `amy watch` once #188 takes `clang` away. Steps 1, 2 and 8 will also find *more* late facts, because they borrow where Amy copies at once today (conclusion). So do step 4 before step 8. **Proof:** functions checked for AmyBrew fall from 32,142 towards one round, about 5,400 (calculated), allocations fall with them, and `amy ir` stays the same to the byte for all programs.

#### 5. Six small changes in the compiler

Each is local, and each is proven by the same `amy ir` with fewer allocations. The counts are measured on Amy at `adeb68f`, for AmyBuild and AmyBrew ([audit, A5](../research_notes/Ultra%20efficient%20Amy%20by%20default/amy_today.md)).

| Change | Allocations today |
| --- | ---: |
| Names of values in the IR as numbers, not as a `String` (`numbered`) | 323,991 and 1,038,613 |
| `complete` looks before it makes its `vec![t]` | 109,586 and 832,659 |
| Lists of arguments and statements with exact room | 119,024 and 584,918 |
| `Path` keeps up to three steps inside of itself | 133,999 and 539,745 |
| `drain` into a buffer that stays, instead of `split_off` | 37,573 and 410,907 |
| Room for the text of the IR from the start, or one piece for each function | few, but 42 and 159 MB of growth |

The first five make about 35 % of all allocations in both programs. That is a share of allocations, not of time. Part of them is made again in each round, so step 4 lowers them too.

Then try one line: `heap::start()` switches on Amy's own allocator, which only `amy test` uses today ([audit, A2](../research_notes/Ultra%20efficient%20Amy%20by%20default/amy_today.md)). In ty, a comparable tool, another allocator saved 7.8 % of the time on Apple silicon, measured by its team in a change that was closed ([ruff#31013](https://github.com/astral-sh/ruff/pull/31013)). Do it after the text of the IR has its room, or old blocks of that growing text stay in the heap. Watch the peak.

#### 6. Read items ahead of the `if`, and tell LLVM more

**The measured part.** `if (on[i]) s += xs[i]` takes 7.5 cycles for an item, and 0.5 if the program reads `xs[i]` before the `if` ([performance.md](https://github.com/gkio/amy-lang/blob/33f854510890074d7141de57ee866c78937a1ea3/docs/performance.md), item 11). The audit saw 47 against 19 M cycles for a whole program. On a busy Linux server the gain was large for 10,000 items and small for 40,000, so measure again on a quiet computer. Where `check_ahead` has proven the range, the code generator can read the item first by itself, if nothing in the loop writes to that array.

**The compile checks.** Small additions change what LLVM makes, with Apple's clang 21 and with LLVM 23. The first three were repeated for this report. None was timed.

| Add | What changes in the check | Today on `main` |
| --- | --- | --- |
| `writable` on `%ret` | the copy from a temporary to the result goes away | `noalias nocapture align dereferenceable`, the copy stays |
| `icmp ne i8 %b, 0` for a `bool` from an array | 16 items a round on an M1 instead of 2 | `trunc i8 … to i1`, merged with #98 |
| `allockind` and `"alloc-family"` on `takeBox` and `freeBox` | a box that never leaves its function vanishes | nothing |
| `nofree` on borrowed parameters | LLVM 23 can again read a length ahead of a loop ([LLVM notes](../research_notes/Ultra%20efficient%20Amy%20by%20default/llvm_ir_quality.md), not repeated) | nothing |

Do not expect much from `noundef` and `nuw` alone: the project removed them from its test loops, and all still used SIMD ([codegen.md, 3c](https://github.com/gkio/amy-lang/blob/33f854510890074d7141de57ee866c78937a1ea3/docs/research/codegen.md)). **Proof:** copied bytes for functions that return a struct, allocations for local boxes, and the number of items in a vector in the optimized IR. For the loops, time them on a quiet Mac as well, since a wider vector is not always a faster one.

#### 7. A loop over `split` without the array

`for (const line of text.split("\n"))` is how nearly everyone reads a text. It makes an array of 24 bytes for each part, and a copy of each part above 23 bytes. A file of 15.9 MB with 400,000 lines needed 44.5 MB with `split`, and 17.1 MB with `indexOf` and positions ([audit, C1](../research_notes/Ultra%20efficient%20Amy%20by%20default/amy_today.md)). Amy already joins `map` and `filter` into one loop. `split` can become a third maker there: its parts borrow from the text, and a part that is kept is copied at that place. If the loop changes the text, leave it as it is. Go needed a second function, `SplitSeq`, and a tool that rewrites programs ([iter.go](https://github.com/golang/go/blob/master/src/strings/iter.go)); it gives no number. `const parts = line.split(",")` with one field used is the next case: 2 allocations for each line today. **Proof:** no allocations for the loop at any size, and row 50 falls from 4,002 to about 2.

#### 8. Lend a text to `T | null`, to a union, and out of an arrow function

Passing `p.name` to a parameter `string | null` copies it, 1,000 times for 1,000 calls. So do `[p.name, p.age]`, `people.map(p => p.name).join(", ")` and `const nameOf = (p) => p.name` ([audit, B1](../research_notes/Ultra%20efficient%20Amy%20by%20default/amy_today.md)). The new value owns its text, so it needs one of its own. #199 covers none of these. Start after #199 is merged, with its rule: the borrow is chosen at the call, and if something is in the way, the copy comes back. The simplest first part is an optional parameter that is only read. **Proof:** no copies in rows 32 and 33, in row 40 (a function whose result is `string | null`), and in the line with a parameter `string | null`.

#### 9. Say which copy stays in a loop

The first eight steps remove copies without a word. Some will stay, and "no hidden costs" is a principle of the project ([#65](https://github.com/gkio/amy-lang/issues/65)). The checker already knows the place, the reason, what is to blame, and whether a borrow is possible (`Why` in `amy_checker`), but only the profiler reads it. `amy build` prints nothing, and `--collect waste` names 11 of the 21 hidden copies and 1 of the 7 lines that grow with the square ([audit, B1](../research_notes/Ultra%20efficient%20Amy%20by%20default/amy_today.md)).

Fix `--collect waste` first ([#212](https://github.com/gkio/amy-lang/issues/212)): it says "no line … worth a change" if the original of a copy is a literal or a part of another text. (The audit blamed methods that return a field. A second check on `33f8545` showed that it does not matter who makes the copy.) Then let `amy build` name a copy only if it is in a loop and nothing bounds its length. A message for each copy would be noise. Be honest about the evidence: no study was found that shows that such messages make programs better, and in one controlled test a profile given once did not help, while updated profiles in a loop made code 1.20 times faster ([paper, 2026](https://arxiv.org/pdf/2612.06881)). That is why this step comes after the defaults. **Proof:** all hidden copies that are left in the audit are named, and none of the 37 good programs gets a message.

#### 10. A box for one member that is much larger

Each item of a `(Ping | User)[]` is as large as a `User`. 100,000 small messages took 21.2 MB, and 2.0 MB as `Ping[]` ([audit, B3](../research_notes/Ultra%20efficient%20Amy%20by%20default/amy_today.md)). A million took 191 MB instead of at most 10 ([performance.md](https://github.com/gkio/amy-lang/blob/33f854510890074d7141de57ee866c78937a1ea3/docs/performance.md), item 15). If the compiler puts only the large member into a box, a message takes 16 bytes. That is at most about 20 MB for a million (calculated). Boxes for types that contain themselves exist already. rustc did this by hand for some of its types: up to 7 % less peak memory for one, 5.1 % for another, and nothing for many others ([Nethercote, 2022](https://nnethercote.github.io/2022/10/27/how-to-speed-up-the-rust-compiler-in-october-2022.html)).

It loses if most items are the large member: one allocation and one more step each. So the limit has to be high. The notes propose two, both guesses: save at least 64 bytes and three quarters of the size, or be more than four times as large as the second largest. Count first how often such unions occur in `apps/`. A cheaper relative is the tag: `i64 | string` takes 32 bytes, although the last byte of a text could hold it, which makes 24 (calculated). **Proof:** `__size<T>()` and `peak_live_bytes` for mostly small, mixed and mostly large items.

#### 11. Start with Amy's own machine code, `-O3` behind it

After an edit, `amy run` waits for `clang`: 0.4 s for `jsonfmt`, 0.8 s for `calls`. Amy's own generator compiles both in 0.04 to 0.1 s for `amy test` ([performance.md](https://github.com/gkio/amy-lang/blob/33f854510890074d7141de57ee866c78937a1ea3/docs/performance.md), item 13). No tuning closes that gap, since `clang` needs about 13 ms for an empty module, and Bun starts such a small program in 14 ms ([codegen.md](https://github.com/gkio/amy-lang/blob/33f854510890074d7141de57ee866c78937a1ea3/docs/research/codegen.md); [#151](https://github.com/gkio/amy-lang/issues/151)). This is the architecture, as `CLAUDE.md` puts it.

The idea is known as tiering: run code that was made fast, and build the fast code behind it. The Umbra database compiles 108 times faster than with LLVM's `-O3` this way, and its first code is only 1.2 times slower ([Kersten et al.](https://db.in.tum.de/~kersten/Tidy%20Tuples%20and%20Flying%20Start%20Fast%20Compilation%20and%20Fast%20Execution%20of%20Relational%20Queries%20in%20Umbra.pdf)). Amy's code can be up to 55 times slower. That is the risk, and it is larger than in any project that shipped this. So go in this order: merge #188, which teaches `amy_native` what C needs. Then use it for the first run after an edit and take the `-O3` program at the next start. Then keep the `-O3` objects of units that did not change. `amy build`, `amy profile` and benchmarks must never use the quick code. **Proof:** no `clang` process starts before the first output, and an edit of one constant changes one of the eight units.

#### 12. Room for maps at once, and a fuller index

A `Map<i64, i64>` with 1,000 keys grew 10 times and asked for 49,056 bytes, of which 24,512 were in use at the peak. Arrays already get their room before a counted loop, maps do not ([audit, B2](../research_notes/Ultra%20efficient%20Amy%20by%20default/amy_today.md)). `Map.withRoom(n)` and the same rule for loops would fix that. The index has at least two places for each entry. With at most three quarters full, a map with 10 million entries would need about 222 instead of 286 MB (calculated in the [notes on the runtime](../research_notes/Ultra%20efficient%20Amy%20by%20default/runtime_and_library.md)). This is not a Swiss table: the layout stays, only the limit moves. The price is a longer search for keys that are missing, where Amy is already behind Rust for a million numbers ([#69](https://github.com/gkio/amy-lang/issues/69)). So only do it for large maps, after #179 and #187, and drop it if misses get slower. **Proof:** allocations for 1,000 keys 10 → 2 or fewer, bytes for each entry at the peak, and steps for each lookup.

#### 13. A profile for the compiler's own build

PGO means: run the program once, note which branches it takes, and build it again with that. Ruff became 8.3 % faster on macOS and 14.0 % on Linux, with one codegen unit and link-time optimization already on ([ruff#27572](https://github.com/astral-sh/ruff/pull/27572), [ruff#27570](https://github.com/astral-sh/ruff/pull/27570)). The compiler of Amy has the same settings, so this is its largest step without a change of code. But I found no published binary of the compiler: the releases on GitHub are those of AmyBrew, and the README builds the compiler with `cargo build --release`. **So it brings nothing until Amy ships a binary.** Then it belongs into that workflow. For Amy programs it exists already: `amy record` and `amy build --recorded`.

#### Smaller ones, each on its own

All are measured on Amy. A text of 32 MB that is printed takes 65.2 instead of 33.2 MB, since `print` makes a line of its own first ([audit, B3](../research_notes/Ultra%20efficient%20Amy%20by%20default/amy_today.md)). JSON fields in another order than in the struct cost 1.3 times with 10 fields and 9 times with 200. Floats below 0.01 with 17 digits take 41 instead of 12 ns. Freeing at the end is 14 to 57 % on top for programs that only build data ([performance.md](https://github.com/gkio/amy-lang/blob/33f854510890074d7141de57ee866c78937a1ea3/docs/performance.md), open items). A source line with 1,024 index checks and one `é` in it still costs the compiler 16,573 instead of 452 M instructions, so `wide_excerpt` needs what #144 gave to plain lines ([audit, A4](../research_notes/Ultra%20efficient%20Amy%20by%20default/amy_today.md)). Equal functions are 32 % of all functions in AmyBrew, but merging them before `clang` saved only 0, 2 and 11 % of its instructions for the three programs. Do that after step 4, in the checker, where a function that is made once is also checked once ([audit, A6](../research_notes/Ultra%20efficient%20Amy%20by%20default/amy_today.md)).

## Guide 1, Rust: smaller types, fewer allocations, and the right counter

Each technique says why it works, what it gained and for whom, when it does not pay, and whether Amy has it. The complete functions in this part were compiled and tested on the public Rust playground for the notes. Nothing in it was benchmarked ([notes on Rust](../research_notes/Ultra%20efficient%20Amy%20by%20default/rust_performance_craft.md)). For this report it was compiled once more, with Rust 1.100.1 and without warnings.

### 1.1 Choose the counter before you change anything

Instructions repeat from run to run, so they are right for "less work". They mislead for layout. rustc made its `Expr` 8 bytes smaller: instructions went **up** by 0.4 %, and cycles went down by 1.6 % on the main benchmarks and 7.1 % on the secondary ones, since less memory was read ([rust#158720](https://github.com/rust-lang/rust/pull/158720)).

| Change | Judge it by |
| --- | --- |
| less work, fewer calls | instructions |
| allocations and copies removed | allocations, copied bytes, peak of live bytes |
| size of types, columns, ids | cache misses and cycles |
| another allocator, huge pages | time, page faults, resident memory |
| inlining, PGO | cycles, misses of the instruction cache, time |
| threads | elapsed time and processor time together |

**Amy:** `amy profile` counts allocations, copied bytes and live bytes. For the size of types, `benchmarks/instructions.py` estimates cycles from instructions and cache misses ([performance.md](https://github.com/gkio/amy-lang/blob/33f854510890074d7141de57ee866c78937a1ea3/docs/performance.md)).

### 1.2 Ids into flat arrays instead of boxes

A `Box` is 8 bytes, a separate allocation, and usually a cache miss. A number of 4 bytes into one `Vec` is half as large, neighbours share a cache line, and everything is freed with one call. Ids are also easier for the borrow checker than references. This is the typed index vector from the notes. It has no `unsafe`, and it passed Miri, the tool that finds undefined behaviour.

```rust
use std::iter::repeat_with;
use std::marker::PhantomData;
use std::num::NonZeroU32;
use std::ops::{Index, IndexMut};

/// Which `T`. It is the index plus one, so that `Option<Id<T>>` has 4 bytes too.
pub struct Id<T>(NonZeroU32, PhantomData<fn() -> T>);

impl<T> Id<T> {
    #[inline]
    pub fn new(index: usize) -> Id<T> {
        let next = u32::try_from(index + 1).expect("more than 4 billion of one kind");
        Id(NonZeroU32::new(next).expect("one more than an index is not 0"), PhantomData)
    }

    #[inline]
    pub fn index(self) -> usize {
        self.0.get() as usize - 1
    }
}

// By hand, since derived ones would ask the same of `T`.
impl<T> Clone for Id<T> {
    fn clone(&self) -> Id<T> {
        *self
    }
}
impl<T> Copy for Id<T> {}
impl<T> PartialEq for Id<T> {
    fn eq(&self, other: &Id<T>) -> bool {
        self.0 == other.0
    }
}
impl<T> Eq for Id<T> {}

/// A value for each `K`, found by the number of the `K` and not by a hash.
pub struct Column<K, V> {
    values: Vec<V>,
    marker: PhantomData<fn(Id<K>)>,
}

impl<K, V> Column<K, V> {
    pub fn new() -> Column<K, V> {
        Column { values: Vec::new(), marker: PhantomData }
    }

    pub fn with_capacity(count: usize) -> Column<K, V> {
        Column { values: Vec::with_capacity(count), marker: PhantomData }
    }

    pub fn push(&mut self, value: V) -> Id<K> {
        let id = Id::new(self.values.len());
        self.values.push(value);
        id
    }

    pub fn get(&self, id: Id<K>) -> Option<&V> {
        self.values.get(id.index())
    }

    /// Makes room up to `id`, for a column that is filled in any order.
    pub fn set(&mut self, id: Id<K>, value: V)
    where
        V: Default,
    {
        if id.index() >= self.values.len() {
            self.values.resize_with(id.index() + 1, V::default);
        }
        self.values[id.index()] = value;
    }

    pub fn iter(&self) -> impl ExactSizeIterator<Item = (Id<K>, &V)> {
        self.values.iter().enumerate().map(|(index, value)| (Id::new(index), value))
    }
}

impl<K, V: Default> Column<K, V> {
    pub fn filled(count: usize) -> Column<K, V> {
        Column { values: repeat_with(V::default).take(count).collect(), marker: PhantomData }
    }
}

impl<K, V> Index<Id<K>> for Column<K, V> {
    type Output = V;
    #[inline]
    fn index(&self, id: Id<K>) -> &V {
        &self.values[id.index()]
    }
}

impl<K, V> IndexMut<Id<K>> for Column<K, V> {
    #[inline]
    fn index_mut(&mut self, id: Id<K>) -> &mut V {
        &mut self.values[id.index()]
    }
}
```

`Option<Id<T>>` takes 4 bytes too, since 0 is never used. A `Column<Expr, X>` is also the cheapest replacement for a hash map whose key is a node: rustc saved 1.20 % of wall time on average by keying queries with a dense id instead of a hash ([rust#119977](https://github.com/rust-lang/rust/pull/119977)).

**Gain, measured elsewhere.** Zig's change of tokens and tree to flat arrays: 22 % less wall time and 15 % fewer cache misses, on a laptop ([Zig 0.8.0](https://ziglang.org/download/0.8.0/release-notes.html)). Ruff's flat syntax tree: 7.1 % less processor time in 15 benchmarks, by its author, not merged ([ruff#29817](https://github.com/astral-sh/ruff/pull/29817)).

**Does not pay** if nearly every visit reads all fields: then two columns are two misses instead of one. The project measured that itself: for 81,182 syntax nodes of 12 bytes, reading a whole node took 1.07 ns as rows and 1.27 as columns, and appending 0.39 against 2.75 ([#68](https://github.com/gkio/amy-lang/issues/68)). Splitting pays for wide items of which one field is read. A wrong id gives a wrong value and no error.

**Amy:** the syntax tree has it (`pool.rs`, 24 bytes for an `Expr`). The typed tree behind it does not: `E` has 80 bytes, and children are boxes and vectors. Those boxes are 16.6 % of the allocations for AmyBuild ([audit, A1 and A5](../research_notes/Ultra%20efficient%20Amy%20by%20default/amy_today.md)). The `i128` in `K::Int` alone costs 8 bytes and an alignment of 16. Large numbers in a table, as the lexer does it, would fix that first and cheaply (conclusion).

### 1.3 An arena, if many small values die together

An arena hands out memory by moving one pointer and frees all of it at once. This one moves downwards, so that rounding to the alignment is one `and`. It needs Rust 1.100 for the stable `Allocator`. It passed Miri with both models of borrowing.

```rust
use std::alloc::{AllocError, Allocator, Layout, alloc, dealloc, handle_alloc_error};
use std::cell::{Cell, RefCell};
use std::ptr::{NonNull, null_mut};

/// Memory that is freed all at once. It never drops what is in it.
pub struct Arena {
    /// The free part of the newest chunk. It is used from its end down.
    start: Cell<*mut u8>,
    end: Cell<*mut u8>,
    chunks: RefCell<Vec<(NonNull<u8>, Layout)>>,
}

// SAFETY: an arena can only move while nobody borrows from it, and it never touches its values again.
// It is not `Sync`: two threads would cut the same piece.
unsafe impl Send for Arena {}

impl Arena {
    pub const fn new() -> Arena {
        Arena { start: Cell::new(null_mut()), end: Cell::new(null_mut()), chunks: RefCell::new(Vec::new()) }
    }

    #[inline(always)]
    fn take(&self, layout: Layout) -> NonNull<u8> {
        if layout.size() == 0 {
            return layout.dangling_ptr();
        }
        let (start, end) = (self.start.get(), self.end.get());
        // A layout has at most `isize::MAX` bytes including its padding, and so has a chunk. So the
        // difference below cannot overflow, and its sign says whether there is room.
        let at = end.addr().wrapping_sub(layout.size()) & !(layout.align() - 1);
        if (at.wrapping_sub(start.addr()) as isize) < 0 {
            return self.take_from_new_chunk(layout);
        }
        let at = end.with_addr(at);
        self.end.set(at);
        // SAFETY: it is not below the start of a chunk, which is not null.
        unsafe { NonNull::new_unchecked(at) }
    }

    #[cold]
    #[inline(never)]
    fn take_from_new_chunk(&self, layout: Layout) -> NonNull<u8> {
        let mut chunks = self.chunks.borrow_mut();
        let size = (4096 << chunks.len().min(6)).max(layout.size());
        let Ok(whole) = Layout::from_size_align(size, layout.align().max(16)) else { handle_alloc_error(layout) };
        // SAFETY: the size is not 0.
        let Some(start) = NonNull::new(unsafe { alloc(whole) }) else { handle_alloc_error(whole) };
        chunks.push((start, whole));
        drop(chunks);
        self.start.set(start.as_ptr());
        // SAFETY: this is the end of what was just allocated.
        self.end.set(unsafe { start.as_ptr().add(size) });
        self.take(layout)
    }

    #[inline(always)]
    #[allow(clippy::mut_from_ref)] // Each call gives out other memory.
    pub fn alloc<T>(&self, value: T) -> &mut T {
        const { assert!(!std::mem::needs_drop::<T>(), "an arena never drops what is in it") };
        let at = self.take(Layout::new::<T>()).cast::<T>();
        // SAFETY: there is room for a `T`, aligned for it, and nobody else has it until `reset` or `drop`,
        // which both need the arena for themselves.
        unsafe {
            at.write(value);
            &mut *at.as_ptr()
        }
    }

    #[allow(clippy::mut_from_ref)]
    pub fn copy<T: Copy>(&self, values: &[T]) -> &mut [T] {
        let at = self.take(Layout::for_value(values)).cast::<T>();
        // SAFETY: as above, and new memory cannot overlap `values`.
        unsafe {
            at.copy_from_nonoverlapping(NonNull::from(values).cast(), values.len());
            std::slice::from_raw_parts_mut(at.as_ptr(), values.len())
        }
    }

    pub fn copy_str(&self, text: &str) -> &str {
        // SAFETY: these are the bytes of a `str`.
        unsafe { std::str::from_utf8_unchecked(self.copy(text.as_bytes())) }
    }

    /// Forgets everything, but keeps the newest chunk to use it again.
    pub fn reset(&mut self) {
        let chunks = self.chunks.get_mut();
        let Some(newest) = chunks.pop() else { return };
        chunks.drain(..).for_each(free);
        self.start.set(newest.0.as_ptr());
        // SAFETY: this is the end of the chunk.
        self.end.set(unsafe { newest.0.as_ptr().add(newest.1.size()) });
        chunks.push(newest);
    }
}

fn free((start, whole): (NonNull<u8>, Layout)) {
    // SAFETY: each chunk was allocated with this layout, and is in the list once.
    unsafe { dealloc(start.as_ptr(), whole) }
}

impl Drop for Arena {
    fn drop(&mut self) {
        self.chunks.get_mut().drain(..).for_each(free);
    }
}

// Only for `&Arena`: while somebody has one, nobody can call `reset` or drop the arena.
// SAFETY: blocks do not overlap and stay valid for as long as the reference. Nothing here unwinds:
// without memory, `handle_alloc_error` ends the process.
unsafe impl Allocator for &Arena {
    fn allocate(&self, layout: Layout) -> Result<NonNull<[u8]>, AllocError> {
        Ok(NonNull::slice_from_raw_parts(self.take(layout), layout.size()))
    }

    unsafe fn deallocate(&self, _: NonNull<u8>, _: Layout) {}
}
```

Four details carry its safety. Chunks are raw pointers, since a `Box<[u8]>` that is touched again takes back every reference that was handed out. `with_addr` keeps the link between a pointer and its memory, which a cast from a number would lose. `alloc` refuses types that need a `drop`, or a `String` in it would leak silently. And the allocator is `&Arena`, so nobody can call `reset` while a `Vec` still uses the memory.

**Gain, measured elsewhere.** oxc says its tree in an arena made it about 20 % faster ([oxc](https://oxc.rs/docs/learn/performance.html)). But when allocation itself became twice as fast later, the parser gained only 0.3 to 0.5 % ([oxc#21483](https://github.com/oxc-project/oxc/pull/21483)).

**Does not pay** if the allocator below is already a moving pointer with a free list for each thread, which is what Amy's own heap is. It does not pay for vectors that grow, as each growth leaves the old block behind. And memory that is never reused is not the fastest: in the linker mold, such an allocator took 1.00 s where mimalloc took 0.89 s ([mold, 5.3](https://arxiv.org/html/2608.23228v1)).

**Amy:** has none, and ids in pools are the better first choice for the typed tree, since an arena puts a lifetime on every type that points into it. A sensible place would be the data of one function while it is checked. Compare it with `heap::start()` before you decide.

### 1.4 Do not make the value

Many gains in rustc come from values that are not made at all. One was needed only for a debug message (up to 3 %, [rust#147293](https://github.com/rust-lang/rust/pull/147293)). One was a list of expected tokens that is read only after an error (up to 2.5 %, [rust#133793](https://github.com/rust-lang/rust/pull/133793)). One was a vector that a function returned instead of filling the one of its caller (up to 2 %, [rust#160473](https://github.com/rust-lang/rust/pull/160473)). These are best cases, measured by rustc's own benchmarks.

```rust
// A fragment, not compiled: the vector keeps its room between two rounds.
let mut found = Vec::new();
for item in items {
    found.clear();
    collect(item, &mut found);
    out.extend_from_slice(&found);
}
```

A number goes into a text without an allocation and without a call through `dyn Write` (Rust 1.98 or later):

```rust
use std::fmt::NumBuffer;

pub fn number(out: &mut String, n: u64) {
    out.push_str(n.format_into(&mut NumBuffer::new()));
}
```

**Does not pay** in code that runs only for an error: `format!` there costs no time. A buffer that is kept can also keep far too much room. Give back what is kept for long with `shrink_to_fit`.

**Amy:** has the way without a call already (`push_number`), but wraps its result into a new `String` for each `%v123`. That is step 5 of the plan. A `Vec` of 80-byte items also starts with room for four, 320 bytes, while most calls have one or two arguments.

### 1.5 Ask a map once, or not at all

First replace maps by columns, where the key is a dense number. Then avoid the second lookup: `entry` instead of `get` and `insert`. Then give the table its size at the start. The hash function comes last. When rustc changed it, instructions fell by 0.1 % on average ([rust#131949](https://github.com/rust-lang/rust/pull/131949)). Rewriting its table of names so that each name is hashed once gave 0.5 % ([rust#157252](https://github.com/rust-lang/rust/pull/157252)).

For membership of dense numbers, one bit each is enough, and 64 of them are joined or compared at once. Measured on Amy: rows of `u64` instead of bytes took an AmyBuild build with 8,000 `import()`s from 1,856 to 977 ms, and from 195 to 84 MiB ([performance.md](https://github.com/gkio/amy-lang/blob/33f854510890074d7141de57ee866c78937a1ea3/docs/performance.md)).

**Does not pay:** a bit set for a few large numbers, where a sorted `Vec<u32>` is smaller. A fast hash for keys that an attacker can choose.

**Amy:** has the fast hasher. The slow standard one is left in three places, one of which hashes the whole IR for the cache ([audit, A1](../research_notes/Ultra%20efficient%20Amy%20by%20default/amy_today.md)). Facts about conditions are lists that are compared all with all, and in AmyBuild they are 56 % of the copied bytes: one set of bits for the excluded cases of each place would do ([audit, A5](../research_notes/Ultra%20efficient%20Amy%20by%20default/amy_today.md)).

### 1.6 Blocks of a fixed size, so that no check is left

The compiler removes a check if the type says the length. Then it can also use SIMD, which handles 16 or more bytes with one instruction. No `unsafe` is needed:

```rust
pub fn newlines(text: &[u8]) -> usize {
    let (blocks, rest) = text.as_chunks::<64>();
    let count = |bytes: &[u8]| bytes.iter().map(|b| (*b == b'\n') as u8).sum::<u8>() as usize;
    blocks.iter().map(|block| count(block)).sum::<usize>() + count(rest)
}
```

**Gain:** index checks alone hardly matter. Readyset removed all of them and found the cost "negligible" ([Readyset, 2022](https://readyset.io/blog/bounds-checks)). They matter where one stops a loop from using SIMD. `include_str!` in rustc got "big wins" from such a loop ([Nethercote, December 2026](https://nnethercote.github.io/2026/12/22/how-to-speed-up-the-rust-compiler-in-december-2026.html)).

**Does not pay:** `get_unchecked` everywhere. At Readyset it was not faster, 33.3 instead of 28.6 ms. Each use is a proof that every later change has to keep.

**Amy:** not audited for the lexer. Reading, lexing and parsing together are 26.6 of 1,124 ms for AmyBrew ([audit, A3](../research_notes/Ultra%20efficient%20Amy%20by%20default/amy_today.md)), so the lexer is not the place to start.

### 1.7 The allocator and large pages

A general allocator that keeps a list of free blocks for each thread has the right shape. Replacing the one of the system gave 8 to 12 % of wall time in comparable tools: jemalloc in ty on Apple silicon 7.8 % ([ruff#31013](https://github.com/astral-sh/ruff/pull/31013)), mimalloc there 12 % at 1.4 % more memory ([ruff#30963](https://github.com/astral-sh/ruff/pull/30963)). Both are closed changes, measured by their authors. On Linux, pages of 2 MiB are the next step. In an experiment for rustc, the best allocator took 12.5 % less time and 18 % more memory than jemalloc, and large pages alone made 69 to 81 % of such gains ([rust#168069](https://github.com/rust-lang/rust/pull/168069), marked "do not merge").

**Does not pay:** large pages for short runs, since the system clears 2 MiB for the first byte. In ty the same change gave 10.4 % on one computer and 0.9 to 1.8 % on two others ([ruff#30945](https://github.com/astral-sh/ruff/pull/30945)). macOS has no such advice to give to the system.

**Amy:** has such an allocator for its own compiler, and uses it only in `amy test`.

### 1.8 Build settings, and a profile

One codegen unit, link-time optimization and `panic = "abort"` belong into the release profile. Amy has all three. What is left is PGO:

```sh
# A sketch from the notes, not run. `llvm-profdata` comes with rustup's `llvm-tools`.
RUSTFLAGS="-Cprofile-generate=/tmp/pgo" cargo build --release --target aarch64-apple-darwin
# run the training programs with target/aarch64-apple-darwin/release/<tool>, then:
llvm-profdata merge -o /tmp/merged.profdata /tmp/pgo
RUSTFLAGS="-Cprofile-use=/tmp/merged.profdata" cargo build --release --target aarch64-apple-darwin
```

A compiler has a flat profile and many branches, so it gains more than a program with one hot loop. Train with what users do, also with programs that have mistakes. Measure with others than those. A tool that ends with `_exit` writes no profile, so the training needs a normal end.

**Gain:** 5 to 14 % in Ruff and Biome, see step 13 of the plan. **Does not pay** for what was not trained: Biome saw such workloads get slower ([biome#13837](https://github.com/biomejs/biome/pull/13837), open). The build of Ruff takes twice as long since then. BOLT on top gave 1.24 % or less in Ruff and was not taken ([ruff#27588](https://github.com/astral-sh/ruff/pull/27588)), and it does not support macOS.

### 1.9 Threads: one counter, and results in order

For independent work, one shared counter is enough. Each thread takes the next item and keeps its results to itself, so no two threads write to one cache line. The sort at the end makes the output independent of who was first, which a compiler needs.

```rust
pub fn fan_out<T: Sync, R: Send>(items: &[T], work: impl Fn(&T) -> R + Sync) -> Vec<(usize, R)> {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let next = AtomicUsize::new(0);
    let count = std::thread::available_parallelism().map_or(1, |n| n.get()).min(items.len());
    let run = || {
        let mut own = Vec::new();
        while let at = next.fetch_add(1, Ordering::Relaxed) && let Some(item) = items.get(at) {
            own.push((at, work(item)));
        }
        own
    };
    let mut all = std::thread::scope(|s| {
        let others: Vec<_> = (1..count).map(|_| s.spawn(run)).collect();
        let mut all = run();
        others.into_iter().for_each(|other| all.extend(other.join().unwrap()));
        all
    });
    all.sort_unstable_by_key(|(at, _)| *at);
    all
}
```

**Gain:** more clever ways of handing out work gave ty 1.6 to 1.9 %, and were not taken ([ruff#30985](https://github.com/astral-sh/ruff/pull/30985)). **Does not pay** below some hundred microseconds of work, since starting a thread costs tens of them.

**Amy:** the compiler itself uses one thread. Writing the IR of functions could be split this way, since it reads a finished program. That is 17 to 23 % of Amy's own time, so at most that much can be gained ([audit, A3](../research_notes/Ultra%20efficient%20Amy%20by%20default/amy_today.md)). Checking is far larger and far harder to split. Fewer rounds bring more than threads there.

### 1.10 Files: `read`, not `mmap`

Read a small file into a buffer of its exact size. Mapping it costs two more calls of the system, a fault for each page, and work for the other cores when it goes. ripgrep maps files only if it gets at most ten of them, and never by default on macOS ([source](https://github.com/BurntSushi/ripgrep/blob/master/crates/core/flags/hiargs.rs)). Amy measured the same: `mmap`, larger reads and more threads than processors are "rarely a gain" ([performance.md](https://github.com/gkio/amy-lang/blob/33f854510890074d7141de57ee866c78937a1ea3/docs/performance.md)). io_uring pays for a cold disk with many requests at once, not for a compiler that reads some hundred files.

## Guide 2, compilers: check once, say less to LLVM, and say it better

### 2.1 Check each thing once: separate the signature from the body

Most edits and most late facts concern the inside of one function. If other code can only depend on the signature, a changed body stops there. Zig splits its work into four kinds of units for this: the layout of a type, the type of a declaration, the value of a constant, and the body of a function. Nothing can depend on a body. If a new value equals the old one, work stops at once ([mlugg](https://mlugg.co.uk/posts/incremental-compilation-internals/)).

```rust
// A sketch, not compiled: what a second round needs instead of a new checker.
for fact in new_facts {
    stale.extend(&asked_for[fact]);                    // functions that asked whether this holds
}
while let Some(function) = stale.pop() {
    let before = signature(function);
    check(function);
    if signature(function) != before {
        stale.extend(&callers[function]);              // only now does anybody else have to know
    }
}
```

**Gain, measured elsewhere:** one changed line of the Zig compiler takes 65 ms instead of 14 s ([Zig 0.16.0](https://ziglang.org/download/0.16.0/release-notes.html)). **Does not pay** if keeping the books costs more than the work. In a Zig update of 37 ms, 31 went into finding out that a graph had not changed ([mlugg](https://mlugg.co.uk/posts/incremental-compilation-internals/)). rust-analyzer needed 300 ms after each key only to confirm answers about the standard library, until it gave the library one mark for all ([rust-analyzer](https://rust-analyzer.github.io/blog/2023/07/24/durable-incrementality.html)). So: one mark for all of `std/`, and no general system of queries.

**Amy:** has it between runs, for a program that did not change at all (#92). Between rounds it has nothing, which is step 4 of the plan.

### 2.2 Keep what every pass reads small and flat

| | Token | Node of the tree | Typed form |
| --- | ---: | ---: | ---: |
| Zig | 5 bytes | 13 | 8 and a tag |
| Carbon | not checked | 8 | 16 |
| **Amy** | 20 | 24 | **80, in boxes** |

Sources: [Zig 0.8.0](https://ziglang.org/download/0.8.0/release-notes.html), [Ast.zig](https://codeberg.org/ziglang/zig/src/branch/master/lib/std/zig/Ast.zig), Carbon's [tree.h](https://github.com/carbon-language/carbon-lang/blob/trunk/toolchain/parse/tree.h) and [inst.h](https://github.com/carbon-language/carbon-lang/blob/trunk/toolchain/sem_ir/inst.h), and the [audit, A1](../research_notes/Ultra%20efficient%20Amy%20by%20default/amy_today.md). Zig's token has no end: it reads the token again if somebody asks. Its nodes keep rare fields in a list of extra numbers.

Lexing and parsing reach about 10 million lines a second in Carbon, and checking 0.28 million, worked out from its public runs ([report](https://api.bencher.dev/v0/projects/carbon-lang/reports/01a2ad2a-c186-71f3-98ca-f2b15eefea4a)). **So the design of the checker matters 10 to 40 times more than that of the lexer.** The code for this is the `Column` of 1.2.

**Does not pay:** another round on Amy's tokens. Loading all of AmyBrew takes 26.6 of 1,124 ms. The typed tree is where the bytes are, but it is the largest rewrite in this report. Do steps 4 and 5 first, then count again.

### 2.3 One number for each type, and facts beside it

If each type exists once, comparing two is comparing two numbers. Facts such as "needs a `drop`", "contains itself" and "how large" are worked out once and kept in a column beside it. rustc and Zig do it ([rustc](https://rustc-dev-guide.rust-lang.org/ty.html), [InternPool.zig](https://codeberg.org/ziglang/zig/src/branch/master/src/InternPool.zig)). Nobody publishes what it saves alone.

**Does not pay** with one lock for all threads: a shared table of texts cost oxc about 30 % of parallel parsing ([oxc](https://oxc.rs/docs/learn/performance.html)). And numbers that depend on which thread was first must never reach the output.

**Amy:** has it, with waste. Each type is stored twice, as a value and as the key of the map, and each unknown type during inference takes an entry of its own. In AmyBrew that is 45 MB for the second copy and 60 MB of growth, over all six rounds ([audit, A5](../research_notes/Ultra%20efficient%20Amy%20by%20default/amy_today.md)). A table of numbers that looks into the one list, as rustc's table of names does since 2026, would remove the second copy.

### 2.4 Names inside of the IR are numbers, too

A value such as `%v123` is a kind and a number. As an own `String`, each one is an allocation, a copy and a free.

```rust
// A sketch, not compiled: 8 bytes, can be copied, and is written straight into the text of the function.
#[derive(Clone, Copy)]
enum Value {
    Local(u32),      // %v123
    Slot(u32),       // %s7
    Constant(u32),   // an index into a table of constants
}
```

**Gain:** measured on Amy is only the loss: 1.04 million of 9.85 million allocations for AmyBrew. The gain in time is unknown. **Does not pay** for names that people see, such as those of functions, which are few and have to stay readable. **Amy:** does not have it (step 5).

### 2.5 Give LLVM less to read

LLVM's time grows with the size of the IR: 16.5 µs for a line at `-O3` ([codegen.md](https://github.com/gkio/amy-lang/blob/33f854510890074d7141de57ee866c78937a1ea3/docs/research/codegen.md), measured on Amy's kind of IR). A variable that gets its value once needs no memory:

```llvm
; Today: a slot, one write, and a read for each use.       ; Enough:
%s1 = alloca i64                                           ; %v1 = call i64 @f()
%v1 = call i64 @f()                                        ; %v3 = add i64 %v1, 1
store i64 %v1, ptr %s1
%v2 = load i64, ptr %s1
%v3 = add i64 %v2, 1
```

(A sketch to show the difference, not the output of `amy ir`.) In AmyBuild 34,421 of 45,662 loads of a slot read one that is written only once, and in AmyBrew 72,233 of 111,887. That is 10 and 7 % of the lines, without the `alloca` and the `store` ([audit, A6](../research_notes/Ultra%20efficient%20Amy%20by%20default/amy_today.md)).

**Gain, measured elsewhere:** inlining small functions before LLVM made rustc up to 10 % faster, and 8.8 % when it builds itself ([Nethercote, 2022](https://nnethercote.github.io/2022/07/20/how-to-speed-up-the-rust-compiler-in-july-2022.html)). Mojo removes variables and dead code before LLVM for the same reason ([Modular, 2024](https://llvm.org/devmtg/2024-10/slides/techtalk/Weiwei-What-We-Learned-Building-Mojo-OptimizationPipeline.pdf)). **Unknown:** what fewer slots save here. LLVM removes them in its first pass, so the gain may be small. The project found that two other ways to make LLVM's work smaller, P2 and P5, would not pay ([#170](https://github.com/gkio/amy-lang/issues/170)).

**Equal functions once.** In AmyBrew 2,203 of 6,794 functions are equal to another one but for names, for example 68 equal copies of each part of `sort`, since each arrow function is a type of its own ([audit, A6](../research_notes/Ultra%20efficient%20Amy%20by%20default/amy_today.md)). Merging them in front of `clang` saved 11 % of its instructions there and nothing for small programs. rustc removed its own way of sharing generic functions at the end of 2024 ([rust#133883](https://github.com/rust-lang/rust/pull/133883)). The better place is the checker: an arrow function that captures nothing can be known by its body and its types (conclusion).

### 2.6 Say what the language knows

A language with one owner knows more than C: a borrowed value has no second name, it is not freed during the call, and the room for a result can be written. LLVM needs to be told. This is what the first line of a function could look like. Apple's clang 21 and LLVM 23 both read it ([notes on LLVM](../research_notes/Ultra%20efficient%20Amy%20by%20default/llvm_ir_quality.md)).

```llvm
define internal void @f(ptr noalias nocapture nofree noundef writable align 8 dereferenceable(48) %ret,
                        ptr noalias readonly nocapture nofree noundef align 8 dereferenceable(24) %p) nounwind
```

| Word | What it promises | Amy |
| --- | --- | --- |
| `noalias` | nothing else reaches what changes here | yes |
| `readonly`, `dereferenceable`, `align` | not written, can be read early, starts at a multiple | yes, but no `align` for an address with a length |
| `writable` (LLVM 18 and later) | the room may be written before the function does | **no**, removes a copy in the check |
| `nofree` | not freed during the call | **no**, needed again since LLVM 23 |
| `noundef` | no undefined bit in it | no, small. Not on the value of a result that failed |
| `!prof` weights, `cold` | this way is rare | yes |

**Gain, measured elsewhere:** averages are small, single loops are not. rustc without `noalias`, `readonly` and `dereferenceable`: 0.3 % fewer instructions on average, and one ray tracer 15 % slower ([rust#137707](https://github.com/rust-lang/rust/pull/137707)). A study that switched off 18 such promises one by one found small averages too, and single programs that lost up to 13 % ([Popescu and Lopes, 2025](https://web.ist.utl.pt/nuno.lopes/pubs/ub-pldi25.pdf)).

**Does not pay, and is dangerous:** a promise that is not always true. Then LLVM may make wrong code without a word. An unknown word is an error in an older clang, so ask for the version first: `writable` from 18, `range(…)` on parameters from 19. In a loop that reads the length of an array again, `dereferenceable` without `align` did nothing at all in the project's own test, 0.586 instead of 0.064 ns ([codegen.md, 3c](https://github.com/gkio/amy-lang/blob/33f854510890074d7141de57ee866c78937a1ea3/docs/research/codegen.md)).

### 2.7 Leave no jump and no doubt inside of a loop

SIMD needs a loop without an early end, and reads that cannot fail. So check the range once before the loop, read first, and choose afterwards:

```llvm
; The range 0 <= i < length is proven before the loop.
%b  = load i8, ptr %on.i, align 1, !range !8, !noundef !0
%c  = icmp ne i8 %b, 0                        ; not `trunc … to i1`
%x  = load double, ptr %xs.i, align 8         ; read whether it is needed or not
%y  = select i1 %c, double %x, double -0.0    ; -0.0 changes no sum, 0.0 would change -0.0
%s2 = fadd reassoc double %s, %y              ; `reassoc` only if the program allowed another order
```

**Gain:** measured on Amy by hand, 7.5 to 0.5 cycles for an item (step 6). A search loop gained 2.8 times in the project's test, if it runs to the length itself and LLVM is told that all of it can be read ([codegen.md](https://github.com/gkio/amy-lang/blob/33f854510890074d7141de57ee866c78937a1ea3/docs/research/codegen.md)). **Does not pay** if the condition is nearly always false and the items are not in the cache: then the early read costs memory for nothing (conclusion). **Amy:** checks ranges before a loop, and joins `map` and `filter`. The early read is missing.

### 2.8 Boxes that LLVM can remove

LLVM drops a pair of "take" and "give back" if it knows that they belong together:

```llvm
define internal noalias ptr @takeBox(i64 %n) nounwind willreturn allockind("alloc,uninitialized") "alloc-family"="box"
define internal void @freeBox(ptr allocptr nocapture %p, i64 %n) nounwind willreturn allockind("free") "alloc-family"="box"
```

**Gain:** in a compile check, a box that is used only in its function vanished, repeated for this report with both compilers. How often Amy programs have one is unknown, and it is probably rare, since only types that contain themselves get a box. **Does not pay, and is wrong,** with `allocsize`, if the program uses the room by which a box was rounded up. Leave it out. In builds for the profiler leave out all of it, or the counts change. **Amy:** does not have it.

### 2.9 Two ways to machine code

`-O3` is right for what runs for long. After an edit, waiting for it is wrong. A generator that goes over the code once or a few times is far faster, and its code can be good.

| Generator | Making code | Its code |
| --- | --- | --- |
| TPDE, reads LLVM IR | 12.2 times faster than `-O0` on x86-64, 19 times on ARM | within 9 % of `-O0` ([paper](https://ar5iv.labs.arxiv.org/html/2505.22610)) |
| Umbra, for queries | 108 times faster than `-O3` | 1.2 times slower than `-O3` ([paper](https://db.in.tum.de/~kersten/Tidy%20Tuples%20and%20Flying%20Start%20Fast%20Compilation%20and%20Fast%20Execution%20of%20Relational%20Queries%20in%20Umbra.pdf)) |
| Cranelift | 1.2 to 1.35 times faster than a tuned `-O0` | as `-O0` ([CGO 2024](https://home.cit.tum.de/~engelke/pubs/2403-cgo.pdf)) |
| **Amy's own** | `jsonfmt` in 0.04 to 0.1 s instead of 0.4 | up to 55 times slower than `-O3` ([performance.md](https://github.com/gkio/amy-lang/blob/33f854510890074d7141de57ee866c78937a1ea3/docs/performance.md)) |

What made one-pass code good in Umbra was keeping values in registers: 32 % of the time of the queries. For Amy the next steps are the same: loop variables in registers across blocks, compare and jump as one, and small functions built in before (conclusion). There is a second lead: TPDE spends about 90 % of its time on *reading* LLVM's binary format ([authors](https://discourse.llvm.org/t/tpde-llvm-10-20x-faster-llvm-o0-back-end/86664)), and `amy_native` reads LLVM IR as text. Measure that share first. If it is large, hand over the data in memory, and write text only for `clang`.

**Does not pay:** taking a foreign generator now. TPDE writes no files for macOS yet, and Cranelift is a large dependency for little gain. **Amy:** has it for `amy test`, and #188 brings it to `amy watch`.

### 2.10 Units, and names that stay where they are

Cutting a module into units uses all processors. An LLVM proposal of 2026 does what Amy's `units.rs` does, with copies of small functions in each unit: 58 to 73 % less time for large files ([RFC](https://discourse.llvm.org/t/rfc-thinlto-multi-thread-parallel-compilation-for-large-modules/90877)). The trap is lost promises about who else can call a function: Mojo's program went from 26.8 to 39.0 s until its split kept them ([Modular, 2025](https://www.llvm.org/devmtg/2025-04/slides/technical_talk/chen_parallelizing.pdf)).

To keep the object of a unit after an edit, its text must not change when something else does. Cranelift hashes a function without its position and without the names of what it calls, and fills those in later ([incremental_cache.rs](https://github.com/bytecodealliance/wasmtime/blob/main/cranelift/codegen/src/incremental_cache.rs)). Swift keeps the hash of the IR in the object file, and does not start LLVM if it is equal ([IRGen.cpp](https://github.com/swiftlang/swift/blob/main/lib/IRGen/IRGen.cpp)). For Amy (conclusion): name functions after their module, their name and their types. Name a text after its content. Number calls inside of each function. Choose the unit by the module, not by size.

**Does not pay:** a cache of results that are quicker to make than to find. The project dropped its cache of compiled tests for that reason ([ARCHITECTURE.md](https://github.com/gkio/amy-lang/blob/33f854510890074d7141de57ee866c78937a1ea3/ARCHITECTURE.md)). **Amy:** has units for `amy run`, #202 asks for `amy build`. Names like `format:448` still move. **Cheapest test:** change one constant in AmyBuild and count how many of the eight texts differ.

### 2.11 Let go of memory early, and keep a count of it

Peak memory comes from keeping all stages alive at once. Zig frees the typed code of a function as soon as its machine code exists, and limits the queue between the two ([mlugg](https://mlugg.co.uk/posts/incremental-compilation-internals/)). In Amy, at the peak for AmyBrew, 45 % of the live bytes are the text of the IR, 79.6 MB of room for 42.8 MB of text ([audit, A4](../research_notes/Ultra%20efficient%20Amy%20by%20default/amy_today.md)). One piece for each function would need no doubling, could go straight to the `clang` of its unit, and would let functions be written side by side. The resident memory would fall by less than those numbers say, since pages at the end of the room are never touched.

**Does not pay:** freeing trees one by one in a process that ends at once. SWC takes 48.8 ms with it and 39.8 without ([benchmark](https://github.com/oxc-project/bench-javascript-parser-written-in-rust)). Never leave it out in the language server.

To keep all this, count the same things on each change, as rustc does with instructions: five programs, and for each the instructions up to the IR, the bytes of IR for each line of source, the peak, and the time from an edit to the first output. Bytes of IR for a line are the cheapest warning, since they never vary. Generate one program in two sizes to see whether the cost grows with the square. The audit found the open cost of a `switch` whose cases meet again in this way: 108, 122 and 211 M instructions for 64, 128 and 256 cases ([audit, A4](../research_notes/Ultra%20efficient%20Amy%20by%20default/amy_today.md)).

## Guide 3, language and runtime: borrow by default, and let the copy be the way out

### 3.1 The rule behind a lean language

Languages without a garbage collector prevent hidden copies in one of three ways, and they differ most in what happens when the proof fails.

| Language | Who decides | If the proof fails |
| --- | --- | --- |
| Rust | the signature | an error |
| Swift | the signature | a silent copy or a count, and an error only where the program asks for it |
| Mojo | the type says whether a copy is cheap | an error for large types |
| Nim, Lean, Koka, Roc | the compiler, from the body | a count, and a silent copy if the value is shared |
| Hylo | the use at the call | the version that changes less |
| **Amy** | the compiler, for texts | a silent copy |

Sources are [Mojo 0.25.6](https://github.com/modular/modular/blob/main/Mojo/docs/site/releases/v0.25.6.md), [Swift SE-0377](https://github.com/swiftlang/swift-evolution/blob/main/proposals/0377-parameter-ownership-modifiers.md), [Nim](https://github.com/nim-lang/Nim/blob/devel/doc/destructors.md), [Lean](https://lean-lang.org/doc/reference/latest/Run-Time-Code/Reference-Counting) and [Hylo](https://docs.hylo-lang.org/language-tour/functions-and-methods). Amy's choice is sound: a copy of a text cannot be told from the text, so a failed proof never refuses a program. It has two duties, though. The proof has to succeed in the ordinary case, and a copy that is left has to be visible. Steps 1, 2 and 8 serve the first, step 9 the second. No language was found that already does all of it: chosen by use, with a copy as the way out, and without counts.

**Does not pay** for values with a `drop` that the user wrote, since there a copy is not the same thing. Amy never copies arrays without being asked, which is right for the same reason.

### 3.2 Choose the version at the call, not in the signature

```ts
struct Lexer { text: string
  source(): string { return this.text } }

if (lexer.source().startsWith("#!")) skip()       // only looks: the version that lends
const kept = lexer.source(); lexer.text = ""      // the text changes meanwhile: the version that copies
```

(From the notes, not run.) In Swift, a function promises the borrow in its declaration, and changing that can break callers ([SE-0507](https://github.com/swiftlang/swift-evolution/blob/main/proposals/0507-borrow-accessors.md)). If the caller chooses, no caller breaks. Only the cost can change when a body changes, which is why step 9 belongs to it.

**Gain, measured on Amy:** 268.5 MB → 65.5 KB copied for 4,096 calls (#199). **Does not pay** for texts of up to 23 bytes, which need no memory anyway, or through an interface, where the function is not known. It costs 0.5 to 1.3 % more instructions in the compiler. **Amy:** in review.

### 3.3 Take the buffer at its last use

This is step 2 of the plan. These lines are cheap in Amy today, and these are not ([audit, B1](../research_notes/Ultra%20efficient%20Amy%20by%20default/amy_today.md)):

```ts
out += x                              // appends in place
out = `${out}${x}`                    // the same
this.out = this.out + x               // the same
xs[i] = xs[i] + "x"                   // the same

out = x + out                         // copies all of it in each round, here and nearly everywhere
out = add(out, x)                     // copies all of it. Until step 2: function add(mut out: string, x: i64)
this.rest = this.rest.slice(at, n)    // copies what is left. A `let` that only gets shorter does not
```

**Does not pay:** ropes, as V8 has them. They make also the prepending cheap, but each read of a text then needs a branch, and the open cases do not need them. For `x + out`, a message is enough.

### 3.4 One lookup

`m.getOrInsert(key, 0) += 1` is one lookup, and Swift and Rust have a word for it too ([Dictionary.swift](https://github.com/swiftlang/swift/blob/main/stdlib/public/core/Dictionary.swift)). The usual line of a TypeScript programmer is two. Step 3 makes them equal. A key made of two values should be a tuple. A template makes a new text for each lookup, a tuple makes nothing:

```ts
seen.has(`${x}:${y}`)      // 1,000 allocations for 1,000 lookups, if the text is longer than 23 bytes
m.get([x, y])              // none
```

**Does not pay** if the key or the new value has an effect, as the order of effects must stay.

### 3.5 Decide while compiling where a value lives

The program itself is the cheapest place, then the stack, then one block of exactly the right size.

```ts
function days(month: i64): i64 { const table = [31, 28, 31, 30]; return table[month] }   // in the program
for (const side of [left, right, top, bottom]) total += side                              // on the stack
for (let i = 0; i < n; i++) xs.push(i)                                                    // one block, asked for once
```

**Gain, measured on Amy:** 62.8 → 0.16 ns for a list of 200 numbers, and 4.71 → 0.99 ns and no allocations for the loop over four ([performance.md](https://github.com/gkio/amy-lang/blob/33f854510890074d7141de57ee866c78937a1ea3/docs/performance.md); [#69](https://github.com/gkio/amy-lang/issues/69)). **Amy:** has all three. What it lacks is the list that grows by a rule nobody can foresee and then stays. Go starts such a list on the stack since 1.25, and since 1.26 it moves it once, with the exact size, when it is returned ([Go blog](https://go.dev/blog/allocation-optimizations)). Go gives no numbers. Count first how much room in kept arrays is empty. If little is, leave it.

**Does not pay:** regions that the compiler works out for whole programs. In MLKit they took between 8 % and more than 3,000 % of the memory of another compiler, and a small change of the program moved values elsewhere ([retrospective](https://elsman.com/pdf/retro.pdf)).

### 3.6 Give no byte to what is not there

| Type | Bytes in Amy | Why |
| --- | ---: | --- |
| `string`, `string \| null` | 24 | up to 23 bytes of text inside, and `null` is a value that no text has |
| `bool \| null`, an enum | 1 | values to spare in the byte |
| `{ a: bool, b: i64, c: bool }` | 16 | fields are sorted by size |
| `i64 \| null` | 16 | each pattern is a number, so there is no value to spare |
| `i64 \| string` | 32 | the tag has a place of its own, 24 would do |
| `Ping \| Text`, 8 and 72 | 80 | the largest member, and a tag |

(Measured on Amy, [audit, B2](../research_notes/Ultra%20efficient%20Amy%20by%20default/amy_today.md).) The first three are as good as in Rust. The last two are step 10. A further idea is `f64 | null` in 8 bytes, with one pattern of "not a number" that computing never makes. JavaScriptCore relies on such patterns ([PureNaN.h](https://github.com/WebKit/WebKit/blob/main/Source/JavaScriptCore/runtime/PureNaN.h)). The gain is half the memory by layout, and nobody measured it. Numbers from files and from C would have to be cleaned.

**Does not pay by itself:** smaller types do not mean a smaller process. JetBrains made object headers smaller: the heap shrank by 6 to 8 %, and the memory of the process changed between −1.3 and +3.2 % ([JetBrains, 2026](https://blog.jetbrains.com/idea/2026/11/where-did-the-saved-bytes-go-compact-object-headers-in-intellij-idea/)). So count resident memory as well.

### 3.7 Join loops, and stop at the first array nobody needs

```ts
const sum = xs.map(x => x * 3).filter(x => x > 10).reduce((a, x) => a + x, 0)   // one loop, no array
```

**Gain, measured on Amy:** 2,003 → 3 allocations for 1,000 rounds, and 142.9 → 42.4 ms, where a loop by hand takes 43.0 ([#69](https://github.com/gkio/amy-lang/issues/69)). Streams in Java 8 build objects at run time instead, and were more than 10 times slower than a loop for one case ([Kiselyov et al.](https://arxiv.org/pdf/1612.06668)). **Does not pay** if a step prints, can fail, or changes what a later one reads: then the order would change. **Amy:** has it for `map`, `filter`, `reduce`, `some` and `join`. `split` is step 7. Another gap is a list of records: `people.map(p => p.name).join(", ")` still copies each name (step 8).

### 3.8 Texts: 24 bytes with 23 inside is the right layout

"German strings" have 16 bytes, with 12 inside and the first 4 bytes of longer ones. They are praised for databases. Their authors name the price: appending is expensive ([CedarDB](https://cedardb.com/blog/german_strings/)). Amy's texts have one owner and grow in place, so this is the case that they give up. **Not worth taking over.** One idea from them is worth a trial: to sort texts, keep the first 8 bytes of each beside its index (conclusion).

### 3.9 The allocator: keep the design, give memory back better

Amy's own pages of 64 KiB for each thread, with lists by size, have the structure of mimalloc. The author of mimalloc ran 28 benchmarks with 12 allocators. They differ much in small tests, and he says that on real programs all modern ones are close ([mimalloc](https://github.com/microsoft/mimalloc/blob/main3/performance.md)). So I would not look for a gain in another design. What is left is large blocks: reserve addresses, so that an array grows where it is and old and new never exist together. On macOS that is #198, measured on Amy: 822 → 44 MB for 40 files, one at a time. On Linux `mremap` does it.

Growing by 1.5 instead of 2 above some size lowers the peak: 7 % for a map, but building it took 14 % longer, measured by the author of `unordered_dense` ([index-design.md](https://github.com/martinus/unordered_dense/blob/main/notes/index-design.md)). **Does not pay** for small arrays. **Amy:** always doubles. Try it from 1 MiB on (conclusion).

At the end of a program, what only gives memory back can be left out. clang does so by default ([Clang.cpp](https://github.com/llvm/llvm-project/blob/main/clang/lib/Driver/ToolChains/Clang.cpp)). On Amy, 14 to 57 % was measured for programs that only build data, and real programs will gain far less, since clang saved about 3 %. Whatever has an effect, such as a file or a `drop` of the user, still has to end properly. Tests need a switch, or leaks stay unseen.

### 3.10 Maps: entries in a row, and a small index

Amy keeps the entries one after another and an index of 4-byte places beside them. That is the best known design for a map that keeps its order: 27 to 39 bytes for an entry at the peak, where hashbrown took 49 to 73, measured on Amy ([#69](https://github.com/gkio/amy-lang/issues/69)). What is left is step 12, and maps with few entries: CPython uses places of 1 or 2 bytes there ([dictobject.c](https://github.com/python/cpython/blob/main/Objects/dictobject.c)), and up to 8 entries need no index at all (conclusion, not tried).

**Does not pay:** Swiss tables. They lose the order or need a second structure, and the project measured no gain that repeats.

### 3.11 Light tasks: work belongs to a thread, and the system is asked rarely

Fast runtimes take stacks from their own list, move them between threads in batches, and give memory back late. Go keeps finished tasks *with* their stacks, and moves 32 at once to a shared list when it has 64 ([proc.go](https://github.com/golang/go/blob/master/src/runtime/proc.go)). What a task starts goes to the thread that it runs on.

**Amy:** did both this week, in its own way (#203, #176). A waiting task takes 14 to 16 µs now. The goal in [#170](https://github.com/gkio/amy-lang/issues/170) is at most twice Go, about 14 µs, so it is nearly there. In memory a waiting task takes 17.5 to 19.5 KB, one page of the system on Apple's processors and little else ([audit, B2](../research_notes/Ultra%20efficient%20Amy%20by%20default/amy_today.md)). Below that, only one design was found for stacks that cannot move: a small stack for what can wait, and one large stack for each thread for everything else, as OCaml does it for C ([arXiv 2104.00250](https://arxiv.org/abs/2104.00250)). That is a large change in the compiler. **It does not pay** before a server needs far more than 10,000 waiting tasks.

A cheaper way for servers (conclusion): end the task between two requests, and keep only the state of the connection. `next` needs 0.3 KB for an idle connection that way, and `answer` 19.7 ([notes on the runtime](../research_notes/Ultra%20efficient%20Amy%20by%20default/runtime_and_library.md)).

### 3.12 Output, files, servers and JSON

**Collect small writes, and do not copy large ones.** Rust's `BufWriter` writes a text that is as large as its buffer from where it lies ([source](https://github.com/rust-lang/rust/blob/1.90.0/library/std/src/io/buffered/bufwriter.rs)). Amy's `print` collects 64 KiB, and also writes a long line directly. But it first makes a line of its own, with the line break. Handing the text and the line break to one `writev` would end that second copy. Amy's server does the same for bodies over 4 KiB since #94.

**Hold no buffer while you wait.** That is what makes idle connections cheap, and #94 did it: 968 → 12 MiB for 1,000 of them. OpenSSL has a setting that saves 34 KB for each idle connection ([OpenSSL](https://docs.openssl.org/master/man3/SSL_CTX_set_mode/)); remember it when TLS comes.

**Read JSON straight into the struct, and guess the next field.** Amy does. If the guess fails, it searches all fields: 9 times slower for 200 of them. Glaze picks a perfect hash while compiling, the cheapest that tells the names apart ([reflect.hpp](https://github.com/stephenberry/glaze/blob/main/include/glaze/core/reflect.hpp)). For small floats, copy the rule of `fast_float`: take zeros at the start out of the count only when there are more than 19 digits ([ascii_number.h](https://github.com/fastfloat/fast_float/blob/main/include/fast_float/ascii_number.h)). **Does not pay:** io_uring as the only way, since Docker blocks it by default ([Docker](https://docs.docker.com/engine/security/seccomp/)).

### 3.13 Keep the checks

Leaving out every index check made Amy's programs at most 5.5 % faster, and most of them not at all ([#69](https://github.com/gkio/amy-lang/issues/69)). Google switched checks on in its C++ library for 0.30 % on average ([Google](https://security.googleblog.com/2024/11/retrofitting-spatial-safety-to-hundreds.html)). Where a check costs much, it stops SIMD in one loop. The cure is a loop in two versions with one check in front, which Amy has.

## Correctness risks: none was reproduced with Amy

These came up while reading about LLVM. They are bugs or changes in other projects that touch something that Amy also uses. **Nobody has seen one of them in an Amy program.** Check them before the next change of the LLVM version, not in a hurry.

| Risk | Where it was seen | Why Amy could meet it | Way around, and the test |
| --- | --- | --- | --- |
| Wrong code for large frames: the loop that touches each page of the stack is put where a register is still in use | x86-64 only, LLVM 17 to at least 23.1.4, frames above about 8 to 10 pages ([rust#165204](https://github.com/rust-lang/rust/issues/165204)) | the code generator writes `"probe-stack"="inline-asm"` for frames over 4,096 bytes. Only arrays of a fixed length make such frames | `-mllvm -enable-shrink-wrap=false`. Test: a function with a fixed array of more than 40 KiB and an early `return`, on x86-64 Linux |
| The start of a function is missing if a local needs a larger alignment | LLVM 23 ([rust#165958](https://github.com/rust-lang/rust/issues/165958)) | the same attribute. Whether Amy ever aligns a local that much was not checked | the same switch |
| Wrong code for a `switch` in a loop (DFA jump threading) | on by default since LLVM 23, bug open ([rust#165528](https://github.com/rust-lang/rust/issues/165528)) | lexers and state machines in Amy are just that. Apple's clang 21 does not switch it on | `-mllvm -enable-dfa-jump-thread=false` |
| Hexadecimal constants for `double` go away | deprecated in LLVM 23 ([release notes](https://releases.llvm.org/23.1.0/docs/ReleaseNotes.html)) | Amy writes each `f64` as `0x…`. The new form `f0x…` is an error in Apple's clang 21 | decimal with 17 digits, and `bitcast (i64 … to double)` for NaN and infinity. Both compilers read these (compile check) |
| Wrong promises | any version | steps 6 and 10 add promises and change layouts | the fuzzing of ownership in `amy_cli/tests/ownership_fuzz.rs`, and `--sanitize` |

Both switches are accepted by Apple's clang 21 and by LLVM 23 ([notes on LLVM](../research_notes/Ultra%20efficient%20Amy%20by%20default/llvm_ir_quality.md)). They cost something, and nobody measured what. So do not add them blindly: write the first test, and add the switch for x86-64 if it fails or if the bug is still open when Amy supports that version.

The audit also found four bugs in Amy itself. Those are real, and each needs an issue or a fix, as `CLAUDE.md` asks ([audit, C2](../research_notes/Ultra%20efficient%20Amy%20by%20default/amy_today.md)):

- More than 198 `else if` in a row are refused, since each one counts as a level of nesting (#210).
- `sleep` from `"clock"` in a light task holds up the whole thread (#211).
- `--collect waste` misses copies whose original is a literal or a part of another text, see step 9 (#212).
- Some runs are up to 50 times slower by bad luck with hashes. #200 fixes it.

The issues #210 to #222 were written on 26 December, after this report. #222 has the risks of LLVM. Both bugs that make wrong code were then tried with Amy programs, and neither showed up.

## What not to do

### What the project rejected stays rejected

I looked in the notes for strong new evidence against each decision and **found none**.

| Idea | What the evidence says |
| --- | --- |
| Garbage collection | needs 5 times the memory to be as fast as `free`, and is 17 % slower with 3 times ([Hertz and Berger](https://people.cs.umass.edu/~emery/pubs/gcvsmalloc.pdf)) |
| Freeing at the last use | even a perfect oracle saves at most 15 % of the memory (same paper), and automatic `free` in Go saved 4 % of the heap ([GoFree](https://homes.cs.washington.edu/~mernst/pubs/explicit-free-cgo2025.pdf)). Step 2 takes the one case that matters |
| Reference counts, written lifetimes, modes, allocator parameters, effect handlers, macros, vector types | nothing new that is strong. The texts show that a proof with a copy behind it needs none of them |
| Swiss tables | up to 60 % faster in small tests of Go, about 1.5 % in whole programs ([Go blog](https://go.dev/blog/swisstable)). Go replaced an older design, Amy would replace a denser one |
| Switching off checks, or removing them by proofs | at most 5.5 % ([#69](https://github.com/gkio/amy-lang/issues/69)) |
| Using a box or an array again for `xs = xs.map(f)` | no gain in time (#69). It does double the peak for a moment, so if peak memory is the goal, this is the one decision to look at again. That is for the owner to decide |

### Praised on the web, little gained

- **An allocator that never frees.** Slower than mimalloc in mold, 1.00 against 0.89 s ([mold, 5.3](https://arxiv.org/html/2608.23228v1)). New memory costs page faults, and used memory is already in the cache.
- **Small vectors.** Each access has to ask where the items are ([perf book](https://nnethercote.github.io/perf-book/heap-allocations.html)). uv tried one and dropped it ([uv#399](https://github.com/astral-sh/uv/pull/399)).
- **A faster hash function.** 0.1 % in rustc. Fewer lookups bring more.
- **Columns made by the compiler.** Slower for whole nodes, and appending was 4 to 7 times slower ([#68](https://github.com/gkio/amy-lang/issues/68)). One array for one hot field is enough.
- **Small structs in registers.** Built and measured: no gain, and `jsonfmt` took 5.2 % more cycles ([#72](https://github.com/gkio/amy-lang/issues/72)).
- **References of 32 bits.** V8's heap became up to 43 % smaller, but the first version was about 35 % slower ([V8](https://v8.dev/blog/pointer-compression)). Amy has few references, since values lie inside of each other.
- **BOLT.** 1.24 % or less after PGO in Ruff, and nothing for macOS.
- **`clang -O1` or `llvm-split` for `amy run`.** The first still took 3.8 instead of 7.6 s, and with the second `jsonfmt` needed 2.8 times the cycles ([performance.md](https://github.com/gkio/amy-lang/blob/33f854510890074d7141de57ee866c78937a1ea3/docs/performance.md), item 13). Two generators are the better answer.
- **An own linker, or a general system of queries.** The first saves at most the 26 to 29 ms of Apple's `ld`. The second made others pay for keeping books.
- **`fastcc`, `coldcc`, `nnan`.** LLVM chooses the first by itself. The second is an error on ARM. The third makes a wrong result legal ([LangRef](https://llvm.org/docs/LangRef.html)).
- **`mmap` for sources, `get_unchecked` everywhere, io_uring everywhere.** See 1.6, 1.10 and 3.12.

## What is unknown, and the cheapest way to find out

| Question | Cheapest test | It decides |
| --- | --- | --- |
| How much time does one round of checking take? | time each round of AmyBrew, no change of code | step 4, and how far to go with it |
| Does putting a late copy into the finished function give the same IR? | do it for the last three rounds of AmyBrew only (6, 1 and 1 facts), and compare | the smallest form of step 4 |
| Does `heap::start()` help the compiler? | one line in `amy ir`, then instructions, time and peak for four programs | the end of step 5, and whether an arena is worth a thought |
| Are 16 `bool`s a round faster than 2 on an M1? | time both forms of the loop on a quiet Mac | the small half of step 6 |
| Is reading ahead still faster when the data is not in the cache? | item 11 with 10,000, 40,000 and 10 million items, with 1, 50 and 99 % true | when step 6 may do it |
| How often is a borrow refused because something changes meanwhile? | count the reasons (`Why`) over `apps/` after #199 | the worth of step 8, and the noise of step 9 |
| How many texts are longer than 23 bytes in real programs? | a count at run time in five apps | how much the hidden copies cost outside of the audit |
| How often is one member of a union much larger? | print the sizes of all unions in `apps/` and `std/` | step 10, and its limit |
| How much room in kept arrays is empty? | count `room - length` at the peak in AmyBuild and a server | whether lists should be moved once with their exact size |
| Where do the 40 to 100 ms of `amy_native` go? | time the four parts: up to the IR, writing, reading, machine code | whether to hand the IR over in memory |
| Does an edit change one unit or all eight? | change one constant in AmyBuild, compare the eight texts | the last part of step 11 |
| Does the bug with large frames reach Amy? | the first test in the table of risks, on x86-64 Linux | whether to add the switch |
| Do messages make people or models write better programs? | give the same ten tasks with and without step 9, count the copies | whether step 9 may ever become more than a note |

The programs of the audit were written for the audit. They show that a cost exists, not how often people meet it. **That is the largest gap in this report**, and it affects the order of steps 1, 2, 3, 7 and 8. The cheapest cure is a set of 10 to 20 ordinary programs, written by people and by models that were not told about speed, and counted once with `--collect waste` after its blind spots are gone.

## Conclusion

Amy does not need a new idea about memory to be lean by default. It needs its present idea to succeed more often. One owner, borrowing worked out by the compiler, and a copy as the way out is a stronger base than the counts of Swift or Nim, and no language was found that has all of it. But a way out that is silent gets used without anybody noticing, in the programs and in the compiler itself. The first three steps are small to medium in size, change nothing that a programmer has to learn, and can be proven by counting allocations, copies and lookups.

The one question for the owner is about the start after an edit. Everything else here makes a good design better. Step 11 changes what `amy run` is, and it carries the largest risk, because Amy's quick code is much further from `-O3` than Umbra's was. I would merge #188 first, live with it in `amy watch` for a while, and decide then with numbers from real use.
