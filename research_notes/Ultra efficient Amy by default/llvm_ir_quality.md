# What a front end has to emit so that LLVM makes the best machine code (AArch64 and x86-64, state December 2026)

How to read these notes:

- **"Own check"** = a small `.ll` file compiled with Apple clang 21.0.0 (clang-2100.5.3.3) and Homebrew LLVM 23.1.8, for `apple-m1`, `x86-64` and `x86-64-v3`, and the resulting IR read. **Compile-only: nothing was timed.** Scripts: `/private/tmp/claude-501/s/301537859722/scratchpad/llvm/` (`acc/run.py`, `slot/`, `alloc/`, `vec/`, `cc/`, `rs/`, `fp/`). A changed IR is no proof of a gain.
- **"Emitted today"** = read in `crates/amy_codegen/src/{lib,abi}.rs`, `crates/amy_driver/src/clang.rs` and the output of `amy ir` on `main`.
- "A21" = Apple clang 21, "L23" = LLVM 23.1.8. "UB" = undefined behaviour. "Poison" = a wrong value that becomes UB only when used in certain ways.
- Rule for all hints (own check on both compilers): an unknown **keyword** attribute, instruction flag, instruction or assume tag is a **parse error**; an unknown **string** attribute (`"name"="value"`) or unknown **metadata kind** is ignored; an unknown `llvm.*` intrinsic compiles to an ordinary call, which then fails at link time.

## 1. Which facts on pointers and parameters change the code, what do rustc, Clang, Swift and Zig emit, and what was gained?

### Takeaway
Averages from removing these facts are small (0 to 1 %), single loops lose up to 15 %. For this compiler three cheap additions change the IR visibly in own checks: `writable` on the result slot, `nofree` on borrowed parameters (needed again since LLVM 23) and `noundef` everywhere.

### Cited Findings

**First LLVM version that has each attribute** (from comparing `Attributes.td` and the LangRef per release tag, [llvm-project tags](https://github.com/llvm/llvm-project/tags)):

| Fact | First LLVM | Older clang |
| --- | --- | --- |
| `noalias`, `readonly`, `writeonly`, `nocapture`, `dereferenceable`, `nonnull`, `align`, `noundef`, `nofree`, `nosync`, `willreturn`, `mustprogress` | 14 or older | - |
| `allockind`, `allocptr`, `allocalign` | 15 | error |
| `memory(...)` | 16 (old `argmemonly`, `readnone` text is still upgraded by A21 and L23, own check) | error |
| `nofpclass` | 17 | error |
| `writable`, `dead_on_unwind` | 18 | error |
| `range(...)`, `initializes(...)` | 19 | error |
| `captures(...)` | 20 (`nocapture` still parsed by A21 and L23 as `captures(none)`, own check) | error |
| `dead_on_return`, `"alloc-variant-zeroed"`, `memory(errnomem: ...)` | 21 | error, except the string attribute |
| `dead_on_return(<bytes>)`, `noipa`, `nooutline` as keyword | 23 (A21: error, own check) | error |
| `nofreeobj` | 24 git (error in L23, own check) | error |

**What each one means and when it is wrong** ([LangRef](https://llvm.org/docs/LangRef.html)):

| IR | Meaning, and what is UB | Used by |
| --- | --- | --- |
| `ptr noalias %p` | Memory reached through `%p` **and modified during the call** is reached only through `%p`. Two `noalias` parameters may be the same address if nobody writes. Covers other threads too. Violation: UB | LICM, GVN, DSE, LoopVectorize (no runtime checks), MemCpyOpt |
| `noalias` on a return value | The result behaves like fresh memory from an allocator | GVN, DSE, InstCombine |
| `dereferenceable(N)` | N bytes may be read speculatively. Implies `nonnull` and `noundef`. Since 23 valid **only at the point of definition**, not for the whole call | LICM, SimplifyCFG, LoopVectorize |
| `nonnull`, `align A`, `range(iN lo, hi)` | A violation gives poison; with `noundef` it is UB at once | InstCombine, CVP, SCEV |
| `noundef` | No undef or poison bit in it, else UB. Makes speculation of a branch on it legal, removes `freeze` | LoopVectorize, SimplifyCFG, SimpleLoopUnswitch |
| `nofree` (parameter) | The object is not freed through this pointer until the function returns, also not by another thread, else UB. Freeing through a pointer not based on it stays allowed. With `noalias dereferenceable` it means "readable during the whole call" | LICM, LoopVectorize |
| `writable` | The first N bytes (from `dereferenceable`) may be loaded and stored back at entry. Not allowed with `readonly`. UB if the memory is a constant | MemCpyOpt, LICM store promotion, SimplifyCFG store speculation |
| `dead_on_unwind` | The caller does not read the memory if the call unwinds | DSE, MemCpyOpt |
| `dead_on_return` | Contents are poison after return. For by-value copies the callee owns | DSE |
| `initializes((lo,hi),...)` | These bytes are written before being read, on all paths. A read first gives poison | DSE across calls |
| `captures(address, read_provenance)` | The address may be compared, and kept only for reading | alias analysis, function attributes |
| `memory(argmem: read)` etc. | What the function touches at most | GVN, LICM, DSE |

**What rustc 1.100.1 emits** (own check, `rustc -O -C no-prepopulate-passes`; the logic is in [rustc abi.rs](https://github.com/rust-lang/rust/blob/main/compiler/rustc_codegen_llvm/src/abi.rs)):

```llvm
&u64        ptr noalias nofree noundef readonly align 8 captures(address, read_provenance) dereferenceable(8)
&mut u64    ptr noalias nofree noundef align 8 dereferenceable(8)
Box<u64>    ptr noalias noundef nonnull align 8
&[u64]      ptr noalias nofree noundef nonnull readonly align 8 captures(address, read_provenance), i64 noundef range(i64 0, 1152921504606846976)
bool        i1 noundef zeroext        ; in memory: load i8, !range {0,2}, !noundef, then trunc nuw
enum of 3   i8 noundef range(i8 0, 3)
result slot ptr dead_on_unwind noalias nofree noundef writable sret([48 x i8]) align 8 captures(none) dereferenceable(48)
big struct  ptr noalias nofree noundef readonly align 8 captures(none) dead_on_return dereferenceable(48)
{f64,f64}   returned as { double, double }
```

- **Clang** (own check, both versions): references `noundef nonnull align 8 dereferenceable(8)`, **no `noalias`**; result slot `dead_on_unwind noalias writable sret(T) align 8`; `noundef` on every scalar; `__restrict` gives `noalias`.
- **Swift 6.4.4** (own check): `inout` is `ptr captures(none) dereferenceable(8)`, **without `noalias`**, although the language has exclusive access; a borrowed large struct is `ptr noalias readonly captures(none) dereferenceable(48)`; no `noundef`.
- **Zig**: `noalias` only where the user wrote it, plus `nonnull`, `readonly` for const and `align` ([FuncGen.zig](https://codeberg.org/ziglang/zig/src/branch/master/src/codegen/llvm/FuncGen.zig)).

**Measured**

- PLDI 2025 study, 18 kinds of UB switched off one by one in Clang: small effect on average, larger on ARM (Neoverse N1) than on AMD and Intel, and LTO recovers most. Dropping `align` or `dereferenceable`: simdjson **-13 %**, since LICM could no longer hoist one load of a header; gone with LTO. Dropping `noalias`: jpegxl -2.2 %, traced to loop alignment, not to aliasing. `dereferenceable` weakened to `_or_null`: pbzip2 -3.2 %. Dropping `inbounds`: jpegxl -4 % (vectorizer) ([Popescu and Lopes](https://web.ist.utl.pt/nuno.lopes/pubs/ub-pldi25.pdf)).
- rustc without `noalias`, `readonly` and `dereferenceable` (experiment, 2025, not merged): instruction counts -0.3 % on average (from -26.9 % to +4.0 %), cycles -0.5 %, bootstrap -1.48 %, but a ray tracer in the runtime benchmarks **15 % slower** ([rust PR 137707](https://github.com/rust-lang/rust/pull/137707)).
- Turning `noalias` on for `&mut`: of the Fuchsia x64 benchmarks 46 got faster and 18 slower, binaries +24 to 56 KiB ([rust PR 82834](https://github.com/rust-lang/rust/pull/82834)). An earlier removal cost 0 to 5 % ([rust issue 54878](https://github.com/rust-lang/rust/issues/54878)).
- `dead_on_return` in rustc: neutral (bootstrap within 0.05 %, artifacts -0.08 %) ([rust PR 145093](https://github.com/rust-lang/rust/pull/145093)).
- LLVM 23 made `dereferenceable` valid only at the definition. A front end that needs the old promise adds `nofree`; some lost hoisting and vectorizing was reported for C and C++, Rust was largely unaffected because it emits `noalias nofree dereferenceable` ([LLVM PR 204795](https://github.com/llvm/llvm-project/pull/204795)).

**Own checks**

1. **`writable` removes a copy.** A function makes a value in a temporary with another call and copies it to its own `%ret`:

   | Attributes on `%ret` | Copy left? A21 / L23 |
   | --- | --- |
   | today: `ptr noalias nocapture align 8 dereferenceable(64)` | yes / yes |
   | the same plus `writable` | **no / no** |
   | plus `sret(T)` but without `writable` | yes / yes |
   | plus `writable`, but functions may unwind | yes, until `dead_on_unwind` is added too |

   Reason in the source: MemCpyOpt asks `isWritableObject`, which wants `writable` and `noalias` on an argument ([AliasAnalysis.cpp](https://github.com/llvm/llvm-project/blob/llvmorg-23.1.0/llvm/lib/Analysis/AliasAnalysis.cpp), [MemCpyOptimizer.cpp](https://github.com/llvm/llvm-project/blob/llvmorg-23.1.0/llvm/lib/Transforms/Scalar/MemCpyOptimizer.cpp)). Here all functions are `nounwind`, so `writable` alone is enough.
2. **`nofree` is needed again in LLVM 23.** A `mut` parameter whose header was first handed to another function, then a loop with an unknown call and a read of that header behind a condition: A21 hoists the read, **L23 leaves it in the loop**, and with `nofree` on the parameter it is hoisted again. `&` parameters (`readonly`) and headers not handed on are hoisted in both.

### Inferences
- Add to every borrowed parameter: `nofree noundef`. In a single-owner language the callee can never free a borrowed value. The exception to look for is `mut T` where `T` is a growing array: the **header** is not freed, but its **items** may be moved by `realloc`. `nofree` on the pointer to the header stays correct, since it speaks only of the object that this pointer is based on, not of a pointer loaded from it. Functions that take ownership and drop functions must not carry it for what they free.
- Views (`ptr %p, i64 %p.length`) lack `align`, `noundef` and a range on the length. Suggested: `ptr noalias nofree noundef readonly align A nocapture %p, i64 noundef range(i64 0, K) %p.length` with K = 2^63 / size of an item, rounded up. `range` needs 19, so version-gate it. `nonnull` only if an empty array never carries a null pointer; with `noundef` a null there would be UB.
- `noundef` is wrong for a value that may come from memory never written, for example padding, or the value part of a `{ T, ptr }` result when the error is set. Do not put `noundef` on a result struct whose `T` is `undef` or `poison` in the error case.
- `noalias` on boxes: rustc emits it for `Box`. Here boxes are plain `ptr`. A box handed to a function that owns it can be `noalias noundef`; whether it changes anything here was not checked.

### Gaps
- No measured gain found for `initializes`, `captures(...)` or `writable`.
- Nothing usable found on what Mojo emits.
- The effect of own checks 1 and 2 on run time is not measured.

## 2. Which alias and load metadata pay off, and what survives inlining?

### Takeaway
Parameter `noalias` is turned into scope metadata by the inliner, so writing scopes by hand is rarely needed. `!noundef`, `!range` and `!align` on loads are cheap and accepted everywhere. Use `llvm.assume` only for the one thing nothing else expresses: a dereferenceable range of dynamic length before a loop.

### Cited Findings
- When a function is inlined, LLVM turns `noalias` parameters into `!alias.scope` and `!noalias` metadata and marks the scope with `llvm.experimental.noalias.scope.decl`; both options are on by default in 21, 23 and main ([InlineFunction.cpp](https://github.com/llvm/llvm-project/blob/llvmorg-23.1.0/llvm/lib/Transforms/Utils/InlineFunction.cpp)).
- The same file has `preserve-alignment-assumptions-during-inlining` **off** by default: `align` of a parameter is not turned into an assumption when inlined ([InlineFunction.cpp](https://github.com/llvm/llvm-project/blob/llvmorg-23.1.0/llvm/lib/Transforms/Utils/InlineFunction.cpp)).
- Own check: facts on parameters of an internal function (`noalias`, `dereferenceable` with `align`, `nonnull`, `range`, load `!range`) were all still used after inlining, also with `alwaysinline`, on both compilers. The test does not cover facts that become useful only *after* inlining.
- "Information from metadata is lost too often, while information from assumes is not lost often enough" ([LLVM: the bad parts, January 2026](https://www.npopov.com/2026/01/11/LLVM-The-bad-parts.html)).
- LLVM's advice: use `llvm.assume` sparingly, since it costs compile time and can block other optimizations ([Performance tips](https://llvm.org/docs/Frontend/PerformanceTips.html)).
- Assume tags: LLVM 23 accepts only `align`, `cold`, `dereferenceable`, `dereferenceable_or_null`, `nonnull`, `noundef`, `separate_storage` ([LLVM 23 notes](https://releases.llvm.org/23.1.0/docs/ReleaseNotes.html)); main adds `range` ([LangRef](https://llvm.org/docs/LangRef.html)). Own check: `"range"` is an error in A21 and L23; `"noalias"` works in A21 and is an **error in L23**.
- WG21 paper P2646: assumptions cut the run time of nested `if` by up to 48 % with Clang in a test made for it, but "code for which such assumptions make no difference is common" ([P2646R0](https://open-std.org/JTC1/SC22/WG21/docs/papers/2022/p2646r0.pdf)).
- PLDI study: ignoring `__builtin_assume` and turning `unreachable` into a trap cost simdjson 4 % ([Popescu and Lopes](https://web.ist.utl.pt/nuno.lopes/pubs/ub-pldi25.pdf)).
- Load `!nofree` metadata: accepted by A21, **error in L23** ("applies only to inttoptr"), own check; renamed `!nofreeobj` in 24 ([notes of main](https://llvm.org/docs/ReleaseNotes.html)).

Exact forms, accepted by A21 and L23 (own check):

```llvm
%h = load ptr, ptr %list, align 8, !nonnull !0, !noundef !0, !align !1, !tbaa !3   ; !0 = !{}, !1 = !{i64 8}
%n = load i64, ptr %len, align 8, !range !2, !noundef !0, !tbaa !3                 ; !2 = !{i64 0, i64 1152921504606846976}
call void @llvm.assume(i1 true) ["align"(ptr %a, i64 8), "dereferenceable"(ptr %a, i64 %bytes)]
call void @llvm.assume(i1 true) ["separate_storage"(ptr %a, ptr %b)]               ; LLVM 16+
```

UB if wrong: a `!range`, `!nonnull` or `!align` violation gives poison, and together with `!noundef` UB at once. `!invariant.load` is UB if the memory ever changes while it is dereferenceable ([LangRef](https://llvm.org/docs/LangRef.html)).

### Inferences
- Richer TBAA: today two leaf types (array header, number). Strict types allow one leaf per scalar type (`i64`, `double`, `i32`, `i8`, pointer) and struct paths. In a language with `noalias` on all borrows the extra gain is likely small, except for memory reached through loaded pointers (boxes, items of items), where parameter `noalias` says nothing. The PLDI study found that switching TBAA off made fftw 3 % *faster*, so expect no broad gain.
- `!invariant.load` fits only what is never written after it was made, such as literal text. The header of a borrowed `&` array is covered by `noalias readonly` already.
- `!range` on each loaded length replaces the assume that says "length is not negative".

### Gaps
- State of the "full restrict" and `ptr_provenance` patches: no sign of anything landed. The Zig project notes that the patch is not upstream ([zig issue 1108](https://github.com/ziglang/zig/issues/1108)). No status later than that found.
- No recent measurement of the compile-time cost of `llvm.assume`.

## 3. Which arithmetic flags matter, and what about 32-bit counters?

### Takeaway
Loop counters should be `i64` with `add nuw nsw`, addresses `getelementptr inbounds nuw` on the item type. All flags give poison, not UB, so they are safe on a value that is used only behind the check.

### Cited Findings
- First versions: `zext nneg` and `or disjoint` 18; `trunc nuw/nsw` and `getelementptr nuw/nusw` 19; `icmp samesign` 20; `uitofp nneg` 19 (tags compared, [llvm-project tags](https://github.com/llvm/llvm-project/tags)). A21 and L23 accept all of them; an older clang gives a parse error (own check for the general rule).
- A violated flag gives poison ([LangRef](https://llvm.org/docs/LangRef.html)).
- Dropping `inbounds` cost jpegxl 4 % (vectorizer); signed wrap defined (`-fwrapv`) had no large average effect ([Popescu and Lopes](https://web.ist.utl.pt/nuno.lopes/pubs/ub-pldi25.pdf)).
- LLVM 2025 canonicalizes address calculations to one offset (`ptradd` style) and splits constant offsets ([This year in LLVM 2025](https://www.npopov.com/2026/01/31/This-year-in-LLVM-2025.html)). rustc emits `getelementptr inbounds nuw` for slice indexing ([rust PR 137271](https://github.com/rust-lang/rust/pull/137271)).
- Front ends should avoid the overflow intrinsics where plain arithmetic with a comparison works, since they block other passes ([Performance tips](https://llvm.org/docs/Frontend/PerformanceTips.html)). rustc uses `llvm.sadd.with.overflow` for its checks (own check).
- Own check: a sum with an overflow check per item stays scalar on all three targets and both compilers.

```llvm
%p  = getelementptr inbounds nuw [8 x i8], ptr %items, i64 %i    ; i < length already checked, i >= 0
%i2 = add nuw nsw i64 %i, 1                                      ; i < length <= 2^63-1
```

### Inferences
- After the bounds check `icmp uge i64 %i, %len` with a length known to be non-negative, `inbounds nuw` is always true, so it can be emitted without extra analysis. `nuw` needs 19.
- For a user-visible `i32` counter, compute in `i64` and check the 32-bit limit once before the loop. A 32-bit counter with a wrap check costs a `sext` per address unless `nsw` is proven.
- Do not put `nsw` on the arithmetic that the overflow check itself tests: the check would then be removed.

### Gaps
- No measurement found for `samesign`, `disjoint` or `trunc nuw` alone.

## 4. How should checks look so that loops still use SIMD, and how can a read behind a condition be speculated?

### Takeaway
Check the range once ahead and leave no exit in the loop. For `if (on[i]) s += xs[i]` the most reliable form is to **read the item unconditionally when the range is already proven**, then `select`; an assume bundle works only on some targets. The form of the bool matters too: `icmp ne i8 %b, 0`, not `trunc ... to i1`.

### Cited Findings

**What others measured for bounds checks**

- Google, hardened libc++ on its servers: 0.30 % on average ([Google security blog](https://security.googleblog.com/2024/11/retrofitting-spatial-safety-to-hundreds.html)).
- 203 benchmarks of 7 Rust libraries: 64.5 % change by less than 1 %, 23.6 % are more than 1 % slower with checks, 11.8 % more than 1 % *faster*. One program had an overhead of 7.7 % on Intel and 2.5 % on Apple M1 ([NADER](https://www.cs.princeton.edu/~npopescu/papers/nader.pdf)).
- Readyset removed checks (1,227 to 576) with little effect ([Readyset](https://readyset.io/blog/bounds-checks)).
- A study of C translated to Rust: the different location in each panic keeps LLVM from merging blocks and so from using conditional moves; two versions of a loop took selection sort from 2.95x to 1.00x of C ([arXiv 2611.33490](https://arxiv.org/abs/2611.33490)).
- Rust's `panic_bounds_check` takes the index and is not marked `memory(argmem: read)`, which was found to block an optimization ([Rust internals](https://internals.rust-lang.org/t/bounds-checking-optimizations/24021)).
- Swift `-Ounchecked`: only old or single reports, from "no significant difference" ([swift-dev 2017](https://lists.swift.org/pipermail/swift-dev/Week-of-Mon-20171030/005778.html)) to 25 to 30 % in one URL parser (a Swift forum post, seen in a search summary only).

**Loops with an early exit**

- Vectorizing loops with an uncountable exit: option off in 20, **on since 21.1** ([LoopVectorize.cpp 21.1](https://github.com/llvm/llvm-project/blob/llvmorg-21.1.0/llvm/lib/Transforms/Vectorize/LoopVectorize.cpp)). In 20 to 22: one such exit, no reduction, no store, all loads provably readable. 23: several exits ([PR 174864](https://github.com/llvm/llvm-project/pull/174864), [PR 182396](https://github.com/llvm/llvm-project/pull/182396)), reductions still refused. Main (24): stores ([PR 205109](https://github.com/llvm/llvm-project/pull/205109)).
- Loads not known to be readable are still refused. The patch for it was open on 9 December 2026; its author reports early-exit loops vectorized in a large corpus rising from about 400 to 20,000 ([PR 180039](https://github.com/llvm/llvm-project/pull/180039)). Intrinsics for speculative loads are only proposed ([RFC](https://discourse.llvm.org/t/rfc-provide-intrinsics-for-speculative-loads/89692)).
- Own check, search loop `if (xs[i] == x) return i`:

  | Form | M1 | x86-64 | x86-64-v3 |
  | --- | --- | --- | --- |
  | runs to `len`, assume bundle | SIMD | scalar | SIMD |
  | runs to `len`, no assume | scalar | scalar | scalar |
  | runs to another `n`, check in the loop, with or without assume | scalar | scalar | scalar |

  Same on A21 and L23.

**Read behind a condition**

- The vectorizer may turn a conditional load into an unconditional one if the memory is dereferenceable and aligned in the whole loop; assumptions count for that ([Loads.cpp](https://github.com/llvm/llvm-project/blob/llvmorg-23.1.0/llvm/lib/Analysis/Loads.cpp), [LoopVectorizationLegality.cpp](https://github.com/llvm/llvm-project/blob/llvmorg-23.1.0/llvm/lib/Transforms/Vectorize/LoopVectorizationLegality.cpp)).
- Own check, `if (on[i]) s += xs[i]`:

  | Form | M1 | x86-64 | x86-64-v3 |
  | --- | --- | --- | --- |
  | plain, i64 | scalar | scalar | masked load |
  | item read ahead of the `if`, i64 | **SIMD, 16 items a round** | SIMD | SIMD |
  | assume `align` + `dereferenceable` before the loop, i64 | legal, but the cost model declines | L23 SIMD, A21 only with `nofree nosync` on the function | SIMD |
  | the same assume, i32 | SIMD | SIMD | SIMD |

  The assume form needs `noundef` on pointer and length; without it L23 stays scalar.
- Own check, form of the bool (item read ahead, `select`, i64, M1, both compilers): `icmp ne i8 %b, 0` or `icmp eq i8 %b, 1` gives 16 items a round (4 vectors of 4, bytes in 16s); **`trunc i8 %b to i1` gives only 2 items a round**, with or without `!range`, `nuw` and `!noundef`; `load i1` stays scalar. On x86-64 the two byte forms give the same widths. This conflicts with the LLVM advice "load `i8` and truncate" ([Performance tips](https://llvm.org/docs/Frontend/PerformanceTips.html)).
- Own check, `double`: `s = select(c, s + x, s)` needs `reassoc` **and** `nnan`; **`s += select(c, x, -0.0)`** needs only `reassoc` and becomes SIMD on all three targets. On M1 it even becomes an ordered SIMD loop without any flag. `-0.0` is the neutral value: `x + -0.0 == x` for all x, while `+0.0` would change `-0.0`.

**Passes**

- ConstraintElimination is on by default; IRCE, guard widening and loop predication exist but are not in the default pipeline ([PassBuilderPipelines.cpp](https://github.com/llvm/llvm-project/blob/llvmorg-23.1.0/llvm/lib/Passes/PassBuilderPipelines.cpp)). `llvm.experimental.widenable.condition` is still in the [LangRef](https://llvm.org/docs/LangRef.html) and needs those passes.
- Blocks with very many predecessors are costly for the register allocator ([Performance tips](https://llvm.org/docs/Frontend/PerformanceTips.html)).

```llvm
; condition: byte, compared, not truncated; item read ahead because 0 <= i < len is proven before the loop
%b = load i8, ptr %on.i, align 1, !range !8, !noundef !0
%c = icmp ne i8 %b, 0
%x = load double, ptr %xs.i, align 8
%y = select i1 %c, double %x, double -0.0
%s2 = fadd reassoc double %s, %y        ; reassoc only if the user allowed it
```

### Inferences
- **The change in review for `bool[]` (#98) reads `load i8 ... !range` and then `trunc i8 to i1`. By the own check, `icmp ne i8 %b, 0` gives wider SIMD on Apple silicon at the same meaning. Worth one timed comparison before it is merged.**
- `check_ahead` already proves the range. That is the moment to read items behind conditions ahead of the `if`. Allowed if the read has no other effect, the size is small, and there is no data race: a single-owner language gives the last.
- The assume bundle is the second choice: for search loops (`len` known), and i32. It costs an extra instruction in the IR and gives nothing for i64 on M1.
- Search loops: let the loop run to `min(n, len)` and do the failing check after it. With a check in the loop no version vectorizes.
- One shared panic block per function saves size but needs a `phi` for index and length and gets many predecessors. A middle way: one block per source line, `cold noreturn` call, `!prof` 1:2000 as now.
- A panic function that reads nothing but its arguments could say so with `memory(...)`, so that stores before the check need not be finished first. Whether that holds here (stack traces, output still in a buffer) and whether it helps was not checked.

### Gaps
- No numbers found for Julia, for Go's check removal, or for `preserve_mostcc` on cold paths.
- The cost model result for i64 on M1 was read from `-Rpass-analysis` messages; whether the SIMD form would be faster there is not timed.

## 5. Which memory facts let LLVM remove copies and allocations?

### Takeaway
Two additions are visible in the IR: `writable` on result slots (section 1) and allocator attributes on the box allocator, after which boxes that never leave a function disappear completely.

### Cited Findings
- `allockind("alloc")` and `allockind("free")` with the same `"alloc-family"` allow LLVM to drop the pair, even if the calls have side effects ([LangRef](https://llvm.org/docs/LangRef.html)).
- `allocsize(0)` promises **exactly** that many bytes; access beyond is UB ([LangRef](https://llvm.org/docs/LangRef.html)).
- rustc: `declare noalias noundef ptr @__rust_alloc(i64 noundef, i64 allocalign noundef) nounwind allockind("alloc,uninitialized,aligned") allocsize(0) "alloc-family"="__rust_alloc" "alloc-variant-zeroed"="..."` (own check); the last one came with [rust PR 144086](https://github.com/rust-lang/rust/pull/144086).
- Own check with an allocator in the same module:

  | Declared as | Box used only locally, A21 / L23 |
  | --- | --- |
  | plain `ptr @takeBox(i64)` and `void @freeBox(ptr)` | calls stay (or their inlined bodies stay) |
  | attributes as below | **gone / gone**, also with a body in the module, with `noinline`, with `"deopt"` bundles |

  ```llvm
  define internal noalias ptr @takeBox(i64 %n) nounwind willreturn allockind("alloc,uninitialized") allocsize(0) "alloc-family"="box"
  define internal void @freeBox(ptr allocptr nocapture %p) nounwind willreturn allockind("free") "alloc-family"="box"
  ```

- LLVM 23 warns that a module that *defines* functions such as `malloc` itself can be compiled wrongly, since LLVM assumes their known behaviour ([LLVM 23 notes](https://releases.llvm.org/23.1.0/docs/ReleaseNotes.html)).
- `llvm.lifetime`: since 22 only on `alloca`, and without the size argument ([LLVM 22 notes](https://releases.llvm.org/22.1.0/docs/ReleaseNotes.html)). Own check: the old form `(i64 64, ptr %a)` works in A21 and is upgraded by L23; the **new one-argument form is an error in A21**. On anything but an `alloca` both report an error.
- Aggregates: do not load and store whole structs; use them only to return several values. Put `alloca` in the entry block ([Performance tips](https://llvm.org/docs/Frontend/PerformanceTips.html)).
- The byte type (`b64`) for raw copies: parsed by L23, in the LangRef of main, error in A21 (own check; [RFC](https://discourse.llvm.org/t/rfc-add-a-new-byte-type-to-llvm-ir/89522)).
- Own check: **`"deopt"(i32 N)` bundles do no harm.** Copy removal, DSE, CSE, hoisting, vectorizing and inlining gave the same result with and without. In the source a deopt bundle makes a call read memory at most, not write ([Instructions.cpp](https://github.com/llvm/llvm-project/blob/llvmorg-23.1.0/llvm/lib/IR/Instructions.cpp)).

### Inferences
- `takeBox` with `allocsize` is UB if the caller uses more than it asked for, such as the rounded-up size. If the allocator gives extra room that is used, leave `allocsize` out; `allockind` alone suffices for removal.
- With box removal, a statistic of the allocator (a counter for a profile) changes: removed calls are not counted. A build for the profiler should leave the attributes out, or the numbers will not match.
- Slots of `alloca` for large temporaries: `llvm.lifetime` in the 2-argument form lets the backend share stack space between them. Useful only for frame size and thus fewer stack probes; not needed for speed.
- Structs of up to 8 words in registers cost nothing on AArch64 (section 7). For parameters the project measured no gain already.
- `byval` copies at each call and should not be used for own functions; `byref` only says the type. A plain `noalias` pointer, as now, is the better form.

### Gaps
- How often a box is local and unused enough to be removed in real programs here: not measured.
- No numbers found for stack colouring.

## 6. How should bools, branches, switches and cold code be written?

### Takeaway
Bools are `i1` in registers and `i8` in memory. Weights with `!prof` are the best tool for cold code without a profile; splitting functions pays 1 to 3 % for programs with a very large text, and only with a profile.

### Cited Findings
- Store a bool as `zext i1 to i8`, load as `i8`; never mix `i1` and `i8` access to the same memory ([Performance tips](https://llvm.org/docs/Frontend/PerformanceTips.html)). Clang loads `i8` with `!range {0,2}` and `!noundef` (own check).
- Taking away the range of bool (`-fno-constrain-bool-value`) had only a small effect ([Popescu and Lopes](https://web.ist.utl.pt/nuno.lopes/pubs/ub-pldi25.pdf)).
- Mark cold paths with `!prof`: this "can make a large difference" in placement and tight loops ([Performance tips](https://llvm.org/docs/Frontend/PerformanceTips.html)).
- Machine function splitting (needs a profile): Clang itself 2.33 % faster over PGO with ThinLTO, Google search 0.8 to 1.2 %, SPEC mixed (+1.6 % on four, -0.6 % on four). The older HotColdSplit pass: 1.1 % on Clang, nothing on Google programs, binary +9.6 % ([RFC](https://discourse.llvm.org/t/rfc-machine-function-splitter-split-out-cold-blocks-from-machine-functions-using-profile-data/56093/1)). HotColdSplit is off by default ([PassBuilderPipelines.cpp](https://github.com/llvm/llvm-project/blob/llvmorg-23.1.0/llvm/lib/Passes/PassBuilderPipelines.cpp)).
- `!unpredictable` asks for `select` instead of a branch and has been accepted since before 14; `llvm.expect.with.probability` too ([LangRef](https://llvm.org/docs/LangRef.html)).
- **DFA jump threading is on by default since 23** ([PR 169183](https://github.com/llvm/llvm-project/pull/169183)), which helps state machines (`switch` in a loop), but it has an **open miscompile** ([rust issue 165528](https://github.com/rust-lang/rust/issues/165528)); the way around is `-mllvm -enable-dfa-jump-thread=false`.
- LLVM 22: `switch` case values are no operands any more ([LLVM 22 notes](https://releases.llvm.org/22.1.0/docs/ReleaseNotes.html)); this matters only to tools that use the API, not to text.

```llvm
br i1 %bad, label %cold, label %next, !prof !5          ; !5 = !{!"branch_weights", i32 1, i32 2000}
%m = select i1 %c, i64 %a, i64 %b, !unpredictable !0    ; a 50:50 branch in hot code
switch i8 %tag, label %never [ i8 0, label %a  i8 1, label %b  i8 2, label %c ]
never: unreachable                                       ; or i8 with range(i8 0, 3)
```

### Inferences
- An exhaustive `match` with `unreachable` as default and a `range` on the tag gives the same information twice. One suffices; `unreachable` works in all versions.
- `freeze` is needed when a `select` replaces a short-circuit `and` or `or` whose right side may be poison. With `noundef` on parameters and loads LLVM drops most of them itself.
- `!unpredictable` cannot be guessed by a front end. Leave it to a profile or to a user's hint.

### Gaps
- No measurement found for `!unpredictable`, jump table settings or block placement on Apple silicon.

## 7. Which calling conventions are worth it?

### Takeaway
For ordinary internal functions `fastcc` brings little: the count of result registers is the same on AArch64. `preserve_mostcc` for rare slow paths (used already) and `musttail` with `preserve_nonecc` for interpreters are the two with a clear purpose.

### Cited Findings
- `preserve_nonecc` keeps no general registers, so all can carry arguments; x86-64, AArch64 and LoongArch only. `preserve_mostcc` keeps almost all for the caller. `tailcc` guarantees tail calls ([LangRef](https://llvm.org/docs/LangRef.html)).
- Own check: `coldcc` is a **fatal error of the backend on arm64** ("unsupported calling convention"), on both compilers. All others (`fastcc`, `tailcc`, `swiftcc`, `swifttailcc`, `preserve_mostcc`, `preserve_allcc`, `preserve_nonecc`, `ghccc`) are accepted.
- Own check, values returned in registers (L23): arm64 8 `i64` or 8 `double` with every convention. x86-64: 3 `i64` (`swiftcc` 4); `double` about 4 with the C convention, 5 with `fastcc` and `tailcc`, 6 with `swiftcc` (read from the assembly by a rough script). Anything beyond silently goes through memory.
- CPython's interpreter with tail calls: against a good computed `goto` 1.03x on Intel and **1.00x on M1**; the first claim of 9 to 15 % came mostly from a regression in LLVM 19 ([Nelson Elhage](https://blog.nelhage.com/post/cpython-tail-call/)). Later: about 5 % on macOS AArch64, 15 to 20 % on Windows with MSVC ([Ken Jin](https://fidget-spinner.github.io/posts/no-longer-sorry.html)). `musttail` without `preserve_none` was "quite bad" ([CPython issue 128563](https://github.com/python/cpython/issues/128563)).
- Go, from stack to registers: about 5 % faster and 2 % smaller ([Go 1.17](https://go.dev/doc/go1.17)).
- Swift returns errors in a register that the caller keeps (`swifterror`, X21 or R12), so the good path costs one test ([Mike Ash](https://mikeash.com/pyblog/friday-qa-2017-08-25-swift-error-handling-implementation.html)).
- rustc maps `extern "rust-cold"` to `preserve_mostcc` ([rustc abi.rs](https://github.com/rust-lang/rust/blob/main/compiler/rustc_codegen_llvm/src/abi.rs)).

```llvm
define internal preserve_mostcc void @list_grow(ptr noalias nofree noundef %list) cold noinline nounwind
%r = musttail call preserve_nonecc i64 @op_add(ptr %pc, ptr %sp, i64 %acc)
```

Caller and callee must name the **same** convention, also in indirect calls ([LangRef](https://llvm.org/docs/LangRef.html)).

### Inferences
- An error as the second value `{ T, ptr }` is on AArch64 as good as `swifterror` as long as `T` has at most 7 words. On x86-64 `{ i64, i64, ptr }` still fits (3 registers); a 3-word `T` with an error goes through memory. `swiftcc` would give one register more there. Not worth a change of convention.
- Own check: LLVM turns an `internal` function that is only called directly into `fastcc` by itself, on both compilers. So emitting it gains nothing.
- Interpreters written in the language would need guaranteed tail calls *and* `preserve_nonecc`. Only worth it if someone writes one.

### Gaps
- No measured gain for `swifterror` or for `preserve_mostcc` found.
- The x86-64 numbers for `double` are approximate.

## 8. What helps closures and indirect calls?

### Takeaway
Specialization of functions for known function arguments is on by default, so passing closures directly and keeping functions `internal` is the main lever. Guessing targets without a profile was already tried here without gain.

### Cited Findings
- FunctionSpecialization runs in IPSCCP by default, except before LTO linking ([PassBuilderPipelines.cpp](https://github.com/llvm/llvm-project/blob/llvmorg-23.1.0/llvm/lib/Passes/PassBuilderPipelines.cpp)). When it was turned on: 505.mcf_r +9.1 % (Neoverse N1, `-O3` with LTO), compile instructions +0.35 % ([D140210](https://reviews.llvm.org/D140210)).
- Argument promotion runs only at `-O3` ([PassBuilderPipelines.cpp](https://github.com/llvm/llvm-project/blob/llvmorg-23.1.0/llvm/lib/Passes/PassBuilderPipelines.cpp)).
- `!callees` on an indirect call lists all possible targets; if one is missing, it is UB ([LangRef](https://llvm.org/docs/LangRef.html)).
- Merging equal functions (MergeFunctions) is off by default ([PassBuilderPipelines.cpp](https://github.com/llvm/llvm-project/blob/llvmorg-23.1.0/llvm/lib/Passes/PassBuilderPipelines.cpp)).

```llvm
%r = call i64 %f(ptr %env, i64 %x), !callees !7     ; !7 = !{ptr @lambda1, ptr @lambda2}
```

### Inferences
- The compiler sees the whole program. For small library functions with a closure parameter (`map`, `sort`) it can make the copy itself, so nothing depends on LLVM's budget. If it relies on LLVM, keep the closure's function pointer a constant at the call and the callee `internal`.
- `!callees` is cheap where the set is known and small, but nothing measured says it pays.

### Gaps
- No numbers found for indirect call promotion or `!callees` outside of PGO reports.

## 9. Which floating-point flags may a safe language set?

### Takeaway
None that changes results by default. As an opt-in per operation: `reassoc nsz arcp contract`, never `nnan` or `ninf`, since those give poison.

### Cited Findings
- `nnan` and `ninf`: a NaN or infinity as operand or result gives **poison**; the other flags only allow other results ([LangRef](https://llvm.org/docs/LangRef.html)).
- Rust's `algebraic_add` and others use exactly `reassoc nsz arcp contract`, without `nnan` and `ninf` ([rust PR 136457](https://github.com/rust-lang/rust/pull/136457)); stable since 1.98, with other sums, `-0.0` or NaN instead of infinity as possible results ([classmethod](https://dev.classmethod.jp/en/articles/rust-1-98-algebraic-float-audio-dsp/)).
- Zig sets `fast` only in its optimized float mode ([FuncGen.zig](https://codeberg.org/ziglang/zig/src/branch/master/src/codegen/llvm/FuncGen.zig)).
- Flags on `uitofp` and `sitofp` exist since 23 ([LLVM 23 notes](https://releases.llvm.org/23.1.0/docs/ReleaseNotes.html)); error in A21 (own check).
- Own check: with `reassoc` alone and the form of section 4, a conditional sum becomes SIMD on all three targets.
- Old hexadecimal constants (`double 0x4000000000000000`) are "legacy" and "will be removed in the future" ([LangRef](https://llvm.org/docs/LangRef.html)); 23 calls them deprecated ([LLVM 23 notes](https://releases.llvm.org/23.1.0/docs/ReleaseNotes.html)). The new `f0x...` form is an **error in A21** (own check). Valid in both and exact (own check): decimal with 17 digits (`0.10000000000000001`), and for NaN and infinity `bitcast (i64 9221120237041090560 to double)`.

### Inferences
- `contract` alone (fused multiply-add) also changes results, and differently per processor: AArch64 always has FMA, baseline x86-64 has not. If programs must print the same everywhere, do not set it by default.
- FMA on AArch64 saves an instruction and latency in chains of `a*b + c`; offer it as a library function (`llvm.fma`, exact, single rounding) which is deterministic. On baseline x86-64 that becomes a slow library call.

### Gaps
- No measured gain found for `contract` alone.

## 10. Which pipeline settings, processors and profiles pay off?

### Takeaway
`-O3` is right. PGO brings about 4 % on servers and more on compilers, BOLT up to 27 % on Clang itself but only for ELF. x86-64 baseline leaves conditional reads scalar, so a `x86-64-v3` option is the largest cheap win there.

### Cited Findings
- `-O3` adds to `-O2`: non-trivial loop unswitching, argument promotion, call-site splitting and, with a profile, control height reduction ([PassBuilderPipelines.cpp](https://github.com/llvm/llvm-project/blob/main/llvm/lib/Passes/PassBuilderPipelines.cpp)).
- **Loop interchange is on since 23**: Polybench `cholesky` and `lu` about 67 to 75 % faster, triggers rarely, compile time +0.13 to 0.30 % ([PR 124911](https://github.com/llvm/llvm-project/pull/124911)).
- Clang for macOS arm64 uses `-target-cpu apple-m1` and passes `-extra-vectorizer-passes` itself; for Linux `generic` and `x86-64` (own check with `-###`).
- All of `apple-a7` to `apple-m6` share the scheduling model `CycloneModel`; A14 and M1 and later have an interleave limit of 4, `apple-m5` came in 22 and `apple-m6` in main ([AArch64Processors.td](https://github.com/llvm/llvm-project/blob/main/llvm/lib/Target/AArch64/AArch64Processors.td)).
- Arm, LLVM 23, its AGI CPU: tuning of the interleave factor +1.7 % on SPEC CPU2017 and +0.8 % on CPU2026; optimized builds compile about 8.7 % faster ([Arm on LLVM 23](https://developer.arm.com/community/arm-community-blogs/b/tools-software-ides-blog/posts/what-is-new-in-llvm-23)).
- PGO, NGINX on an Arm server against ThinLTO: IR-PGO +3.96 %, context-sensitive +3.67 %, with BOLT +4.41 % ([Arm learning path](https://learn.arm.com/learning-paths/servers-and-cloud-computing/server-pgo-bolt/compare-builds/)).
- PGO and BOLT for the Rust compiler: PGO for LLVM -2.48 % instructions on average, BOLT for LLVM -3.67 % cycles, LTO for the compiler library -4.10 % instructions; full LTO there "no real improvements" over thin ([Kobzol](https://kobzol.github.io/rust/rustc/2022/10/27/speeding-rustc-without-changing-its-code.html)).
- BOLT for Clang 20 on AArch64: 27 % faster; Clang 19 was 4 % slower on SQLite, C code it was not trained for ([EuroLLVM 2025](https://www.llvm.org/devmtg/2025-04/slides/quick_talk/yakubova_lto_bolt.pdf)). BOLT gave 2 to 6 % on top of ThinLTO and PGO for Google's large programs; Propeller claims the same with 20 % of the memory ([Propeller RFC](https://discourse.llvm.org/t/rfc-propeller-a-frame-work-for-post-link-optimizations/53161)). Propeller needs LLVM 19 and branch records of the processor ([kernel docs](https://docs.kernel.org/7.3/dev-tools/propeller.html)).
- MLGO: up to 7 % smaller at `-Oz`, 0.3 to 1.5 % more throughput for register allocation ([Google](https://research.google/blog/mlgo-a-machine-learning-framework-for-compiler-optimization/)); off by default.
- amd64v3 packages of Ubuntu 26.10 on EPYC: "slightly faster" over more than 200 tests, more in single ones ([Phoronix](https://www.phoronix.com/review/ubuntu-2610-amd64v3-epyc)).
- Machine outliner modes that use a profile exist since 22: `-mllvm -enable-machine-outliner=optimistic-pgo` or `conservative-pgo` ([LLVM 22 notes](https://releases.llvm.org/22.1.0/docs/ReleaseNotes.html)).
- `alwaysinline` no longer ignores different target features since 23 ([LLVM 23 notes](https://releases.llvm.org/23.1.0/docs/ReleaseNotes.html)).

**Two miscompiles on x86-64 with inline stack probes**

- Shrink-wrapping puts the probe loop where register r11 is live: since LLVM 17, through 23.1.4, frames above about 8 to 10 pages, x86-64 only ([rust issue 165204](https://github.com/rust-lang/rust/issues/165204)).
- With `"probe-stack"="inline-asm"` and an over-aligned local the prologue is missing, LLVM 23 ([rust issue 165958](https://github.com/rust-lang/rust/issues/165958)). Way around for both: `-mllvm -enable-shrink-wrap=false`. A21 and L23 accept this flag and `-enable-dfa-jump-thread=false` (own check).

### Inferences
- **The compiler emits `"probe-stack"="inline-asm"` for frames above 4 KiB, so both apply to its Linux x86-64 programs.** Either pass the flag on x86-64 or keep large values out of the frame. A test with a frame above 40 KiB and a live value across the prologue would show it.
- With one module for the whole program LTO adds nothing for own code; it would only matter for C libraries linked in.
- With `-mcpu=native` as an option on Linux AArch64 the user gets SVE and a real scheduling model instead of `generic`; on macOS `apple-m1` is already close.
- PGO fits this compiler well: it writes text IR and calls clang, so `-fprofile-generate` and `-fprofile-use` need no front-end work beyond stable function names. Expect 3 to 5 % for servers, more for large branchy programs.

### Gaps
- No good modern measurement of `-O2` against `-O3`, of Polly, or of SLP alone. BOLT does not support Mach-O, so nothing for macOS.
- Function multi-versioning: a Clang feature (`target_clones`); in text IR it needs an `ifunc` with a resolver written by the front end. Not studied in detail.
- Exact Phoronix averages could not be read (page refused).

## 11. What changed in LLVM 20 to 24, and which LLVM is in Xcode?

### Takeaway
A front end that writes text must hit the range from Apple clang 21 to LLVM 23, and soon 24. The old spelling is the safe one for `nocapture`, `llvm.lifetime` and `llvm.masked.load`; the double constants are the one old spelling with an announced end.

### Cited Findings

| Version | What matters for a front end | Source |
| --- | --- | --- |
| 20 | `captures(...)`, `icmp samesign` | [notes](https://releases.llvm.org/20.1.0/docs/ReleaseNotes.html) |
| 21 | `nocapture` becomes `captures(none)` (still read); `dead_on_return`; early-exit vectorizing on | [notes](https://releases.llvm.org/21.1.0/docs/ReleaseNotes.html) |
| 22 | `llvm.lifetime` only on `alloca`, no size; `ptrtoaddr`; masked load and store lose the align argument (old form upgraded) | [notes](https://releases.llvm.org/22.1.0/docs/ReleaseNotes.html) |
| 23 | `dereferenceable` only at definition; loop interchange and DFA jump threading on; old hex floats deprecated; `f0x`; fewer assume tags; flags on int-to-float | [notes](https://releases.llvm.org/23.1.0/docs/ReleaseNotes.html) |
| 24 git | `nofreeobj`; `llvm.umulh`, `llvm.smulh`; `optnone` implies `noinline`; `!nofree` renamed | [notes](https://llvm.org/docs/ReleaseNotes.html) |

- Newest Xcode: 27.3 (27C47), 14 December 2026 ([Apple releases](https://developer.apple.com/news/releases/)). Xcode 27 shipped clang-2100.3.34.1 ([Xcode 27](https://blakecrosley.com/blog/xcode-27-release)). The command line tools here have clang-2100.5.3.3; its linker reports "LTO support using: LLVM version 21.0.0", and it rejects everything new in 22 (own check). So Apple is **two major versions behind**.
- A library to compute the C ABI for front ends is only proposed ([RFC](https://discourse.llvm.org/t/rfc-an-abi-lowering-library-for-llvm/84495)); until then: look at what Clang does and copy it ([LLVM: the bad parts](https://www.npopov.com/2026/01/11/LLVM-The-bad-parts.html)).

**Accept or reject, own check:**

| IR | A21 | L23 |
| --- | --- | --- |
| all attributes of LLVM 18 to 21 in section 1, `nocapture`, `argmemonly` | ok | ok |
| 2-argument `llvm.lifetime`, old hex double, masked load with align argument | ok | ok (upgraded) |
| 1-argument `llvm.lifetime`, `ptrtoaddr`, `f0x...`, `dead_on_return(16)`, `nooutline`, `noipa`, `b64`, flags on `uitofp` | **error** | ok |
| load `!nofree`, assume `"noalias"` | ok | **error** |
| `nofreeobj`, assume `"range"` | **error** | **error** |
| `coldcc` on arm64 | **error** | **error** |

### Inferences
- Ask `clang --version` once and keep two numbers: LLVM ≥ 18 allows `writable`, ≥ 19 `range` and `getelementptr nuw`, ≥ 21 `dead_on_return`. For Apple's clang map 21 to LLVM 21; its earlier versions do not match LLVM's numbers in general.
- Below the gate leave the hint out. All of them are optional, so an old clang gets slower code, not wrong code.
- Replace the hex doubles now, since the decimal form is valid in every version.

### Gaps
- Which release removes the old hex form is not stated.

## 12. Table: hint, emitted already, worth adding, evidence

Sorted by my judgement of value against cost. "Own" = own compile-only check, no timing.

| Hint | Emitted today? | Worth adding? | Evidence |
| --- | --- | --- | --- |
| `writable` on `%ret` (18+) | no | **Yes, first** | Own: removes the copy from a temporary to the result on A21 and L23. No timing |
| `icmp ne i8 %b, 0` instead of `trunc ... to i1` for bools from arrays | no (`load i1`; #98 uses `trunc`) | **Yes, compare in #98** | Own: M1 16 against 2 items a round |
| Read the item ahead of the `if` when `check_ahead` proved the range; for doubles `select(c, x, -0.0)` | only where the program is written so | **Yes** | Own: SIMD on all targets; the project measured 7.5 to 0.5 cycles an item by hand |
| `nofree` on `&` and `mut` parameters (all versions) | no | **Yes** | Own: L23 stops hoisting without it; [PR 204795](https://github.com/llvm/llvm-project/pull/204795) |
| `noundef` on parameters and lengths, `!noundef` on loads (all versions) | no | **Yes**, not on the value of a failed result | Own: needed for the speculated read; Clang and rustc emit it everywhere |
| `allockind`, `"alloc-family"`, `noalias` result for boxes (15+) | no | **Yes**, not in profiled builds | Own: unused local boxes vanish. How often is unknown |
| Off switch for miscompiles: `-mllvm -enable-shrink-wrap=false` on x86-64, `-mllvm -enable-dfa-jump-thread=false` on LLVM 23 | no | **Yes, correctness** until fixed | [165204](https://github.com/rust-lang/rust/issues/165204), [165958](https://github.com/rust-lang/rust/issues/165958), [165528](https://github.com/rust-lang/rust/issues/165528) |
| Decimal or `bitcast` doubles instead of `0x...` | no | **Yes, before LLVM 24 or later** | [LangRef](https://llvm.org/docs/LangRef.html); own: exact on both |
| `range(i64 0, K)` on lengths (19+), `!range` on loaded lengths (all) | no | Yes, small | rustc emits it; PLDI: small on average |
| `align A` on view pointers (all) | no | Yes, small | Needed for speculated reads; PLDI: simdjson -13 % without |
| `getelementptr inbounds nuw` (19+), `add nuw nsw` on counters (all) | `inbounds` only | Yes, small | rustc does; dropping `inbounds` jpegxl -4 % |
| Search loops: run to `min(n, len)`, assume bundle, no check inside | partly (`check_ahead`) | Yes for M1 and x86-64-v3 | Own: SIMD only in that form |
| `x86-64-v3` or `-mcpu` offered prominently | only if the user passes it | Yes on x86-64 | Own: masked reads; Phoronix "slightly faster" |
| PGO as a build option | no | Yes, later | 3 to 5 % on servers, see section 10 |
| `reassoc nsz arcp contract` per operation | no | Yes, as opt-in only | Rust `algebraic_*`; own: SIMD sums |
| Assume `align` + `dereferenceable` for conditional reads | no | Only i32 and x86-64 | Own: M1 cost model refuses i64 |
| `captures(address, read_provenance)` (20+) | no (`nocapture` or nothing) | Only for borrows that are returned | rustc emits it; no gain measured |
| `dead_on_return` on by-value structs (21+) | no | Low | [PR 145093](https://github.com/rust-lang/rust/pull/145093): neutral |
| `dead_on_unwind` | no | No, everything is `nounwind` | Own |
| Finer TBAA | two leaf types | Low, try on nested boxes | PLDI: TBAA off made fftw 3 % faster |
| `llvm.lifetime`, 2-argument form | no | Only for smaller frames | No measurement found |
| `nonnull` on views | no | Only if empty arrays are never null | UB otherwise |
| `initializes` (19+) | no | No, LLVM infers it for internal functions | Own: seen in Swift's output; no gain found |
| `noalias` on borrows and `%ret` | **yes** | keep | rustc: 0 to 5 %, single loops 15 % |
| `readonly`, `dereferenceable`, `align` on borrows | **yes** | keep | PLDI |
| `!prof` weights, `cold` functions | **yes** | keep | Performance tips |
| `preserve_mostcc` for slow paths | **yes** | keep | No outside measurement found |
| `"deopt"` bundles on calls that may fail | **yes** | keep | Own: change nothing |
| `sret` | no | No | Own: does not help without `writable` |
| `fastcc` | no | No | Own: same registers on arm64 |
| `coldcc` | no | **Never** | Own: backend error on arm64 |
| `nnan`, `ninf` | no | **Never by default** | Poison, [LangRef](https://llvm.org/docs/LangRef.html) |
| assume `"noalias"`, load `!nofree` | no | **Never** | Own: error in L23 |
| `preserve_nonecc` + `musttail` for interpreters | `musttail` for drops | Only on demand | CPython 0 to 5 % |
| `-O2` instead of `-O3`, Polly, MLGO, HotColdSplit | no | No | No gain found that fits here |
