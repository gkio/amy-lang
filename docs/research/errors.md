# Errors: how to compile `throw`, `try`, `catch` and `finally`

Snapshot 2026-12-23. Source links are pinned to the commit read. Marks: **[M]** measured by the source named, under its conditions; **[A]** claimed by the authors, no numbers; **[S]** seen by compiling small files for these notes (instruction counts and bytes, never times); **[I]** our inference. No benchmark was run for these notes. Amy's code is cited by function name.

**Built since then:** everything under "The design" except `finally` and errors that leave an arrow function, and `fs` and `http` with it. What it costs is in [ARCHITECTURE.md](../../ARCHITECTURE.md). One thing turned out differently: a function that can fail returns from a single block. With several, LLVM rebuilt the pair of value and error after the last call, which made recursive `fib` 12 % slower.

| Project | Commit | What was read |
|---|---|---|
| swiftlang/swift, swift-evolution | `6228f666`, `d0aae69c` | error rationale, calling convention, SILGen cleanups, SE-0413 |
| rust-lang/rust | `df72f21e` | MIR scopes, `try_map`, `io::Error` |
| ziglang/zig | `be248cc1` | AstGen, language reference |
| nim-lang/Nim, koka-lang/koka, ocaml/ocaml | `1faa1d25`, `d370c014`, `4707a6d8` | C code generator; yielding flag; arm64 traps, `Fun.protect` |
| modular/modular, anomalyco/blood, hylo-lang/hylo-new | `342bd6a4`, `9ccdccf9`, `1d558859` | error guides; Hylo's `Docs` |
| golang/go, llvm/llvm-project | `e580d345`, `ca7933e4` | `net/http`; LangRef |

## Answer

An error is a second return value: one pointer, null if all went well. A call that can fail is followed by one branch, marked unlikely. There is one type, `Error`, with a message and a code. `try` marks each place where an error leaves a function, so whether a function can fail is read off its text. Every failure edge is an ordinary early exit for `own.rs`. Panics still end the program.

## 1. Lowering: a second return value, no unwinding

- Unwinding costs almost no time on success. Swift still ["should not use table-based unwinding"](https://github.com/swiftlang/swift/blob/6228f6664b2322eb531f7f50b416650618600585/docs/ErrorHandlingRationale.md?plain=1#L1983-L1991) for ordinary errors: that favours success so far that failure becomes too slow [A]. Cleaning up needs [about as much code](https://github.com/swiftlang/swift/blob/6228f6664b2322eb531f7f50b416650618600585/docs/ErrorHandlingRationale.md?plain=1#L858-L863) either way [A].
- **Success, time:** return codes cost [1 to 4 cycles](https://www.open-std.org/jtc1/sc22/wg21/docs/papers/2019/p1886r0.html) more per function than aborting; exceptions on x64 about none [M, micro-benchmarks].
- **Size:** exceptions cost [382 KB once](https://www.open-std.org/jtc1/sc22/wg21/docs/papers/2019/p1640r1.html), and unwind tables 57 KB, on Clang x64 with `-Os` and static runtimes. For each function in between, return values were always smaller than exceptions [M].
- **Failure:** 100,000 C++ calls, 10 % failing: 19 ms became 247 ms with 12 threads, 31 ms became 6,425 ms with 128, because of a global lock ([P2544R0](https://www.open-std.org/jtc1/sc22/wg21/docs/papers/2022/p2544r0.html), Ryzen 9 5900X and EPYC 7713, gcc 11.2) [M]. Throwing was [over 100 times slower](https://www.open-std.org/jtc1/sc22/wg21/docs/papers/2019/p1886r0.html) than returning a code [M, micro-benchmark].
- **The shape of the result decides.** Recursive `fib`, their worst case, no failures: exceptions 12 ms, `std::expected` 63 ms, the same idea with the result in registers 19 ms, in assembly with a CPU flag 13 ms ([P2544R0](https://www.open-std.org/jtc1/sc22/wg21/docs/papers/2022/p2544r0.html)) [M]. So returning in registers matters more than avoiding the branch [I].
- **Against us:** exceptions beat return codes by 7 % in size and 4 % in time in [Midori](https://joeduffyblog.com/2015/12/19/safe-native-code/) [A: "some key benchmarks", unpublished]. Parsing JSON in Rust got [0 to 40 % faster](https://purplesyringa.moe/blog/you-might-want-to-use-panics-for-error-handling/) with unwinding instead of `Result` [M, success path, one library]. Part of that may be results that go through memory [I].
- Others: Nim tests [an error flag](https://github.com/nim-lang/Nim/blob/1faa1d2565597857ddda8dcd735fc20b66b20899/compiler/ccgstmts.nim#L839-L849) after calls that can raise, Koka a [yielding flag](https://github.com/koka-lang/koka/blob/d370c014eb875fa8c6aaf269a6eedf6fbb21b6d2/kklib/include/kklib.h#L470-L476). Go and [Mojo](https://github.com/modular/modular/blob/342bd6a4bd90a073b1a384f6185b900ac8d52858/Mojo/docs/site/manual/errors/index.mdx?plain=1#L5-L9) return errors as results. OCaml sets up a handler in [three instructions](https://github.com/ocaml/ocaml/blob/4707a6d8e74ea52b60958e16f752e8bab1481fa2/asmcomp/arm64/emit.mlp#L1201-L1207) and jumps to it, which needs a collector: nothing is freed on the way. Hylo documents nothing yet.

**Recommendation:** error values. Amy also has no choice: `nounwind` is on every function, and the fibers planned in `concurrency-and-std.md` have no stack to spare for an unwinder.

## 2. In LLVM IR: a pointer in a register

The same program in six shapes, by hand in IR, `clang -O3` (Apple 21). `leaf` fails if its argument is negative; `mid` calls it twice while owning a buffer. Numbers are instructions on the path without an error [S].

| Shape | arm64 `leaf` / `mid` | x86-64 |
|---|---|---|
| cannot fail | 2 / 20 | 2 / 24 |
| unwinding (`invoke`) | 3 / 20 | 5 / 21 |
| **`{ i64, ptr }` returned** | **4 / 23** | **6 / 26** |
| `swifterror` | 3 / 25 | 5 / 31 |
| `ptr` returned, value through a pointer | 5 / 28 | 6 / 30 |
| value and flag through a pointer, today's `T \| null` | 7 / 35 | 7 / 35 |

- On x86-64, differences of about 3 are register allocation: unwinding "beats" a function that cannot fail.
- `swifterror` pins the error to [one register](https://github.com/llvm/llvm-project/blob/ca7933e47d3a3451d81e72ac174dcb5aa28b59d1/llvm/docs/LangRef.rst?plain=1#L1608-L1622), `x21` or `r12`. Swift chose it so that a function that cannot fail can stand in for one that can, at the price of [a callee-saved register](https://github.com/swiftlang/swift/blob/6228f6664b2322eb531f7f50b416650618600585/docs/ABI/CallingConvention.rst?plain=1#L665-L677). Amy compiles whole programs and does not need that.
- Swift also warns against [mixing the error into the result](https://github.com/swiftlang/swift/blob/6228f6664b2322eb531f7f50b416650618600585/docs/ABI/CallingConvention.rst?plain=1#L631-L637). Others do mix: rustc 1.100 returns `Result<i64, Box<E>>` in two registers, but `Result<&[u8], Box<E>>` and any result with a 48-byte error in memory; Zig 0.17.1 with ReleaseFast even `E!i32` [S]. A separate pointer avoids that.
- `{ ptr, i64, ptr }` and `{ double, ptr }` stay in registers too, and a loop whose index check throws still vectorises [S].
- **Give the branch weights, and repeat the drops on each edge.** Sixteen failing calls in a row, each with a value to free, arm64 bytes [S]:

| | drops on each edge | one shared chain |
|---|---|---|
| `drop` is a call | 604 | 604 |
| `drop` inlined, no weights | 1,468 | 1,116 |
| `drop` inlined, weights 1 to 2,000 | 1,084 | 1,084 |

So a shared chain gains nothing once there are weights; LLVM seems to merge equal tails [I]. Unwinding took 688, and 204 of tables. Do not mark callees `cold`: it spreads (`RESEARCH.md`).

**Recommendation**

| Result | Function returns | Value |
|---|---|---|
| nothing | `ptr` | |
| number, `bool`, pointer | `{ T, ptr }` | in the pair |
| borrowed array or string | `{ ptr, i64, ptr }` | in the triple |
| struct, array, string, `T \| null` | `ptr` | through `%ret`, as today |

Only functions that can fail change. In the last row the return register is free today, so an owned result costs one test [I].

## 3. What can be thrown: one `Error`

```ts
export struct Error {
  message: string
  code: string
  static new(own message: string, own code: string = ""): Error { return { message: message, code: code } }
  format(mut out: string) { out.push(this.message) }
}
```

- Swift started with one type and asked for ["reasons why they need anything more"](https://github.com/swiftlang/swift/blob/6228f6664b2322eb531f7f50b416650618600585/docs/ErrorHandlingRationale.md?plain=1#L682-L686). Having added typed throws, it still calls the untyped form [the better default for most code](https://github.com/swiftlang/swift-evolution/blob/d0aae69cad105358714847c79c2d4be5f16019fb/proposals/0413-typed-throws.md?plain=1#L91) [A]. Midori needed about [one typed error for ten plain ones](https://joeduffyblog.com/2016/02/07/the-error-model/) and added types after years [A].
- `code` is what programs compare. Node calls it ["the most stable way to identify an error"](https://github.com/nodejs/node/blob/1083142e4894beb5806100513770aabcba93f52b/doc/api/errors.md?plain=1#L286-L293) [A].
- Throwing any value needs runtime types, unions need `match`, and bare codes lose the path.
- **Size.** `Error` is 48 bytes. It travels in a box, as [`io::Error`](https://github.com/rust-lang/rust/blob/df72f21ebbce200bb5f5756c920b7ee4d6122756/library/core/src/io/error/repr_bitpacked.rs#L23-L28) does to fit one pointer. `throw` allocates, `catch` unpacks and frees. Swift finds [allocating here acceptable](https://github.com/swiftlang/swift/blob/6228f6664b2322eb531f7f50b416650618600585/docs/ErrorHandlingRationale.md?plain=1#L1518) [A]. Literal messages and codes own no memory, so a failure is one allocation plus what the message needs [I].
- **Context** goes in the message at the place that knows it: `cannot open notes.txt: no such file`. No `cause` chain yet.
- **Uncaught:** drop everything, print `error: ` with the message and the line of the top-level statement to stderr, exit with 1, as [Blood](https://github.com/anomalyco/blood/blob/9ccdccf99f290c9f872cd8423623b5e787ff7494/docs/guide/effects.md?plain=1#L48) does. A panic stays 101 and drops nothing.
- **Risk.** In 198 failures of five distributed systems, 92 % of the catastrophic ones came from [handling errors wrongly](https://www.usenix.org/system/files/conference/osdi14/osdi14-paper-yuan.pdf), 35 % from trivial causes such as empty handlers or catching too much [M]. One type invites catching too much. The answer is a short way to pass the rest on: `if (e.code != "ENOENT") throw e`.

## 4. Written or inferred: `try` at the call, `throws` on exports

- Swift: without marks a reader [cannot see which calls can fail](https://github.com/swiftlang/swift/blob/6228f6664b2322eb531f7f50b416650618600585/docs/ErrorHandlingRationale.md?plain=1#L389-L433). If all are marked, whether a function throws can be decided [before type checking](https://github.com/swiftlang/swift/blob/6228f6664b2322eb531f7f50b416650618600585/docs/ErrorHandlingRationale.md?plain=1#L1390-L1395), which "dramatically simplifies" the checker [A]. Swift does this for [closures](https://github.com/swiftlang/swift-evolution/blob/d0aae69cad105358714847c79c2d4be5f16019fb/proposals/0413-typed-throws.md?plain=1#L1136).
- Zig infers sets instead. Such functions become generic and are ["incompatible with recursion"](https://codeberg.org/ziglang/zig/src/commit/be248cc1fdc3cc654f9ec8ba68514bcb93b204fe/doc/langref.html.in#L3246-L3251).
- Java's lists fail for two reasons, says [Hejlsberg](https://www.artima.com/articles/the-trouble-with-checked-exceptions): adding one breaks callers, and they grow until people write `throws Exception`. A yes or no cannot grow, and breaking callers when it changes is [right](https://joeduffyblog.com/2016/02/07/the-error-model/), since they must decide something new.
- **Against marks:** the C++ committee polled [mostly against them](https://www.open-std.org/jtc1/sc22/wg21/docs/papers/2019/p0709r4.pdf), section 4.5, and Go dropped `try` because it [hid exits inside nested expressions](https://go.dev/blog/error-syntax). So ours stands at the front of the whole expression, never in the middle.
- `throws` after the return type is what people [asked of TypeScript](https://github.com/microsoft/TypeScript/issues/13219), which closed the request as not planned.

**Recommendation:** `try` before an expression whose error leaves the function. Inside a `try` block no more marks are needed, so JavaScript works there unchanged. A private function needs no declaration; an exported one that can fail must say `throws`. Swift wants the mark inside its blocks too, so leaving it out is our choice, not evidence.

## 5. Drops on failure edges

- Swift gives each `throw` a [destination with a cleanup depth](https://github.com/swiftlang/swift/blob/6228f6664b2322eb531f7f50b416650618600585/lib/SILGen/SILGenStmt.cpp#L1374-L1402) and [emits the cleanups down to it](https://github.com/swiftlang/swift/blob/6228f6664b2322eb531f7f50b416650618600585/lib/SILGen/Cleanup.cpp#L165-L182) before the jump. Amy's `jump` does exactly this for `break`.
- **The hard case** is `f(make(), g())` when `g` fails: `make()` has no owner yet. rustc [schedules each finished operand for drop](https://github.com/rust-lang/rust/blob/df72f21ebbce200bb5f5756c920b7ee4d6122756/compiler/rustc_mir_build/src/builder/scope.rs#L1519-L1549) and marks it moved at the call. Unchanged, Amy would leak here, and in `return { a: f(), b: g() }`, whose fields are written straight into `%ret` [S].

| Case | On failure | Work |
|---|---|---|
| earlier `own` argument, earlier struct field | hidden owned local, moved once the last operand is done | **new** |
| partly built array, template | already a hidden owned local | none |
| `own` arguments of the failing call | the callee owns and drops them | none |
| `mut` arguments | valid, perhaps half changed | document |
| borrowed values | nothing: the owner drops them, and the borrow ends with the call | none |
| `break`, `continue`, `return` in a loop or `try` | the drops they have today, plus `finally` | none |
| `x = try f()` | `x` keeps its old value, since the value is finished first | none |
| moved on one failing path only | missing drops on the other edges, as for `break` | extend |

- **`finally`.** Zig puts the deferred code [at each exit](https://codeberg.org/ziglang/zig/src/commit/be248cc1fdc3cc654f9ec8ba68514bcb93b204fe/lib/std/zig/AstGen.zig#L2999-L3013). Do the same: check the block, in the scope outside the `try`, once for the normal end, once for each `return`, `break` and `continue`, and once for all errors together, as a hidden handler that throws again. `own.rs` then sees ordinary code, without flags. Nested blocks multiply, so keep a limit.
- **Leaving it early** is an error in [C#](https://github.com/dotnet/csharpstandard/blob/4071193271c836b3d2038a755f973795c4f223db/standard/statements.md?plain=1#L1831-L1833), and for `defer` in [Swift](https://github.com/swiftlang/swift/blob/6228f6664b2322eb531f7f50b416650618600585/include/swift/AST/DiagnosticsSema.def#L5803-L5805) and [Zig](https://codeberg.org/ziglang/zig/src/commit/be248cc1fdc3cc654f9ec8ba68514bcb93b204fe/lib/std/zig/AstGen.zig#L7982-L7990). Python [now warns](https://peps.python.org/pep-0765/), since most uses found were wrong. An error may not leave it either: OCaml has to wrap it in [`Finally_raised`](https://github.com/ocaml/ocaml/blob/4707a6d8e74ea52b60958e16f752e8bab1481fa2/stdlib/fun.ml#L28-L39) so as not to lose the first one.
- `drop` stays the main tool. `errdefer` is not needed: whatever is not moved is dropped.

## 6. Panics

- Index, division, memory and `panic()` stay panics. Midori counted about [ten bugs for one recoverable error](https://joeduffyblog.com/2016/02/07/the-error-model/), and over 90 % of its functions could not fail [A].
- A panic cannot be caught. Without unwinding nothing on the way is dropped, and a `mut` value may be half changed. Go's server does [recover from a handler's panic](https://github.com/golang/go/blob/e580d345730fd53d8e8a2c660a9b8b91a781632a/src/net/http/server.go#L3885-L3906), but Go runs deferred calls on the way and collects garbage.
- **A server survives a failing request**, because an error is a value caught in the loop. It does not survive a bug; run several processes and restart the one that ends.

## 7. Callbacks

- Rust writes [`try_map`](https://github.com/rust-lang/rust/blob/df72f21ebbce200bb5f5756c920b7ee4d6122756/library/core/src/array/mod.rs#L642) next to `map`. Swift has `rethrows`, and [typed throws with `Never`](https://github.com/swiftlang/swift-evolution/blob/d0aae69cad105358714847c79c2d4be5f16019fb/proposals/0413-typed-throws.md?plain=1#L352-L356) replace it. Mojo [infers it from the argument](https://github.com/modular/modular/blob/342bd6a4bd90a073b1a384f6185b900ac8d52858/Mojo/docs/site/manual/errors/index.mdx?plain=1#L726-L738).
- [closures.md](closures.md) makes an arrow a hidden type argument, so `map` is compiled for each arrow. It writes `try f(x)` once, and `try paths.map(p => try readFile(p))` can fail because this arrow can. C++ proposed the same: [in generic code `try` is allowed, not required](https://www.open-std.org/jtc1/sc22/wg21/docs/papers/2019/p0709r4.pdf).
- A function that fails only through a function passed to it says nothing about it, even if exported. For such an instance the answer comes from its checked body, on demand, as in `inferred_return`; if it calls itself, from its text.

**Needed from closures:** (1) `T::Closure` knows whether its arrow can fail, by the rule for functions; (2) the signature in `T::Function` has the same bit, written `(path: string) => string throws`; (3) one that cannot fail fits where one that can is expected; (4) `K::Closure`, like `K::Struct`, saves captures if a later operand can fail.

## The design

1. `throw new Error(message, code)` leaves the function. Only an `Error` can be thrown.
2. If a call can fail and nothing here handles that, write `try` before the expression. It covers everything to its right: `try a() + b()`.
3. `try { } catch (e) { }` handles what fails inside. A block needs no more marks inside, with or without `catch`.
4. `try f() catch other` gives `other` if `f` fails.
5. A function can fail if it has a `throw` or a `try` that no `catch` handles. Exported functions then say `throws` after the return type. Saying it without failing is allowed.
6. `T | null` means "there is none". `throws` means "it did not work, and here is why".
7. `finally { }` runs on every way out, and cannot be left early.
8. `drop` and `format` may not fail, and C functions never throw.
9. At the top level, `try` ends the program with the message and exit code 1.

### Must compile

```ts
import { readFile, writeFile } from "fs"

export struct Config { port: i64, name: string }

export function load(path: string): Config throws {
  const text = try readFile(path)                    // leaves with its error
  const port = parseInt(text.trim())
  if (port == null) throw new Error(`${path}: not a port`, "BAD_CONFIG")
  return { port: port, name: path.clone() }
}

function loadOr(path: string, port: i64): Config {   // cannot fail
  try {
    return load(path)
  } catch (e) {
    if (e.code == "BAD_CONFIG") print(e)
    return { port: port, name: "default" }
  }
}

struct Pair { a: string, b: string }
function both(): Pair { return try { a: readFile("a"), b: readFile("b") } }   // private: inferred. `a` is freed if `b` fails

const notes = try readFile("notes.txt") catch ""
const config = try load("app.conf") catch panic("no configuration")

let tries = 0
while (true) {
  try { writeFile("out.txt", notes); break }
  catch (e) { if (tries == 3) throw e }
  finally { tries++ }
}
```

`try {` starts a block only at the start of a statement; elsewhere it is an expression.

### Must be rejected

```ts
const text = readFile("a")           // error: `readFile` can fail; write `try` before it, or put it in a `try` block
const n = try parseInt("5")          // error: nothing here can fail; remove `try`
const m = 1 + try count()            // error: `try` goes before the whole expression
throw "no"                           // error: expected Error, found string
export function a(): string { return try readFile("a") }  // error: `a` can fail, so it needs `throws` after its return type
struct File { mut drop() { try flush() } }                // error: `drop` cannot fail; handle the error here
try { count() } finally { return }   // error: `return` cannot leave `finally`
try { count() } finally { try flush() }   // error: an error cannot leave `finally`; handle it here
try { count() }                      // error: expected `catch` or `finally`

let list = [1]
try { take(list); count() } catch (e) { print(list) }     // error: `list` no longer has a value here
let size: i64 | null = 1
try { size = null; count() } catch (e) { print(size + 1) } // error: this may be null; compare it with `null` first
```

Here `count` and `flush` can fail, and `take` takes its argument over. Generic functions may contain a `try` in which nothing fails.

### The standard library

```ts
export function readFile(path: string): string throws {
  const name = try cText(path)                       // "a path cannot contain a zero byte", EINVAL
  let text = ""
  unsafe {
    const number = open(name._bytes._items, 0)
    if (number < 0) throw systemError("cannot open", path)
    const file: File = { _number: number }           // closed by `drop` on every way out
    if (!readAll(number, mut text._bytes)) throw systemError("cannot read", path)
  }
  return text
}
```

`systemError` reads `errno` first. The value of a `throw` is finished before the drops run, so `close` cannot overwrite it. `writeFile` still calls `close` itself, because a full disk may only show there and `drop` cannot fail. `errno` is `*__error()` on macOS and `*__errno_location()` on Linux, so it goes into files like `std/http/system.*.amy`.

| Module | Signatures |
|---|---|
| `fs` | `readFile(path): string throws`, `writeFile(path, text) throws`, `remove(path) throws`, `exists(path): bool` |
| `http` | `serve(port, address): Server throws` (`EADDRINUSE`, `EACCES`, `EINVAL`). `next` and `respond` do not fail: a lost connection is the server's business. A client's `fetch` fails if there is no answer, not on status 404 |
| `process` | `args()`, `quit(code)` as today. Later `env(name): string \| null` and `run(program, args): Output throws`, where a bad exit code is part of `Output` |
| core | `parseInt`, `indexOf`, `pop`, `at` keep `null`: "none" is their answer |

```ts
let server = try serve(8080)
while (true) {
  const request = server.next()
  try { server.respond(request, answer(request.query())) }
  catch (e) { server.respond(request, e.message, e.code == "BAD_REQUEST" ? 400 : 500) }
}
```

Cancelling a blocked call, which `concurrency-and-std.md` needs, is one more code: `ECANCELED`.

## What has to change

- **Parser.** `finally` becomes a keyword; `throws` is only a word after a return type. `StmtKind::Try` gets optional `catch` and `finally`; a new expression `Try(value, fallback)` sits at the level of `assignment`. `Func.fails` is set like `returns_value`, and `arrow` saves and restores it. New keywords also belong in the editor grammar, which a test compares.
- **hir.rs.** `Function.fails`, and three nodes:

```rust
/// Leaves with the error in the local: to the innermost `Catch`, or out of the function.
Throw(L),
/// The value of `call`. If it failed, the error is in the local and `failed`, which never finishes, runs.
Check { call: Box<E>, error: L, failed: Box<E> },
/// `body`, or `handler` if an error left it.
Catch { body: Box<E>, error: L, handler: Box<E> },
```

- **check.rs, call.rs.** `Signature.fails` comes from the parser, so it is known before any body is checked, except where section 7 asks the instance. `apply` wraps a failing call in `Check` and reports a missing mark. `drop` and `format` are refused next to today's shape check. Two core functions box and unbox.
- **body.rs.** Builds `Throw` and `Catch`. `try a catch b` is a `Catch` with a value. At the start of a handler, `forget_changed` runs over the block; after it, only what is known on both paths stays. Copies `finally` as in section 5 and refuses to leave it.
- **own.rs.** `Check`: walk the call, keep a copy of the flow, walk `failed`, restore it, as `branch` does for a side that never finishes. `Throw`: `drops(outer)` of the innermost `Catch`, or `drops(0)`, and note what is moved, as `jump` does. `Catch`: what is moved at the handler is the union over its edges; `before_breaks`, made general, adds the missing drops. In `call` and for `K::Struct`: `save` an operand that needs dropping if a later one can fail. **Two traps:** `sources` must look through `Check` and `Catch`, since its last arm takes any other node for "no borrow" and would accept dangling ones. And `before_breaks` stops at inner loops, while the version for errors must enter them and stop at the body of an inner `Catch`.
- **codegen.rs.** `returned` and `call` follow the table in section 2. `Check` is `icmp`, `br` with weights. `Throw` is a jump or a `ret`; at the top level it calls a function that prints the error and the line and exits with 1. `K::Return` adds a null. Assignment already finishes its value in a temporary, so a failing call never writes into what a handler can see.

**Order:** (1) `throw`, `try`, `catch` and the ownership cases, with the fuzzer; (2) `fs` and `http`; (3) `finally`; (4) callbacks, with closures.

## Experiments for what is open

1. **Is it sound?** Let `crates/amy_cli/tests/ownership_fuzz.rs` create functions that fail at the n-th call, for every n, under `--sanitize`. This decides whether stage 1 is done.
2. **What does it cost?** JSON parser and HTTP server, inner functions with and without `throws`, both machines. Try `swifterror` only if checks cost over 3 %.
3. **Do hidden operands cost?** Compare the assembly of `both()` with and without failing calls.
4. **Do marks get in the way?** Port `std` and three programs, count the marks, and try both rules inside `try` blocks.
5. **Compile time.** Drops grow with failing calls times live values. Time 200 calls with 50 values; share the tail only if it shows.

## Left out on purpose

- Typed errors, `instanceof`, several `catch` clauses. They can come later: nothing outside the program depends on the layout.
- `cause`, stack traces and traces of returns. Zig calls return traces [practically free on success](https://codeberg.org/ziglang/zig/src/commit/be248cc1fdc3cc654f9ec8ba68514bcb93b204fe/doc/langref.html.in#L3300-L3326) [A]; add them to debug builds if one line is not enough.
- Catching panics, `errdefer`, retry, a warning for empty handlers.

## Weak evidence

- Nothing is timed in Amy. The counts in section 2 come from one tiny program.
- All timings are from other languages, mostly micro-benchmarks. The two on real code, Midori and JSON in Rust, favour unwinding on the success path.
- That marks and a single error type suit people is the opinion of implementers. C++ and Go turned them down.
- Not read: Renwick et al. on cheap C++ exceptions (access refused) and TypeScript's reasons for refusing `throws`.
