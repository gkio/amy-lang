# The language

[Files](#files) · [Types and numbers](#types-and-numbers) · [Text](#text) · [Variables and constants](#variables-and-constants) ·
[Functions](#functions) · [Arrow functions](#arrow-functions) · [Ownership](#ownership) · [Structs](#structs) ·
[Enums](#enums) · [One of several types](#one-of-several-types) · [Newer parts](#newer-parts) · [Null](#null) · [Control flow](#control-flow) ·
[Errors](#errors) · [Panics](#panics)

A line with `// error:` shows what the compiler refuses, and its message.

## Files

- A program is one file and what it imports. Its top-level statements run from top to bottom. There is no `main`.
- `type Id = i64` and `type Handler = (request: Request) => Answer` give a type another name; it stays the same type.
- `import { a, B } from "./shapes"` reads `./shapes.amy`, relative to this file. `import { a as other }` gives it another name here. A name without `./` is a module of the
  [library](library.md). There is no other form of import.
- `export` goes before a `function`, `struct`, `enum`, `type` or `const`. An imported file can only declare things, and
  its constants have to be known when compiling. Files cannot import each other in a circle.
- `;` is optional. A line that starts with `.`, `+`, `&&` or `?` continues the one before; one that starts with `[` or `(`
  is a new statement.

## Types and numbers

| | |
| --- | --- |
| `i8` `i16` `i32` `i64`, `u8` `u16` `u32` `u64` | integers; `i64` unless something else is wanted |
| `f32` `f64` | a literal with a `.` or an exponent is `f64` |
| `bool`, `string`, `T[]`, `T \| null`, `Map<K, V>` | `Array<T>` is `T[]` |
| `(x: i64) => string` | a function |

- Both sides of an operator need the same type. A literal takes the type of the other side, an integer converts to a wider
  one by itself, and everything else needs `as`: `n as f64`, `x as u8`.
- `as` keeps the low bits of an integer, cuts off the fraction of a float, and turns `true` into 1. For text there is
  `n.toString()` or a template, and `parseInt`.
- Integers wrap around. `/` of two integers rounds towards zero: `7 / 2` is 3. `%` has the sign of the left side.
- Literals: `1_000_000`, `0xff`, `0b11`, `0o7`, `1e3` (a float).
- Operators: `+ - * / %`, `& | ^ ~ << >>`, `< <= > >=`, `== !=` (`===` means the same), `&& || !`, `?:`, `??`, `+=` and
  the like. `i++` is a statement and has no value.
- What goes first is as in JavaScript, but `as` comes before `*` and `+`: write `(a + b) as f64`.

```ts
const count = 3
const half = count as f64 / 2.0
const byte = 300 as u8           // 44
const ratio = count * 1.5        // error: expected i64, found f64
```

## Text

UTF-8. `length` and all positions count **bytes**, `text[i]` is a `u8`, and a literal of one byte can stand for one:
`text[i] == "a"`, `b >= "0" && b <= "9"`. The bytes cannot be changed one by one.

`+` joins text with a number, a `bool` or anything else that can be printed. `text += part` on a `let` adds to the end
without copying the rest, and so do `text = text + part`, ``text += `a ${b}` `` and ``text = `${text}a ${b}` ``, which make no other
text first. The same goes for fields and items, as in ``this.lines[i] = `${this.lines[i]}${part}` ``. Only if a part can change what the
text is in, as in `this.out = this.out + this.next()`, all of it is copied: put that part in a `const` before.

Escapes: `\n \r \t \0 \\ \" \' \x1b \u{1f600}`. Not `\u0041` and not `\b`.

## Variables and constants

`const` cannot get another value, but what is in it can change: `const xs = [1]`, then `xs.push(2)` is fine. `let` can do
both. Each needs a value. A name can be declared once per block, and one outside of functions only once per file, with functions, types and imports. An inner block can use it again.

A `const` outside of functions whose value is known when compiling is a **constant**: numbers, text, members of enums, and
arrays and structs of these. Functions can use it, it can be exported, and nothing can change it. Functions cannot see
any other variable from outside:

```ts
struct Weapon { name: string, damage: i64 }
const weapons: Weapon[] = [{ name: "knife", damage: 8 }, { name: "bow", damage: 20 }]
let hits = 0

function strongest(): i64 { return weapons.reduce((most, w) => w.damage > most ? w.damage : most, 0) }
function hit() { hits += 1 }     // a `let` at the top level is for all functions of the file
```

Its functions pass such a variable on by themselves, so nothing else changes: a list cannot change while a loop goes through it. Other files and methods do
not see it: pass it as a parameter there.

## Functions

```ts
function greet(name: string, greeting: string = "Hello"): string { return `${greeting} ${name}` }
function largest<T>(a: T, b: T): T { return a > b ? a : b }
function add(list: string[], word: string) { list.push(word) }      // changes the array of the caller
function addOne(mut n: i64) { n += 1 }
function keep(own list: string[]): string[] { return list }

const words: string[] = []
add(words, "one")
let n = 1
addOne(mut n)
print(`${greet("Ann")} ${largest(2.5, 1.5)} ${n} ${keep(words)}`)   // Hello Ann 2.5 2 [one]
```

- Parameters need types. The result type can be left out, except if the function calls itself.
- `return f(...)` in `f` is a loop in every build and needs no stack, also with `try` or a text to free. It stays a call if an argument borrows a variable of the function, or if one of them has a `drop` that does more than free memory.
- Defaults are literals or arrow functions, not named constants, which only fields of structs can have. There are no optional (`x?`), named or rest parameters.
- **Exported functions, methods of exported structs and methods in `extend`** have to say what others need to know: `mut`
  for a parameter that they change (`export function add(mut list: string[], ...)`), `mut` before a method that changes
  `this`, and `throws` if they can fail.
- The caller writes `mut` for an argument that gets another value, and for every number, `bool`, `string` and `T | null`
  that is changed. For the others it may be left out.
- Two arguments cannot be the same variable if the function changes it.
- A generic function is checked for each type it is used with, so errors show up at the call.
- `never` is the result type of a function that does not return, such as `quit`.

## Arrow functions

What an arrow function does with the variables around it depends on where it is written:

| Written | It uses them |
| --- | --- |
| as an argument, or after `const` | directly; it can change them, and nothing is allocated |
| in a field, an array or a `let`, after `return`, or for an `own` parameter | by taking them along: numbers and text are copied, arrays and structs move in |

```ts
let sum = 0
const add = (x: i64) => { sum += x }
add(1)
[2, 3].forEach(x => add(x))
print(sum)                                     // 6

struct Route { path: string, run: (name: string) => string }
const greeting = "Hello"
const routes: Route[] = [{ path: "/", run: name => `${greeting} ${name}` }]
print(routes[0].run("Ada"))

function adder(by: i64): (x: i64) => i64 { return x => x + by }
print(adder(2)(3))                             // 5
```

**A block after a call** is one more argument, for a function that takes one without parameters. `row({ gap: 4 }) { count++ }`
is `row(() => { count++ }, { gap: 4 })`, and `row { }` is `row(() => { })`. The call has to be a statement of its own, or
stand after `try`, and the `{` has to be in the same line. `return` leaves only the block.

- One that is kept cannot change what it took, and an error cannot leave it. Put a counter in a struct with a `mut` method.
- `return` leaves only the arrow function, and `break` cannot leave it. To stop early, use `for`, `find` or `some`.
- To return an object from an arrow, say which struct: `x => { return { x } as Point }`.
- Errors do not pass through `map`, `forEach`, `filter`, `sort` and so on: write a `for` loop, or handle the error inside.
- `xs.map(double)` works for a function declared with `function double(x: i64)`. For one in a variable, write
  `xs.map(x => double(x))`.
- `(change: (mut app: App) => void)` is a parameter that gets something to change; inside, call `change(mut app)`.

## Ownership

Numbers, `bool`, enums and structs of only these are copied. Text is copied whenever needed, without you noticing (except
in the [profiler](tools.md#profiler)); `return tree.text` moves it if `tree` ends there. Arrays, maps, structs with one of these or text inside, and structs with a `drop`
method have one owner, and are freed when it goes out of scope.

- `let b = a` moves. `const b = a` borrows. `mut b = a[0]` borrows and can give that place another value.
- A parameter borrows, `own` takes over. A field, an array item, `push`, `set` and `return` take over.
- Nothing can be moved out of an array item, a borrow or `this`. `let list = team.names` takes the field and ends `team`.
- A borrow lasts until its last use on the way that runs. Until then its source cannot be changed (after `const`) or used (after `mut`).
- A borrow cannot be stored in a field or an array, except in a [`ref struct`](#newer-parts). A function that returns one says `ref`:

```ts
struct Team { name: string, members: string[] }
extend Team { mut join(who: string) { this.members.push(who) } }

function longer(a: string[], b: string[]): ref string[] { return a.length > b.length ? a : b }
function copy(team: Team): Team { return { name: team.name, members: team.members.map(m => m) } }

const teams: Team[] = [{ name: "red", members: ["Ann"] }, { name: "blue", members: [] }]
for (const team of teams) team.join("Bo")              // changes the teams in the array
const saved = copy(teams[0])
teams[0] = { name: "green", members: [] }              // frees the old one
print(longer(saved.members, teams[1].members))         // [Ann, Bo]
const all: Team[] = [teams[0]]                         // error: cannot be moved out of it
```

**To empty a field of something you only borrow**, move its items with `pop()`, or give the whole struct another value.
**To remove an item**, `xs.remove(i)` or `xs.keep(x => !x.done)`. `filter` makes a new array, and works for text and plain data
only.

## Structs

```ts
struct Account {
  owner: string
  cents: i64 = 0                                       // a default is a constant, not a call
  _notes: string[] = []                                // `_`: private to this file

  static new(owner: string): Account { return { owner } }
  mut pay(cents: i64) { this.cents += cents; this._notes.push(`+${cents}`) }
  close(): i64 { return this.cents }
  format(mut out: string) { out += `${this.owner}: ${this.cents}` }
}
struct Pair<A, B> { first: A, second: B }

const account = new Account("Ann")                     // calls the static method `new`
account.pay(500)
print(account)                                         // Ann: 500, because it has `format`
const pair: Pair<string, i64> = { first: "a", second: 1 }
```

- Fields are separated by `,` or a new line. `{ owner }` is short for `{ owner: owner }`.
- `constructor` has no meaning; it would be a method with that name.
- `new` of a generic struct needs its types: `new Box<i64>(1)`.
- A struct with a private field can only be made in its own file, so export a function or `static new` for that.
- `mut` before a method that changes `this` is needed for exported structs, and good style for all.
- `own` before a method takes `this` over: it can change `this`, and give its fields away. `mut drop() { }` runs when the value is freed; it cannot be called or fail.
- A struct can contain itself behind `T | null` or in an array: `struct Node { value: i64, next: Node | null }`.
- `extend i64 { isEven(): bool { return this % 2 == 0 } }` adds methods to any type, also `extend<T> T[] { ... }` and `extend Color { ... }` for an enum. A name that the type already has as a method, also from another file or the library, is an error.
- `==` compares what is in structs, arrays, unions and tuples.
- `for (const key in value)` goes through the fields: `key` is the name, `value[key]` the field.

## Enums

`enum Color { Red, Green }` counts from 0; values such as `= 5` or text are not possible. A member prints as its number.
For its name use a table, `const names = ["red", "green"]`, then `names[color as i64]`. A number does not become a member.

## One of several types

```ts
struct Num { value: f64 }
struct Neg { of: Expr }
struct Add { left: Expr, right: Expr }
type Expr = Num | Neg | Add

function evaluate(e: Expr): f64 {
  switch (e) {                                         // has to handle all of them, or have a `default`
    case Num: return e.value
    case Neg: return -evaluate(e.of)
    case Add: return evaluate(e.left) + evaluate(e.right)
  }
}

// Borrows the tree and makes a new one: parts cannot be moved out of `e`.
function simplify(e: Expr): Expr {
  switch (e) {
    case Num: return { value: e.value }
    case Neg: return { of: simplify(e.of) }
    case Add: {
      const left = simplify(e.left)
      const right = simplify(e.right)
      if (left instanceof Num && left.value == 0.0) return right
      return { left, right }
    }
  }
}

const e: Expr = { left: { value: 0.0 }, right: { of: { value: 2.0 } } }
print(evaluate(simplify(e)))                           // -2
```

- Members can be any types, `type Id = i64 | string`, and generic, `type Result<T> = T | Failure`. `null` cannot be one:
  write `Expr | null` where it is used. Every choice except `T | null` needs a name of its own with `type`.
- An object becomes the member with exactly its fields. If two fit, say which: `{ side: 2.0 } as Square`.
  `switch` and `instanceof` tell them apart also if their fields are the same.
- `instanceof` narrows variables and fields, `switch` only variables. For an item: `const part = parts[i]`, then `part instanceof Num`.

## Newer parts

```ts
struct User { name: string, tags: string[], at: [i64, i64] }
interface Named { title(): string }
extend User { title(): string { return this.name } }
ref struct Token { text: string, at: i64 }

function titles<T extends Named>(all: T[]): string { return all.map(one => one.title()).join() }
function firstWord(text: string): Token { return { text: text.slice(0, text.indexOf(" ") ?? text.length), at: 0 } }
function* upTo(end: i64): Generator<i64> { for (let i = 0; i < end; i++) yield i }
function kind(at: [i64, i64]): string {
  switch (at) {
    case [0, 0]: return "corner"
    case [0, _]: return "side"
    case [x, y] if (x == y): return "diagonal"
    default: return "inside"
  }
}

const user: User = { name: "Ann", tags: ["new"], at: [3, 3] }
const { name, at: [x, y] } = user                      // borrows; `let` moves the parts, `mut` changes them in place
print(`${name} ${x + y} ${kind(user.at)} ${titles([user])}`)       // Ann 6 diagonal Ann
print(firstWord("let x = 1").text)                     // let
for (const n of upTo(3)) print(n)
print([1, 2, 3].values().map(n => n * 2).filter(n => n > 2).toArray())      // [4, 6]
let cells: u8[64]                                      // zeros, in place, without `push`
cells[0] = 1
```

- A tuple `[A, B]` has 2 to 16 parts and needs its type or a function that returns it: `[1, 2]` alone is an array.
- An interface is only for `<T extends Named>`. Having the methods is enough. For a mixed array, use `type Any = A | B`.
- A `ref struct` holds borrows. It can be a `const`, a parameter or a result, but not in an array, a map or a `let`.
- A generator is no value: use it in `for...of`, or with `map`, `filter`, `take`, `toArray`, `reduce`, `forEach`, `find`, `some`, `every` after it.
- `xs.map(f).filter(g).length` and the like run as one loop without an array in between, unless more than one of the functions does more than
  compute (prints, changes a variable, indexes, divides). `xs.values().map(f)...` never makes one, and `find`, `some`, `every` then stop it early.
- A constant can be made by a function of your own, which then runs while compiling: `const table = squares()`. It can read texts, but not put new ones together.

## Null

```ts
struct Node { value: i64, next: Node | null }

function last(node: Node): i64 {
  if (node.next == null) return node.value
  return last(node.next)                               // here it is a Node
}
print(last({ value: 1, next: { value: 2, next: null } }))
const port = parseInt("80x") ?? 8080
```

A test narrows a variable or a field through `if`, `else`, `&&`, `||`, `?:`, loops and early `return`, `continue` and `break`, until
something may have changed it: a new value, or a call that changes `node`, also without `mut` in front. The error then says which. Ask again after
that, or take `const next = node.next` before. An item (`nodes[i].next`) and the result of a call always need such a `const`. `??` gives
a value for `null`. There is no `?.` and no `!`.

If the items themselves can be `null`, compare twice: `pop`, `at`, `get` and `receive` of a `(string | null)[]`, `Map` or
`Channel` return a `string | null | null`.

```ts
const names: (string | null)[] = ["ann", null]
const name = names.pop()
if (name == null) print("there was no item")
else if (name == null) print("the item is null")     // this one
else print(name)
```

## Control flow

`if`, `while`, `for (let i = 0; i < n; i++)`, `for (const x of xs)`, `break`, `continue` as in JavaScript, also with a label:
`rows: for (...) for (...) { if (done) break rows }`.

- `for (const x of xs)` borrows each item, `for (mut x of xs) x *= 2` can give it another value. `xs` cannot grow or shrink
  meanwhile; use an index for that.
- `for...of` goes over arrays, `text.bytes()` and maps (`const [key, value]`). There is no `entries()`: use an index.
- `switch` takes numbers, text, `bool`, enums, `T | null` and types. Only the first `case` that fits runs, so no `break` is
  needed. `case 1: case 2:` share a body, and `case Circle { color }: case Square { color }:` too, if each names the same parts
  with the same types. If a `case` declares variables, give it braces.
- For an enum, a `bool` or one of several types, every possibility needs a `case`, or there is a `default`.

## Errors

A function that can fail leaves with an `Error`, which has a `message` for people and a `code` for programs:

```ts
import { readFile } from "fs"

export function readPort(path: string): i64 throws {
  const text = try readFile(path)                      // passes the error on
  const port = parseInt(text.trim())
  if (port == null) throw new Error(`${path} contains no port`, "BAD_PORT")
  return port
}

const port = try readPort("port.txt") catch 8080       // a value instead of the error
try {
  print(readPort("port.txt"))                          // no `try` needed inside of the block
} catch (e) {
  if (e.code == "ENOENT") print("there is no such file")
  else print(e)                                        // the message
}
const again = readPort("port.txt")                     // error: `readPort` can fail; write `try` before the expression
```

- `try` stands before the whole expression, `try a() + b()`, not in the middle: `try -f(x)`, not `-try f(x)`.
- `try` where nothing can fail is a mistake as well. A panic cannot be caught, so an index out of bounds is no reason.
- Only `Error` can be thrown, and `throw e` in a `catch` passes on what came. Put details into `message` and the kind into `code`. For more, return a `type`.
- `throws` is written after the result type: `f(): i64 throws`, or `f() throws`. Only exported functions need it.
- An error that nobody handles ends the program with status 1.
- A function that takes one which can fail: `function twice<R, E>(run: () => R throws E): R throws E { try run(); return try run() }`.

## Panics

An index or a slice out of bounds, dividing an integer by 0, running out of memory and `panic("message")` end the program
with status 101 and say where. Nothing is freed first. Check before: `xs.at(i)` and `text.indexOf(x)` return `null`.
So does very deep recursion (`Too many calls inside of each other`), after some 20,000 calls of a small function, in a light
task after some 600, and with `--sanitize` after some 5,000. Limit the depth to 1,000 when you parse what others wrote.

What must happen also after a panic or `quit`, such as giving a terminal back or deleting a file, goes into `atEnd`:

```ts
import { atEnd } from "cleanup"
import { remove, writeFile } from "fs"

const path = "/tmp/amy.lock"
const lock = atEnd(path, path => { try { remove(path) } catch { } })   // it can use only its argument
try writeFile(path, "")
```

It runs once: when `lock` goes out of scope, after a panic, at `quit`, or with `lock.run()`. `lock.disarm()` cancels it.
