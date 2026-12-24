# Closures: source-level notes and a design

Snapshot 2026-12-23. Code links are pinned to the commit read. **[M]** = measured here by counting instructions in generated code; nothing was timed. "Claim" = the authors say so. **Inference** = our reasoning. Everything under "Rec" and in the second half is our recommendation. When it was written, no closure compiled in Amy.

**The design in one paragraph.** Where a function is written decides what it is. Passed to an ordinary parameter, or named with `const`, it *borrows* the variables it uses, costs no allocation, and the function that receives it is compiled once per closure. Passed to an `own` parameter, or stored, returned or named with `let`, it is *kept*: it takes over what it uses and lives behind one pointer. Nobody writes a capture list: the compiler sees in the body what is read and what is changed.

**Built, 24 December 2026:** all of the design, with every row of "Must compile" and "Must be rejected" as a test
(`crates/amy_cli/tests/cases/functions_design.amy` and `fail_functions_*.amy`). [SPEC.md](../../SPEC.md) says how it behaves. The rest of
this page is the design as it was before, so "today" in it means 23 December. What came out differently:

- The rule for copied variables is part of the flow through the function, not a search for names (experiment 5).
- A type argument for the closure is not solved but filled in, so its captures never contain open types.
- A kept function that fails, a method as a value and `==` between functions are refused, with a message of their own.
- `T | null` of a kept function needs 16 bytes, not 8: the empty pointer is not used for `null`.

[Results of the experiments](#results-of-the-experiments) are at the end.

Experiment 2 is done: one million numbers through `map`, `filter`, `reduce` and `forEach`, 300 times, need 1,762 million
cycles with closures and 1,777 with loops (Rust's iterators 2,259, Bun 5,718; Apple M1 Max, fastest of 5). No call through
a pointer is left.

## 1. Capture mode without annotations

- **Rust infers from use.** Each variable starts as a shared borrow and is ["escalated"](https://github.com/rust-lang/rust/blob/df72f21ebbce200bb5f5756c920b7ee4d6122756/compiler/rustc_hir_typeck/src/upvar.rs#L1-L19) when the body changes or moves it.
- **One thing cannot be inferred.** RFC 231 replaced all capture annotations by one word, `move`: for `|| (*x).clone()` ["no sensible default"](https://github.com/rust-lang/rfcs/blob/8d5464536b47165c6ddc2d51e5667a482b5c164a/text/0231-upvar-capture-inference.md?plain=1#L13) exists, because the body does not say whether the closure outlives `x`. So a second input is needed:

| Language | Where the second input comes from |
|---|---|
| Rust | the word `move` on the closure |
| Swift | the parameter: for a variable, a non-escaping closure captures [the address, an escaping one a heap box](https://github.com/swiftlang/swift/blob/9cdc49ba276bfc57b0068f84ca4b7d7ef77f3cdd/lib/SIL/IR/TypeLowering.cpp#L221-L225) |
| C++ | the programmer. Guideline: by reference if [used locally](https://github.com/isocpp/CppCoreGuidelines/blob/5baf9fe252d034e8363217efc6e12c2215f2a442/CppCoreGuidelines.md?plain=1#L4067), by value if [stored, returned or sent to a thread](https://github.com/isocpp/CppCoreGuidelines/blob/5baf9fe252d034e8363217efc6e12c2215f2a442/CppCoreGuidelines.md?plain=1#L4108). Unchecked |
| Go | nothing: [a copy if never reassigned and at most 128 bytes](https://github.com/golang/go/blob/a9ce111d580581fb925ae88f125c69b7d93504ea/src/cmd/compile/internal/escape/escape.go#L262-L263), else shared |
| Nim | [by reference, environment on the heap or the stack](https://github.com/nim-lang/Nim/blob/1faa1d2565597857ddda8dcd735fc20b66b20899/doc/manual.md?plain=1#L4476-L4481) |
| Mojo | a capture list: "Mojo [requires captures to be explicit](https://github.com/modular/modular/blob/342bd6a4bd90a073b1a384f6185b900ac8d52858/Mojo/docs/site/manual/functions/closures.mdx?plain=1#L73-L75)". Its newer lambda proposal [infers them](https://github.com/modular/modular/blob/342bd6a4bd90a073b1a384f6185b900ac8d52858/Mojo/proposals/partially-untyped-lambda.md?plain=1#L87-L88) |
| Hylo | the new checker [collects captures from the body](https://github.com/hylo-lang/hylo-new/blob/1c254e0344438208845aab827bccef93648f00d3/Sources/FrontEnd/Typer/Typer.swift#L309-L346), mutating if one use is marked so |
| Zig | no closures: ["using functions as lambdas is generally discouraged"](https://github.com/ziglang/zig/issues/1717#issuecomment-1627790251) |

- **Fields matter.** RFC 2229 exists because `self.list.retain(\|i\| self.filter.allowed(i))` [did not compile](https://github.com/rust-lang/rfcs/blob/8d5464536b47165c6ddc2d51e5667a482b5c164a/text/2229-capture-disjoint-fields.md?plain=1#L52) when a closure captured all of `self`. Since the 2021 edition Rust [captures paths](https://github.com/rust-lang/rust/blob/df72f21ebbce200bb5f5756c920b7ee4d6122756/compiler/rustc_hir_typeck/src/upvar.rs#L2742-L2748). The price is one pointer per path; whether borrows of one object can share a pointer is [left open](https://github.com/rust-lang/rfcs/blob/8d5464536b47165c6ddc2d51e5667a482b5c164a/text/2229-capture-disjoint-fields.md?plain=1#L302-L304).
- **Rec.** Infer shared or exclusive from the body, as Rust does. Take the second input from the *destination*, as Swift does. Amy already has the words: a parameter borrows, `own` keeps; `const` borrows, `let` takes. Record loans per field path, but store one pointer per root variable. A pointer needs no permission, only the loan does, so closures do not grow. Experiment 1 tests this.

## 2. What a borrowing closure is

- **Swift made non-escaping the default** and [requires `@escaping`](https://github.com/swiftlang/swift-evolution/blob/d0aae69cad105358714847c79c2d4be5f16019fb/proposals/0103-make-noescape-default.md?plain=1#L15) although "the escaping case can be statically detected"; detection serves [a fix-it](https://github.com/swiftlang/swift/blob/9cdc49ba276bfc57b0068f84ca4b7d7ef77f3cdd/include/swift/AST/DiagnosticsSema.def#L5770-L5771). For move-only values it uses our split: a non-escaping closure [borrows a constant, and mutably borrows a variable](https://github.com/swiftlang/swift-evolution/blob/d0aae69cad105358714847c79c2d4be5f16019fb/proposals/0390-noncopyable-structs-and-enums.md?plain=1#L622-L647), for the length of the call.
- **OxCaml** says the same with a mode: a closure over a local value [must be local](https://github.com/oxcaml/oxcaml/blob/1ced426e2fc85dbca8e66d4727e7e1aac7db3fbe/jane/doc/extensions/_02-stack-allocation/reference.md?plain=1#L332-L335), and [`List.iter` rejects it](https://github.com/oxcaml/oxcaml/blob/1ced426e2fc85dbca8e66d4727e7e1aac7db3fbe/jane/doc/extensions/_02-stack-allocation/reference.md?plain=1#L358-L396) until its parameter is `@ local`.
- **Kotlin** ties it to `inline`: such lambdas can only be [called or passed on to inline functions](https://kotlinlang.org/docs/inline-functions.html). **Mojo**: a capturing closure "travels only as a `Some[...]` argument or through a type parameter, and [only while its captures stay alive](https://github.com/modular/modular/blob/342bd6a4bd90a073b1a384f6185b900ac8d52858/Mojo/docs/site/reference/closure-declarations.mdx?plain=1#L338-L344)"; a function [cannot return one](https://github.com/modular/modular/blob/342bd6a4bd90a073b1a384f6185b900ac8d52858/Mojo/docs/site/reference/closure-declarations.mdx?plain=1#L359-L361). It began with [two kinds of closure](https://github.com/modular/modular/blob/342bd6a4bd90a073b1a384f6185b900ac8d52858/Mojo/docs/site/releases/v0.7.0.md?plain=1#L290-L300) and is [moving its library](https://github.com/modular/modular/blob/342bd6a4bd90a073b1a384f6185b900ac8d52858/Mojo/docs/site/releases/v1.1.0.md?plain=1#L22-L25) from the compile-time kind to one "unified" kind. **Go** infers escape and falls back to the heap; **Rust** puts lifetimes in the type.
- **Blood**, the system closest to ours, has not solved this: ["A capturing closure can't be kept yet"](https://github.com/anomalyco/blood/blob/9ccdccf99f290c9f872cd8423623b5e787ff7494/docs/features/ownership-spec.md?plain=1#L129-L137). Its design lets the parameter say `f`, `mut f` or `move f`.
- **Rec.** The parameter says it. Inferring escape from the callee's body would make a library edit break its callers, and a function value has no body to look at. This overturns the row "Escaping closure" in [memory.md](memory.md), which asked for an inferred summary.
- A borrowing closure is a struct of borrows made by the compiler, with a type of its own. Users cannot name that type, so "no borrows in fields" stays true for everything they write. `unify` already refuses to bind a type variable to a borrow, which keeps such a closure out of arrays, fields and `Option`.

## 3. Kept functions

- **Shapes in use.** Go: [one pointer](https://github.com/golang/go/blob/a9ce111d580581fb925ae88f125c69b7d93504ea/src/cmd/compile/abi-internal.md?plain=1#L356-L359) to an object that starts with the code address, followed by the captures. Nim: [two words](https://github.com/nim-lang/Nim/blob/1faa1d2565597857ddda8dcd735fc20b66b20899/doc/manual.md?plain=1#L2441-L2443), code and environment. Mojo: only functions [without captures](https://github.com/modular/modular/blob/342bd6a4bd90a073b1a384f6185b900ac8d52858/Mojo/docs/site/reference/closure-declarations.mdx?plain=1#L338-L343) become a plain pointer that can be stored.
- **Rec.** One pointer to a block `[call, drop, captures...]`. A field or array item costs 8 bytes. A plain function, or an arrow without captures, is a constant block with an empty `drop`: no allocation, nothing to free. So does Go: ["closure converted to global"](https://github.com/golang/go/blob/a9ce111d580581fb925ae88f125c69b7d93504ea/src/cmd/compile/internal/walk/closure.go#L97-L102).
- The owner of the value drops it, like a string. `drop` drops the captures and frees the block. It moves and is never copied.
- A call passes the block as an extra argument. A plain function gets a small wrapper that ignores it.
- **A kept function may read what it took over, but not change it or give it away.** Swift also refuses to [consume a move-only capture](https://github.com/swiftlang/swift/blob/9cdc49ba276bfc57b0068f84ca4b7d7ef77f3cdd/include/swift/AST/DiagnosticsSIL.def#L965-L966) in an escaping closure. Mojo allows changes, and its tests note that they persist ["also when the caller holds the closure immutably"](https://github.com/modular/modular/blob/342bd6a4bd90a073b1a384f6185b900ac8d52858/Mojo/test/mojo-integration/closure_struct_emission.mojo#L44-L45). We refuse, so calling needs only a shared borrow and works through `const`, fields and arrays; Rust needs three traits (`Fn`, `FnMut`, `FnOnce`) for these cases.

## 4. Two closures that change one variable

- JavaScript, Go and Nim share the variable. Java forbids it: capture of changing locals ["would likely introduce concurrency problems"](https://docs.oracle.com/javase/specs/jls/se21/html/jls-15.html#jls-15.27.2). Go's shared loop variable ["caused production problems at many companies"](https://go.dev/blog/loopvar-preview) until 1.22 made it one per round.
- Swift boxes silently: a `var` captured by an escaping closure [costs a heap box](https://github.com/swiftlang/swift/blob/9cdc49ba276bfc57b0068f84ca4b7d7ef77f3cdd/docs/OptimizationTips.rst?plain=1#L592-L598). Rust forbids two closures that change the same variable, and closures that change data [are never copied](https://github.com/rust-lang/rfcs/blob/8d5464536b47165c6ddc2d51e5667a482b5c164a/text/2132-copy-closures.md?plain=1#L24).
- Silent copies mislead too; Rust has a lint for it: ["value captured by … is never read … did you mean to capture by reference instead?"](https://github.com/rust-lang/rust/blob/df72f21ebbce200bb5f5756c920b7ee4d6122756/compiler/rustc_mir_transform/src/diagnostics.rs#L187-L188)
- **Rec.** An error, and the message names the two ways out: a struct with a `mut` method, or the state as a `mut` parameter of the function. After a kept function copied a plain variable, changing that variable is an error too. That is Java's rule, but only from the capture on.
- **A closure that changes something is exclusive.** `const g = f` borrows `f`, and `f` cannot be called while `g` is in use. The rule needs code: such a closure owns nothing, so today's checker would allow a copy. Swift needed [a rule of its own](https://github.com/swiftlang/swift-evolution/blob/d0aae69cad105358714847c79c2d4be5f16019fb/proposals/0176-enforce-exclusive-access-to-memory.md?plain=1#L656-L672) for closures that call each other. We check each instance with the real closure type, so the existing check finds one changing closure passed twice.

## 5. Zero cost

**What we observed [M].** Closures written out by hand as structs with a `call` method already compile in Amy. Apple clang 21, `-O3 -mllvm -force-target-max-scalar-interleave=1`:

| Program | Closure version | Hand-written loop |
|---|---|---|
| `map`, no capture | 49 instructions | 49, same code |
| `map`, captured number behind a pointer | 52 | 52, same code |
| `forEach` adding to a captured total | 46 | 46, same code |

**What a plain pointer call gives [M].** C at `-O3`; "specialised" is the same code as a C++ template. The last two rows count all five sorts with their comparators, for Apple clang 21 / LLVM 22.1.8.

| Program | Indirect calls | Instructions |
|---|---|---|
| small `map` through a pointer | 0, inlined | 32, same as the loop |
| a sort, one comparator | 0, the constant is propagated | one copy |
| the sort, five comparators, one shared copy | **13** | 289 / 293 |
| the sort, five comparators, specialised | 0 | 966 / 984 |

So LLVM alone handles small callees and functions used once, and fails on a large callee used often. Its function specialisation pass makes [at most 3 copies](https://github.com/llvm/llvm-project/blob/ca7933e47d3a3451d81e72ac174dcb5aa28b59d1/llvm/lib/Transforms/IPO/FunctionSpecialization.cpp#L39-L42), skips functions [under 500 instructions](https://github.com/llvm/llvm-project/blob/ca7933e47d3a3451d81e72ac174dcb5aa28b59d1/llvm/lib/Transforms/IPO/FunctionSpecialization.cpp#L61-L64) and is [off at `-Os`](https://github.com/llvm/llvm-project/blob/ca7933e47d3a3451d81e72ac174dcb5aa28b59d1/llvm/lib/Passes/PassBuilderPipelines.cpp#L1188-L1192).

**What specialising costs.** Above: 3.3 times the code for five sorts. Elsewhere, all claims:
- hashbrown replaced small closures by `match`: programs built [up to 3.5 % faster](https://github.com/rust-lang/hashbrown/pull/183). Later: ["Each of the previous closures would cause an entirely new reserve/resize function to be instantiated"](https://github.com/rust-lang/hashbrown/pull/204).
- A closure inside a generic function is compiled again [for every outer type](https://github.com/rust-lang/rust/issues/46477), even if it does not use the type.
- One more element type for Rust's sort costs [5.3 to 6.6 KB](https://github.com/Voultapher/sort-research-rs/blob/8d3eae46244e527554a302dce8358966d1cf7f22/writeup/driftsort_introduction/text.md?plain=1#L409-L416). That is per type, not per closure.
- A recursive generic function that passes itself a new closure [never stops instantiating](https://github.com/rust-lang/rust/issues/43520): the closure's type depends on the function's type arguments.

**What others do.** Mojo builds [a struct with the captures as fields and the body as a method](https://github.com/modular/modular/blob/342bd6a4bd90a073b1a384f6185b900ac8d52858/Mojo/lib/MojoParser/ClosureEmitter.cpp#L1738-L1739), the same shape as our hand-written test. Lobster: a function over a generic variable is [always inlined; a declared function type is not](https://github.com/aardappel/lobster/blob/f80a1349d6d667033d5e6365e0b8a5ffd588ccf7/docs/source/language_reference.md?plain=1#L642-L650), "which may reduce code-bloat". Swift compiles one copy with a pointer call and [specialises as an optimisation](https://github.com/swiftlang/swift/blob/9cdc49ba276bfc57b0068f84ca4b7d7ef77f3cdd/SwiftCompilerSources/Sources/Optimizer/FunctionPasses/ClosureSpecialization.swift#L23-L30).

**Rec.** Always specialise borrowed function parameters. The switch is the argument: a kept function passed to a borrowed parameter has one type per signature, so all of them share one copy that calls through the pointer. `let compare = ...; xs.sort(compare)` is the small version. Library rule: code that does not call the closure goes in a function of its own.

- **`return`** leaves the closure, as in JavaScript. Kotlin's [return from the outer function](https://kotlinlang.org/docs/inline-functions.html) works only for inlined lambdas and needs `crossinline` to switch it off.
- **Recursion.** Passing a function parameter on uses the same type, so it terminates. Passing a new arrow (`walk(child, n => visit(n))`) makes a new type each time and hits the existing limit.
- **Generic functions** need nothing new: the closure is one more, hidden type argument.

## 6. Types of `x => x * 2`

- **rustc** checks the arguments twice: ["first we type-check any arguments that are not closures, then we type-check the closures"](https://github.com/rust-lang/rust/blob/df72f21ebbce200bb5f5756c920b7ee4d6122756/compiler/rustc_hir_typeck/src/fn_ctxt/checks.rs#L424-L428). **TypeScript** does the same with [a first round that skips context-sensitive arguments](https://github.com/microsoft/typescript-go/blob/89d5d5b2849a0db0957065889ca58536fa6d2e4a/internal/checker/checker.go#L8973-L8977).
- **Mojo** without a context reports ["cannot infer the type of argument 'x' without a contextual type"](https://github.com/modular/modular/blob/342bd6a4bd90a073b1a384f6185b900ac8d52858/Mojo/proposals/partially-untyped-lambda.md?plain=1#L297-L298) and says what to add.
- **Rec.** Two rounds in `apply`: arguments that are not arrows, then arrows, each from left to right. The program still runs them in the written order. An arrow takes its parameter types from the parameter, and its body's type settles what is open.
- `xs.reduce((a, b) => a + b, 0)` with `reduce<U>(f: (sum: U, item: T) => U, start: U): U`: round one gives `U` an open whole-number type from `0`. Round two starts with `a: U, b: i64`; `a + b` makes `U` = `i64`.
- The closure's type picks the instance. It depends on what is captured, not on `U`, so `U` may stay open until the function is finished.

## Rules a user can learn

1. A function you pass on or name with `const` uses your variables directly. Nothing is copied or allocated.
2. While it is in use you cannot change what it reads, or touch what it changes.
3. A function you store, return, name with `let`, or pass to an `own` parameter takes your variables with it: strings, arrays and structs move in, numbers and bools are copied.
4. A kept function cannot change what it took. Put changing state in a struct, or pass it as a `mut` parameter.
5. `return` leaves the function it is in.

A literal needs no `mut` at the call: the change is visible in its body. This is the one exception to "changes are marked at the call".

### Must compile

```js
const by = 3
let total = 0
let xs = [3, 1, 2]
print(xs.map(x => x * by))              // borrows `by`
xs.forEach(x => { total += x })         // changes `total` during the call
xs.sort((a, b) => b - a)
print(xs.reduce((a, b) => a + b, 0))

const add = (x: i64) => { total += x }  // holds `total` until the last `add`
add(1)
add(2)
print(total)

struct Window {
  items: i64[]
  least: i64

  mut trim() { this.items.retain(x => x >= this.least) }   // two fields, no conflict
}

struct Route {
  path: string
  run: (name: string) => string
}

function adder(by: i64): (x: i64) => i64 { return x => x + by }

const greeting = "Hello " + by
const route: Route = { path: "/", run: name => greeting + name }   // `greeting` moves in
print(route.run("Ada"))

struct App { hits: i64 }
function visit(mut app: App, handle: (mut app: App, path: string) => void) { handle(mut app, "/") }
let state: App = { hits: 0 }
visit(mut state, (mut app, path) => { app.hits += 1 })
```

### Must be rejected

| Code | Message | Exists |
|---|---|---|
| `const a = () => { n += 1 }; const b = () => { n += 1 }; a(); b(); a()` | cannot use `n` here / this can still change it | yes; add: "put `n` in a struct with a `mut` method" |
| `function counter(): () => i64 { let n = 0; return () => { n += 1; return n } }` | this function is kept, so it cannot change `n`; put `n` in a struct with a `mut` method, or pass it as a `mut` parameter | new |
| `let log = () => n; n += 1` | cannot change `n`: the function here has its own copy; copy `n` to a `const` first if that is what you want | new |
| `const f = () => n; n += 1; f()` | cannot change `n` here / this still borrows it | yes |
| `xs.forEach(x => xs.push(x))` | cannot change `xs` here / this still borrows it | yes |
| `function on(run: () => void) { handlers.push(run) }` | `run` only borrows its value; declare the parameter `own` to take it over | yes, for any other type |
| `function hi(name: string): () => string { return () => name }` | `name` only borrows its value; declare the parameter `own` to take it over | yes; add: "or use `name.clone()`" |
| `const f = () => { n += 1 }; keep(f)` where `keep` takes `own` | `f` borrows `n`, so it cannot be kept; write the function in the call | new |
| `const f = x => x` | cannot tell the type of `x`; write it, as in `(x: i64) => ...` | new |
| `prices.reduce((a, b) => a + b, 0)` on `f64[]` | expected i64, found f64; write `0.0` | text only |
| `walk(child, n => visit(n))` inside `walk` | this keeps creating larger types without end; pass `visit` itself | yes, plus the hint |
| `xs.forEach(x => { if (x < 0) break })` | not inside a loop | yes |

Today's compiler gave the messages marked "yes" for the same mistake without a closure. Both ways out compile today.

## What changes in the compiler

**parse.rs, ast.rs.** Function types keep `mut`, `own` and `ref`, which `fn_ty` drops now. `Arrow` stores whether its body returns a value, which `arrow` computes and discards.

**types.rs.** Two kinds:
- `T::Closure`: which arrow, the type arguments of the function around it, and the types of its captures (`Ref` or `Mut` for borrows). `depth` counts both lists, so endless new closures hit the existing limit. `is_borrow` looks at the captures; `unify` then keeps it out of arrays and fields without new code.
- `T::Function(signature)`: a kept function. Always owned, never a borrow.

**hir.rs.** `K::Closure` with the captures as child nodes, each a `K::Borrow` or a plain value: `K::Struct` with a function attached. `Callee::Value`: call through a kept function. `Function` gets the list of its captured locals.

**check.rs, body.rs.** An arrow is checked at once, as a `Function` of its own with its own `Frame`. The frames around it are on a stack. A name found in one of them becomes a captured local, and also in every arrow between. `return`, `loops` and `in_unsafe` start fresh. `require_mutable`, which every change passes through, marks the captured variable as changed. So the closure's type is complete as soon as its body is checked, before `apply` needs it and long before the ownership pass. `resolve` finishes the arrow, ownership pass included, when it reaches `K::Closure`; it visits arguments before it creates the callee's instance. After a closure is made, `forget_changed` drops what was known about `null` for each variable it changes. Its captured types go into `shapes.fields`: layout, `needs_drop` and the drop function then come from existing code.

**call.rs.**
- A parameter whose whole type is a function type and that is neither `own` nor `mut` adds a hidden type argument at the end of `targs`. `apply` fills it in directly, not through `unify`. `instance_ids` then specialises with no change. A written `map<string>(...)` does not count it.
- Everywhere else a function type means `T::Function`, including `((x: T) => U) | null`.
- Arguments in two rounds.
- `call` accepts a local, a field and a parameter as callee. `this.run(x)` looks for a method first, then a field.
- A function's name as a value is an arrow without captures.
- Only a literal or a function's name becomes a `T::Function`. A borrowed function parameter or a borrowing closure in that place gets the `own` message, not a type mismatch.
- The closure is the *last* argument of its own call. `f(f(x))` then works for a changing closure, because the inner call is over before the outer one borrows. Hylo's order is the same: ["arguments are evaluated first … callee and captures are evaluated next"](https://github.com/hylo-lang/hylo-old/blob/2b7acb126e2fd46d68289ac4fa3e0faf79b90445/Sources/IR/Emitter.swift#L1701).

**own.rs.**
- The arrow's own pass has already run. It listed the paths used, exclusive where `writable` was asked, and refused `take` on a captured local. `steps` already turns a local that became a borrow into a `Deref`.
- In the pass over the function around it, `K::Closure` is handled like `K::Struct`. `sources` then records one loan per path, and `call`, `outlives` and `return_` do the rest.
- `statement`: `const g = f` becomes an exclusive borrow if `f` changes something. Today that rewrite applies only to types that need a drop.
- A closure with an exclusive capture goes to its parameter as `T::Mut`, any other as `T::Ref`. The function that receives it writes nothing for this.
- Captures of a kept closure go through `take`. Captured plain variables may not be assigned later: check `ast.changed` from the closure to the end of the function, or from the start of a loop around it that does not contain the declaration.

**codegen.rs, layout.rs.** `%s{l}` of a captured local is an address inside the environment argument instead of an `alloca`; nothing else in the body changes. `T::Function` is one pointer. New: write the block, write constant blocks, the call through a pointer, the drop call.

## Experiments that settle the open points

1. **One pointer per root with loans per path.** Is it right together with `noalias`? In `trim` above, `retain` holds `this.items` exclusively while the closure reaches `this.least` through a pointer to all of `this`. Inference: yes, as `noalias` is about the bytes accessed. Test: closures in `ownership_fuzz.rs`, with AddressSanitizer, against `-O0`.
2. **Repeat the first table of section 5** with real closures. Accept only the same code as the loop.
3. **Code size.** A program with 50 `map` and 20 `sort` calls, borrowed against kept comparators: size, build time, run time.
4. **One pointer against a pair.** The pair saves one load per call and costs 8 bytes per value. Measure a table of 100 handlers.
5. **The copied variable rule.** `ast.changed` works on names and text, so it may refuse correct programs. Run it over the examples; if it does, move the check into the flow state.

## Left out on purpose

- Functions that can be called once (`FnOnce`), and kept functions that change their state. A type `mut (x: T) => U` can be added without breaking anything.
- Capture lists, silent boxing, inferring that a parameter keeps its function.
- `return` out of the outer function, closures that call themselves, named functions inside functions, methods as values (write `x => this.run(x)`).
- Capturing one field of a struct in a kept function. It takes the whole variable; write `const port = config.port` first.
- Parallel loops. The closure's type says whether it changes a capture, which is what [concurrency-and-std.md](concurrency-and-std.md), H1, needs to refuse `total += x` on two threads.

## Not found

A published cost per closure. A compiler with one pointer per captured variable and loans per field path. TypeScript's `checker.ts`, gone from the main branch; `typescript-go` was read instead.

## Weak points

- The equal results of section 5 are for three small functions.
- The rule "one pointer per root" rests on our reading of LLVM's rules, not on a precedent.
- Blood's design is a plan, not code. We read only parts of Mojo's closure compiler.
- The order in check.rs was worked out by reading and is not tried.
- A function that takes a function is checked per instance, like generic code: never called, it is never checked. A closure's type includes the type arguments around it, so it has the cost of rust#46477 too.
- Errors inside a library function appear per instance as well: a closure that changes something can make `std` code fail to check. The message must point at the call; not designed yet.
- Rule 2 is stricter than JavaScript, and `const` against `let` now matters more. No user has tried either.

## Results of the experiments

Measured on 24 December 2026 on a shared server (x86-64 Linux, LLVM 23.1.8). Other work ran on it all the time, so times
are processor time of ordinary builds that took turns, and only large differences count: the same program against itself
differed by up to 10 % in the median of the pairs. Sizes, allocations and generated code are exact. Programs, the script and the patch
for the pair are in `benchmarks/functions`:

```sh
cd benchmarks/functions
python3 measure.py 80 calls_borrowed.amy=AMY calls_kept.amy=AMY -- 50 600     # experiment 3
# Experiment 4 needs a second compiler, PAIR. The patch fits the commit that was measured:
git worktree add /tmp/amy-pair 571a889
git -C /tmp/amy-pair apply "$PWD/pair.patch"
(cd /tmp/amy-pair && cargo build --release --locked)
python3 measure.py 60 table.amy=AMY table.amy=PAIR -- 0 6000000               # calls; `15000 0` creates tables
```

**1. One pointer per variable, loans per field: right.** `trim` compiles, and a closure that uses two fields of `this` is 8
bytes. The random programs of `ownership_fuzz.rs` now have closures over fields and kept functions. `-O0`, `-O3` and
AddressSanitizer agree on all seeds that ran.

**Existing callbacks cost what they did.** 114 programs without kept functions give the same LLVM IR before and after, but for
the numbers in the names of drop functions. The nine benchmarks, `callbacks.amy` and `calls_borrowed.amy` give the same
executable, byte for byte.

**3. Code size.** 50 `map` and 20 `sort`, each with a function of its own:

| | Borrowed | Kept |
|---|---|---|
| executable | 173,568 bytes | 81,536 bytes |
| machine code | 130,845 bytes | 48,093 bytes |
| copies of `quicksort` | 20 | 1 |
| build, processor time | 6.2 to 9.4 s | 1.7 to 4.5 s |
| 50 numbers, 600 rounds: fastest, median of 80 | 11.0, 20.0 ms | 24.8, 47.1 ms |
| 2,000 numbers, 15 rounds: fastest, median of 80 | 34.0, 67.6 ms | 49.7, 98.1 ms |
| peak memory, for these two inputs | 1,280 and 1,928 KiB | 1,152 and 1,832 KiB |

40 more pairs gave 2.3 and 1.5 times the time for the kept ones, after 2.3 and 1.3 here (median of the pairs). So the default
is right: a borrowed function is 1.3 to 2.3 times as fast, and a kept one is the way to about a third of the code.

**4. One pointer against a pair.** 100 handlers. Times are the fastest of 60. The last column has the median of the pairs of
three measurements: the pointer first, the pair first, and the pointer first again with 40:

| | One pointer | Pair | Pair / pointer |
|---|---|---|---|
| table | 800 bytes | 1,600 bytes | 2 |
| allocations, 1,000 tables, with captures | 101,105 | 101,105 | 1 |
| allocations, 1,000 tables, without | 1,005 | 1,005 | 1 |
| allocated bytes, with captures | 4,420,640 | 5,637,856 | 1.28 |
| allocated bytes, without | 2,018,240 | 4,036,256 | 2 |
| most bytes alive, with captures | 3,456 | 3,680 | 1.06 |
| most bytes alive, without | 1,056 | 2,080 | 1.97 |
| machine code, with captures | 40,511 bytes | 41,099 bytes | 1.01 |
| machine code, without | 26,363 bytes | 27,487 bytes | 1.04 |
| 6,000,000 calls, with captures | 61.6 ms | 62.6 ms | 1.09, 1.09, 1.14 |
| 6,000,000 calls, without | 35.9 ms | 34.6 ms | 0.86, 1.13, 0.78 |
| 15,000 tables, with captures | 16.3 ms | 22.4 ms | 1.35, 1.45, 1.05 |
| 15,000 tables, without | 5.7 ms | 8.3 ms | 1.21, 1.30, 0.98 |
| 1,000 functions 6,000 times, nothing else | 16.3 ms | 12.9 ms | 0.91, 0.81, 0.95 |

The call through the table is `mov (table,i,8),%rsi; call *(%rsi)` with one pointer and
`mov 8(table,i),%rsi; call *(table,i)` with the pair: two loads each, but with one pointer the second waits for the first.
No time here is certain enough to decide: calls through the table show no clear winner, and where a loop does nothing but call (last
row), the pair was ahead twice by 10 to 20 % and once by no more than the noise. What is certain is that the pair makes tables twice as large.
**One pointer stays.** Reasons to look again: a real program that spends its time on calls through tables too large for the
cache, which this did not test, or a quiet computer that shows a clear gain.

**5. The rule for copied variables** was never built on `ast.changed`. It is in the flow state: only a change that can come
after the function was made is refused. All programs of the repository compile as before.
