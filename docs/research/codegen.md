# Code generation and optimization: research notes

Hypothesis tested: emit textual LLVM IR, whole program in one module, compile with `clang -O3`, no optimizer of our own except for facts LLVM cannot know.
Measured on Apple M1 Max, macOS 27.0 (26A428). **The machine was shared: load average was 5 to 27 during runs.** Tables show medians; minima are in the raw outputs (`exp/c/homebrew22.txt`, `exp/c/apple.txt`, `exp/a/json/`). Compare numbers within a table, not across tables.
Anything marked UNVERIFIED was not checked in source or measured.

## Corrections, 23 December 2026

A second round of research found these. The text below is unchanged.

- **Loops that stop early (section 1).** LLVM's main branch vectorises more of them than 22.1.8: with stores ([#205109](https://github.com/llvm/llvm-project/pull/205109)) and with reductions ([#232959](https://github.com/llvm/llvm-project/pull/232959), [#233139](https://github.com/llvm/llvm-project/pull/233139)). Loads that may fault are [still open](https://github.com/llvm/llvm-project/pull/180039).
- **Zig not vectorising (section 2).** Its IR does vectorise when `zig cc -O3` compiles it, so the cause is how Zig sets up the passes ([lunebit, finding 4](https://github.com/lunebit/mojo-rust-zig-bench), one author).
- **"Any form of panic works" (verdict 6)** holds for the loops tested here, not in general. In a merge sort, checks with different panic locations could not be merged, which blocked conditional moves ([Davis et al., 6.2.3](https://arxiv.org/pdf/2611.33490)).
- **Two versions of a loop, one without checks (verdict 2).** The same paper has a design with exact panics: selection sort from 2.95x to 1.00x of C, a merge sort from 1.43x to 0.91x. Try it by hand before building it.
- **Alias tags matter most for arrays of arrays**, where the header of an inner row cannot be read once before the loop. Restructuring a matrix multiplication by hand gave 1.30x (same paper). Tags have not been measured there.

## 0. Pinned sources and versions

| Project | Version | Commit | Base URL |
|---|---|---|---|
| LLVM | 22.1.8 (Homebrew `llvm@22`) | ca7933e47d3a3451d81e72ac174dcb5aa28b59d1 | https://github.com/llvm/llvm-project/blob/ca7933e47d3a3451d81e72ac174dcb5aa28b59d1/llvm/ |
| Rust | 1.100.0 (bundles LLVM 23.1.5) | 0ef1bc386059596dada8fb65b50425aab2ea637a | https://github.com/rust-lang/rust/blob/0ef1bc386059596dada8fb65b50425aab2ea637a/ |
| Go | 1.26.4 | a9ce111d580581fb925ae88f125c69b7d93504ea | https://github.com/golang/go/blob/a9ce111d580581fb925ae88f125c69b7d93504ea/ |
| Wasmtime/Cranelift | 52.0.1 / 0.139.1, regalloc2 0.15.4 | f2806c6e85233af950703a0b7df4a804458563ed | https://github.com/bytecodealliance/wasmtime/blob/f2806c6e85233af950703a0b7df4a804458563ed/ |
| Zig | 0.17.1 | be248cc1fdc3cc654f9ec8ba68514bcb93b204fe | https://codeberg.org/ziglang/zig/src/commit/be248cc1fdc3cc654f9ec8ba68514bcb93b204fe/ |

Also used: Apple clang 21.0.0 (clang-2100.3.34.2), Apple ld-27037.1, lld@22 22.1.8, hyperfine 2.0.0. Which upstream LLVM Apple clang 21 is based on: UNVERIFIED.

## 1. LLVM source findings

**Default pipeline** ([PassBuilderPipelines.cpp](https://github.com/llvm/llvm-project/blob/ca7933e47d3a3451d81e72ac174dcb5aa28b59d1/llvm/lib/Passes/PassBuilderPipelines.cpp))
- ConstraintElimination is on by default ([#L280-L283](https://github.com/llvm/llvm-project/blob/ca7933e47d3a3451d81e72ac174dcb5aa28b59d1/llvm/lib/Passes/PassBuilderPipelines.cpp#L280-L283)) and runs before the loop passes ([#L659-L660](https://github.com/llvm/llvm-project/blob/ca7933e47d3a3451d81e72ac174dcb5aa28b59d1/llvm/lib/Passes/PassBuilderPipelines.cpp#L659-L660)). IndVarSimplify runs in the second loop pipeline ([#L701](https://github.com/llvm/llvm-project/blob/ca7933e47d3a3451d81e72ac174dcb5aa28b59d1/llvm/lib/Passes/PassBuilderPipelines.cpp#L701)). LoopVectorize runs later, in `addVectorPasses` ([#L1322](https://github.com/llvm/llvm-project/blob/ca7933e47d3a3451d81e72ac174dcb5aa28b59d1/llvm/lib/Passes/PassBuilderPipelines.cpp#L1322)).
- IRCE is **not** in the default pipeline. It exists only as an opt-in pass name: [PassRegistry.def#L460](https://github.com/llvm/llvm-project/blob/ca7933e47d3a3451d81e72ac174dcb5aa28b59d1/llvm/lib/Passes/PassRegistry.def#L460). LLVM's own frontend guide says so and suggests it for range-checked languages: [PerformanceTips.rst#L289-L290](https://github.com/llvm/llvm-project/blob/ca7933e47d3a3451d81e72ac174dcb5aa28b59d1/llvm/docs/Frontend/PerformanceTips.rst#L289-L290).

**Who removes bounds checks**
- ConstraintElimination ([ConstraintElimination.cpp](https://github.com/llvm/llvm-project/blob/ca7933e47d3a3451d81e72ac174dcb5aa28b59d1/llvm/lib/Transforms/Scalar/ConstraintElimination.cpp)): linear facts from dominating branches, `llvm.assume`, min/max. Induction facts come only from a loop header that ends in an `eq`/`ne` compare with a loop-invariant bound ([#L965-L1000](https://github.com/llvm/llvm-project/blob/ca7933e47d3a3451d81e72ac174dcb5aa28b59d1/llvm/lib/Transforms/Scalar/ConstraintElimination.cpp#L965-L1000)), step 1 or a provable multiple.
- IndVarSimplify ([IndVarSimplify.cpp](https://github.com/llvm/llvm-project/blob/ca7933e47d3a3451d81e72ac174dcb5aa28b59d1/llvm/lib/Transforms/Scalar/IndVarSimplify.cpp)): `optimizeLoopExits` ([#L1650](https://github.com/llvm/llvm-project/blob/ca7933e47d3a3451d81e72ac174dcb5aa28b59d1/llvm/lib/Transforms/Scalar/IndVarSimplify.cpp#L1650)) and `predicateLoopExits` ([#L1838](https://github.com/llvm/llvm-project/blob/ca7933e47d3a3451d81e72ac174dcb5aa28b59d1/llvm/lib/Transforms/Scalar/IndVarSimplify.cpp#L1838)) rewrite a per-iteration check into a loop-invariant one. `predicateLoopExits` skips an exit whose block has phis ([#L1885](https://github.com/llvm/llvm-project/blob/ca7933e47d3a3451d81e72ac174dcb5aa28b59d1/llvm/lib/Transforms/Scalar/IndVarSimplify.cpp#L1885)); in a loop with stores it also requires the exit block to hold only `unreachable` and calls that touch inaccessible memory ([#L1820-L1836](https://github.com/llvm/llvm-project/blob/ca7933e47d3a3451d81e72ac174dcb5aa28b59d1/llvm/lib/Transforms/Scalar/IndVarSimplify.cpp#L1820-L1836), [#L2010](https://github.com/llvm/llvm-project/blob/ca7933e47d3a3451d81e72ac174dcb5aa28b59d1/llvm/lib/Transforms/Scalar/IndVarSimplify.cpp#L2010)).
- Traced with `opt -passes='default<O3>' -print-changed=quiet`: for `i<n` plus `i<len`, IndVarSimplify makes the check loop-invariant and LoopVectorize then vectorizes. When `n` *is* `len`, EarlyCSE folds the check to `true`.
- If the panic call takes `i` as an argument in a loop with stores, the check stays loop-varying, but the loop **still vectorizes** (table 3c). All exit counts are computable, so it never enters the restrictive early-exit path.

**What blocks LoopVectorize** ([LoopVectorizationLegality.cpp](https://github.com/llvm/llvm-project/blob/ca7933e47d3a3451d81e72ac174dcb5aa28b59d1/llvm/lib/Transforms/Vectorize/LoopVectorizationLegality.cpp)). The early-exit path is entered only when some exit count is *not computable* ([#L2023-L2045](https://github.com/llvm/llvm-project/blob/ca7933e47d3a3451d81e72ac174dcb5aa28b59d1/llvm/lib/Transforms/Vectorize/LoopVectorizationLegality.cpp#L2023-L2045)). It then rejects:
- reductions or recurrences ([#L1709-L1715](https://github.com/llvm/llvm-project/blob/ca7933e47d3a3451d81e72ac174dcb5aa28b59d1/llvm/lib/Transforms/Vectorize/LoopVectorizationLegality.cpp#L1709-L1715)); more than one uncountable exit ([#L1735-L1741](https://github.com/llvm/llvm-project/blob/ca7933e47d3a3451d81e72ac174dcb5aa28b59d1/llvm/lib/Transforms/Vectorize/LoopVectorizationLegality.cpp#L1735-L1741)); an early exit that is not the latch's only predecessor ([#L1760-L1766](https://github.com/llvm/llvm-project/blob/ca7933e47d3a3451d81e72ac174dcb5aa28b59d1/llvm/lib/Transforms/Vectorize/LoopVectorizationLegality.cpp#L1760-L1766))
- any store ([#L2053-L2060](https://github.com/llvm/llvm-project/blob/ca7933e47d3a3451d81e72ac174dcb5aa28b59d1/llvm/lib/Transforms/Vectorize/LoopVectorizationLegality.cpp#L2053-L2060), after partial support at [#L1837](https://github.com/llvm/llvm-project/blob/ca7933e47d3a3451d81e72ac174dcb5aa28b59d1/llvm/lib/Transforms/Vectorize/LoopVectorizationLegality.cpp#L1837))
- loads that might fault: [LoopVectorize.cpp#L9749-L9754](https://github.com/llvm/llvm-project/blob/ca7933e47d3a3451d81e72ac174dcb5aa28b59d1/llvm/lib/Transforms/Vectorize/LoopVectorize.cpp#L9749-L9754). Provable via `dereferenceable` assumes, if alignment is also known: [Loads.cpp#L35-L67](https://github.com/llvm/llvm-project/blob/ca7933e47d3a3451d81e72ac174dcb5aa28b59d1/llvm/lib/Analysis/Loads.cpp#L35-L67), [#L289](https://github.com/llvm/llvm-project/blob/ca7933e47d3a3451d81e72ac174dcb5aa28b59d1/llvm/lib/Analysis/Loads.cpp#L289)

**Hoisting a reloaded length**: LICM moves a load that is not guaranteed to execute only if it is safe to speculate ([LICM.cpp#L1730-L1736](https://github.com/llvm/llvm-project/blob/ca7933e47d3a3451d81e72ac174dcb5aa28b59d1/llvm/lib/Transforms/Scalar/LICM.cpp#L1730-L1736)), which for loads means dereferenceable **and aligned** ([ValueTracking.cpp#L7167](https://github.com/llvm/llvm-project/blob/ca7933e47d3a3451d81e72ac174dcb5aa28b59d1/llvm/lib/Analysis/ValueTracking.cpp#L7167)).

**Frontend guidance worth following** ([PerformanceTips.rst](https://github.com/llvm/llvm-project/blob/ca7933e47d3a3451d81e72ac174dcb5aa28b59d1/llvm/docs/Frontend/PerformanceTips.rst)): always emit datalayout and triple ([#L37](https://github.com/llvm/llvm-project/blob/ca7933e47d3a3451d81e72ac174dcb5aa28b59d1/llvm/docs/Frontend/PerformanceTips.rst#L37)); no first-class aggregates ([#L70](https://github.com/llvm/llvm-project/blob/ca7933e47d3a3451d81e72ac174dcb5aa28b59d1/llvm/docs/Frontend/PerformanceTips.rst#L70)); avoid overflow intrinsics ([#L202](https://github.com/llvm/llvm-project/blob/ca7933e47d3a3451d81e72ac174dcb5aa28b59d1/llvm/docs/Frontend/PerformanceTips.rst#L202)); use `llvm.assume` sparingly ([#L204](https://github.com/llvm/llvm-project/blob/ca7933e47d3a3451d81e72ac174dcb5aa28b59d1/llvm/docs/Frontend/PerformanceTips.rst#L204)).
Attribute semantics: [LangRef.rst](https://github.com/llvm/llvm-project/blob/ca7933e47d3a3451d81e72ac174dcb5aa28b59d1/llvm/docs/LangRef.rst): `noalias` [#L1471](https://github.com/llvm/llvm-project/blob/ca7933e47d3a3451d81e72ac174dcb5aa28b59d1/llvm/docs/LangRef.rst#L1471), `captures(...)` [#L1497](https://github.com/llvm/llvm-project/blob/ca7933e47d3a3451d81e72ac174dcb5aa28b59d1/llvm/docs/LangRef.rst#L1497) (replaces `nocapture`), `nofree` [#L1533](https://github.com/llvm/llvm-project/blob/ca7933e47d3a3451d81e72ac174dcb5aa28b59d1/llvm/docs/LangRef.rst#L1533), `nonnull` [#L1554](https://github.com/llvm/llvm-project/blob/ca7933e47d3a3451d81e72ac174dcb5aa28b59d1/llvm/docs/LangRef.rst#L1554), `dereferenceable` [#L1565](https://github.com/llvm/llvm-project/blob/ca7933e47d3a3451d81e72ac174dcb5aa28b59d1/llvm/docs/LangRef.rst#L1565), `noundef` [#L1635](https://github.com/llvm/llvm-project/blob/ca7933e47d3a3451d81e72ac174dcb5aa28b59d1/llvm/docs/LangRef.rst#L1635), `range` [#L1862](https://github.com/llvm/llvm-project/blob/ca7933e47d3a3451d81e72ac174dcb5aa28b59d1/llvm/docs/LangRef.rst#L1862), `alloc-family` [#L2043](https://github.com/llvm/llvm-project/blob/ca7933e47d3a3451d81e72ac174dcb5aa28b59d1/llvm/docs/LangRef.rst#L2043), `allockind` [#L2051](https://github.com/llvm/llvm-project/blob/ca7933e47d3a3451d81e72ac174dcb5aa28b59d1/llvm/docs/LangRef.rst#L2051), `allocsize` [#L2079](https://github.com/llvm/llvm-project/blob/ca7933e47d3a3451d81e72ac174dcb5aa28b59d1/llvm/docs/LangRef.rst#L2079), `memory(...)` [#L2183](https://github.com/llvm/llvm-project/blob/ca7933e47d3a3451d81e72ac174dcb5aa28b59d1/llvm/docs/LangRef.rst#L2183), assume bundles [#L3048](https://github.com/llvm/llvm-project/blob/ca7933e47d3a3451d81e72ac174dcb5aa28b59d1/llvm/docs/LangRef.rst#L3048), scoped noalias [#L7317](https://github.com/llvm/llvm-project/blob/ca7933e47d3a3451d81e72ac174dcb5aa28b59d1/llvm/docs/LangRef.rst#L7317).

## 2. Other compilers

**rustc**
- Slices are two scalars, not a struct. Actual IR from `rustc -O -C no-prepopulate-passes` for `&[i32]`:
  `ptr noalias nofree noundef nonnull readonly align 4 captures(address, read_provenance) %a.0, i64 noundef range(i64 0, 2305843009213693952) %a.1`. `&mut [i32]` is the same minus `readonly`/`captures`.
- `noalias` for frozen `&T`, `&mut T` (Unpin) and Box; never in return position for references ([abi.rs#L362-L377](https://github.com/rust-lang/rust/blob/0ef1bc386059596dada8fb65b50425aab2ea637a/compiler/rustc_ty_utils/src/abi.rs#L362-L377)). `dereferenceable` is emitted only together with nofree, because LLVM's version implies it ([abi.rs#L81-L92](https://github.com/rust-lang/rust/blob/0ef1bc386059596dada8fb65b50425aab2ea637a/compiler/rustc_codegen_llvm/src/abi.rs#L81-L92)).
- Allocator: `noalias` return, `allockind`, `allocsize`, `alloc-family`, `allocptr` on free ([attributes.rs#L483](https://github.com/rust-lang/rust/blob/0ef1bc386059596dada8fb65b50425aab2ea637a/compiler/rustc_codegen_llvm/src/attributes.rs#L483), [#L597-L650](https://github.com/rust-lang/rust/blob/0ef1bc386059596dada8fb65b50425aab2ea637a/compiler/rustc_codegen_llvm/src/attributes.rs#L597-L650)).
- Niches: with one tagged variant the discriminant read is a single `icmp eq tag, niche_start` ([operand.rs#L523-L569](https://github.com/rust-lang/rust/blob/0ef1bc386059596dada8fb65b50425aab2ea637a/compiler/rustc_codegen_ssa/src/mir/operand.rs#L523-L569)). `Option<&T>` is `dereferenceable_or_null`; `Option<bool>` is `i8 range(i8 0, 3)`. Loads carry `!range`, `!noundef`, `!nonnull`, `!align` ([builder.rs#L750-L785](https://github.com/rust-lang/rust/blob/0ef1bc386059596dada8fb65b50425aab2ea637a/compiler/rustc_codegen_llvm/src/builder.rs#L750-L785)).
- Bounds failure: plain `cond_br` to a cold block calling `panic_bounds_check(index, len, location)`, no `expect` ([block.rs#L781-L808](https://github.com/rust-lang/rust/blob/0ef1bc386059596dada8fb65b50425aab2ea637a/compiler/rustc_codegen_ssa/src/mir/block.rs#L781-L808)).
- `rustc -O` does **not** vectorize `a.iter().position(..)`, nor `a[i]+b[i]` with `-C overflow-checks=on` (checked: no vector types in the output IR).

**Cranelift**
- The mid-end is an acyclic e-graph: GVN, rewrite rules, alias analysis, LICM. It runs only when `opt_level != none` ([context.rs#L195](https://github.com/bytecodealliance/wasmtime/blob/f2806c6e85233af950703a0b7df4a804458563ed/cranelift/codegen/src/context.rs#L195)). LICM setting: [settings.rs#L71](https://github.com/bytecodealliance/wasmtime/blob/f2806c6e85233af950703a0b7df4a804458563ed/cranelift/codegen/meta/src/shared/settings.rs#L71). Two register allocators, `backtracking` and `single_pass` ([#L34](https://github.com/bytecodealliance/wasmtime/blob/f2806c6e85233af950703a0b7df4a804458563ed/cranelift/codegen/meta/src/shared/settings.rs#L34)).
- No loop vectorizer or unroller: a recursive text search of `cranelift/codegen/src` for `unroll|vectoriz` finds no loop transform (only stack-probe unrolling, NaN handling and comments). [compare-llvm.md#L97](https://github.com/bytecodealliance/wasmtime/blob/f2806c6e85233af950703a0b7df4a804458563ed/cranelift/docs/compare-llvm.md#L97) says Cranelift does no mid-level optimization; that is stale, given `egraph/` and `opts/*.isle`.

**Go**
- BCE is one pass, `prove` ([prove.go#L1496](https://github.com/golang/go/blob/a9ce111d580581fb925ae88f125c69b7d93504ea/src/cmd/compile/internal/ssa/prove.go#L1496)): a fact table over dominating branches plus induction-variable ranges ([#L2167](https://github.com/golang/go/blob/a9ce111d580581fb925ae88f125c69b7d93504ea/src/cmd/compile/internal/ssa/prove.go#L2167)).
- The full pass list ([compile.go#L457-L516](https://github.com/golang/go/blob/a9ce111d580581fb925ae88f125c69b7d93504ea/src/cmd/compile/internal/ssa/compile.go#L457-L516)) has no loop vectorizer, no unroller and no LICM; "loop rotate" is the only loop-shape pass. My reading: this, more than missed BCE, is why Go trails. Measured: `for range` with the check eliminated is no faster than the checked loop (table 3b).

**Zig**
- LLVM is always chosen for release builds. In debug the self-hosted backend is used only where it is "as robust as LLVM" ([Config.zig#L358-L370](https://codeberg.org/ziglang/zig/src/commit/be248cc1fdc3cc654f9ec8ba68514bcb93b204fe/src/Compilation/Config.zig#L358-L370)). That list is x86_64 ELF and SPIR-V, **not aarch64 macOS** ([target.zig#L311-L334](https://codeberg.org/ziglang/zig/src/commit/be248cc1fdc3cc654f9ec8ba68514bcb93b204fe/src/target.zig#L311-L334)), so on this Mac Zig debug builds default to LLVM too.
- Self-hosted x86_64 codegen is 192,827 lines (`src/codegen/x86_64/CodeGen.zig`), aarch64 `Select.zig` 12,530. That is the price of a second native backend.
- Incremental compilation works only with `-fincremental` ([Compilation.zig#L1371-L1373](https://codeberg.org/ziglang/zig/src/commit/be248cc1fdc3cc654f9ec8ba68514bcb93b204fe/src/Compilation.zig#L1371-L1373)).
- ReleaseSafe versus ReleaseFast is a frontend choice: `wantSafety` is true for debug/safe, false for fast/small ([Sema.zig#L548-L556](https://codeberg.org/ziglang/zig/src/commit/be248cc1fdc3cc654f9ec8ba68514bcb93b204fe/src/Sema.zig#L548-L556)). Both go through LLVM.
- One-function object: 3.3 KB in ReleaseFast, 2.4 MB in ReleaseSafe. Likely cause is the default panic handler and its formatting code (UNVERIFIED). Keep our panic runtime tiny.
- Observed and unexplained: ReleaseFast unrolled but did not vectorize a plain `+%=` sum over a slice.

## 3. Experiments

Scripts and inputs: `exp/` next to this file (`a/` latency, `b/` Cranelift, `c/` bounds checks, `other/` rustc, Go, Zig).

### 3a. Compile latency

Input: C generator (`a/genc.py`, 10 function families, internal linkage, all reachable from main) lowered at `-O0` with optnone disabled, so IR is alloca-heavy like a naive frontend's. Synthetic, not a real program.
Command: `<clang> -Wno-override-module -O{0,1,2,3} -c X.ll -o x.o` under `hyperfine -N`, 15 runs (10 for the two largest). Wall-clock median in ms.

| Input (.ll lines) | Apple O0 | O1 | O2 | O3 | llvm@22 O0 | O1 | O2 | O3 |
|---|---|---|---|---|---|---|---|---|
| empty module (1) | 13.6 | 13.2 | 13.1 | 13.4 | 45.5 | 46.8 | 46.7 | 50.3 |
| 62 | 16.4 | 16.7 | 18.8 | 19.4 | 52.6 | 49.3 | 52.7 | 53.2 |
| 2,053 | 20.1 | 46.0 | 51.6 | 51.3 | 53.5 | 86.5 | 92.1 | 91.8 |
| 19,667 | 62.5 | 278 | 325 | 335 | 104 | 401 | 442 | 455 |
| 194,153 | 479 | - | - | 3250 | 622 | - | - | 4148 |

(19,667-line O3 is from a rerun; the first run was disturbed: 360 / 648.)
- **Linear in size**: about 16.5 µs per IR line at O3 and 2.4 µs at O0 (Apple clang, startup subtracted).
- Homebrew clang pays about 32 ms more startup and, with startup subtracted, is about 27% slower at O3 on the two largest inputs. The `/usr/bin/clang` shim adds roughly 12 ms per compile over the real path (`xcrun -f clang`; noisy run): resolve it once and cache it.
- **Text parsing is not the bottleneck**: 19,667 lines take 8 ms longer as `.ll` than as `.bc` (`opt -passes=verify`, 33.9 vs 26.1 ms).
- Turning off loop and SLP vectorization saves about 1% (450 vs 455 ms).
- `-ftime-report`, 19,667 lines, O3: optimizer 43%, machine code generation 55%. Largest single passes: AArch64 instruction selection 17.5%, InstCombine 12.9%. O0: machine code generation 88%, front end (parse) 11%.

Link (20 runs, median ms):

| Object | Apple ld | ld64.lld | via clang + Apple ld | via clang + lld |
|---|---|---|---|---|
| 62-line | 26.3 | 42.3 | 33.7 | 48.9 |
| 19,667-line | 26.9 | 42.7 | 34.1 | 49.5 |
| 194,153-line (778 KB) | 28.7 | 45.5 | 34.7 | 53.0 |

Link cost is flat here, and Apple ld beats lld. End to end `.ll` to executable, Apple clang: 62 lines 42.7 (O0) / 47.2 (O3) ms; 2,053 lines 47.8 / 80.9 ms.

### 3b. Cranelift versus LLVM

Setup worked (cranelift-object, linked to the same C driver; first `cargo build` took about 3 min). Compile time is **in-process** for both: LLVM through its C API (parse a 194-line `.ll`, `default<Ox>`, emit object to memory), 200 iterations. Not identical work: Cranelift gets hand-built SSA through its builder and never parses text. Run-time objects for LLVM came from `clang -Ox -c k.c`, not from that `.ll`.

| | LLVM O0 | O1 | O2 | O3 | Cranelift none | Cranelift speed |
|---|---|---|---|---|---|---|
| compile 3 kernels, median µs | 1103 | 6165 | 8294 | 8636 | 71 | 97 |
| i32 sum, ns/elem | 0.956 | 0.378 | 0.048 | 0.038 | 0.642 | 0.323 |
| matmul 200x200 f64, ms | 27.3 | 6.25 | 6.46 | 6.28 | 6.88 | 5.86 |
| fib(32), ms | 11.8 | 6.07 | 6.76 | 6.58 | 10.6 | 10.6 |

Whole process, 20 runs: Cranelift binary 3.1-3.3 ms, llvm@22 clang 46.5 (O0) / 54.6 (O3) ms.
- Cranelift `speed` compiles about 90x faster than O3 and about 11x faster than O0. Its code is about 8x slower where vectorization matters, 1.6x slower on fib, and about equal on matmul.
- Disassembly: LLVM O3 turned one of fib's two recursive calls into a loop, Cranelift makes both. LLVM's matmul inner loop is scalar too, but uses `fmadd` (C default contraction) where Cranelift emits separate multiply and add, so that row is not the same FP semantics. Why Cranelift is slightly faster there: UNVERIFIED.
- Even Cranelift `none` beats LLVM O0 at run time, partly because the O0 input keeps every local in an alloca.
- Go 1.26.4, same kernels (10 runs): sum 0.325, `range` sum 0.325, add 0.485, add with `b=b[:len(a)]` 0.348 ns/elem; matmul 9.04 ms; fib 7.45 ms.

### 3c. Bounds checks: formulation, vectorized?, ns/elem

Frontend-style IR: allocas, header-tested loop, `cond_br` to a cold `noreturn` panic. 4096 i32 elements, kernel in its own object, no LTO. Each value: median over 5 process runs of the median of 400 samples. `-O3`, llvm@22. **Apple clang 21 gives the same vectorized/not result on every row of the first table.** Rows marked with several forms had the same result for each.

| Kernel | Formulation | Vec? | ns/elem |
|---|---|---|---|
| sum | no check (baseline) | yes | 0.039 |
| sum | `i < len` check, 18 variants: panic with/without args, trap, i32/u32/i64 index, wrapping/nsw/checked increment, unsigned or signed two-compare, assume, length reloaded | yes, all | 0.038-0.039 |
| sum | **overflow-checked i32 add**, no bounds check | **no** | 0.333 |
| sum | overflow-checked add plus bounds check | **no** | 0.497 |
| sum f64 | strict FP (ordered reduction) | in name only | 0.955 |
| sum f64 | `fadd reassoc nsz contract` | yes | 0.118 |
| a[i]+=b[i] | no check (baseline) | yes | 0.064 |
| a[i]+=b[i] | both checks, by-value ptr+len: any panic form (even `free()` first), any index type, with or without `noalias` | yes, all | 0.063-0.066 |
| a[i]+=b[i] | ptr+len loaded once at entry | yes | 0.064 |
| a[i]+=b[i] | reloaded each iteration, header `noalias dereferenceable(16)`, **no `align 8`** | **no** | 0.586 |
| a[i]+=b[i] | same plus alias.scope, or TBAA, or `!invariant.load` | **no** | 0.586 |
| a[i]+=b[i] | reloaded, header `noalias dereferenceable(16) align 8` | yes | 0.064 |
| a[i]+=b[i] | reloaded, `dereferenceable(16) align 8`, no `noalias` | **no** | 0.687 |
| a[i]+=b[i] | previous row plus alias.scope, TBAA or `!invariant.load` | yes | 0.064 |

So for a reloaded length two facts are needed: *not aliased by the store* **and** *speculatable* (`dereferenceable` + `align`). Without `noalias` on data pointers LLVM adds a runtime overlap check once per loop entry; its cost for short loops is unmeasured.

**Ablation** (classification only, both compilers, on `a_inacc`, `a_i32_wrap_inacc`, `a_reload_align`, `s_ult_panicargs`): removing GEP `inbounds`/`nuw`, `noundef`, increment `nsw`/`nuw`, or `nounwind`, singly or (except `nounwind`) together, changed nothing: all still vectorize.

Harder patterns (written in C with explicit checks, same harness; times are llvm@22). Apple clang 21 gives the same yes/no for every row and every C-level fix, except the unchecked indirect sum, which only llvm@22 vectorizes. IRCE was tested with llvm@22 only:

| Pattern | Vec? | ns/elem | Fix tested |
|---|---|---|---|
| stencil a[i-1]+a[i]+a[i+1], 4 checks; i64, i32 nsw, wrapping or checked index | yes | 0.09 | not needed |
| flattened row `y*w+x` | yes | 0.21 | not needed |
| reverse loop, `n` unrelated to `len` | **no** | 0.449 | one check before the loop: 0.061; IRCE: 0.064 |
| conditional store `if (a[i]>3) b[i]=a[i]` | **no** | 0.481 | split loop at `min(n,la,lb)`: 0.213; IRCE: 0.239 |
| a[i]=a[i]+b[i] with overflow panic | **no** | 0.482 | sticky flag, plain xor test, panic after loop: 0.102 |
| same sticky flag but `sadd.with.overflow` | **no** | 0.473 | do not use the intrinsic here |
| i32 sum accumulated in i64, checked after loop | yes | 0.081 | changes semantics: ignores overflow in partial sums |
| step 2, `n` unrelated to `len` | **no** | 0.162 | none found (IRCE did not help) |
| indirect a[b[i]] | **no** | 0.481 | check is really needed; unchecked 0.170 |
| push with capacity check | **no** | 0.588 | none tried |
| search `a[i]==x` over `0..len` | **no** | 0.333 | `range` on len + assume bundle: **0.118** (0.167 with a redundant check); also works on Apple clang |
| search over `0..n` with check | **no** | 0.48 | none found: two exits |

IRCE pipeline tested: `opt -irce-skip-profitability-checks -irce-allow-unsigned-latch -passes='function(sroa,lower-expect,simplifycfg,instcombine,loop-simplify,loop(loop-rotate),loop-mssa(licm),lcssa,irce),default<O3>'`. It also turned a checked copy loop into `memcpy`. It did not rescue the reload or overflow rows. Xcode ships no `opt`, `llc` or `lld`.

## 4. Verdict

**Yes: textual LLVM IR as the only backend, compiled with `clang -O3`. But "no optimizer of our own" does not fully hold.**
1. Text is cheap: 8 ms per 20k lines. Startup and code generation dominate, so bitcode or a linked libLLVM would mainly save the 13 ms startup, which matters only for tiny programs.
2. Ordinary bounds-checked loops need nothing from us. Overflow-checked loops, conditional stores and reverse loops with an unrelated bound do. For those, choose one: (a) loop versioning in our frontend, which needs induction-variable and side-effect analysis, a small loop optimizer; (b) ship `opt` with IRCE, which handles the last two but not overflow; (c) accept scalar code, 2x to 7x slower on these kernels. Recommended: (c) first, (a) when a real program needs it.
3. No second debug backend now. `clang -O0` takes 63 ms for 20k IR lines. Cranelift would remove most of that but not the 27 ms link. Revisit when real programs pass roughly 100k IR lines (about 0.25 s at O0 and 1.6 s at O3, interpolated).

**Latency budget** (Apple clang, one module, link included): hello world about 45 ms at any level; 2k IR lines 50 ms O0 / 80 ms O3; 20k lines 0.1 / 0.37 s; 200k lines 0.5 / 3.3 s. IR lines per source line in our language: UNVERIFIED, measure early. One module means one thread; splitting it, as rustc does, is the escape hatch and is untested here.

**What codegen must emit.** Tags: **[M]** made a measured difference here; **[S]** supported by LLVM source or docs, no effect seen or not measured; **[R]** copied from rustc, unmeasured.
1. **[S]** `target datalayout` and `target triple`; `internal` linkage except `main`; allocas in the entry block; load and pass fields, not whole structs.
2. **[M]** No vendor string attributes. Apple's `"probe-stack"="__chkstk_darwin"` makes llvm@22 abort ("Unsupported stack probing method").
3. **[M]** Arrays and slices as two SSA values, ptr and len. If the callee holds a header pointer, load both **once before the loop**. That vectorized with no header attributes at all. *Requires:* nothing in the loop can resize or free the array.
4. **[M]** If the header must be reloaded inside a loop, both facts are needed:
   - speculatable: `align 8 dereferenceable(16)`. `dereferenceable` without `align` silently did nothing (9x slower).
   - not aliased by element stores: `noalias` on the header parameter, or header loads in an `!alias.scope` that element accesses name in `!noalias`, or TBAA.
   *Requires:* the header is not freed while the function runs (`dereferenceable` implies nofree, so rustc withholds it for Box), and no element store can ever write a header. Otherwise this is undefined behaviour, not a missed optimization. Owned, growable arrays should use item 3.
5. **[M]** `range(i64 0, 2^63/sizeof(T))` on the length parameter. Needed for item 7. *Requires:* the allocator refuses larger arrays and no length is ever negative.
6. **[M: any form works]** Bounds check: `icmp ult i64 idx, len`, then `br` to a cold block that calls a `cold noreturn` function. i32, u32 or i64 index, wrapping or checked increment, and panic with or without index and length arguments all vectorize. Panic arguments cost at most about 3% at 4096 elements, near timer resolution; short loops are unmeasured. So report index and length.
7. **[M]** Search loops (`indexOf`, `find`, `includes`), 2.8x faster: just before the loop, `call void @llvm.assume(i1 true) ["align"(ptr %p, i64 A), "dereferenceable"(ptr %p, i64 %bytes)]` with `%bytes = shl nuw nsw i64 %len, k`. *Requires:* iterate to `len` itself, all `len` elements are allocated, and nothing between the assume and the loop can free. Only in these library loops, since LLVM advises against broad use of assume.
8. **[M]** Overflow checks are the expensive safety feature, not bounds checks: about 8x on i32 sums and elementwise adds. Elementwise fix, 4.7x faster: wrapping add, OR `(a^r)&(b^r)` into a flag, panic after the loop. *Requires:* panics abort (partial writes are otherwise visible) and the loop has no other observable effect. Do not use `sadd.with.overflow` for this. I found no semantics-preserving fix for sums, so offer explicit wrapping arithmetic. Checked *index* increments cost nothing.
9. **[M]** Floats strict by default; an explicit opt-in that emits `reassoc nsz contract` is 8x faster on sums.
10. **[M]** If we do loop versioning: one check before a reverse loop, or split at `min(n, len...)` and keep the checked loop as the tail.
11. **[S]** `noalias` on element pointers where ownership proves it. Without it LLVM adds one overlap check per loop entry; no difference at 4096 elements. *Requires:* no other access to memory that is modified during the call.
12. **[S]** GEP `inbounds nuw`, `noundef`, `nounwind`, `nsw`/`nuw` on increments: cheap and correct when true, but ablation showed no effect on these loops. Add them only where the language guarantees them.
13. **[R]** `!range`/`!noundef`/`!nonnull` on loads of enums and options; allocator `noalias` return, `allockind`, `allocsize`, `"alloc-family"`, `allocptr`. `nonnull` *requires* that empty arrays also carry a non-null pointer.

**IR version risk:** `captures(...)`, parameter `range`, GEP `nuw` and assume bundles were accepted by exactly two compilers here, Apple clang 21.0.0 and LLVM 22.1.8. Older versions are untested. Pin a minimum clang version and test it in CI.

**Not covered:** x86_64 and other CPUs; short loops; debug info cost; PGO; module splitting; real programs instead of the synthetic generator; the cost of many assumes in a large module; a call that may free between the assume and the loop (LLVM requires that nothing frees in between, [Loads.cpp#L56-L60](https://github.com/llvm/llvm-project/blob/ca7933e47d3a3451d81e72ac174dcb5aa28b59d1/llvm/lib/Analysis/Loads.cpp#L56-L60)).
