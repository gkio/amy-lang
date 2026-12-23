# Tagged unions and recursive types: source notes (2026-12-23)

Marks: [S] read in source or paper. [I] my inference. [M] my own measurement. UNVERIFIED = could not check.

Pins: Roc old `c1cb2159`, Roc new (Zig) `679ee0be`, Swift `6228f666`, rustc+clippy `69158f3c`, TypeScript v6.0.3 `050880ce`
(HEAD `89f33179` is the Go port, same rules in `tsc/internal/checker/flow.go`), oxc `989c22b9`, bumpalo `88246e78`, mimalloc `2ee7ccfd`,
Zig `18ce961f`, Koka `d370c014`, Lean `98d42f35`.

## 0. The rule I would implement instead

Size graph: nodes = structs and choices (`A | B`, `T | null`). Edge = "stored inline in". Arrays, maps, strings cut edges.

1. Flatten first. `Expr | null` is one choice {null, Num, Add}, not a choice around a choice.
2. Compute SCCs (Tarjan) on the monomorphized size graph, before any boxing. A struct on a cycle is "recursive".
3. Box a recursive struct in EVERY choice that has it as a member. Never box choice -> choice.
4. Remove those edges. If a cycle is left, it is made of struct fields only: infinite size, error, print the path.
5. "Can never be built" is a separate check, a least fixed point: a struct is buildable if all fields are, a choice if one member is;
   null, numbers, strings, arrays always are. Swift only finds the case where every payload directly contains the enum itself.
6. A second SCC pass over ALL ownership edges (arrays and maps included) decides which drops need bounded stack.

- [M] `union-experiments/rules.py`, 60,000 random type graphs of 1-4 structs: after step 3 all sizes are finite exactly if no struct-only cycle exists, 0 mismatches.
  Two easier-looking rules failed: "error if the SCC has no choice" (misses `struct D { a: A | D, b: D }`) and "never buildable if all members are boxed".
- [M] "Box only if this choice is reachable" (the tentative wording) is also always finite, but in 134 cases `C` and `C | null` box a member differently.
  Then passing a `C` where `C | null` is expected needs an allocation. Step 3 per struct avoids that.
- [I] Why the tentative wording ("T of `T | null` is boxed if the choice is reachable from it") is wrong:
  `struct Add { left: Expr | null }` puts Expr in a cycle with `Expr | null`. The rule then boxes Expr, which holds a boxed Add:
  two pointers, two allocations. It also contradicts "tag 0 is reserved, so `Union | null` needs no extra byte".
  Same for nested unions: `type Expr = Arith | Lit; type Arith = Add | Mul`.

## 1. Roc

Old compiler, `UnionLayout` ([enum](https://github.com/roc-lang/roc/blob/c1cb2159f9c74288b85baf538c208c282acb0e6e/crates/compiler/mono/src/layout.rs#L733-L780), [choice](https://github.com/roc-lang/roc/blob/c1cb2159f9c74288b85baf538c208c282acb0e6e/crates/compiler/mono/src/layout.rs#L4411-L4520)) [S]
- NonRecursive: inline payload + tag.
- Recursive: the WHOLE union is one heap pointer, every variant included (also leaves).
- NonNullableUnwrapped: one constructor, no tag.
- NullableUnwrapped: one empty tag + one other: null pointer, no tag. This is `Node | null`.
- NullableWrapped: one empty tag is null, the others carry a tag.
- The empty tag becomes null only if there are 2+ payload tags, or exactly one empty tag ([find_nullable_tag](https://github.com/roc-lang/roc/blob/c1cb2159f9c74288b85baf538c208c282acb0e6e/crates/compiler/mono/src/layout.rs#L4004-L4032)).
- Tag goes in pointer bits when `tags.len() < pointer width in bytes`, so up to 7 on 64 bit, 3 on 32 bit; else it is stored in the block
  ([rule](https://github.com/roc-lang/roc/blob/c1cb2159f9c74288b85baf538c208c282acb0e6e/crates/compiler/mono/src/layout.rs#L968-L1003)). For NullableWrapped the null tag is not counted.
- Every block has the size of the largest variant ([allocate_tag](https://github.com/roc-lang/roc/blob/c1cb2159f9c74288b85baf538c208c282acb0e6e/crates/compiler/gen_llvm/src/llvm/build.rs#L2524-L2583) gets all tags). [I] Good for reuse in place, bad for memory.

Mutual recursion, limits, bugs [S]
- One recursion variable per union; the code says "TODO does this cause problems with mutually recursive unions?" ([L4452](https://github.com/roc-lang/roc/blob/c1cb2159f9c74288b85baf538c208c282acb0e6e/crates/compiler/mono/src/layout.rs#L4452)).
- [#4905](https://github.com/roc-lang/roc/issues/4905): pointers did not name which union they return to, so unions that intersect were not supported.
- [#3996](https://github.com/roc-lang/roc/issues/3996), [#3216](https://github.com/roc-lang/roc/issues/3216): compiler stack overflow on mutually recursive aliases. [#2290](https://github.com/roc-lang/roc/issues/2290): bad LLVM code for a small flat union inside a recursive one.
- `POINTER_MASK_32BIT`/`64BIT` in mono are swapped ([L972](https://github.com/roc-lang/roc/blob/c1cb2159f9c74288b85baf538c208c282acb0e6e/crates/compiler/mono/src/layout.rs#L972-L981)); no use in mono, gen_llvm, gen_dev, gen_wasm; the backends have their own correct masks.
- The LLVM drop loads the fields, frees the cell, then makes tail calls: "roughly a 2X speedup on linked lists" ([L1300](https://github.com/roc-lang/roc/blob/c1cb2159f9c74288b85baf538c208c282acb0e6e/crates/compiler/gen_llvm/src/llvm/refcounting.rs#L1300-L1327)). It uses `tail`, only a hint.
- The dev/wasm helper turns the drop loop OFF when a field IS recursive ([mod.rs L669](https://github.com/roc-lang/roc/blob/c1cb2159f9c74288b85baf538c208c282acb0e6e/crates/compiler/mono/src/code_gen_help/mod.rs#L669-L684)). [I] Looks like an inverted test; not run.

New compiler (same repo, 2026): it already does automatic boxing for all nominal types [S]
- Tarjan SCC on the finished layout graph, with two edge sets: `size` decides boxes, `all` decides which drops need care
  ([store.zig L1581](https://github.com/roc-lang/roc/blob/679ee0beaeeb24f2d22c05a714d44d072e585861/src/layout/store.zig#L1581-L1640)).
- Its cut is the mirror of ours: struct slots in the cycle are boxed, a struct payload stays inline in the union ([L1245](https://github.com/roc-lang/roc/blob/679ee0beaeeb24f2d22c05a714d44d072e585861/src/layout/store.zig#L1245-L1264)).
- Recursive types must be nominal, and must pass their type parameters to themselves unchanged; `Nest(a) := [More(Nest(List(a)))]` is an error ([types.md L392](https://github.com/roc-lang/roc/blob/679ee0beaeeb24f2d22c05a714d44d072e585861/docs/langref/types.md#L392-L426)).
- Dropping a deep value crashed: [#12917](https://github.com/roc-lang/roc/issues/12917) (speed build: fails between 100k and 250k levels, 8 MB stack). Fix [#13151](https://github.com/roc-lang/roc/pull/13151):
  a queue threaded through the dying blocks; "stack use is bounded by the type rather than the value". It covers cycles through lists.

Cost of the three cuts for `Expr = Num(f64) | Add(Expr, Expr)`, n Adds, n+1 Nums, no refcounts [I, arithmetic]

| cut | size of Expr | allocations | heap bytes |
|---|---|---|---|
| tentative: box the member struct | 16 | n | 32n |
| old Roc: whole union behind a tagged pointer | 8 | 2n+1 | 32n + 16 |
| new Roc: box each recursive slot | 24 | 2n | 48n |

Adopt: SCC on the size graph after monomorphization; second SCC for drops; regular-recursion rule; free cell first, then children.
Reject: whole union behind a pointer; pointer-bit tags (they only pay if leaves are on the heap too).
Improve: box choice -> struct, not struct slot: half the allocations, leaves inline.

## 2. Swift

- `indirect` boxes the whole case payload; the tag stays in the value, not in the box (Slava Pestov, [2015](https://forums.swift.org/t/location-of-indirect-declaration-modifier/442/5)) [S]. This is our cut.
- Error search: walk of stored properties and case payloads per declaration; `indirect` cases, classes and all non-value types are leaves; a type met again while
  still open is a cycle; a depth limit catches generics that grow forever ([TypeCheckCircularity.cpp L271-L336](https://github.com/swiftlang/swift/blob/6228f6664b2322eb531f7f50b416650618600585/lib/Sema/TypeCheckCircularity.cpp#L271-L336)) [S]. Fix-it inserts `indirect `.
- Diagnostics worth copying ([L7094](https://github.com/swiftlang/swift/blob/6228f6664b2322eb531f7f50b416650618600585/include/swift/AST/DiagnosticsSema.def#L7094-L7106)) [S]: infinite size, "cycle beginning here: path", and the warning "enum containing only recursive cases is impossible to instantiate".
- Could it be automatic? Yes for plain cycles, says Pestov: "The compiler could certainly infer 'indirect' if there is a cycle of unsubstituted types". Why not [S]:
  - `A<S, R>` would need case Y boxed and `A<R, S>` case Z, "which would complicate code generation for functions which manipulate A<T, U> generically" (same post).
  - `Optional` is compiled once in the standard library; it must not box `Int?` ([Joe Groff 2019](https://forums.swift.org/t/who-benefits-from-the-indirect-keyword/20167/7), again [2020](https://forums.swift.org/t/who-benefits-from-the-indirect-keyword/20167/9)).
  - Users should control size against speed (both).
  - [I] The first two do not apply to a fully monomorphized language. The third does: give a way to see it (`--print-layout`, a hint), not a keyword.
- Layout ([TypeLayout.rst L109](https://github.com/swiftlang/swift/blob/6228f6664b2322eb531f7f50b416650618600585/docs/ABI/TypeLayout.rst#L109-L262)) [S]: one payload case: other cases use invalid bit patterns ("extra inhabitants"), unused ones pass to the outer enum;
  several payload cases: tag in common spare bits, else extra tag bits. For heap pointers the low 4 KB of addresses are invalid ([GenEnum.cpp L65-L71](https://github.com/swiftlang/swift/blob/6228f6664b2322eb531f7f50b416650618600585/lib/IRGen/GenEnum.cpp#L58-L90)).
- `switch` check: subtract covered "spaces" from the type's space, must be empty; a case with `where` counts as not covering; a repeated case is a warning; there is a step
  budget ([TypeCheckSwitchStmt.cpp L49-L64](https://github.com/swiftlang/swift/blob/6228f6664b2322eb531f7f50b416650618600585/lib/Sema/TypeCheckSwitchStmt.cpp#L49-L64), [L981](https://github.com/swiftlang/swift/blob/6228f6664b2322eb531f7f50b416650618600585/lib/Sema/TypeCheckSwitchStmt.cpp#L981-L1069)) [S].

Adopt: diagnostics with the cycle path; the "impossible to instantiate" check; tag outside the box.
Reject: a keyword; the space algebra (one flat set of members needs a bit set, nothing more, as long as there are no nested patterns).
Improve: automatic boxing is safe here because layout is decided per instantiation.

## 3. rustc and clippy

Niche rule ([enum_layout.rs L33-L58](https://github.com/rust-lang/rust/blob/69158f3cde76e9cdfbcf7a2c86a8b4a45d0366cd/compiler/rustc_abi/src/layout/enum_layout.rs#L33-L58), [L587-L700](https://github.com/rust-lang/rust/blob/69158f3cde76e9cdfbcf7a2c86a8b4a45d0366cd/compiler/rustc_abi/src/layout/enum_layout.rs#L587-L700)) [S]
- Both layouts are computed. The niche layout wins if it is smaller; at equal size only if it leaves a larger niche; otherwise tagged, "simpler codegen".
- Candidate: the largest niche of the largest variant only; it must have enough free values for the other inhabited variants, and all of them must fit before or after the niche.
- With one extra value, the free value closest to zero is taken, so `None` is often 0 ([Niche::reserve](https://github.com/rust-lang/rust/blob/69158f3cde76e9cdfbcf7a2c86a8b4a45d0366cd/compiler/rustc_abi/src/lib.rs#L2196-L2260)).
- The unused values of a tag are themselves a niche, so `Option<Enum>` costs no byte. This is what "reserve tag 0" does.

clippy `large_enum_variant` [S]
- Fires if largest minus second-largest variant > 200 bytes ([conf.rs L587](https://github.com/rust-lang/rust/blob/69158f3cde76e9cdfbcf7a2c86a8b4a45d0366cd/src/tools/clippy/clippy_config/src/conf.rs#L585-L587)). A contributor calls it "an arbitrary 200-byte-difference" ([#9793](https://github.com/rust-lang/rust-clippy/issues/9793#issuecomment-1304622241)). The lint text itself says to measure.
- Real case: oxc boxed every variant of its AST enums (more than 200 bytes to 16): "around 10% speed-up" ([post L140, L161](https://github.com/oxc-project/website/blob/3bb72a78d7c3b10b9fbeba89587c09a50196d1ed/src/docs/learn/performance.md?plain=1#L140-L161); the author's number, method not given). `Expression` is still [16 bytes](https://github.com/oxc-project/oxc/blob/989c22b985db25c45cc1bf6a7c705e0770d5b6c8/crates/oxc_ast/src/generated/assert_layouts.rs#L26).
- [I] So "other members stay inline" is wrong inside a recursive union: one 40-byte leaf makes every `Expr` slot 48 bytes and every Add 96.

Recursive drop [S]
- Drop glue is plain recursion. Open since 2013/2015: [rfcs#686](https://github.com/rust-lang/rfcs/issues/686), [rust#58068](https://github.com/rust-lang/rust/issues/58068) (trees too), [rfcs#3132](https://github.com/rust-lang/rfcs/issues/3132) (warn). Comments report that debug builds crash where release builds do not.
- `LinkedList` uses a loop, `while pop_front_node()` ([L1254](https://github.com/rust-lang/rust/blob/69158f3cde76e9cdfbcf7a2c86a8b4a45d0366cd/library/alloc/src/collections/linked_list.rs#L1254-L1271)).

Adopt: tag 0 = null; later, a pointer field of T as the null marker of `T | null`.
Reject: general niche search now.
Improve: in a union with a recursive member, box the other members too when larger than a small limit (start: 16 bytes, so a slot is at most 24). The best limit is UNVERIFIED: measure.

## 4. TypeScript (v6.0.3) [S]

- Narrowable references: names, `this`, `super`, `a.b.c`, `a["lit"]`, `a[i]` with a name `i`, through parentheses, `!`, comma and assignment ([binder L1269](https://github.com/microsoft/TypeScript/blob/050880ce59e30b356b686bd3144efe24f875ebc8/src/compiler/binder.ts#L1269-L1288)). Not call results.
- Same reference = same symbol + same property names. `a[i]` matches only if `i` is const or never assigned ([L27838](https://github.com/microsoft/TypeScript/blob/050880ce59e30b356b686bd3144efe24f875ebc8/src/compiler/checker.ts#L27838-L27894)).
- `instanceof`: true branch keeps the members derived from the class; false branch removes them ([L30005](https://github.com/microsoft/TypeScript/blob/050880ce59e30b356b686bd3144efe24f875ebc8/src/compiler/checker.ts#L30005-L30118)).
- `switch (true)` narrows by all earlier cases being false ([L29919](https://github.com/microsoft/TypeScript/blob/050880ce59e30b356b686bd3144efe24f875ebc8/src/compiler/checker.ts#L29919)). `switch (x) { case Circle: }` in TS compares x with the class value; ours is new meaning.
- What ends a narrowing:
  - Assignment to the reference: type becomes the declared type reduced by the assigned type. Assignment to a prefix (`a = ..` or `a.b = ..` for `a.b.c`): declared type again ([L29146](https://github.com/microsoft/TypeScript/blob/050880ce59e30b356b686bd3144efe24f875ebc8/src/compiler/checker.ts#L29146-L29199)).
  - Joins take the union; loops run to a fixed point ([L29372](https://github.com/microsoft/TypeScript/blob/050880ce59e30b356b686bd3144efe24f875ebc8/src/compiler/checker.ts#L29372)).
  - A function boundary, except for names that are const, or never assigned after that point ([L28978](https://github.com/microsoft/TypeScript/blob/050880ce59e30b356b686bd3144efe24f875ebc8/src/compiler/checker.ts#L28978), [L30279](https://github.com/microsoft/TypeScript/blob/050880ce59e30b356b686bd3144efe24f875ebc8/src/compiler/checker.ts#L30279)).
  - A call does NOT end it: only `asserts` and `never` results matter ([L29217](https://github.com/microsoft/TypeScript/blob/050880ce59e30b356b686bd3144efe24f875ebc8/src/compiler/checker.ts#L29217-L29236)). Known hole, [#9998](https://github.com/microsoft/TypeScript/issues/9998), still open.
- Exhaustive: no error of its own. For unit types and `typeof` a complete switch makes the no-match path unreachable ([L28912](https://github.com/microsoft/TypeScript/blob/050880ce59e30b356b686bd3144efe24f875ebc8/src/compiler/checker.ts#L28912), [L39384](https://github.com/microsoft/TypeScript/blob/050880ce59e30b356b686bd3144efe24f875ebc8/src/compiler/checker.ts#L39384-L39409)), so "missing return" goes away. Otherwise users write `const x: never = s`.
- Unions are sets: equal members collapse ([L18081](https://github.com/microsoft/TypeScript/blob/050880ce59e30b356b686bd3144efe24f875ebc8/src/compiler/checker.ts#L18081-L18102)).

[I] Hole in feature 1: `type Either<A, B> = A | B` with A = B, or `Box<number> | Box<string>`. After monomorphization `case A` and `case B` are the same type.
Rust, Swift, Zig and Roc never meet this: their cases have names, not types. Decide: reject equal members at instantiation (clear), or collapse them (first case wins).

Adopt: names + field paths; assignment to the path or a prefix resets; loop fixed point; after a complete switch the end is unreachable.
Reject: keeping a narrowing across calls that can write.
Improve: ownership makes it sound: also reset when the root or a prefix is moved or passed to a mutable parameter. While a narrowed payload is borrowed, writing to the path is an error.
A missing case is an error that names the member (Swift, Zig), not a `never` trick.

## 5. Memory for trees

Automatic Pool Allocation ([PLDI 2005](https://llvm.org/pubs/2005-05-21-PLDI-PoolAlloc.pdf)) [S]
- Abstract: 10-25% faster "in many cases", about 2x in two, more than 10x in two. Table 5, pools alone against malloc (ratio, lower is better):
  ft 0.09, chomp 0.10, analyzer 0.59; pointer-tree programs treeadd 0.99, bisort 1.00, tsp 0.97, perimeter 0.89, mst 0.89, health 0.95.
- Only replacing malloc by their allocator with ONE pool: within about 5% in all but 4 programs; 43% slower for parser, "because we use a singly-linked free list" that prevents merging free blocks.
- Needs: whole-program, context-sensitive points-to analysis with separate heap nodes per call path (DSA); extra pool parameters on functions. Under 1.25 s compile time in all cases.
- LLVM: DSA moved out of the tree to the poolalloc project ([Dec 2006](https://lists.llvm.org/pipermail/llvm-dev/2006-December/007553.html), [Lattner 2007](https://lists.llvm.org/pipermail/llvm-dev/2007-August/010433.html)); in 2011 its alias and optimization passes were deleted: "As far as I know, no one is using them" ([r136714](https://lists.llvm.org/pipermail/llvm-commits/Week-of-Mon-20110801/125352.html)). A technical reason from the authors: UNVERIFIED.

Arenas
- oxc: nodes are never dropped; types with Drop do not compile in the arena; freed or grown data stays as dead space ([L161](https://github.com/oxc-project/oxc/blob/989c22b985db25c45cc1bf6a7c705e0770d5b6c8/crates/oxc_allocator/src/allocator.rs#L161-L200), [L593](https://github.com/oxc-project/oxc/blob/989c22b985db25c45cc1bf6a7c705e0770d5b6c8/crates/oxc_allocator/src/allocator.rs#L593-L598)) [S]. Gain "around 20%"; the profiler had shown "a lot of time calling `drop`" ([L62, L94](https://github.com/oxc-project/website/blob/3bb72a78d7c3b10b9fbeba89587c09a50196d1ed/src/docs/learn/performance.md?plain=1#L60-L94)).
- bumpalo: "no general way to deallocate individual objects"; fits phases only ([README](https://github.com/fitzgen/bumpalo/blob/88246e782d533dd9c11ae9e90b8b3d699af284de/README.md)). Its benchmark page warns that its malloc column looks worse than it is.
- Berger et al. 2002, [Reconsidering Custom Memory Allocation](https://people.cs.umass.edu/~emery/pubs/berger-oopsla2002.pdf) [S]: 6 of 8 programs with custom allocators were no faster than with a good malloc (less than 2% on average). Only regions won: malloc was 21-47% slower there. Regions can hold up to 230% more memory.

Free list, one per size class or one per page
- mimalloc [report](https://www.microsoft.com/en-us/research/uploads/prod/2019/06/mimalloc-tr-v1.pdf) section 2.1 [S]: "Many allocators use a single free list per size class which can lead to bad spatial locality", and "most functional style programs will converge to this form of heap state".
  Lean 3 had exactly our design; one list per page instead gave "over 25%" on some benchmarks with large data in a 1 GiB heap.
- Section 2.2: free list plus bump in the same fast path was "consistently about 2% worse" than a free list only. [I] Bump only on the slow path avoids that.
- Zig `SmpAllocator` IS the tentative design (per-thread size-class lists, bump inside 64 KiB slabs, nothing per page, [source](https://github.com/ziglang/zig/blob/18ce961fca33704095d3d09ddbc34703164812d0/lib/std/heap/SmpAllocator.zig#L51-L240)). Against glibc ([PR 22808](https://github.com/ziglang/zig/pull/22808)) [S]:
  building the compiler 0.0% ± 1.5% time; allocation-heavy ast-check -4.9% time, -12.1% memory; hello world -1.3% ± 2.4% time, +8.0% memory. Memory is never returned: [#23592](https://github.com/ziglang/zig/issues/23592), open.
- Threads: "pure private heaps" (each thread frees into its own list) have "unbounded memory consumption" with a producer and a consumer thread ([Hoard](https://people.cs.umass.edu/~emery/pubs/berger-asplos2000.pdf) sections 2.2 and 6) [S].
- System malloc on Apple M5 Max against mimalloc (Sep 2026, [chart](https://github.com/microsoft/mimalloc/blob/2ee7ccfd8929cb22178d678b9855fdf1b10327b0/doc/bench-2026/bench-m5-time.svg)) [S]: cfrac 1.29x, leanN 1.13x, espresso 1.09x, lua 1.00x; allocation only: 1.48x to 1.59x single-threaded.
- A published malloc / free list / bump comparison on AST-like trees: none found. All 9 native (C, C++, Rust) binary-trees programs I opened use pools or arenas, so that table has no malloc baseline.

My measurement [M] (`union-experiments/tree.c`; M1 Max, macOS 27.0, clang -O2, 24-byte nodes, 2M-node tree; machine busy, load about 40; best of 15 for "fresh", 3 runs for "aged"; ns per node)

| | build | walk | drop |
|---|---|---|---|
| fresh: malloc | 7.0 | 2.1 | 9.8 |
| fresh: one free list | 3.4 | 2.1 | 2.2 |
| fresh: free list per 64 KiB page | 3.4 | 2.2 | 2.3 |
| fresh: bump, reset at once | 2.4 | 2.0 | 0 |
| after freeing 127-node trees in random order: malloc | 9.3-10.2 | 4.6-5.0 | 12.2-12.4 |
| same: one free list | 7.5-8.2 | 5.0-5.9 | 5.4-5.8 |
| same: per page | 5.4-5.5 | 3.4-3.6 | 3.9-4.2 |
| after freeing single nodes in random order (worst case): malloc | 8.9-10.1 | 2.6-2.8 | 11.2-12.0 |
| same: one free list | 150-159 | 34 | 19-23 |
| same: per page | 9.2-10.4 | 4.4-4.5 | 5.0-6.4 |

- So yes, the plain list can be a bad idea: in the worst case it is about 15x slower to build than malloc, and the tree it makes is about 12x slower to walk. Page lists cost almost nothing when fresh.

Drop without stack overflow
- Koka: no recursion for ordinary blocks. The parent link is stored in a field already visited: "it is faster than a recursive version" ([refcount.c L315-L455](https://github.com/koka-lang/koka/blob/d370c014eb875fa8c6aaf269a6eedf6fbb21b6d2/kklib/src/refcount.c#L315-L455)) [S]. Lean: a to-do list through the dead objects ([object.cpp L469](https://github.com/leanprover/lean4/blob/98d42f35c100262309b09af6164c45b2ff2baa75/src/runtime/object.cpp#L469-L485)) [S].
- LLVM: `tail` "is a hint that can be ignored"; `musttail` is guaranteed but needs equal prototypes ([LangRef](https://github.com/llvm/llvm-project/blob/llvmorg-23.1.0/llvm/docs/LangRef.md?plain=1#L13520-L13620)) [S].
- [M] 8 MB stack, last field dropped by a loop: right chain of 10M fine; LEFT chain fine at 100k, crash at 200k. Parent link in the left slot: 10M both ways, 3.1-3.3 ns/node; on the balanced tree 2.0 ns against 2.2 for the recursive one.
- [I] `a + b + c + ...` parses to a left chain. The tail call on the last field protects the wrong side.
- [I] Koka keeps the field index in the block header. Without a header: put it, and the struct kind for mutual recursion, in the low 3 bits of the parent link (blocks are 8-aligned), or emit one resume state per slot.
- [I] `struct Rose { children: Rose[] }` needs no box, but its drop recurses too (Roc #12917 is this case).

Adopt: free list per 64 KiB aligned page with a used count; constant-size fast path inlined; bump only on refill; stackless drop.
Reject: one global list per size class; pool inference; implicit arenas.
Improve: skip the final drops at process exit [I]; if threads exist, return a block to the page that owns it.

## 6. Zig

- Tagged union = largest payload + integer tag, padded; no niche ([getUnionLayout](https://github.com/ziglang/zig/blob/18ce961fca33704095d3d09ddbc34703164812d0/src/Type.zig#L2732-L2797)) [S].
- `switch` check: one "seen" slot per tag. Missing: error "switch must handle all possibilities" plus one note per missing tag. `else` when all tags are handled is an error too ([Sema.zig L11395](https://github.com/ziglang/zig/blob/18ce961fca33704095d3d09ddbc34703164812d0/src/Sema.zig#L11395-L11445)) [S].
- Lowering: LLVM `switch` on the tag, default block `unreachable` when complete and safety is off ([FuncGen.zig L1753](https://github.com/ziglang/zig/blob/18ce961fca33704095d3d09ddbc34703164812d0/src/codegen/llvm/FuncGen.zig#L1753), [L1970](https://github.com/ziglang/zig/blob/18ce961fca33704095d3d09ddbc34703164812d0/src/codegen/llvm/FuncGen.zig#L1965-L1971)) [S]. Zig builds its own jump table only for labeled loop switches.
- AST: one array per field, u32 indexes, 1 + 4 + 8 = 13 bytes per node, rare nodes spill into `extra_data` ([Ast.zig L2946](https://github.com/ziglang/zig/blob/18ce961fca33704095d3d09ddbc34703164812d0/lib/std/zig/Ast.zig#L2946-L2949)) [S].
- Measured ([PR 7920](https://github.com/ziglang/zig/pull/7920)) [S]: parsing only: 15% fewer cache misses, 28% fewer instructions, 22% less time. `zig fmt`: 12.5% less time but 2.4% MORE peak memory (37 to 38 MiB).
  A memory gain is claimed as a goal, but I found no measurement of one for the AST.

Adopt: seen-set check, one note per missing member, error on a useless `default`, `unreachable` default in release and a trap in debug.
Reject: automatic index/struct-of-arrays encoding. It needs one owner array and gives up `node.left`.
Improve: users can already write it by hand with arrays of structs.

## Open questions this research cannot answer

- Inline limit for non-recursive members of a recursive union (8, 16 or 24 bytes): needs a benchmark on a real AST.
- Equal members after instantiation: reject or collapse.
- Are there threads? If yes, cross-thread free must be designed now.
