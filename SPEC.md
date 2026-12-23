# The Amy language

This describes what the compiler does today. Every code block here is compiled by the test suite;
where a comment says `error:`, the compiler has to reject that line with that message. What is
missing is listed [at the end](#not-implemented).

## Programs

A program is one file with the extension `.amy` and whatever it imports. The statements at the top
level run from top to bottom; there is no `main` function. A `;` at the end of a line is optional.

```ts
import { readFile } from "fs"        // the standard library
// import { area } from "./shapes"   // ./shapes.amy, next to this file

const text = try readFile("notes.txt") catch ""
print(`${text.length} bytes`)
```

`export` makes a function, struct, enum or constant available to other files. Files cannot import each other in a
circle. Only the entry file's top-level statements run. A file that is imported can only declare things.

## Types

| Type | Values |
| --- | --- |
| `i8` `i16` `i32` `i64`, `u8` `u16` `u32` `u64` | integers; `i64` unless something else is expected |
| `f32` `f64` | IEEE 754 numbers |
| `bool` | `true`, `false` |
| `string` | UTF-8 text |
| `T[]` | an array |
| `T \| null` | a `T`, or nothing |
| a struct, an enum, one of several types | see below |
| `Ptr<T>` | an unchecked address, for `unsafe` code |

Types are written after a colon and usually inferred. Every expression has one type, known when the
program is compiled.

```ts
const count = 3            // i64
const small: u8 = 200
const ratio = 0.5          // f64
const wide: i64 = small    // every u8 is an i64
const back: u8 = wide      // error: expected u8, found i64; convert it with `as`
```

A number converts by itself only where every value survives. `as` converts anything numeric: integers
keep the low bits, a float that does not fit becomes the nearest integer that does, and NaN becomes 0.

## Operators

`+ - * / %`, `& | ^ ~ << >>`, `< <= > >=`, `=== !==` (`==` and `!=` mean the same), `&& || !`, `?:`,
`??`, and assignments such as `+=` and `++`. They bind as in JavaScript.

- Both operands need the same type. A literal takes the type of the other side.
- Integers wrap around on overflow. `/` rounds towards zero, and dividing by zero is a
  [panic](#panics).
- Shifts use the amount modulo the width of the type.
- Conditions have to be `bool`; there are no truthy values.
- `===` compares numbers, booleans and the text of strings. `<` compares strings by their characters.

```ts
print(7 / 2)                     // 3
print(7.0 / 2.0 > 3.0)           // true
print((255 as u8) + 1)           // 0
if (1) print("one")              // error: expected bool, found integer
```

## Variables

`const` cannot be changed, not even inside. `let` can. A variable has one type from where it is declared;
if it starts with a whole number and says nothing else, that is `i64`.

```ts
let total = 0
total += 5
const xs = [1, 2]
xs.push(3)                       // fine: `xs` is still the same array
xs = []                          // error: cannot change `xs`; declare it with `let`
```

Outside of functions, a `const` whose value is known when the program is compiled is a **constant**, which all functions
can use and which can be exported. That is a number, `true` or `false`, a text or a member of an enum, or an operation on
such values that needs no memory:

```ts
export const kilobyte = 1024
const largest = 64 * kilobyte
function fits(size: i64): bool { return size <= largest }
```

Any other variable outside of functions belongs to the statements around it, and functions cannot see it.

## Functions

```ts
function clamp(x: i64, low: i64, high: i64): i64 {
  return x < low ? low : x > high ? high : x
}
function largest<T>(a: T, b: T): T { return a > b ? a : b }

print(clamp(12, 0, 10))
print(largest(2.5, 1.5))
```

Parameters need types. The return type may be left out unless the function calls itself. A generic
function is compiled again for every type it is used with, and checked then.

A parameter can have a default, which has to be a literal or an arrow function. Those after it need one too.

```ts
function price(amount: i64, currency: string = "EUR"): string { return `${amount} ${currency}` }
print(price(5))
```

As in JavaScript, a function sees the caller's arrays and structs, and can change what is in them:

```ts
function add(list: string[], word: string) { list.push(word) }

const words: string[] = []
add(words, "one")
print(words)                     // [one]
```

It cannot give a parameter another value. An `export`ed function, a method of an `export`ed struct and a method in
`extend` have to say `mut` where they change something, since their callers may be in another file:

```ts
export function addTwice(mut list: string[], word: string) { list.push(word); list.push(word) }
```

Two words before a parameter ask for something that JavaScript does not have:

| Parameter | The function | The caller |
| --- | --- | --- |
| `mut x: T` | may also give `x` another value | sees that, and writes `f(mut a)` |
| `own x: T` | takes `x` over | no longer has it, if it owns memory |

The caller has to write `mut` if the function gives `x` another value, or if `x` is a number, a `bool`, a `string` or
a `T | null`. Otherwise it may leave it out.

```ts
function count(mut n: i64) { n += 1 }

let n = 1
count(mut n)
print(n)                         // 2
count(n)                         // error: the function changes this argument; pass it as `mut`
```

### Functions as arguments

A parameter can be a function. The caller writes an arrow function there:

```ts
function repeat(times: i64, run: (round: i64) => void) {
  for (let i = 0; i < times; i++) run(i)
}

let total = 0
const step = 5
repeat(3, i => { total += i * step })
print(total)                     // 15
print([1, 2, 3].map(x => x * step).join())
```

- The types of its parameters and of its result come from the function that is called. It may leave out the
  last parameters.
- It uses the variables around it directly; nothing is copied and no memory is allocated. While the call runs,
  they count as borrowed, and those it changes cannot be used by anything else. It cannot move them.
- `return` leaves the arrow function, and `break` cannot leave it.

```ts
let xs = [1, 2, 3]
xs.forEach(x => xs.push(x))      // error: cannot change `xs` here
```

The function that is called is compiled again for every arrow function, so that LLVM can build the one into the
other. A loop with `map` or `reduce` is as fast as the same loop written by hand.

For now, functions can only be called and passed on. They cannot be stored in a variable, a field or an array, or
be returned, and their parameters cannot be `mut` or `own`. To pass a declared function, write `x => f(x)`.

## Ownership

Memory is managed without a garbage collector or reference counts. Arrays, strings and structs with a
`drop` method, and everything that contains one of them, have exactly one owner. When the owner goes
out of scope, the value is freed. All other values, such as numbers and plain structs, are copied.

**None of this concerns text.** A string can be used as often and wherever you like. Where the rules below would
not allow it, the compiler makes a copy, and nobody can tell a copy of a text from the text. For everything else:

- `let b = a` moves an owned value to `b`; `a` cannot be used until it is given a new value.
- `const b = a` borrows it instead.
- `let b = a.items` moves a field out of `a`, and drops the rest of `a`, which cannot be used any more either.
- A value cannot be moved out of an array item, something borrowed, or a value with a `drop` method.

```ts
let a = [1, 2, 3]
const view = a                   // borrows
let b = a                        // moves
print(b.length)
print(a.length)                  // error: `a` no longer has a value here
```

A **borrow** lasts from where it is made to the last use of the variable holding it. During that time:

- the source of a `const` borrow cannot be changed, moved or freed;
- the source of a `mut` borrow cannot be used at all.

```ts
let grid = [[1, 2], [3, 4]]
const first = grid[0]
grid.push([5, 6])                // error: cannot change `grid` here
print(first)
```

A `const` can be used to change what it stands for. It then counts as a `mut` borrow:

```ts
let grid = [[1, 2], [3, 4]]
const row = grid[1]
row[0] = 30
print(grid)                      // [[1, 2], [30, 4]]
```

Declared with `mut` instead of `const`, it can also give that place another value: `mut row = grid[1]`, then
`row = [7]`.

Choosing between borrowed values borrows as well: `const name = nick ?? fullName` copies neither.

A function that returns a borrow says so with `ref`. The result counts as borrowed from every argument
the function borrowed.

```ts
function longer(a: string, b: string): ref string { return a.length > b.length ? a : b }
print(longer("one", "three"))
```

Borrows are kept in variables and never stored in fields or arrays.

## Structs

```ts
struct Point {
  x: f64
  y: f64

  static origin(): Point { return { x: 0.0, y: 0.0 } }
  lengthSquared(): f64 { return this.x * this.x + this.y * this.y }
  move(dx: f64) { this.x += dx }
}

const p = Point.origin()
p.move(3.0)
const q: Point = { x: 1.0, y: 2.0 }
print(p.lengthSquared() > q.lengthSquared())
```

- A method can read and change `this`. Declared `own`, it takes it over.
- `new Point(...)` calls a static method called `new`.
- `mut drop()` runs when a value is freed. The fields are freed after it.
- Structs can be generic: `struct Pair<A, B> { first: A, second: B }`.
- Fields and methods whose names start with `_` are private to the file.
- A struct can contain itself where that can end: in a `T | null` or an array.

```ts
struct Tree { left: Tree | null, name: string, right: Tree | null }

function insert(mut tree: Tree | null, name: string) {
  if (tree == null) tree = { left: null, name, right: null }
  else if (name < tree.name) insert(mut tree.left, name)
  else insert(mut tree.right, name)
}
```

A tree owns its parts: one that goes away frees them, and `tree.left = null` frees that half. Nothing can be part of two
trees, or of itself. A list can have any length. A tree that is more than some hundred thousand levels deep other than
by the last of its fields runs out of stack when it is freed.

`extend` adds methods to any type:

```ts
extend i64 { isEven(): bool { return this % 2 == 0 } }
extend<T> T[] { last(): ref T { return this[this.length - 1] } }

print(4.isEven())
print([1, 2, 3].last())
```

A type can be printed and used in templates if it has a method `format(mut out: string)`.

## Enums

```ts
enum Color { Red, Green, Blue }
const favorite = Color.Blue
print(favorite == Color.Red)     // false
print(favorite as i64)           // 2
```

The members count from 0, and one with a lower number is `<` one with a higher. As in JavaScript, a member is printed as
its number, and can be used where a number is expected. A number is not a member, though: `const c: Color = 2` is an
error. An enum takes one byte, so it can have up to 256 members.

## Printing

A terminal shows every printed line at once. A file or another program gets them together: when there are 64 KiB, when
the program waits for input or a request, and when it ends, however it does. The same happens before every call of a C
function, except for those that only take and return `f32` and `f64`.

`printError(x)` writes to standard error instead, at once.

## Arrays

`[a, b]` makes an array; an empty one needs a type. `xs[i]` stops the program with a panic if there is
no such item.

| | |
| --- | --- |
| `xs.length` | number of items |
| `xs.push(x)`, `xs.pop()` | add or remove at the end; `pop` returns `T \| null` |
| `xs.at(i)` | the item, or `null`; negative positions count from the end |
| `xs.slice(from, to)` | borrows a part, without copying |
| `xs.indexOf(x, from = 0)`, `xs.includes(x)` | the first place of `x`, or `null`; whether there is one |
| `xs.swap(i, j)`, `xs.clear()`, `xs.reserve(n)` | |
| `xs.join(separator = ",")` | a string of all items |
| `xs.sort(compare)` | sorts in place; `compare(a, b)` is below 0 if `a` comes first and above 0 if `b` does, and items for which it is 0 keep their order; strings do not need it |
| `xs.map(f)`, `xs.forEach(f)` | call `f(item, index)` for every item; `map` returns the results |
| `xs.filter(test)` | copies of the items that pass, which have to be strings or plain data |
| `xs.reduce(f, start)` | combines all items with `f(result, item, index)` |
| `xs.find(test)`, `xs.findIndex(test)` | the first item that passes, borrowed, or where it is; or `null` |
| `xs.some(test)`, `xs.every(test)` | whether any or all pass |
| `Array.withRoom(n)` | an empty array with memory for `n` items |

```ts
for (const x of [1, 2, 3]) print(x)
let xs = [1, 2, 3]
for (mut x of xs) x *= 10        // gives the items other values
for (const x of xs) xs.push(x)   // error: cannot change `xs` here
```

## Maps

A `Map<K, V>` finds values by a key, which is text or a whole number. It keeps the keys in the order in which they were
added.

```ts
const ages = new Map<string, i64>()
ages.set("Ann", 31)
ages.set("Bo", 25)
print(ages.get("Bo") ?? 0)       // 25
for (const [name, age] of ages) print(`${name} is ${age}`)
for (const [name, age] of ages) ages.delete(name)   // error: cannot change `ages` here
```

| | |
| --- | --- |
| `map.size` | number of keys |
| `map.set(key, value)` | adds the key, or replaces its value |
| `map.get(key)` | borrows the value, or `null` |
| `map.has(key)`, `map.delete(key)` | whether the key is there; `delete` removes it |
| `map.forEach(f)`, `map.clear()` | call `f(value, key)` for every key; remove all |

`new Map()` is enough where the type is known, as in `const ages: Map<string, i64> = new Map()`. What `get` returns, and
the names in a loop, cannot be used to change a value yet: call `set`.

## Strings

Strings hold UTF-8 text. Lengths and positions count bytes, and `s[i]` is a `u8`. A string is changed
by appending to it; `+` and templates make a new one.

```ts
let line = "a"
line += "b"
line.push("c")
print(`${line} has ${line.length} bytes`)
print(line.slice(0, 2) == "ab")
```

A literal of one byte can stand for a `u8`, as in `s[0] == "a"`.

| | |
| --- | --- |
| `s.slice(from, to)`, `s.bytes()` | borrows a part, or the bytes |
| `s.trim()`, `s.trimStart()`, `s.trimEnd()` | borrows what is left without spaces, tabs and line breaks |
| `s.indexOf(part, from = 0)` | the first place of `part`, or `null` |
| `s.includes(part)`, `s.startsWith(part)`, `s.endsWith(part)` | |
| `s.split(separator)` | copies of the parts, as a `string[]` |
| `s.replaceAll(part, other)`, `s.repeat(n)`, `s.clone()` | a new string |

`parseInt(s)` and `parseFloat(s)` return the number a string holds. Unlike in JavaScript, they return
`null` if there is anything else in it.

```ts
const port = parseInt("80x") ?? 8080
for (const field of "a=1;b=2".split(";")) print(field.slice(0, field.indexOf("=") ?? 0))
```

## Null

Only a `T | null` can be null, and its value can be used where the compiler knows it is there.
Comparing a variable with `null` is what tells it:

```ts
function parity(n: i64 | null): string {
  if (n == null) return "nothing"
  return n % 2 == 0 ? "even" : "odd"          // n is an i64 from here on
}

let next: i64 | null = [4, 5].length
print(parity(next))
next = null
print(next ?? 0)
print(next + 1)                  // error: this may be null; compare it with `null` first
```

This follows `if`, `else`, `&&`, `||`, `!`, `?:`, loops and early exits. Assigning a value makes the
variable usable as well; assigning `null`, or passing it as `mut`, ends that. It works for variables,
not for fields: put `node.next` in a `const` first.

## One of several types

`type` names a value that can be of one type or another. A `switch` or `instanceof` finds out which, and from there on
the variable is of that type:

```ts
struct Circle { radius: f64 }
struct Square { side: f64 }
type Shape = Circle | Square

function area(shape: Shape): f64 {
  switch (shape) {
    case Circle: return 3.14 * shape.radius * shape.radius
    case Square: return shape.side * shape.side
  }
}

function describe(shape: Shape | null): string {
  if (shape instanceof Circle) return `circle of ${shape.radius}`
  if (shape == null) return "nothing"
  return `square of ${shape.side}`            // what is left
}

const shapes: Shape[] = [{ radius: 1.0 }, { side: 2.0 }]
for (const shape of shapes) print(area(shape))
print(shapes[0].radius)                       // error: this can be Circle or Square
```

- Any types can be members: `type Id = i64 | string`. They can be generic, as in `type Result<T> = T | Failure`, and
  contain the type itself, which makes a tree of different nodes. `null` is not one of them; write `Shape | null` where
  it is needed.
- A value of a member becomes a `Shape` where one is wanted. An object becomes the struct with exactly its fields. If
  there are two, `{ side: 2.0 } as Square` says which.
- Only a `type` can have members that are not null: `function show(id: i64 | string)` is an error.
- What is known about a variable ends when it gets another value or is passed as `mut`, as with `null`.
- `extend Shape { ... }` adds methods to all of them. Such a method can change what is in `this`, but not make it a
  different `Shape`, since the call would not show that. A function with a `mut` parameter can.
- If a member is a `type` as well, a first `switch` finds that, and a second one what it is.
- A value takes as much memory as its largest member and a byte that says which it is, rounded up as for a struct.

Unlike in TypeScript, the members keep their names while the program runs, so there is no need for a field like
`kind: "circle"`.

## Control flow

`if`, `while`, `for (;;)`, `for (... of array)`, `break`, `continue` and `return` work as in JavaScript.

`switch` compares a value with each `case`, or finds out [which type it has](#one-of-several-types). Only the first
`case` that fits runs, and none after it, so it needs no `break`:

```ts
enum Light { Red, Yellow, Green }

function wait(light: Light): i64 {
  switch (light) {
    case Light.Red: return 30
    case Light.Yellow: return 3
    case Light.Green: return 0
  }
}

for (const word of ["if", "while", "x"]) {
  switch (word) {
    case "if": case "while": print("keyword")
    default: print("name")
  }
}

switch (Light.Red) { case Light.Red: print(1) }   // error: this `switch` has no `case` for Light.Yellow and Light.Green
```

There has to be a `case` for everything that an enum, a `bool`, a `T | null` or one of several types can be, or a
`default`. So a new member shows every place that has to handle it. A `break` can be written as the last statement of a
`case`, where it changes nothing. `continue` goes on with the loop around the `switch`.

`for (const key in object)` goes through the fields of a struct. `key` is the name of the field and `object[key]` the
field itself. In a generic function, that works for every struct.

```ts
function describe<T>(value: T): string {
  let out = ""
  for (const key in value) out += `${key} = ${value[key]}; `
  return out
}
```

The compiler repeats the body for every field, so each can have another type, and nothing is looked up while the program
runs. For now, `break` and `continue` do not work directly in such a loop.

## Errors

`throw` leaves a function because something did not work. Whoever calls such a function has to say what happens then.

```ts
import { readFile } from "fs"

export function readPort(path: string): i64 throws {
  const text = try readFile(path)              // `try`: if this fails, so does `readPort`
  const port = parseInt(text.trim())
  if (port == null) throw new Error(`${path} contains no port`, "BAD_PORT")
  return port
}

try {
  print(readPort("port.txt"))                  // no other `try` is needed in a block
} catch (e) {
  if (e.code == "ENOENT") print("there is no such file")
  else print(e)                                // the message
}

const port = try readPort("port.txt") catch 8080
const failed = readPort("port.txt")            // error: `readPort` can fail; write `try` before the expression
```

- Only an `Error` can be thrown. It has a `message` for people and a `code` for programs, which may be empty.
- `try` covers everything to its right, so it goes before the whole expression: `try a() + b()`.
- A function can fail if an error can leave it. An exported one has to say so, with `throws` after the type of its result.
- `T | null` means that there is none, as in `xs.indexOf(x)`. An error means that something did not work, and why.
- An error that leaves the top level ends the program with a [report](#reports) of the `throw` and exit code 1. One that
  is handled prints nothing. An error has no field for another error that caused it.
- Everything a function owns is freed when an error leaves it, as with `return`. A variable that some errors find moved
  has no value in `catch`.
- `drop` and `format` cannot fail. An error cannot leave an arrow function yet, so handle it in there.

## Panics

Mistakes that cannot be found before running stop the program with a [report](#reports) and exit
code 101: an index out of bounds, dividing an integer by zero, or running out of memory. Your own
code can call `panic(message)`. Nothing is freed first, but everything printed before is written.

## Reports

A panic, or an error that nothing handled, says on standard error what went wrong, where, and which calls led there, the
latest first. The compiler reports its errors in the same form.

```text
error Index 3 is outside an array of length 3
  src/scores.amy:8:10
  8 │ return scores[index];
    │        ^^^^^^^^^^^^^

  at scoreAt  src/scores.amy:8:10
  at bestOf   src/rank.amy:14:19
  at main     main.amy:4:7
```

- The place at the top is the latest one in a file of the program. Calls inside the standard library are in the list.
- Rows and columns count from 1, and columns count characters. Paths are relative to where the program was compiled.
  Those outside of there start with `~` if they are in the home folder.
- The line of source is the one that was compiled. It is part of the program, so it is also shown where the source is
  missing or has changed since. Whoever has the program can read such lines.
- The list has at most 16 different calls. A call that repeats directly is shown once with a count, and what is left out
  is counted too, in optimised builds sometimes too low.
- Functions that call themselves or each other can run as a loop. The report then ends with `calls may be missing,
  since f can run as a loop`. This only happens in optimised builds.
- An error that is caught and thrown again lists the calls of both times. After many times, only their number is given.
  `made at` says where it was made if that is another line than the `throw`.
- Running out of memory, an array or a map that would be too large, and a failure while reporting another one are
  reported with the message alone. A signal ends the program without a report, for example when functions call each
  other so deeply that the stack is full.
- Colours are used if standard error is a terminal, unless `NO_COLOR` is set and not empty, or `TERM` is `dumb` or
  missing.
- Characters that could give a terminal orders are written as in `\u{1b}`, and further lines of a message are indented.

## Unsafe code

`unsafe { }` allows calling C functions and reading through `Ptr<T>`. It is how the standard library is
written. The compiler checks neither, so a mistake there can break everything promised above. In particular,
the compiler relies on numbers never being stored over the address or the length of an array.

```ts
extern function getpid(): i32
unsafe { print(getpid() > 0) }
```

C functions can take and return numbers and pointers, but not structs, and cannot be variadic.
Amy stores the largest fields of a struct first, whatever their order in the source. C keeps the order in
the source, so a struct that C reads through a pointer needs its fields sorted from large to small.

## Standard library

Available everywhere: `print(value)`, `panic(message)`, `parseInt(text)`, `parseFloat(text)` and
`value.toString()`.

`"fs"`: `readFile(path): string throws`, `writeFile(path, text) throws`, `remove(path) throws`, `exists(path): bool`,
`readFolder(path): FolderEntry[] throws`. A `FolderEntry` has a `name: string` and `isFolder: bool`.

`JSON.parse(text)` and `JSON.stringify(value)`, also available everywhere:

```ts
struct User { name: string, age: i64 | null, tags: string[] }

const user: User = try JSON.parse(`{ "name": "Ann", "tags": ["a", "b",], }`)
print(JSON.stringify(user))      // {"name":"Ann","age":null,"tags":["a","b"]}
```

- The type that is wanted says what the text has to look like. `JSON.parse<User>(text)` names it. It can be made of
  structs, arrays, `Map<string, T>`, `T | null`, strings, numbers and booleans.
- Unlike in JavaScript, a comma after the last item and comments are fine. What `stringify` writes has neither.
- A field that is missing is `null` if its type allows that, and an error otherwise. Unknown fields are skipped.
- An error has the code `BAD_JSON` and says where it is: ``line 3, column 7: expected a number, found `x` ``. Numbers have
  to fit: `300` is no `u8`, and `1.5` no `i64`.
- Objects and arrays can contain each other up to 128 levels deep.
- As in JavaScript, infinity and NaN become `null`, and a member of an enum its number. An enum cannot be read yet, and
  one of several types neither read nor written.
- A struct with private fields can only be read and written by other code of its file.

Errors from the operating system say what failed and why, as in `cannot open notes.txt: No such file or directory`. Their
code is the name C has for the reason, here `ENOENT`. `systemError(what, name)` from `"system"` makes such an error after a
C function has failed.

`"process"`: `args(): string[]`, `quit(code)`.

`"log"`: messages on standard error for whoever runs the program, and values as text for whoever writes it.

```ts
import { info, debug, warn, error, inspect } from "log"

const scores = [8, 13, 21]
info("Loaded scores")
debug(scores)
print(scores)
warn("Using cached scores")
error("Could not save scores")
print(inspect(["a\n", "b"]))                  // ["a\n", "b"]
```

| | |
| --- | --- |
| `info(value)`, `warn(value)`, `error(value)` | write what `print` would, after `info`, `warn` or `error`. `error` changes neither the flow nor the exit code |
| `debug(value)` | writes a text as it is and anything else like `inspect`, if the environment variable `AMY_DEBUG` is set and not `0` |
| `inspect(value)` | the value as a `string`, without colours |

Each call writes one message at once, after everything that was printed before. On a terminal the labels have colours,
under the same conditions as in [reports](#reports), and further lines and special characters are written in the same
way.

The argument is worked out once in any case, as with every function. A disabled `debug(scores)` does not look at the
value, but `debug(inspect(scores))` makes a text that nobody sees.

`inspect` shows texts with quotes, structs with their names, members of enums as `Color.Red`, `-0`, and pointers as
`<pointer>`. It uses one line if that has at most 72 characters, and one for each part otherwise. It shows four levels,
20 items of each array or map, 256 characters of each text (or 1,024 bytes that are none) and 8 KiB in all, and says
what it left out: `… 80 more`, `"aaa"… 744 more bytes`, `Node {…}`, `… cut off`. Fields that start with `_` are private
and only shown as `…`. It never calls a `format` of the program.

`"http"`: a server for HTTP/1.1.

```ts
import { serve } from "http"

let server = try serve(8080)
while (true) {
  const request = server.next()
  const name = request.header("x-name") ?? "you"
  if (request.path() == "/hello") server.respond(request, `Hello ${name}`)
  else server.respond(request, "Not found", 404)
}
```

| | |
| --- | --- |
| `serve(port, address = "127.0.0.1")` | a server; fails if it cannot listen there, with `EADDRINUSE` if the port is taken; `"0.0.0.0"` lets other computers connect |
| `server.next()` | waits for the next request from any connection |
| `server.respond(request, body, status = 200, type = "text/plain; charset=utf-8")` | answers it |
| `request.method()`, `.path()`, `.query()`, `.body()` | borrow parts of the request, as they were sent |
| `request.header(name)` | the value of a header, or `null` |

One thread serves all connections and keeps them open between requests. A request that gets no answer
before the next call of `next` is answered with status 500. The server refuses malformed requests, bodies
over 16 MiB, heads over 64 KiB and, for now, bodies sent in chunks. It does not have time limits, other
headers in answers or HTTPS yet, so do not put it on the internet without another server in front.

## Not implemented

These do not exist yet: storing and returning functions, sets, comparing whole structs or arrays,
destructuring, `finally`, errors that leave an arrow function,
threads, async, sockets, HTTP requests to others, regular expressions, a formatter, a language server and a package
manager.

Classes with inheritance, prototypes, `any`, `undefined` and `eval` are not planned.
