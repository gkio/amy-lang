# Messages of the compiler and what to do

[Ownership](#ownership) · [Null and types](#null-and-types) · [Errors and `try`](#errors-and-try) ·
[Functions](#functions) · [Tasks](#tasks) · [Names and syntax](#names-and-syntax) · [While running](#while-running)

A message has the place, the line, and often a second place that explains it ("it was moved here", "this still borrows
it"). Read that one first. `(in ... with T = P)` means that a generic function does not fit the type you gave it. Fix the
first message, run again. `...` stands for a name or a type here.

## Ownership

| Message | Do |
| --- | --- |
| `` `x` no longer has a value here`` | it was moved by `let b = x`, `push(x)`, a field, `return` or an `own` parameter. Use it before that, borrow with `const b = x`, or give away a copy |
| `` `n` is no longer whole here, without `n.tags` `` | `let t = n.tags` took a field out. Use `n` as a whole before that, or give the field a new value first: `n.tags = []` |
| `` `x` only borrows its value; declare the parameter `own` to take it over`` | you store or return a parameter. Write `own x`, or return a copy; to only lend it on, use the result type `ref T` |
| `` `x` only borrows its value; declare it with `let` to take it over`` | `x` stands for an item of something else: store a copy, or take the item out with `pop()` |
| `this value is part of a larger one and cannot be moved out of it` | `let x = xs[0]`, `filter` on structs, `return this.items`. Use `const x = xs[0]`, or copy the fields into a new struct |
| `this value is borrowed and cannot be moved` | the same for what `slice`, `find`, `at`, `get` return: copy it with `.map(x => x)`, or shorten the array itself with `pop()` |
| `cannot change ... here` + `this still borrows it` | a `const` into it is used further down. Move that use up, keep an index, or copy the value |
| `cannot use ... here` | something that changes it is still in use: a `mut` variable, an arrow function or a task |
| `cannot change a borrowed value` | an item of a slice. Keep an index into the array |
| ``an array of a fixed length has no `push` `` | `let a: i64[4]` always has four items. Give them new values with `a[i] = ...`, or use `i64[]` |
| ``a chain has no `first` `` | after `values()` come `map`, `filter` and `take`, and then one of the ends that the message lists |
| `... is moved inside a loop` | make the value inside the loop, or copy it in each round |
| `... is passed twice, and the function changes it` | pass a copy as one of them |
| `this method only borrows this` | you give away a field of `this`. Declare the method `own`, or return a copy |
| `... ends with this function, so a borrow of it cannot be returned` | return the value itself: remove `ref` |
| `... a change to that one would be lost; to change what the map has, write map.getOrInsert(key, [])` | `const g = map.get(key) ?? []` is for reading. `map.getOrInsert(key, []).push(x)` adds to the list in the map |
| `this value would be freed before it is used; store it in a variable first` | give the temporary text or array a name with `const` |
| ``this is a part of `a`, whose type names no type parameter of the result`` | in `f<K, V>(a: K, b: V): ref V`, callers take it that the result is no part of `a`. Return a part of `b`, or give `a` a type that names `V` |
| `a ... only borrows, so it can be a variable, a parameter or a result, but nothing can keep it` | a `ref struct`, or what `xs.at(0)` and `map.get(key)` give, cannot go into an array, a map or another struct. Store an index, or check for `null` and store a copy |
| `` `f` returns a borrow, and has to say so `` | write the type of the result that the message names, as in `: ref string \| null` |
| `` cannot change `x`: it is a constant that functions share `` | pass it as a parameter, or copy what is in it into a variable |

## Null and types

| Message | Do |
| --- | --- |
| `this may be null; compare it with null first` | `if (x == null) return ...` before, or `x ?? other`. If it was compared, the note names what may have changed it since: compare again after that |
| `this may be null; store it in a const, and compare it with null first` | it is an item or a call, which can be another one each time: `const next = nodes[i].next`. |
| `this can be ... or ...; find out which` | `switch (x) { case Circle: ... }` or `x instanceof Circle`, on a variable; `instanceof` also on a field |
| `string is never null` | remove the comparison; for text that may be missing, the type is `string \| null` |
| `expected i64, found f64`, `expected integer, found f64` | `n as f64`, or write the literal as `2.0` |
| `expected i32, found i64; convert it with as` | `x as i32` keeps the low bits |
| `expected bool, found ...` | compare: `n != 0`, `text != ""`, `x != null` |
| `cannot tell which struct this is` | `const p: P = { ... }` or `{ ... } as P` |
| `... has no field ...; did you mean ...?`, `...; it has ...` | the name does not exist; the message has the one that was probably meant, or all that there are |
| `... is not defined; it is in the library: import { ... } from "..."` | add that import |
| `cannot infer T`, `x needs a type` | nothing says what is in it: `const xs: i64[] = []` or a first `xs.push(1)`, `let x: string \| null = null` |
| `P has no method format` | `print` of a struct or a function: add `format(mut out: string)`, or print `inspect(p)` from `"log"` |
| `this operator does not apply to ...` | no `<` for `bool`, arrays and structs; no `==` for functions and types of the library such as `Map`: compare parts |
| `nothing in ... has exactly these fields` | the object fits no member of the `type`: check the names, or add `as Member` |
| `this switch has no case for ...` | add it, or a `default` |
| `` `|` puts the bits of these numbers together, so this is one number `` | `case 1 \| 2:` would mean `case 3:`. Write `case 1: case 2:` |
| `... contains itself, so it would have infinite size` | put `T \| null` or an array in between |
| `` `...` is an interface, and no type of its own `` | `function show<T extends Named>(x: T)`. For a list of several types, `type Any = Cat \| Dog` |

## Errors and `try`

| Message | Do |
| --- | --- |
| `` `f` can fail; write `try` before the expression`` | `try f()`, `try f() catch other`, or put the statements into `try { } catch (e) { }` |
| `` `try` goes before the whole expression`` | `try -f(x)`, `const n = try a() + b()` |
| `` nothing here can fail; remove `try` `` | remove it. Panics, such as an index out of bounds, cannot be caught |
| `` `f` can fail, so it needs `throws` after its return type`` | `export function f(): i64 throws { ... }` |
| `an error cannot leave a function that is passed on; handle it in there` | `map`, `forEach` and the like: use a `for` loop, or `try ... catch` inside. Tests, tasks and handlers of a server may fail |
| `expected Error, found string` | `throw new Error("message", "CODE")` |

## Functions

| Message | Do |
| --- | --- |
| `` the function changes this argument; pass it as `mut` `` | `f(mut x)` |
| `` `f` changes `x`, and others can call it, so it has to say so`` | exported functions and methods: `mut x: T`, or `mut method()` |
| `` cannot change `x`; declare it with `let` `` | for a parameter: `let y = x`, or `mut x: T` if the caller should see it |
| `` `x` is not defined here: it is no constant`` | functions see each `let` of the top level, but no `const` that is worked out when the program runs: say `let`, or pass it |
| `` `f` calls itself, so it needs an explicit return type`` | add it. An arrow function cannot call itself: use `function` |
| `... must return ... on every path` | a `return` at the end, or `panic("...")` where it cannot come |
| `` `slice` takes 2 arguments, but 1 was given`` | `s.slice(from, s.length)` |
| `` `x` would hold no value`` | `sort`, `push` and `reserve` return nothing |
| `this function is kept, so it cannot change ...` | put what changes into a struct with a `mut` method |
| `cannot change ...: the function here has its own copy` | the function was made before the change: make it after that, or pass the value as a parameter |
| `expected (integer, i64) => unknown, found (i64) => i64` | `xs.map(f)` with `f` in a variable: `xs.map(x => f(x))` |
| `... is private to the module that declares it` | names with `_`. A struct with such a field needs a function in its own file that makes it |
| `... only runs with the program` | constants that functions use are made while compiling: no files, clock or printing there. Make it in the statements, and pass it on |

## Tasks

| Message | Do |
| --- | --- |
| `... cannot change here, because several threads run this function at once` | return a value and combine the results, or put it into a `Mutex` or an `Atomic` from `"shared"` |
| `this task can go on after the end of ...` | pass the value as the argument: `group.task(own => f(own), value)` |
| `cannot use ... here` + `this task can still change it` | `join` the task first, or end the block of the group |
| `a group needs a block to end with`, `a group stays in the block that made it` | `const group = new Group()` where it is used, never as a parameter or field |
| `` this gives it a mutex, a connection or an end of a channel; use `task` or `thread` `` | `run` and `parallelMap` are for work that never waits |

## Names and syntax

| Message | Do |
| --- | --- |
| `string has no method ...`, `i64[] has no method ...` | it does not exist: see [library.md](library.md) |
| `there is no standard module ...` | names are short: `"fs"`, `"process"`, `"http"`, not `"node:fs"` or `"std/fs"` |
| `expected ; or a new line, found ...` | a keyword that does not exist, such as `class`, `async`, `var` |
| `expected a name, found {` | `type P = { ... }`, which is `struct P { ... }`, or a pattern as a parameter: take the value apart inside |
| `expected an expression, found ...` | spread, a regular expression, `function` or `if` as a value |
| `only the file being run can have top-level statements` | move the statements out of the imported file |
| `cannot loop over string` | `for (const byte of text.bytes())`, or an index |
| `... takes no function, so no block can follow it` | a `{` after a call in the same line belongs to the call; for a block of its own, begin a new line |
| `... is an extern function; call it inside unsafe { }` | [unsafe.md](unsafe.md) |
| `C does not know where the fields of ... are` | declare it as `extern struct` |
| `C has no values of type string` | pass the address of its bytes, see [unsafe.md](unsafe.md) |

## While running

```text
error Index 3 is outside an array of length 3
  src/scores.amy:8:10
  8 │ return scores[index];
    │        ^^^^^^^^^^^^^
  at scoreAt  src/scores.amy:8:10
  at main     main.amy:4:7
```

| What happens | Why |
| --- | --- |
| status 101 | a panic: an index or slice out of bounds, division by zero, `panic()`. The place at the top is in your code |
| `Too many calls inside of each other`, status 101 | recursion without an end or too deep. The list says which functions, and how often |
| status 1 with a message | an error that nobody handled, or a program that does not compile |
| `Segmentation fault`, status 139, or nothing at all | a mistake in `unsafe`: run it with `--sanitize` |
| it hangs | tasks that wait for each other, or a [sender that still exists](concurrency.md#traps) |

If a program that has no `unsafe` crashes in another way, or the compiler itself stops, it is a bug in Amy: make the program
as small as you can and report it at https://github.com/gkio/amy-lang/issues, after asking the person you work for.
