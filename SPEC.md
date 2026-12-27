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

`export` makes a function, struct, enum or constant available to other files. `export { area } from "./shapes"` passes on what
another file has. `import { parse as parseDate } from "./date"` gives what is imported another name here, so that two
files with the same name in them can be used together. Files cannot import each other in a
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

- If one side has a type whose values all fit in that of the other, as with `u8` and `i64`, it converts by itself. Any other two types,
  such as `i32` and `u32`, need an `as`. A literal takes the type of the other side.
- Integers wrap around on overflow. `/` rounds towards zero, and dividing by zero is a
  [panic](#panics).
- Where that would be a mistake, `a.checkedAdd(b)` is null if there is no room for the result, and `a.saturatingAdd(b)` the largest or
  smallest number of the type. The same goes for `Sub` and `Mul`.
- Shifts use the amount modulo the width of the type.
- `n.countOnes()` is how many bits are 1. `n.rotateLeft(places)` and `n.rotateRight(places)` let the bits that leave on one side come back
  on the other, for any number of places.
- `n.bits(from, count)` is the number in `count` bits, where `from` 0 is the lowest. If the type of `n` has a sign, the highest of
  these bits is the sign, as in `(n as i8).bits(4, 4)`. `n.withBits(from, count, value)` is `n` with `value` in them, and all other
  bits as they were. Bits that the type does not have are a panic, and so is a value that needs more than `count`.
- `n.trailingZeros()` is the position of the lowest bit that is 1, counted from 0, as an `i64`. `n.leadingZeros()` is how many zeros are above the
  highest one. For 0, both are the width of the type.
- `n.abs()`, `a.min(b)` and `a.max(b)` are for whole numbers, and those of [`"math"`](#math) for `f64`. The smallest number has no size that fits, so
  `abs` wraps around, as `-n` does.
- Conditions have to be `bool`; there are no truthy values.
- `===` compares numbers, booleans and the text of strings. `<` compares strings by their characters.
- It also compares structs, arrays, unions and `T | null`, by what is in them. In JavaScript, two objects are only equal if
  they are the same one. A value that has something in it that cannot be compared, such as a `Map`, cannot be either.

Several small numbers in one are a struct with methods for its parts, which costs the same as shifts and masks written by hand. In
memory, the bytes of `u16` and larger types are in the order of the processor, lowest first, so a header of a network is put together
from its bytes:

```ts
struct Header {
  byte: u8
  version(): u8 { return this.byte.bits(0, 3) }
  kind(): u8 { return this.byte.bits(3, 5) }
  mut setKind(value: u8) { this.byte = this.byte.withBits(3, 5, value) }
}
```

```ts
struct Point { x: i64, y: i64 }
const a: Point = { x: 1, y: 2 }
print(a == { x: 1, y: 2 })             // true
print([a].includes({ x: 1, y: 3 }))    // false
```

```ts
print(7 / 2)                     // 3
print(7.0 / 2.0 > 3.0)           // true
print((255 as u8) + 1)           // 0
print((255 as u8).checkedAdd(1)) // null
print((255 as u8).saturatingAdd(1)) // 255
print((129 as u8).rotateLeft(1)) // 3
print((40 as u64).trailingZeros()) // 3
print((0x45 as u8).bits(4, 4))   // 4
print((0x45 as u8).withBits(0, 4, 15)) // 79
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
can use and which can be exported. That is a number, `true` or `false`, a text or a member of an enum, an operation on
such values that needs no memory, or an array or a struct made of constants:

```ts
export const kilobyte = 1024
const largest = 64 * kilobyte
function fits(size: i64): bool { return size <= largest }

struct Weapon { name: string, damage: i64 }
const weapons: Weapon[] = [{ name: "knife", damage: 8 }, { name: "bow", damage: 20 }]
function strongest(): i64 { return weapons.reduce((most, w) => w.damage > most ? w.damage : most, 0) }
function sharpen() { weapons[0].damage = 9 }   // error: cannot change `weapons`: it is a constant that functions share
```

There is one copy of such a table, inside the program. Using it takes no memory and no time to prepare, and nothing can
change it or take it over. That is unlike JavaScript, where a function can change what is in a `const`. An array that no
function uses and that is not exported is a variable like any other.

### Taking values apart

`{ }` gives names to fields and `[ ]` to the parts of a [tuple](#tuples), an array of a fixed length, or the key and value of a
map in a loop. What is on the right is made once.

```ts
struct User { name: string, tags: string[], at: [i64, i64] }
const user: User = { name: "Ann", tags: ["new"], at: [3, 4] }

const { name, at: [x, y] } = user      // borrows the parts
print(`${name} ${x} ${y}`)
mut { tags: labels } = user            // `labels` can change the field
labels.push("admin")

let { tags } = user                    // moves this field out of `user`
print(user.name)                       // the others are still there
print(user.tags)                       // error: `user.tags` no longer has a value here
```

Every name follows the rules of a variable declared with the same word, so `const` borrows its part, `let` moves it and `mut`
changes it in place. JavaScript copies a reference instead. Names can be left out, and `_` stands for a part that is not needed.
There are no defaults, no `...others`, and no patterns as parameters. The length of a `T[]` is not known when compiling, so take
its items with an index.

### Constants made by functions

If functions use a `const`, or it is exported or in a file that is imported, functions can make it as well. They run while the program is
compiled, and the program has only the result:

```ts
function squares(): i64[] {
  const all: i64[] = []
  for (let i = 0; i < 4; i++) all.push(i * i)
  return all
}

const table = squares()                        // [0, 1, 4, 9] is in the program
function square(i: i64): i64 { return table[i] }
print(square(3))                               // 9
```

- The functions are ordinary ones, with loops, recursion, arrays, structs, generators and arrow functions. Numbers behave as in
  the program, down to the last bit: whole numbers wrap around, and an `f32` is rounded to an `f32`.
- What reaches the outside does not run: printing, files, the clock, and all of C, which includes `sin` and the like. Neither do a
  `drop` of your own, a type that contains itself, a `Map` and putting texts together. Texts can be read, compared,
  stored, copied and passed on.
- What would end the program is a mistake now: an index outside of an array, a division by zero, `panic`, and an error that
  is thrown. `try f() catch 0` works as long as nothing is thrown.
- They have to end within 10,000,000 steps, which takes about a second, and cannot call one another without end.
- The result is made of numbers, `bool`, texts, enums, structs, arrays, `T | null` and `A | B`.

If only the statements after it use a `const`, it is made when the program runs, and `const now = clock()` is fine there.

A `let` outside of functions belongs to the statements around it, and **the functions of the same file can use and change it**:

```ts
let count = 0
function add() { count++ }
add()
print(count)   // 1
```

The compiler passes it along with each call, so it is no global variable: what holds for a borrowed or `mut` parameter holds here as well. A
list cannot change while somebody goes through it, and a function cannot give the variable away: `past.push(clips.clone())`. A
function that is given another one, as in `card(() => add())`, hands it the variables too. Methods and other files do not see them.
Any other `const`, whose value is only known when the program runs, cannot be used by functions.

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

A function that calls itself last is a loop. It takes no more stack for that, however often it does so, in every build:

```ts
function sum(n: i64, soFar: i64): i64 { return n == 0 ? soFar : sum(n - 1, soFar + n) }
print(sum(10000000, 0))
```

That is so for `return f(...)`, also with `try`, and for the last statement of a function that returns nothing. Its variables are
freed before the next round and not after all of them. If that could be noticed, it stays a call: if freeing one of them does more
than give memory back, such as a `drop` that prints, or if an argument borrows from one of them. `return 1 + f(...)` is a call, too,
as the addition comes last, and so are functions that call each other.

A parameter can have a default, which has to be a literal, a constant by its name, an empty `{}` or `[]`, or an arrow
function. With `{}`, a struct of options takes its own defaults: `function get(url: string, options: Options = {})`. Those after it need one too.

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
  they count as borrowed, and those it changes cannot be used by anything else. It cannot move them. Of a struct, only the
  fields that it uses count: `this.items.forEach(x => { this.sum += x })` is fine.
- `return` leaves the arrow function, and `break` cannot leave it.
- The parameters of a function type can be `own` or `mut`, as in `change: (mut app: App) => void`. Whoever calls such a
  function writes `mut` as for any other: `change(mut app)`.

```ts
let xs = [1, 2, 3]
xs.forEach(x => xs.push(x))      // error: cannot change `xs` here
```

The name of a declared function can stand for an arrow function that calls it: `xs.map(double)`. A function with a name
of its own, after `const`, also uses the variables around it directly, until it is called for the last time:

```ts
let sum = 0
const add = (x: i64) => { sum += x }
add(1)
add(2)
print(sum)                       // 3
```

A block after a call is one more argument, for functions that take a function without parameters:

```ts
function twice(label: string, run: () => void) {
  print(label)
  run()
  run()
}

let count = 0
twice("add") { count++ }         // the same as: twice("add", () => { count++ })
print(count)                     // 2
```

- It works for a call that is a statement of its own, or one after `try`. The block has to begin in the same line. If there
  is nothing in the parentheses, they can be left out: `row { ... }`.
- It becomes the first parameter that is a function, wherever that is. So with `function row(body: () => void, gap: i64 = 8)`,
  `row(4) { ... }` means `row(() => { ... }, 4)`. What is left out before it has its default: with
  `function row(gap: i64 = 8, body: () => void = () => {})`, `row { ... }` means `row(8, () => { ... })`.
- It is an arrow function: `return` leaves the block, and `break` cannot leave it.

The function that is called is compiled again for every arrow function, so that LLVM can build the one into the
other. A loop with `map` or `reduce` is as fast as the same loop written by hand.

### Functions that are kept

A function is a value like any other in a field, an array, a `let`, a result, or a parameter with `own`:

```ts
struct Route {
  path: string
  run: (name: string) => string
}

const route: Route = { path: "/", run: name => `Hello ${name}` }
print(route.run("Ada"))          // Hello Ada

function adder(by: i64): (x: i64) => i64 { return x => x + by }
print(adder(2)(3))               // 5
```

It can outlast the variables around it, so it **takes** what it uses instead of borrowing it. Strings, arrays and structs
move in, as if they were assigned; numbers and bools are copied. It has one owner, which frees all of that with it.

| It is written | It uses the variables around it |
| --- | --- |
| as an argument, or after `const` | directly, for as long as it is in use |
| in a field, an array or a `let`, after `return`, or for an `own` parameter | by taking them along |

- It can be called any number of times, also through a `const` or a borrow, so it cannot change what it took or give it
  away. Put what changes in a struct with a `mut` method, or pass it as a `mut` parameter.
- In JavaScript it would see what the variables change to later. Here it has its own copy, so they no longer change once it
  is made. In a loop, each round has variables of its own, also the `i` of `for (let i = 0; ...)`.
- A function that was passed in only lends itself. To keep it, declare the parameter `own`.
- An error cannot leave it, and it cannot go to another thread. Functions cannot be compared.

```ts
let n = 1
let log = () => n
n += 1                           // error: cannot change `n`: the function here has its own copy; copy `n` to a `const` first if that is what you want
```

```ts
function counter(): () => i64 {
  let n = 0
  return () => { n += 1; return n }     // error: this function is kept, so it cannot change `n`
}
counter()
```

A function that is kept takes 8 bytes where it is stored. If it took something, that is in memory of its own, together with
two addresses. One that took nothing is a constant and allocates nothing. Calling it goes through an address, so LLVM cannot
build it into its caller; for the function of a `map`, prefer to write it there.

## Ownership

Memory is managed without a garbage collector or reference counts. Arrays, strings and structs with a
`drop` method, and everything that contains one of them, have exactly one owner. When the owner goes
out of scope, the value is freed. All other values, such as numbers and plain structs, are copied.

**None of this concerns text.** A string can be used as often and wherever you like. Where the rules below would
not allow it, the compiler makes a copy, and nobody can tell a copy of a text from the text, except by the time that a long one takes.
A call only makes one needed if it can change the text itself: after `const text = this.text`, `this.skip()` may change
`this.at` as often as it likes. Only a function that is kept cannot
take a text that its parameter borrows: say `own` there, or `clone()` it first. For everything else:

- `let b = a` moves an owned value to `b`; `a` cannot be used until it is given a new value.
- `const b = a` borrows it instead.
- `let b = a.items` moves a field out of `a`. The other fields can still be used, and are dropped when `a` ends. `a` as a whole
  can be used again once the field has a new value. The same holds after a check: in `if (a != null)` or
  `if (a instanceof Add)`, a field of what `a` is can be moved out. Until it has a new value, `a` cannot be checked again.
- A value cannot be moved out of an array item, something borrowed, or a value with a `drop` method.

```ts
let a = [1, 2, 3]
const view = a                   // borrows
let b = a                        // moves
print(b.length)
print(a.length)                  // error: `a` no longer has a value here
```

A **borrow** lasts from where it is made to the last use of the variable holding it, on the way that runs: uses in another arm of an
`if`, or after an arm that leaves, do not count there. During that time:

- the source of a `const` borrow cannot be changed, moved or freed;
- the source of a `mut` borrow cannot be used at all.

A branch that always returns is a way of its own: what comes after it does not count there. So a loop can remove the item it borrows, if it
returns right after: `if (gone) { remove(todos, todo.id); return }`.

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

Choosing between borrowed values borrows as well: `const name = nick ?? fullName` copies neither. That holds wherever
the choice is only looked at, as in `(short ? a : b).length` and `for (const x of short ? a : b)`. Nothing can be changed
through such a choice, also not the items in that loop; change the one you mean directly. After a borrowed value
that may be `null`, an empty array can stand in: `const group = groups.get(name) ?? []` borrows what the map has, or an
empty array that needs no memory. Nothing can be added to it; `groups.getOrInsert(name, [])` gives the one in the map.

A function that returns a borrow says so with `ref`. The result counts as borrowed from every argument
the function borrowed. Only the declared types can rule an argument out: if the result is declared with type
parameters, as in `get(key: K): ref V | null`, a parameter whose type names none of them lends nothing. So a key can be
a text that was just made, as in ``scores.get(`a${n}`)``, and the function cannot return a part of such a parameter.

```ts
function longer(a: string, b: string): ref string { return a.length > b.length ? a : b }
print(longer("one", "three"))
```

If what it was called with can be changed, so can the result, and the function says nothing about that:

```ts
extend<T> T[] { final(): ref T { return this[this.length - 1] } }
const scores = [[1], [2]]
scores.final().push(3)
print(scores)                    // [[1], [2, 3]]
const last = scores.final()
print(scores.length)             // error: cannot use `scores` here
last.push(4)
```

Borrows are kept in variables, and in the fields of a [`ref struct`](#structs-that-borrow). Arrays and other structs never
have any.

A borrowed value that may be `null`, as `scores.get("Ann")` and `rows.at(0)` give, can be passed to any function that
only looks at it: `print(scores.get("Ann"))`. A function that would keep it is refused, and one that returns it without a
declared type has to say `: ref i64[] | null`.

## Arrays of a fixed length

`T[4]` has room for exactly four items, and stores them in place: in the variable, or in the struct that has it as a
field. It needs no memory of its own.

```ts
struct Matrix { cells: f32[4] }

let buffer: u8[4096]             // zeros
buffer[7] = 65
const unit: Matrix = { cells: [1, 0, 0, 1] }
print(buffer.slice(6, 9))        // [0, 65, 0]
print(unit.cells.length)         // 4
```

- Without a value, numbers are 0 and a `bool` is `false`. Of other types, all items have to be given.
- `__uninit()` as the value leaves it unfilled, which only [`unsafe` code](#unsafe-code) can do.
- An index that is known when the program is compiled is checked then: `buffer[4096]` is an error. Others are checked
  when the program runs, as for any array.
- It can be passed to whatever only reads a `T[]`, and has the methods that only read. It cannot grow or shrink, so
  there is no `push`, and no `sort`, which works on the memory of an array.
- `T[4]` and `T[5]` are different types. A function cannot be generic over the length; let it take a `T[]`.
- As a whole, it moves like a struct. Give a function `mut cells: i64[8]` to have it fill one.

**Several items at once.** Processors can calculate with a few numbers in one step. There is no type for that. A loop over a few items
with one result for each of their places is enough, and gives the same numbers on every processor:

```ts
function sum(xs: f64[]): f64 {
  let lanes: f64[8]
  let i = 0
  for (; i + 8 <= xs.length; i += 8) {
    const part = xs.slice(i, i + 8)
    for (let k = 0; k < 8; k++) lanes[k] += part[k]
  }
  let all = 0.0
  for (const lane of lanes) all += lane
  for (; i < xs.length; i++) all += xs[i]
  return all
}
```

With `f32`, this is more than ten times as fast as adding one after the other. The compiler cannot do it by itself, since floats added in
another order give another result. For whole numbers it does, so a simple loop is fine. `amy build --cpu=native` uses all that this processor can do,
and `--cpu=x86-64-v3` what those since about 2013 can. The program then does not run on older ones.

One takes at most 64 KiB, a quarter of the stack of a [light task](#light-tasks). A program whose stack is full ends, and
never writes past it. JavaScript has nothing like this: even a `Uint8Array` is an object with memory elsewhere.

## Tuples

`[string, i64]` is a value of exactly two parts, each with its own type. It is for returning a few things that need no names:

```ts
function divide(a: i64, b: i64): [i64, i64] { return [a / b, a % b] }
const [whole, rest] = divide(17, 5)
const pair: [string, i64] = ["Ann", 36]
print(pair[1])                         // 36
print(pair)                            // [Ann, 36]
```

- It needs no memory of its own, and moves, compares, prints and becomes JSON like a struct with these fields.
- The index has to be a number that is written there: every part can have another type. A tuple has 2 to 16 parts.
- Without a type, `[1, 2]` is an array and `[1, "a"]` is an error, so say `[i64, string]` where a tuple is meant. In JavaScript, both
  are arrays.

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
by the last of its fields ends the program when it is freed, since [the stack is full](#panics).
- A field can have a default, which stands in wherever the field is left out:

```ts
struct Monster { name: string, health: i64 = 20, loot: string[] = [] }
const bat: Monster = { name: "bat" }
const ogre: Monster = { name: "ogre", health: 90, loot: ["club"] }
bat.loot.push("wing")            // its own, not the array of all monsters
const nobody: Monster = {}       // error: `name` is missing
```

A default is made of constants and is filled in when the program is compiled, so it costs no more than writing it out.
It can use the constants of the file that has the struct, but no other field.

### Structs that borrow

The fields of a `ref struct` borrow what they are given, as parameters do. So a parser can hand out parts of a text
without copying them:

```ts
ref struct Token { text: string, at: i64 }

function firstWord(text: string): Token {
  return { text: text.slice(0, text.indexOf(" ") ?? text.length), at: 0 }
}

let line = "let x = 1"
const word = firstWord(line)
print(word.text)                 // let
line = ""                        // error: cannot change `line` here
print(word.text)
```

As long as the token is used, what it was made from can neither change nor go away. As for what a function returns with
`ref`, everything that the function borrowed counts.

A `ref struct` can be a `const`, a parameter or a result, also with `| null`, and a field of another `ref struct`. Nothing
can keep one for longer:

```ts
ref struct Token { text: string, at: i64 }
const token: Token = { text: "let", at: 0 }
const tokens = [token]           // error: a Token only borrows
```

So there are no arrays or maps of them, no `T` stands for one, no arrow function returns one, and `let` cannot hold one.
Its numbers can be changed, but not what it borrows. A text is never copied to make this work: that would leave the copy
without an owner. In JavaScript, an object can be kept anywhere, because the garbage collector keeps what it refers to.

`extend` adds methods to any type:

```ts
extend i64 { isEven(): bool { return this % 2 == 0 } }
extend<T> T[] { last(): ref T { return this[this.length - 1] } }

print(4.isEven())
print([1, 2, 3].last())
```

A method `format(mut out: string)` says how a type is printed and put into templates. Without one, it looks as
[`inspect`](#standard-library) shows it.

An `extend` for a certain type goes before one for more types, such as `extend<T> T[]`, if it is written first. A method that nobody could
call, because the type already has one with its name, is an error. That also goes for methods in other files and in the library.

## Enums

```ts
enum Color { Red, Green, Blue }
const favorite = Color.Blue
print(favorite == Color.Red)     // false
print(favorite as i64)           // 2
```

The members count from 0, and one with a lower number is `<` one with a higher. As in JavaScript, a member is printed as
its number, and can be used where a number is expected. It has the methods of a number too, and those of an `extend Color { ... }`. A number is not a member, though: `const c: Color = 2` is an
error. An enum takes one byte, so it can have up to 256 members.

## Printing

A terminal shows every printed line at once. A file or another program gets them together: when there are 64 KiB, when
the program waits for input or a request, when one of its threads has nothing to do, as in a `sleep`, `receive` or
`join`, and when it ends, however it does. The same happens before every call of a C function, because it could print or
wait too. Two kinds need no such care: those that only take and return `f32` and `f64`, and those of the C library that surely
do neither, such as `memcpy`, `snprintf`, `strtol`, `getenv` and `time`. These are known by their names, which C keeps for them.
If a library of your own has a `time` that prints, its line can come before some that the program printed earlier.

If the system does not take the text, for example because the disk is full, the program says so at its end and exits with
code 101.

`printError(x)` writes to standard error instead, at once.

## Arrays

`[a, b]` makes an array. An empty one needs a type, or a first `push` that says what is in it: `const xs = []`, then
`xs.push(1)`. `xs[i]` stops the program with a panic if there is
no such item.

| | |
| --- | --- |
| `xs.length` | number of items |
| `xs.push(x)`, `xs.pop()` | add or remove at the end; `pop` returns `T \| null` |
| `xs.clone()` | a copy that shares nothing, also of the texts and arrays in its items; every other value has `clone()` too |
| `xs.at(i)` | the item, or `null`; negative positions count from the end |
| `xs.slice(from, to)`, `xs.slice(from)` | borrows a part, or all from there on, without copying |
| `xs.indexOf(x, from = 0)`, `xs.includes(x)` | the first place of `x`, or `null`, also if `from` is past the end; whether there is one. NaN is equal to nothing, so it is never found |
| `xs.lastIndexOf(x)` | the last place of `x`, or `null` |
| `xs.insert(i, x)`, `xs.remove(i)` | puts `x` at position `i`, where `xs.length` is the end; takes the item out and returns it. All items after it move, so there is no `shift` |
| `xs.truncate(n)` | drops all but the first `n` items, and keeps the memory |
| `xs.reverse()`, `xs.keep(test)` | in place: turns the order round; drops the items for which `test(item, index)` is false. Neither returns anything |
| `xs.concat(others)` | a new array with copies of the items of both, which have to be strings or plain data |
| `xs.swap(i, j)`, `xs.clear()`, `xs.reserve(n)` | |
| `xs.fill(x)` | gives every item the value `x`, for numbers and other plain data as fast as memory can be written; strings are copied |
| `xs.join(separator = ",")` | a string of all items |
| `xs.sort(compare)` | sorts in place; `compare(a, b)` is below 0 if `a` comes first and above 0 if `b` does, and items for which it is 0 keep their order; strings do not need it. The result has to be of a type that goes below 0, so for `u8[]` write `a as i64 - b as i64`. As the result of an arrow function that is written there, `a - b` of whole numbers says which one is less, also if the difference does not fit into its type |
| `xs.map(f)`, `xs.forEach(f)` | call `f(item, index)` for every item; `map` returns the results |
| `xs.filter(test)` | copies of the items that pass, which have to be strings or plain data |
| `xs.reduce(f, start)` | combines all items with `f(result, item, index)`, which gets `result` to keep, so it can also change it and return it |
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
| `map.getOrInsert(key, value)` | borrows the value; if there is none, adds this one first |
| `map.has(key)`, `map.delete(key)` | whether the key is there; `delete` removes it |
| `map.forEach(f)`, `map.clear()` | call `f(value, key)` for every key; remove all |

`new Map()` is enough where the type is known, as in `const ages: Map<string, i64> = new Map()`. The arguments of `new` can say it
too: `new Mutex(1)` is a `Mutex<i64>`.

What `get` and `getOrInsert` return can be changed where it is, which looks for the key only once. While it is used for
that, the map cannot be used, since adding a key can move the values. A key never changes.

```ts
struct Player { health: i64 }
const players = new Map<string, Player>()
players.set("Ann", { health: 10 })
const ann = players.get("Ann")
if (ann != null) ann.health -= 1                          // Ann has 9
for (const [name, player] of players) player.health += 1  // and 10 again
players.getOrInsert("Bo", { health: 5 }).health += 1      // Bo has 6

const bo = players.getOrInsert("Bo", { health: 5 })
players.delete("Bo")             // error: cannot use `players` here
bo.health = 0
```

A key is a text, a whole number, a `bool` or an enum, or a struct, an array, a union or a `T | null` made of these. Two keys are
the same if `==` says so:

```ts
struct Place { x: i64, y: i64 }
const visits = new Map<Place, i64>()
visits.getOrInsert({ x: 1, y: 2 }, 0) += 1
print(visits.get({ x: 1, y: 2 }) ?? 0)    // 1
```

In JavaScript, that finds nothing, because it is another object. The map keeps a copy of each key. Numbers with a fraction
cannot be in a key: `NaN` is not even equal to itself, so it would never be found again.

## Strings

Strings hold UTF-8 text. Lengths and positions count bytes, and `s[i]` is a `u8`. A string is changed
by appending to it; `+` and templates make a new one.

Nobody checks that it is UTF-8: a string can hold any bytes, such as those of a file, or half a character after a `slice` that cut
it in two. Only what has to be UTF-8 replaces them: `JSON.stringify` writes U+FFFD for each byte that belongs to no character.

```ts
let line = "a"
line += "b"
line.push("c")
print(`${line} has ${line.length} bytes`)
print(line.slice(0, 2) == "ab")
```

A literal of one byte can stand for a `u8`, as in `s[0] == "a"`.

`\n`, `\r`, `\t`, `\0`, `\\` and the quotes are written as in JavaScript, and any character by its number: `\x1b` with
exactly two hexadecimal digits, or `\u{1f600}`. As in JavaScript, both name a character and not a byte, so `"\xe9"` is `é`
and has two bytes.

| | |
| --- | --- |
| `s.slice(from, to)`, `s.slice(from)`, `s.bytes()` | borrows a part, all from there on, or the bytes |
| `s.characters()` | a [generator](#generators) of the characters, each a borrowed text. What people see as one can be several, such as a flag. Each byte that belongs to no character is a U+FFFD |
| `s.clear()` | empties it, and keeps the memory for new text |
| `s.trim()`, `s.trimStart()`, `s.trimEnd()` | borrows what is left without spaces, tabs and line breaks |
| `s.indexOf(part, from = 0)` | the first place of `part`, or `null`, also if `from` is past the end |
| `s.lastIndexOf(part)` | the last place of `part`, or `null` |
| `s.includes(part)`, `s.startsWith(part)`, `s.endsWith(part)` | |
| `s.split(separator)` | copies of the parts, as a `string[]`. `for (const part of s.split(x))`, `s.split(x)[i]` and `s.split(x).length` make neither the array nor the copies |
| `s.replace(part, other)`, `s.replaceAll(part, other)`, `s.repeat(n)`, `s.clone()` | a new string; `replace` only changes the first `part`, and `part` cannot be empty |
| `s.padStart(length, fill = " ")`, `s.padEnd(length, fill = " ")` | a new string of at least `length` bytes, with `fill` before or after it as often as needed |
| `s.toUpperCase()`, `s.toLowerCase()` | a new string. Only the letters from A to Z change, and not `é` |

`parseInt(s)` and `parseFloat(s)` return the number a string holds. Unlike in JavaScript, they return
`null` if there is anything else in it. `parseInt(s, radix)` reads another base from 2 to 36, without a `0x` in front.
`parseUnsigned(s, radix = 10)` returns a `u64`, for numbers that an `i64` has no room for.

`n.toString(radix)` writes a whole number in another base. `x.toFixed(digits = 0)` writes an `f64` with 0 to 100 digits after the point. As
in JavaScript, it rounds the exact value, and away from 0 in the middle; from 1e21 on, it is the same as `x.toString()`.

```ts
const port = parseInt("80x") ?? 8080
print(`${(255).toString(16)} ${parseInt("ff", 16)}`)                // ff 255
print(`${(2.5).toFixed()} ${(1.005).toFixed(2)} ${"7".padStart(3, "0")}`)   // 3 1.00 007
print("a/b/c.TXT".slice("a/b/c.TXT".lastIndexOf(".") ?? 0).toLowerCase())   // .txt
for (const field of "a=1;b=2".split(";")) print(field.slice(0, field.indexOf("=") ?? 0))
```

## Null

Only a `T | null` can be null, and its value can be used where the compiler knows it is there.
Comparing it with `null` is what tells it:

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
variable usable as well; assigning `null`, or passing it as `mut`, ends that.

It works for fields too, until something may have changed the field or what it is in: an assignment, or a call that changes what it is
given, also by way of another function or another name. A call that only reads changes nothing, nor does one that changes the
city itself:

```ts
struct City { name: string }
struct User { city: City | null, age: i64 = 0 }

function rename(city: City) { city.name += "!" }
function leave(user: User) { user.city = null }

function show(user: User) {
  if (user.city == null) return
  user.age += 1
  rename(user.city)
  print(user.city.name)                       // still there
  leave(user)
  print(user.city.name)                       // error: this may be null; compare it with `null` first
}
```

The same holds for parts of a tuple and for constants. An item, as in `users[i].city`, and what a call returns can be something else
each time: put those in a `const` first.

## One of several types

With one type after it, `type` gives that type another name: `type Id = i64`, or
`type Handler = (request: Request) => Answer` for a long one. It is the same type under both names. A type of its own
is a struct, as in `struct UserId { value: i64 }`.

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
- A value of a member becomes a `Shape` where one is wanted. An object becomes the struct with exactly its fields, or else
  the one with a default for all others. If
  there are two, `{ side: 2.0 } as Square` says which.
- Only a `type` can have members that are not null: `function show(id: i64 | string)` is an error.
- What is known about a variable or a field ends as with `null`. A `switch` tells it only about a variable, `instanceof` about both.
- `extend Shape { ... }` adds methods to all of them. Such a method can change what is in `this`, but not make it a
  different `Shape`, since the call would not show that. A function with a `mut` parameter can.
- If a member is a `type` as well, a first `switch` finds that, and a second one what it is.
- A method that all members have can be called on the union: `shape.area()` calls that of whichever it is. It has to return the
  same for all of them. One that takes over its value (`own`) needs a `switch` first.
- A value takes as much memory as its largest member and a byte that says which it is, rounded up as for a struct.

Unlike in TypeScript, the members keep their names while the program runs, so there is no need for a field like
`kind: "circle"`.

## Interfaces

An `interface` lists methods. `T extends Shape` says that a type parameter can be any type that has them:

```ts
interface Shape { area(): f64 }
struct Circle { radius: f64
  area(): f64 { return 3.0 * this.radius * this.radius }
}
struct Square { side: f64
  area(): f64 { return this.side * this.side }
}

function total<T extends Shape>(shapes: T[]): f64 {
  let sum = 0.0
  for (const shape of shapes) sum += shape.area()
  return sum
}

type Either = Circle | Square
const both: Either[] = [{ radius: 1.0 }, { side: 2.0 }]
print(total([{ side: 3.0 } as Square]))    // 9
print(total(both))                         // 7
```

- No type says which interfaces it has. As in TypeScript, having the methods is enough, also those of an `extend` block. A
  union has them if each member does.
- The methods have to take and return exactly what the interface says. If one changes what it is called on, the interface
  says so with `mut`, as in `mut add(n: i64): void`; if one takes it over, with `own`. A method that only looks at its value fits both.
  An interface method with `throws` also fits one that cannot fail.
- If all type parameters of a function extend an interface, its body is checked where it is written, for all types at once. It can
  use the methods of the interface, and otherwise move, lend and drop such values, but not compare or print them. Without
  `extends`, a body is checked for each type it is used with, as before; `interface Any {}` asks for that check without
  asking for a method. A function that takes a function is also only checked for the types it is used with.
- The function is compiled for each type, so a call costs the same as one written for that type.
- An interface is no type of its own, unlike in TypeScript: there is no `Shape[]`. For values of different types in one array,
  list them: `type Either = Circle | Square`.
- It has no fields, no type parameters and no `static` methods.

## Control flow

`if`, `while`, `for (;;)`, `for (... of array)`, `break`, `continue` and `return` work as in JavaScript. So do labels, with which
`break` and `continue` are about a loop further out:

```ts
search: for (const a of [1, 2, 3]) {
  for (const b of [1, 2, 3]) {
    if (b > a) continue search
    if (a + b == 5) { print(`${a} ${b}`); break search }   // 3 2
  }
}
```

Everything that the loops in between own is freed on the way. Only `while` and `for` can have a label, and an arrow function cannot leave
a loop around it.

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

Several values share code as `case 1: case 2:`. `case 1 | 2:` would be the one number 3, as in JavaScript, so `|` between
numbers is refused there. Between constants with names it puts their bits together: `case READ | WRITE:`.

A `case` can also look inside the value, with the same [patterns](#taking-values-apart) as a declaration, and have a condition:

```ts
struct Leaf { value: i64 }
struct Node { left: Tree, right: Tree }
type Tree = Leaf | Node

function sum(tree: Tree): i64 {
  switch (tree) {
    case Leaf { value } if (value < 0): return 0
    case Leaf { value }: return value
    case Node { left: Leaf { value: 1 }, right }: return 1 + sum(right)
    case Node { left, right }: return sum(left) + sum(right)
  }
}

function fizz(i: i64): string {
  switch ([i % 3, i % 5]) {
    case [0, 0]: return "FizzBuzz"
    case [0, _]: return "Fizz"
    case [_, 0]: return "Buzz"
    default: return `${i}`
  }
}
```

- `Name { field }` asks for a type and names a field of it, `{ field: pattern }` looks into the field, `[a, b]` into a tuple. A number,
  a text, `null`, a member of an enum or a constant asks for that value. `_` fits everything.
- A name that starts with a small letter is new and borrows its part. Names of constants keep their meaning.
- Cases that share code can name parts if each names the same ones, with the same types:
  `case Circle { color }: case Square { color }: return color`. A name then stands for the part in the case that fits. Nothing in
  the part can be changed through it, as after `const color = a ? b : c`.
- The cases are tried in order, but nothing is made or tested twice. With more than four texts, the length decides first which of
  them are compared at all, so 52 keywords take no longer than a few.
- One with a condition may not run, so it does not count as the `case` for anything. The condition cannot change the value that the
  `switch` looks at.
- `error: this `switch` has no `case` for every `Node { left: Node, right: Node }`` names something that was forgotten, and a `case`
  that can never run is an error as well, such as a second one for the same number or text.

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
runs. For now, `break` and `continue` do not work directly in such a loop, but with a label they can be about a loop around it.

### Generators

A `function*` hands out values one after the other with `yield`. A `for...of` asks for them.

```ts
function* upTo(end: i64): Generator<i64> {
  for (let i = 0; i < end; i++) yield i
}

struct Tree {
  value: i64
  left: Tree[] = []
  right: Tree[] = []

  *walk(): Generator<i64> {
    for (const tree of this.left) yield* tree.walk()
    yield this.value
    for (const tree of this.right) yield* tree.walk()
  }
}

for (const n of upTo(100)) {
  if (n == 3) break
  print(n)
}
const tree: Tree = { value: 2, left: [{ value: 1 }], right: [{ value: 3 }] }
for (const n of tree.walk()) print(n)
```

`yield* other` hands on all values of another generator or of an array. The result type is always `Generator<T>`. `return` ends the
generator, and takes no value.

`break`, `continue`, `return` and errors in the loop do what they do in any other loop. If the loop ends early, the `yield` where the
generator is does not come back: what the generator owns is freed, and nothing else in it runs. A `try` in the generator does not
see the errors of the loop. The values are borrowed until the next round, unless they are plain data.

**Different from JavaScript:** a generator is no object. It runs in the loop itself, so nothing is allocated, and it costs as much as
a loop written by hand. There is no `next()`, it cannot be kept in a variable or passed on, and it only runs where something asks for
its values:

```ts
function* upTo(end: i64): Generator<i64> { for (let i = 0; i < end; i++) yield i }
const later = upTo(3)   // error: a generator and a chain only run when something asks for their values
```

A generator that goes through itself can only hand on the values with `yield*`, as `walk` does, and not change them on the way. The
body of a loop over a generator can use and change the variables around it, but not give them away, and cannot return a borrow.

### Chains

`xs.values()` is the generator of the items of an array. On any generator, these can follow:

| | |
| --- | --- |
| `map(f)`, `filter(test)`, `take(n)` | a step: another chain, which can go on or be looped over |
| `toArray()`, `reduce(f, start)`, `forEach(f)` | goes through all values at once |
| `find(test)`, `some(test)`, `every(test)` | stops at the first value that decides; without one, `null`, `false` and `true` |

```ts
const names = ["ann", "bo", "christopher"]
print(names.values().map(name => name.length).filter(n => n > 2).toArray())   // [3, 11]
print(names.values().map(name => name + "!").find(name => name.length < 4))   // bo!
for (const name of names.values().filter(name => name.length == 2)) print(name)
```

Every value goes through all steps before the next one starts, and `take` ends the whole chain, as in JavaScript. So nothing is stored in
between. What `find` returns is borrowed from the array, as with `xs.find(test)`, unless a `map` made it.

`xs.map(f).filter(g)` on the array itself means something else, in JavaScript too: all of the first step, and then all of the second. If
nobody can tell the difference, the compiler still makes one loop of it, without the array in between. The same goes for whatever ends it:
`reduce`, `forEach`, `join`, `some`, `every`, `findIndex`, and `length`, so `xs.filter(test).length` only counts. Somebody could tell if

- more than one of the functions does more than compute: it prints, changes a variable, may end the program with an index or a division,
  may run forever, or is one that cannot be looked into, since it is kept somewhere or written in C;
- one of them does, and what follows stops early, so that it would run less often;
- one of them changes what another one uses.

Then the arrays are made, and everything happens in the order in which it is written. `amy profile build` says where, and why.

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
- Methods called `drop` and `format` cannot fail, because they run where nobody can write `try`.

An error can leave an arrow function if the function that is called allows it, with `throws` and a name after the type.
It then fails with whatever the arrow fails with, and cannot fail if the arrow cannot:

```ts
import { args } from "process"

function twice<R, E>(run: () => R throws E): R throws E {
  try run()
  return try run()
}

print(twice(() => 1))                          // no `try`: this arrow cannot fail
print(try twice(() => {
  if (args().length == 0) throw new Error("too few arguments")
  return args().length
}))
```

Of the standard library, `parallelMap` and tasks allow it. Elsewhere, as in `map`, handle the error in the arrow.

## Panics

Mistakes that cannot be found before running stop the program with a [report](#reports) and exit
code 101: an index out of bounds, dividing an integer by zero, or running out of memory. Your own
code can call `panic(message)`. Nothing is freed first and no `drop` runs, but everything printed
before is written.

What has to be put back in any case, such as the settings of a terminal, goes into `atEnd` from `"cleanup"`:

```ts
import { atEnd } from "cleanup"

function work(folder: string) {
  // Before the change that has to be undone. The function gets the first argument, and can use nothing else.
  const restore = atEnd(folder, folder => { print(`leaving ${folder}`) })
  print(`entering ${folder}`)
  if (folder == "") return       // runs it here,
  if (folder == "/") panic("no") // here, before the message is printed,
  restore.run()                  // here, and then never again,
}                                // or else here
work("notes")
atEnd(1, n => {})                // error: nothing keeps this, so it would run at once
```

- It runs once: when the variable is dropped, or if the program panics on any thread or calls `quit`. The newest comes
  first. `restore.disarm()` has it never run.
- A panic in one of them does not keep the others from running, and all messages are printed at the end.
- After a panic, all of them together have two seconds. Then the program ends, and what was printed last may be lost.
- They do not run if the system ends the program, as `kill` and an invalid memory
  access do, or if C code calls `_exit` or `abort`.

This is less than unwinding, which Rust and Go do: other variables are not dropped, and a panic cannot be caught.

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
- An error only looks at the latest 128 calls that led to a `throw`, because most errors are caught at once, and says that there
  were more. A panic looks at all of them.
- A function that calls itself last is [a loop](#functions), and in optimised builds, functions that call each other can be
  one. The report then ends with `calls may be missing, since f can run as a loop`.
- An error that is caught and thrown again lists the calls of both times. After many times, only their number is given.
  `made at` says where it was made if that is another line than the `throw`.
- Running out of memory, an array or a map that would be too large, and a failure while reporting another one are
  reported with the message alone. A signal ends the program without a report, for example after an invalid access in
  `unsafe`.
- Functions that call each other so deeply that the stack is full are reported as well, and the program ends with 101:

  ```text
  error Too many calls inside of each other: the stack of 8 MB is full
    main.amy:4:10
    4 │ return depth(n - 1) + below.length
      │        ^^^^^^^^^^^^

    at depth  main.amy:4:10  130408 times
    at main   main.amy:7:7
  ```

  The list has the functions that lead to themselves and what called these, and can lack what called those. What `atEnd`
  was told to do is done, but if the stack got full while the program asked for memory, it may not get any. If that
  stops it, or it takes more than 2 seconds or some 40 KB of stack, the message comes alone. With `--sanitize`, the
  report is the one of the sanitizer. A thread that C started has none: there, a signal ends the program.
- Colours are used if standard error is a terminal, unless `NO_COLOR` is set and not empty, or `TERM` is `dumb` or
  missing.
- Characters that could give a terminal orders are written as in `\u{1b}`, and further lines of a message are indented.

## Threads

`parallelMap` is `map` on all processors:

```ts
function slow(n: i64): i64 {
  let x = n
  for (let i = 0; i < 1000000; i++) x = x * 7 % 1000003
  return x
}

print([1, 2, 3, 4].parallelMap(n => slow(n)))
```

The function runs for several items at once, in any order, and the results are in the order of the items. If it can
fail, `parallelMap` can too, with the error that `map` would have met first; it may have run for later items as well.
How the items are shared out follows from how long they take, and for little work no other thread is woken. Arrays can
be mapped inside of each other.

A `Group` runs different things at the same time:

```ts
import { readFile } from "fs"
import { Group } from "tasks"

function words(path: string): i64 throws { return try readFile(path).split(" ").length }

function wordsOfBoth(left: string, right: string): i64 throws {
  const group = new Group()
  const a = try group.run(() => try words(left))
  const b = try words(right)                   // meanwhile, on this thread
  return try a.join() + b
}                                              // the group ends here at the latest
```

| | |
| --- | --- |
| `group.run(work)` | a task for the threads that share the work, for calculating; if none is free, `join` runs it |
| `group.thread(work)` | a thread of its own, for what waits long outside of Amy, such as reading a file or calling C |
| `group.task(work)` | a [light task](#light-tasks), for what waits for a connection, another task or the clock |
| `task.join()` | waits for the task and returns its result; each can be joined once, or not at all |
| `group.cancel()` | asks all tasks of the group to stop, and theirs |
| `group.limit(milliseconds)` | does the same once the time is over; see [below](#time-limits) |
| `checkCancelled()` | fails with the code `CANCELLED` if this task should stop |

`run` is for calculating, `thread` for calls that keep a thread waiting, and `task` for thousands of things that mostly
wait. All three follow the same rules.

**A block does not end before its groups do.** So tasks can use the variables around them, and nothing outlives what it
uses. This is why a group is a `const` that cannot be passed on, and why there are no tasks without a group.

- A group ends where its block does, and waits for its tasks there. After that, or after `join` for a task in a `const`,
  what the task used is free again.
- If a `return`, `break`, `continue` or error leaves the block earlier, the group is cancelled first.
- If a task fails, its group is cancelled. The first error comes out of `join`, or out of the end of the block. That is
  why starting such a task needs a `try`.
- Cancelling stops nothing by force. A task ends at the next `checkCancelled()`, start of a task or item of a
  `parallelMap` that can fail, and wherever it waits in Amy. A loop without any of these, or a C function, runs to its end. A task that cannot fail
  always runs.
- A panic ends the program at once, without waiting for anyone.

**Data races do not compile.** Tasks that run at the same time can all read a value, or one of them can change it and
nobody else may use it. The function of a `parallelMap` runs for several items at once, so it can change nothing outside.

```ts
let total = 0
[1, 2, 3].parallelMap(x => { total += x; return x })     // error: `total` cannot change here, because several threads run
```

Numbers that a task only reads are copied when it starts, so the `i` of a loop is the one from its round. A task that is
to own something gets it as an argument: `group.run(own => use(own), text)`. Values with an address in them that Amy knows
nothing about, such as `Ptr<T>`, cannot go to another thread.

### Light tasks

A light task is what Go calls a goroutine, except that it belongs to a group. A few threads share any number of them.
While one waits, its thread goes on with others:

```ts
import { listen, Socket } from "net"
import { Group } from "tasks"

function echo(own socket: Socket) {
  let text = ""
  try {
    while (try socket.read(mut text) > 0) { try socket.write(text); text.clear() }
  } catch (e) {}                               // this connection is gone, which is no reason to end the others
}

let ear = try listen(8080)
const group = new Group()
while (true) {
  const socket = try ear.accept()
  group.task(own => echo(own), socket)
}
```

There is no `async` or `await`: a function that waits looks like any other, and may be called from a task, from a thread
or from the top level, where it keeps the thread waiting. These let others go on:

- `read`, `write` and `accept` of a connection
- `send` and `receive` of a channel
- `join`, and the end of a group
- `sleep(milliseconds)` from `"tasks"`, and `sleep` and `sleepUntil` from [`"clock"`](#time)

The two kinds of `sleep` differ in what happens if the group is cancelled: the one from `"tasks"` ends with an error, so it needs a `try`. The
one from `"clock"` cannot fail and waits to the end. It keeps the thread in a function that C has called, since C may hold a lock that only
this thread can give back, and in what [`atEnd`](#panics) does.

Everything else keeps the thread: calculating, `readFile`, C functions, and `print` if nobody reads what was printed.
Nothing interrupts a task that calculates. Tasks of the other threads go on, but as many such tasks as there are threads
keep all others waiting. If something takes long, start it with `group.thread` and join it, which leaves the thread to
others. `group.run` is not enough for that: if no thread is free, whoever joins calculates.

A light task that waits needs about 1 KB, if the compiler knows everything that it calls until then. If a function that waits calls itself, or is one that was kept, or if the
task uses `run` or `parallelMap`, it keeps its stack while it waits: that has 256 KiB, of which only what it used takes memory, about 17 KB on macOS and
5 KB on Linux. One that needs more than 256 KiB ends the program with [a report](#panics), as with any other thread. So does starting more than the
system has room for. Linux allows about half as many waiting tasks as `/proc/sys/vm/max_map_count` says, which is 32,000
or 500,000 on most computers. After waiting, a task can go on on another thread. Amy code does not notice that, but a C library
that keeps something for each thread does.

### Time limits

`limit` gives a group so many milliseconds from then on. That goes for its whole block, with all tasks in it and all that they wait for:

```ts
import { connectTo } from "net"
import { Group } from "tasks"

function ask(port: i64): string throws {
  const group = new Group()
  try group.limit(5000)
  let socket = try connectTo(port)
  try socket.write("hello")
  let answer = ""
  while (try socket.read(mut answer) > 0) {}
  return answer
}                                              // throws an error with the code TIMEOUT if this takes too long
```

- When the time is over, the group is cancelled. What waits in it ends with the code `CANCELLED`, and the block with `TIMEOUT`. So the
  code tells the two apart: `CANCELLED` if someone else told this to stop, `TIMEOUT` if its own time was over.
- If everything was done anyway, there is no error.
- Calling it again begins again, for example after each line that arrived. The shorter one of a group and the one around it counts.
- As with `cancel`, nothing stops by force: what calculates should call `checkCancelled()`.

### Starting again

`restart(work, most = 3, within = 5000)` calls `work` again when it fails. If it had to do so `most` times within so many milliseconds
already, the error comes out instead:

```ts
import { Response, serve } from "http"
import { Group, restart } from "tasks"

const group = new Group()
try group.task(() => try restart(() => {
  try serve(8080, app => { app.get("/", () => Response.text("Hello")) })
}))
```

If the task should stop, `work` is not called again. Tasks that need each other belong to one group in `work`, and then begin again together.
A panic is a mistake in the program and ends all of it, as everywhere.

### Channels

What one task sends, another receives, and then owns:

```ts
import { Channel } from "channels"
import { Group } from "tasks"

let lines = new Channel<string>(16)            // up to 16 can wait here
const group = new Group()
try group.task(out => { for (let i = 0; i < 100; i++) try out.send(`line ${i}`) }, lines.sender())
while (true) {
  const line = try lines.receive()
  if (line == null) break                      // no sender is left
  print(line)
}
```

| | |
| --- | --- |
| `new Channel<T>(room)` | the end that receives; `room` values can wait, and with 0 `send` returns once somebody has the value |
| `channel.sender()` | another end that sends; there can be any number |
| `sender.send(value)` | waits while there is no room; fails with the code `CLOSED` if nobody can receive any more, and drops the value |
| `channel.receive()` | the next value, or `null` once no sender is left and everything was received |

- Values of one sender arrive in the order in which they were sent.
- A `Channel<T | null>` can send `null` too. Then `value == null` asks first whether the channel is over, and once that is
  known not to be so, whether the value is `null`.
- An end is closed when its owner goes away. At the end of a block, the ends and connections that nobody can use any more
  go before the block waits for its tasks. So a task that waits for them does not wait for ever.
- `run` and `parallelMap` refuse functions that use a channel or a connection. The threads they share are for
  calculating, and all of them could end up waiting.
- If all tasks wait for each other, the program hangs. Nothing finds that out.
- Who waits for several things gives all of them ends of one channel, whose values say what happened, as in `type Event = Line | Tick`. If it is
  full, those that send take turns, so one that always has something keeps no other out.

### Shared values

A value that several tasks change belongs to a `Mutex`, which lets one of them in at a time:

```ts
import { Mutex } from "shared"
import { Group } from "tasks"

const seen = new Mutex(new Map<string, i64>())
{
  const group = new Group()
  for (let i = 0; i < 10; i++) group.task(() => seen.use(map => { map.set("a", (map.get("a") ?? 0) + 1) }))
}
print(seen.use(map => map.get("a") ?? 0))      // 10
```

`mutex.use(work)` waits until nobody else uses the value, calls `work` with it and returns the result.

- There is no other way to the value, and it cannot leave `work`. To take something out of it, return a copy or a number.
- The next one gets in however `work` ends, also with an error. The value is then as `work` left it.
- `work` may wait, for example for a connection. Others that want the value wait as well, so keep it short.
- Using a mutex inside of its own `use` ends the program with a message, because it would wait for itself.
- Two tasks that each have what the other wants wait for ever. If one needs several, always take them in the same order.
- Someone who just comes can be faster than those who wait. After a millisecond, those who wait come first.
- Cancelling a group does not end this wait, as it does with `receive`: nobody has the value for long.
- As with channels, `run` and `parallelMap` refuse functions that use a mutex.

An `Atomic` is a number that each task changes in one step. It never waits, so every task can use it:

```ts
import { Atomic } from "shared"

const done = new Atomic(0)
print([1, 2, 3].parallelMap(x => { done.add(1); return x * 2 }))
print(done.load())                             // 3
```

| | |
| --- | --- |
| `load()` | the number |
| `store(value)` | another one |
| `add(more)` | adds and returns what was there before; goes on at the other end if it gets too large |
| `exchange(value)` | stores a number and returns the one from before |

All tasks see all changes of all atomics in the same order. In JavaScript, `Atomics` does this for shared arrays, which nothing
protects otherwise.

A `Cache` keeps what was found out once and stays as it is, for all tasks to read:

```ts
import { Cache } from "shared"

const lengths = new Cache<string, i64>()
print(["one", "three", "one"].parallelMap(word => lengths.get(word) ?? lengths.add(word, word.length)))   // [3, 5, 3]
```

| | |
| --- | --- |
| `get(key)` | the value, or `null`. Takes no lock and writes nothing, so many threads can read the same value at once |
| `add(key, value)` | adds a value and returns the one that is there: that of another task if it was faster |
| `deleteIf((key, value) => ...)` | removes those it says `true` for. Needs a `let`, and nobody may still use a value |

`get` and `add` return borrows, as those of a map do. Unlike a mutex, `run` and `parallelMap` can use a cache.

A constant that functions use cannot be any of the three, since it is made while compiling: pass it to them.

### Connections

`"net"` has connections over TCP:

| | |
| --- | --- |
| `listen(port, address = "127.0.0.1")` | waits for connections to an IPv4 address; port 0 is any that is free, and `listener.port` says which |
| `listener.accept()` | the next connection, a `Socket` |
| `connectTo(port, address = "127.0.0.1")` | connects to another program. The address can be a name, which may have several over IPv4 and IPv6: each gets a head start of 250 ms before the next one is tried too, and the first that answers counts |
| `socket.read(mut text)` | adds what arrived to `text` and returns how many bytes, or 0 once the other side sends no more |
| `socket.write(text)` | sends all of it, and waits if the other side is slow |
| `socket.finish()` | tells the other side that nothing more comes |

To wait only for so long, give the group a [limit](#time-limits).

### How many threads

There are as many threads as processors, or as many as the environment variable `AMY_WORKERS` says. A program without any
of this contains no code for threads. `amy run --sanitize=thread` looks for races in `unsafe` code.

## Unsafe code

`unsafe { }` allows calling C functions and reading through `Ptr<T>`. It is how the standard library is
written. The compiler checks neither, so a mistake there can break everything promised above. In particular,
the compiler relies on numbers never being stored over the address or the length of an array, and on a function not changing what
it only got for reading, also not through an address: that needs a `mut` parameter, or `this` in a `mut` method.

```ts
extern function getpid(): i32
unsafe { print(getpid() > 0) }
```

`let buffer: u8[4096] = __uninit()` makes an array of a fixed length without filling it with zeros first. For a buffer that C
fills, that can take longer than the work itself. Whatever is read before something was written there can be anything, and
different each time. `--sanitize` puts the byte 170 (`0xaa`) everywhere, so that such a mistake shows. Items that need to be
freed, such as `string`, cannot be left out.

C functions can take and return numbers, pointers and the structs of the next section.

### Structs of C

Amy stores the largest fields of a struct first, whatever their order in the source. An `extern struct` keeps its fields
where C has them, so C can take one, return one, and read it through a pointer:

```ts
extern struct Division { quotient: i32, rest: i32 }           // what C calls `div_t`
extern function div(a: i32, b: i32): Division

unsafe {
  const { quotient, rest } = div(47, 10)
  print(`${quotient} rest ${rest}`)                           // 4 rest 7
}
```

- Its fields can be numbers, `bool`, pointers, other structs of this kind, and arrays of a fixed length of all these. Not
  an enum, which is one byte here and usually four in C.
- C gets a copy. For a parameter `mut p: Point`, it gets the address instead, as for `Point *p`.
- In Amy, it is a struct like any other: it can have methods, be compared, and be the key of a map. It cannot have a
  `drop` or type parameters, and it takes more room than others if its fields leave gaps.
- Bit fields, `union`, and structs that C has `packed` or aligned do not exist here. Nothing compares the declaration with
  the one in C: a wrong one reads memory that means nothing.

### Any number of arguments

A declaration that ends in `...` is for a C function such as `printf`:

```ts
extern function snprintf(to: Ptr<u8>, size: i64, format: Ptr<u8>, ...): i32

const format = "%d%% of %.1f\0".bytes()
const out: u8[] = [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]
unsafe {
  const length = snprintf(__address(out[0]), out.length, __address(format[0]), 25 as i32, 1.5)
  print(__text(__address(out[0]), length as i64))              // 25% of 1.5
  snprintf(null, 0, __address(format[0]), "25")                // error: C cannot take a value of type string here
}
```

The compiler checks what comes before the `...`. After it, there can be numbers, `bool`, members of an enum and pointers.
As in C, those smaller than an `i32` arrive as one, and an `f32` arrives as an `f64`. Whether they are what the format
asks for is up to you: `%d` takes an `i32` and `%lld` an `i64`, and a mistake reads memory that means nothing.

Text for C has to end with `\0`, and has to exist for as long as C uses it. So keep it in a variable, as above. What C
prints itself does not go through `print`; call its `fflush(null)` to have it in order.

### Functions for C

If a parameter of an `extern` function is a function, C gets its address:

```ts
extern function qsort(items: Ptr<i64>, count: i64, size: i64, compare: (a: Ptr<i64>, b: Ptr<i64>) => i32): void
extern function atexit(action: (() => void) | null): i32

function descending(a: Ptr<i64>, b: Ptr<i64>): i32 {
  unsafe { return a[0] > b[0] ? -1 : a[0] < b[0] ? 1 : 0 }
}
const xs = [3, 1, 2]
let sign = -1 as i32
unsafe {
  qsort(__address(xs[0]), xs.length, 8, descending)            // a function by its name
  qsort(__address(xs[0]), xs.length, 8, (a, b) => 0)           // or one that is written here
  qsort(__address(xs[0]), xs.length, 8, (a, b) => sign)        // error: it cannot use `sign` from around it; pass a pointer that C hands back
}
```

- Its types have to be exactly those of the parameter: numbers, `bool`, members of an enum, pointers, and `void` for the
  result. An error cannot leave it. `null` is for parameters that say `| null`.
- C gets an address and nothing else, so the function cannot use variables around it. C libraries have a parameter for
  that, often called `data`, which they hand back. Whatever it points to has to stay where it is until C no longer uses
  it: not in an array that grows, or in a variable of a function that returns.
- If C keeps the address, tell it to forget it before the program ends.
- C may call it on a thread of its own. `print` and maps work there, and a panic ends the program, as anywhere. Nothing
  checks that both threads do not use the same data at the same time. Whether the function may wait or allocate is up to
  the library: one that fills a sound buffer must do neither.

### Functions with a name for C

An `extern` function that is written here is one that C can call by its name:

```ts
extern struct Point { x: i32, y: i32 }
extern function turned(p: Point): Point { return { x: -p.y, y: p.x } }

print(turned({ x: 3, y: 4 }).x)                               // -4: here it is a function like any other
```

It takes and returns what C functions can, without `mut`, says what it returns, and cannot fail: C does not know errors. A
program has one function of each name, together with the C library. What is said above about threads counts here too.

`amy build --library shapes.amy` makes `libshapes.so`, or `libshapes.dylib` on macOS, with all functions of this kind in
that file and those it imports. Programs link with it or load it later. A library has no statements that run, only
constants. A panic in it ends the whole program. There is no header yet: declare the functions in C yourself.

### Other names for C functions

After `as` comes the name that this file uses. One function of C can be declared several times this way, with different types:

```ts
extern function objc_msgSend as sendText(to: Ptr<u8>, what: Ptr<u8>, text: Ptr<u8>): Ptr<u8>
extern function objc_msgSend as sendNumber(to: Ptr<u8>, what: Ptr<u8>, number: f64): void
```

### Libraries

A file says which library its `extern` functions are in, besides the C library:

```ts
extern library "z"
extern function crc32(old: u64, bytes: Ptr<u8>, length: u32): u64

export function checksum(text: string): u64 {
  const bytes = text.bytes()
  if (bytes.length == 0) return 0
  unsafe { return crc32(0, __address(bytes[0]), bytes.length as u32) }
}
```

Whoever imports `checksum` does not have to know. `extern framework "AudioToolbox"` is the same for the frameworks of
macOS. Only the name counts, without `lib`, a path or options. A library is part of the program only if the program can
call something in it. The linker looks for it where it always does, and in the folders of `LIBRARY_PATH`.

Libraries are loaded when the program starts. In a program from `amy build` that needs no others, `Security` and `CoreFoundation` are only
loaded by the first call of something in them, or when `dlsym` does not find a name without them.

## Standard library

Available everywhere: `print(value)`, `panic(message)`, `parseInt(text)`, `parseUnsigned(text)`, `parseFloat(text)` and
`value.toString()`.

`"fs"`: `readFile(path): string throws`, `writeFile(path, text) throws`, `appendFile(path, text) throws` adds to the end of a file
or creates it, `copyFile(from, to) throws`, `replaceFile(path, text) throws`, `fileKind(path): FileKind | null`, `readLink(path): string | null`, `remove(path) throws`, `exists(path): bool`,
`fileInfo(path): FileInfo | null` says how long a file is (`size`, in bytes) and when it was last changed (`modified`,
nanoseconds since 1970) without opening it. Programs can set that date to any other. `changed` is when anything about the file
was last changed, which none can set: who keeps what is in a file compares all three. `watchFiles(): FileWatcher throws` has the system say when files change.
`watcher.add(path)` watches a file, and `addFolder(path)` what is added to, removed from or renamed in a folder; both give
a number, or -1 if the system refuses. `watcher.signal().wait(ms, mut changed)` waits at most that long, puts the numbers of
what changed into `changed` and is `true` if anything did. `add` has to be called again for a file that another one has
replaced. `readFolder(path): FolderEntry[] throws`. A `FolderEntry` has a `name: string` and `isFolder: bool`. `readInput(): string throws`
returns all of standard input once nobody can write to it any more. `writeOutput(text) throws` writes a text as it is, without a line
break and without copying it first, and fails at once if that does not work. `print` only says so at the end of the program.

`embedText(path): string` and `embedBytes(path): u8[]` make a file a part of the program, so nothing is read when it runs:

```ts
import { embedText, embedBytes } from "fs"

const page = embedText("./page.html")
const logo = embedBytes("./logo.png")
```

The compiler reads the file, so the path is written out. It begins with `./` or `../` and starts from the file that says it,
as in an import. A file from outside of the project is refused, also behind a symbolic link: the project is the nearest folder
above that has a `.git`, or without one, the folder of the file that says it. A text has to be UTF-8. `amy run` and `--watch`
notice when the file changes. The bytes stay where the program has them: they can be read and passed on, but whoever wants to
change or keep them makes a copy.

A file that may be too large to have all of it in memory can be read in pieces:

```ts
import { openFile } from "fs"

let file = try openFile("access.log")
let piece = ""
let lines = 0
while (try file.read(mut piece) > 0) {
  for (const byte of piece.bytes()) if (byte == "\n") lines++
  piece.clear()
}
```

`file.read(mut text)` adds up to 64 KiB to the end of `text` and returns how many bytes, or 0 at the end of the file. A piece can end in the
middle of a line, or of a character that needs several bytes. The file is closed when its owner goes away.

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
- If reading fails, the [`drop`](#structs) of a struct only runs for those that were read completely.
- As in JavaScript, infinity and NaN become `null`, and a member of an enum its number. An enum cannot be read yet, and
  one of several types neither read nor written.
- A struct with private fields can only be read and written by other code of its file.

Errors from the operating system say what failed and why, as in `cannot open notes.txt: No such file or directory`. Their
code is the name C has for the reason, here `ENOENT`. `systemError(what, name)` from `"system"` makes such an error after a
C function has failed.

`"process"`: `args(): string[]`, `quit(code)`, `env(name): string | null`, `currentFolder(): string throws`.

`"programs"` starts others:

```ts
import { run } from "programs"

const { code, output } = try run("tr", ["a-z", "A-Z"], "loud")
print(`${code} ${output}`)   // 0 LOUD
```

| | |
| --- | --- |
| `run(name, words, input, options): Output throws` | runs a program to its end. `code` is its status, or 128 and the number of the signal that ended it. A status that is not 0 is no error |
| `start(name, words, options): Program throws` | starts one that goes on next to this one |
| `program.takePipes(): Pipes throws` | `input`, `output` and `errors`, which are [sockets](#connections), once. Dropping `input` tells the program that nothing more comes |
| `program.wait(): i64 throws` | the `code`, once it has ended |
| `program.stop(signal)` | asks it to end, with SIGTERM or another signal |

The words reach the program as they are: no shell sees them, so nothing has to be escaped. Whoever waits here only waits alone, as for a connection. A `Program` that is dropped
ends at once, so a time limit of a `Group` ends it too. `options` can have a `folder`, variables such as `["LANG=C"]` in `env`, and `onlyEnv`, `shared` to use the input and output of
this program, and `group` to end also what the program has started itself. A program gets none of the open files of this one.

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

`"cleanup"`: `atEnd(data, action)`, see [panics](#panics). `"tasks"`, `"channels"` and `"net"`: see [threads](#threads).

### Math

`"math"` has functions for `f64`, with angles in radians:

| | |
| --- | --- |
| `PI`, `E` | |
| `sin(x)`, `cos(x)`, `tan(x)`, `asin(x)`, `acos(x)`, `atan(x)` | |
| `atan2(y, x)` | the angle of a point, from `-PI` to `PI` |
| `sqrt(x)`, `cbrt(x)`, `pow(x, y)`, `hypot(x, y)` | |
| `exp(x)`, `log(x)`, `log2(x)`, `log10(x)` | `log` is the natural logarithm |
| `floor(x)`, `ceil(x)`, `round(x)`, `trunc(x)`, `abs(x)` | `trunc` leaves out what is after the point |
| `min(a, b)`, `max(a, b)` | |
| `isNaN(x)` | |
| `fma(x, y, z)` | `x * y + z`, rounded once instead of twice; nothing else in a program is ever joined like that |

- They are the functions of the C library of the system, so the last digit can differ between systems. `sqrt`, `floor`,
  `ceil`, `round`, `trunc`, `abs`, `min` and `max` are exact everywhere.
- `round` moves away from 0 in the middle, as in C, Rust and Go: `round(-2.5)` is -3. In JavaScript it is -2.
- What has no result is NaN, as in `sqrt(-1.0)`. NaN goes in, NaN comes out, with these exceptions: `pow(x, 0.0)` and
  `pow(1.0, y)` are 1, and `hypot` is infinite if either side is. In JavaScript, `Math.pow(1, NaN)` is NaN.
- `min` and `max` take 0 to be larger than -0, and return NaN if either is.

### Sets of numbers

`"bits"` has a set of whole numbers below a limit, with one bit for each. It is for flags of many things, such as which of a million
entries match: 125 KB instead of the 1 MB of a `bool[]`.

```ts
import { Bits } from "bits"

let found = new Bits<u64[]>(1000000)
found.add(7)
found.add(70)
let old = new Bits<u64[]>(1000000)
old.add(7)
found.differenceWith(old)
for (const n of found.values()) print(n)      // 70

let vowels = new Bits<u64[4]>(256)            // in place, without memory of its own
for (const byte of "aeiou".bytes()) vowels.add(byte as i64)
print(vowels.has(101))                        // true
```

What is in `<` and `>` says where the bits are: a `u64[]` is as long as it has to be, and `u64[4]` has room for 256.

| | |
| --- | --- |
| `add(n)`, `delete(n)`, `has(n)` | one number; one that is not below the limit ends the program, as an index does |
| `count()`, `clear()` | how many there are; deletes all |
| `values()` | a [generator](#generators) of all numbers, from the smallest to the largest |
| `unionWith(other)`, `intersectWith(other)`, `differenceWith(other)` | adds what the other set has, keeps only that, or deletes it; both sets need the same limit |

**Different from JavaScript:** its `union`, `intersection` and `difference` make another set. These change the one they are called on, so
nothing is allocated.

### Time

`"clock"` has a clock that only goes forward, for measuring and waiting. It does not know the time of day.

| | |
| --- | --- |
| `now()` | nanoseconds since some moment; a millisecond has 1,000,000 of them |
| `sleep(ms)` | waits for at least that many **milliseconds**; not at all for 0 and less |
| `sleepUntil(time)` | waits until `now()` is at least `time`, in nanoseconds; not at all if it is |

```ts
import { now, sleepUntil } from "clock"

let next = now()
for (let frame = 0; frame < 3; frame++) {
  print(frame)
  next += 16666667                     // 60 frames per second, however long each takes
  sleepUntil(next)
}
```

The system can wake a program up later than it asked for, and does so by up to a few milliseconds if the computer is busy.
Neither uses the processor while it waits. In a [light task](#light-tasks), both let others go on meanwhile. The thread may be busy with
one of them when the time is over, so what has to be on time to the millisecond belongs into a `group.thread`.

### Terminal

`"terminal"` is for programs that draw their screen themselves:

```ts
import { Key, Terminal } from "terminal"

let terminal = try Terminal.open()
let x = 0
while (true) {
  const press = terminal.readKey(16)
  if (press != null) {
    if (press.key == Key.Escape || press.key == Key.Closed || press.text == "q") break
    if (press.key == Key.Right) x += 1
  }
  terminal.moveTo(x, 0)
  terminal.write("@")
  terminal.flush()
}
```

| | |
| --- | --- |
| `Terminal.open()` | takes over the terminal; fails with `ENOTTY` if input or output is something else, `ENOTSUP` if it can only print lines, and `EBUSY` if it is open already |
| `terminal.readKey(ms = 0)` | the next key, or `null` if none comes in that many milliseconds; -1 waits for ever |
| `terminal.size()` | `columns` and `rows`, as they are now |
| `terminal.write(text)`, `.moveTo(column, row)`, `.clear()`, `.showCursor(visible)` | draw; the top left corner is 0, 0 |
| `terminal.flush()` | shows what was drawn, in one piece |
| `terminal.close()` | gives the terminal back |
| `isTerminal()` | whether `open` can work |

While it is open, keys come one by one and are not shown, Ctrl-C is `Key.Interrupt` and does not end the program, and an
empty screen covers what was there. `close`, dropping it, `quit` and a panic undo all of that. If the system ends the
program, as `kill` does, nothing can; the command `reset` helps then. `amy watch` does it for the programs it stops.

A `Press` has a `key`: `Text`, `Up`, `Down`, `Left`, `Right`, `Enter`, `Tab`, `Backspace`, `Escape`, `Interrupt`,
`Closed` if the terminal is gone, or `Unknown`. With `Text`, its `text` is one character. The key Escape is told apart from
the sequences that begin with one by waiting 25 ms for the rest.

### Sound

`"audio"` plays sounds next to each other:

```ts
import { Audio, RATE } from "audio"
import { PI, sin } from "math"

const beep: f32[] = []
for (let i = 0; i < RATE / 10; i++) beep.push(sin(i as f64 / RATE as f64 * 440.0 * 2.0 * PI) as f32)

let audio = try Audio.open() catch Audio.offline()
const sound = try audio.add(beep)
audio.play(sound)
audio.play(sound, 0.5, -1.0)
```

| | |
| --- | --- |
| `Audio.open()` | opens the device; fails with `ENODEV` if there is none |
| `Audio.offline()` | the same without a device, where `audio.mix(mut block)` returns what would be played |
| `audio.add(samples, channels = 1, rate = RATE)` | takes over the `f32[]` of a sound; fails with `EINVAL` if it does not have 48,000 frames a second, 1 or 2 channels and finite numbers |
| `audio.play(sound, volume = 1.0, pan = 0.0, again = false)` | starts it and returns a voice; `pan` goes from -1, left, to 1, right |
| `audio.stop(voice)` | ends it |
| `audio.close()` | closes the device; dropping the `Audio` does so as well |
| `audio.mixed()`, `audio.late()` | how many frames were mixed, and how often the device ran out of them |

There is one format: 48,000 frames a second, with an `f32` from -1 to 1 for the left and one for the right side. The sum
of all sounds is cut off there. 32 can play; one more ends the oldest that does not repeat. `play` returns `null` if the
device has 256 calls to catch up with. A sound is heard about 32 ms after `play`, and later if the device takes time.

On Linux, building a program that calls `Audio.open` needs the package `libasound2-dev`, or `alsa-lib-devel` on Fedora.

`"bench"` compares two functions, for `amy bench`: `compare(first, a, second, b)` takes a name and a function, twice. Each function
gets a number and returns a result.

- If the result is an `i64`, it is the number for the next call, which has to wait for it. Otherwise that is another number each
  time.
- LLVM cannot work out a result while it compiles, since it does not know the number, nor leave a result out. But what has no
  part in the result can go. `amy bench` says so if nothing is left.
- What a function needs is the median of up to 101 batches that take a millisecond or more. So it is an average over many calls,
  and does not show that a few of them take longer.
- On a Mac, `amy bench` counts cycles, which do not depend on what else runs. Elsewhere it measures time.
- The answer goes to standard error. Less than 2 % counts as the same.

### Windows

They can be written with tags, as in HTML. Between tags is HTML, between `{ }` is Amy, and nothing is imported:

```ts
let count = 0

<html>
  <title>Counter</title>
  <button onclick={count++} while-tap={{ scale: 0.95 }}>Pressed {count} times</button>
</html>
```

A `<` starts a tag where a statement can start, or after `=>`, `return` and `{` in a tag, where no comparison can be. Each element becomes a call of a
function in `std/html.amy`, and `<Card title="Sound">` one of `Card`, with attributes as arguments by name. [html.md](.agents/skills/amy-lang/references/html.md)
has all of it, and what is still missing.

`"ui"` has the functions below that, and shows windows that a graphics processor draws:

```ts
import { button, row, text, window } from "ui"

let count = 0
try window("Counter") {
  text(`Count: ${count}`)
  row {
    if (button("Add one")) count++
    if (button("Reset")) count = 0
  }
}
```

The body describes what the window shows. It runs again whenever something happened: a press, a key, a new size. After a
control has returned `true`, it runs once more before anything is drawn, so all of it shows the new values, and the
control returns `false` again. While nothing happens, nothing runs. `window` returns when the window is closed, or throws
what the body throws. The body is only borrowed until then.

| | |
| --- | --- |
| `window(title, options) { }` | opens it; fails with `ENODEV` without a graphics processor, and with `ENOSYS` on Linux, for now. In a page it fills a [canvas](#programs-for-the-web) |
| `block(look) { }`, `row(look) { }` | put things below or beside each other. Both are as wide as there is room, and as high as what is in them; a row goes on below if it is full |
| `scroll(look) { }` | a block that takes the height that is left, and scrolls |
| `text`, `heading`, `separator`, `space` | show something |
| `button(label)` | returns `true` once for each press, with the pointer or with Space or Enter |
| `checkbox(label, mut on)`, `radio(label, mut value, choice)`, `slider(label, mut value, { from, to, step })`, `input(mut text, hint, { lines })` | change a variable, and return whether they did just now |
| `key(value) { }` | says to which item of a list something belongs. It comes in softly, and glides when its place changes |
| `look(theme)`, `themed(theme) { }`, `theme()` | change and read colors and sizes. Without them, a window looks as the system does: light, dark, or with high contrast |
| `css(sheet)` | rules in CSS for what is in the window, see below |
| `smooth(goal, pace)` | a number that goes to its goal over several pictures, and turns around without a jump |
| `fold(open, look) { }` | a part that opens and closes with a motion, as high as what is in it |
| `canvas(pen => { })` | draws by itself: `pen.box`, `line`, `curve`, `text` and `image`; `pen.slider` and `pen.dial` do what controls do, and the program draws them |
| `tray(title, open => sign, options)` | a program in the menu bar. The body returns a `Sign` with a text and small bars. A click on it opens a panel, and `open` says whether to describe what is in there |
| `animate()`, `closeWindow()`, `graphics()` | runs the body again for the next picture; closes the window; names what draws |
| `new Screen(width, height)` | shows a body without a window, for tests |

**What stays the same.** A control is known by its place in the source, by the blocks around it, and by its number if that
place is used several times. That is how the keyboard, the position of something that scrolls and the cursor of an input
survive that the body runs again. In a list whose items change places, `key(item.id) { }` makes the identity of the item
count instead of its number. If what has the keyboard is gone, Tab goes on from there.

**A look** comes after what a control says and changes, and before the `{ }`: a `Style`, or a text, which is its class. So `block("card") { }` is
`block({ class: "card" }) { }`, and `block("line")` has nothing in it. `chosen` marks the picked one of several buttons.

**Sizes** are in points, which are as large on every screen, and edges are where the points of the screen begin. A `Style`
changes a block or control: `{ padding: 16, gap: 8, background: 0x202020 }`. Its text fields `color`, `size`, `bold` and `mono` also
hold for what is inside.

**Style sheets** are CSS: `css(".primary:hover { background: var(--accent) }")` in the body, and `class`, `id` or `css` in a `Style`. The names
of the functions are the types, and the colors and sizes of the theme are custom properties. Selectors, the cascade, units,
colors, flexbox, grid, positions, transitions, animations, `@media` and `@container` work as in a browser. There are no floats, tables, columns or
generated content, and each text is a box of its own. The code for it is only in programs that call `css`.

**The keyboard**: Tab and Shift-Tab go through everything that can be used, in the order of the body. Space presses when it
is let go, and Enter at once. Whoever moves the pointer away before letting go, or presses Escape, has pressed nothing.
Screen readers get the same parts, names and values, and can do the same.

`"http"`: a [client](#requests-to-servers) and a server for HTTP/1.1.

```ts
import { cookie, Response, serve } from "http"

struct User { name: string }

try serve(8080, app => {
  app.get("/", () => Response.text("Hello"))
  app.get("/users/:id", request => Response.text(`User ${request.param("id")}, page ${request.query("page") ?? "1"}`))
  app.post("/users", request => {
    const user: User = try request.json()
    return Response.json(user, 201)
  })
  app.post("/login", () => ({ status: 303, headers: [["location", "/"], cookie("session", "x7")] }))
  app.files("/assets/*", "public")
})
```

The function with the routes runs for each request, and the first route that fits answers it. So the order counts, as in Express, and what should stay between requests, such as a
[`Mutex`](#shared-values), belongs outside of it. If none fits, the client gets 404, or 405 if there is one for another method.

| Routes | |
| --- | --- |
| `app.get(path, handler)`, `post`, `put`, `patch`, `delete` | answer this method with what `handler` returns. `get` also answers `HEAD` |
| `app.all(path, handler)`, `app.on("PROPFIND", path, handler)` | the same for every method, or for any other |
| `app.files(path, folder)` | sends the files of a folder, see `files` below |
| `app.use(check)` | runs before what comes after it. If it returns an answer, that is the one, and with `null` it goes on: `app.use(request => request.header("key") == key ? null : { status: 401 })` |
| `app.header(name, value)` | adds a header to all answers of what comes after it, also to 404 |

In a path, `:id` stands for one part, and `*` at the end for all that is left.

`serve(port, routes, options = {})` answers many requests at the same time. The options are `address = "127.0.0.1"`
(`"0.0.0.0"` lets other computers connect), `patience = 60000`, `largestBody` (16 MiB) and `listening: port => ...`, which is called once clients can
connect. Port 0 means any that is free. It fails if it cannot listen there, with `EADDRINUSE` if the port is taken.

| A request has | |
| --- | --- |
| `param(name)` | what stands in the path for `:name`, without escapes, and `param("*")` for the end. It is a mistake of the program to ask for one that the route does not have |
| `query(name)`, `form(name)`, `cookie(name)` | the value of a field behind the `?`, of a form in the body, or of a cookie, without escapes, or `null` |
| `json()` | the body as the type that is wanted. If it does not fit, the client gets 400 with the reason |
| `header(name)` | the value of a header, or `null` |
| `method()`, `url()`, `path()`, `body()` | borrow parts of the request, as they were sent. `url()` is the path with the query |
| `address()` | that of the client, or of the server in front |

| An answer is a `Response` | |
| --- | --- |
| `{ body, status, type, headers }` | each can be left out. `status` is 200, `type` plain text, `headers` a list as in `[["cache-control", "no-store"]]` |
| `Response.text(text, status = 200)`, `Response.html(text, status = 200)`, `Response.json(value, status = 200)` | with the type for that |
| `Response.redirect(to, status = 303)` | sends the client to another address |
| `Response.file(path)` | a file, read while it is sent. Clients that have it get 304, and those that want a part get only that. Fails if there is none |
| `files(folder, path)` | the same for a path that a client asks for, or 404. Nothing outside of the folder, no names that start with a dot, and `index.html` for a folder |
| `cookie(name, value, options = {})` | the header that sets a cookie. Scripts cannot read it, unless `httpOnly` is `false`. More options: `maxAge` in seconds, `path`, `secure`, `sameSite = "Lax"` |

`encodeURIComponent(text)` and `decodeURIComponent(text)` are those of JavaScript, except that what is no escape stays as it is.

**An answer in pieces** is for what takes long or never ends. The handler takes a second parameter for that:

```ts
import { serve } from "http"
import { sleep } from "tasks"

try serve(8080, app => {
  app.get("/events", (request, reply) => {
    try reply.start({ type: "text/event-stream" })
    for (let i = 0; i < 10; i++) { try reply.write(`data: ${i}\n\n`); try sleep(1000) }
    return {}
  })
})
```

`start` sends all but the rest of the body, and `write` a piece. It waits while the client is too slow, and fails once it is gone. What the handler returns then ends the
answer, with its body as the last piece. If it fails instead, the connection breaks off, so nobody takes the answer for a complete one. For `HEAD`, `write` fails with the code
`"NO_BODY"`, which ends the answer as it should unless the handler catches it.

- Each connection has a [light task](#light-tasks), so a handler that waits, for example for another server, keeps nobody else waiting. The rules for tasks
  hold: handlers can read what is around them but not change it, unless it is in a [`Mutex`, an `Atomic` or a `Cache`](#shared-values).
- If a handler fails, the error is printed and the answer has the status 500. That also goes for a header with a line break, which would start another one, and for
  `content-length`, `connection` and the like, which the server writes itself. An error with the code `"BAD_REQUEST"` gives 400 and its message.
- `serve` goes on until the group of its task is cancelled. Then it waits for the handlers that are busy, sends of their answers what the clients take at once, and closes the
  connections. So a large answer to a slow client breaks off.
- A client has `patience` milliseconds for its next request, or for 64 KiB of a longer one, and as long to take as much of an answer. Then its connection is closed,
  so silent ones do not keep others out.

**One request after the other**, on one thread for all connections, is for programs that keep what they know in ordinary variables. Nobody else gets an answer meanwhile:

```ts
import { Response, Server } from "http"

let server = try new Server(8080)              // and the address, `"127.0.0.1"` if left out
let visits = 0
while (true) {
  server.answer(app => {
    app.get("/", () => { visits += 1; return Response.text(`Visit ${visits}`) })
  })
}
```

`server.port` says which port it is. `answer` waits for one request and answers it. There are no time limits
and no pieces, and a file is read as a whole.

Either way, connections stay open between requests, and the answers on one of them have the order of its requests. A server
raises the limit of open files as far as the system lets it. If there are too many nevertheless, new connections wait until others end. A client that asks before it sends a large body, with
`Expect: 100-continue` as `curl` does, is told at once to go on. The server refuses malformed requests, bodies that are too long and heads over 64 KiB. Bodies in
chunks arrive as one. There is no HTTPS, HTTP/2 or compression, and forms with files (`multipart/form-data`) are not taken apart: put another server in front for the first three.

### Requests to servers

`"http"` also asks other servers, with `https://` and `http://`:

```ts
import { get, post } from "http"

struct Release { tag_name: string }

function latest(name: string): Release throws {
  let answer = try get(`https://api.github.com/repos/${name}/releases/latest`)
  if (!answer.ok()) throw new Error(`the server says ${answer.status}`)
  return try answer.json()
}

function send(own report: string) throws {
  try post("https://example.org/reports", report, { headers: [["content-type", "application/json"]], patience: 5000 })
}
```

| | |
| --- | --- |
| `get(url, options)`, `post(url, body, options)`, `fetch(url, options)` | send a request and return when the head of the answer is there |
| `answer.status`, `answer.ok()` | a status such as 404 is no error; `ok()` is true from 200 to 299 |
| `answer.header(name)` | a header, or `null` |
| `answer.text()`, `answer.json()` | the whole body |
| `answer.read(mut text)` | adds the next piece of the body to `text` and returns how many bytes, or 0 at the end |
| `answer.url` | what answered, which is another address after a redirect |

The options are `method`, `headers`, `body`, and:

- **`patience`:** for how many milliseconds the server can be silent, 30,000 if left out: before it answers, and between two pieces of the body. Then
  the request fails with the code `TIMEOUT`. For a limit for all of it, give the group a [limit](#time-limits).
- **`redirects`:** how many of them are followed, 10 if left out. `authorization`, `cookie` and `host` do not go along to another server. With 0, the
  redirect itself is the answer.
- **`trust`:** the text of a PEM file with certificates to trust besides those of the system.

The certificate of a server is always checked, with what the system trusts, and there is no way to turn that off. If it is refused, the code is `CERTIFICATE`, and
`TLS` if there is no secure connection for another reason. Other codes are `ENOTFOUND` for an unknown name, `EINVAL` for a request that cannot be sent, `BAD_ANSWER`
for an answer that is not HTTP, `ECONNRESET` for one that ends early, and `REDIRECTS`.

Connections are kept for the next request to the same server, for 55 seconds, by all tasks together. If a server ended one just then, the request is sent again
on a new one, but not `POST` and `PATCH`, since nobody knows whether the server has seen it. A body stays with the server until it is read, so a large one read in
pieces needs little memory. There is no HTTP/2, no compression and no proxy, and a program with HTTPS can only be built on a computer like the one it is for.

## Tests

`amy test` runs every file that ends in `.test.amy` in the current folder and those inside it, `amy test <folder>` those in
another one, and `amy test <file>` one file, whatever its name is. Hidden files and folders, `target`, `node_modules` and
links to folders are skipped. Files are reported in the order of their paths, and tests run in the order in which they are written.

```ts
import { test, Test } from "test"
import { readFile } from "fs"

function isSorted(t: Test, numbers: i64[]) {
  for (let i = 1; i < numbers.length; i++) t.ok(numbers[i - 1] <= numbers[i])
}

for (const name of ["ann", "bo"]) {
  test(`${name} has no spaces`, t => { t.is(name.trim(), name) })
}

test("sorts", t => {
  let numbers = [3, 1, 2]
  numbers.sort((a, b) => a - b)
  isSorted(t, numbers)
})

test("needs the file", t => {
  const text = try readFile("missing.txt") catch "none"
  t.is(text, "none")
})
```

A test file is an ordinary program. `test` calls its function at once, so everything happens in the order in which it is
written, and a test can use the variables around it and change them. `t` cannot be kept for later.

| | |
| --- | --- |
| `t.is(actual, expected)` | checks that `actual == expected`; does not compile for types without `==`, such as `Map` |
| `t.ok(condition)` | checks that a `bool` is true |
| `t.within(budget, work, warmUps = 1)` | checks how much memory `work` asks for and how often it copies |

A failed check does not end its test, unlike in most languages: Amy cannot leave a function from inside another one. Of each test,
the first five are shown. A test also fails if an error leaves it and if it checks nothing. Two tests can have the same
name; both run and count.

`t.within` keeps a function from getting expensive again. A `Budget` has at most so many `allocations` and `copies`; what is
left out has no limit:

```ts
import { test } from "test"

function add(mut list: i64[], n: i64) {
  list.clear()
  list.push(n)
}

test("needs no memory once the list has room", t => {
  let list: i64[] = []
  t.within({ allocations: 0, copies: 0 }, () => add(mut list, 1))
})
```

`work` runs `warmUps` times without being counted and then once more. From then until it returns, everything counts that the
program does, in the functions that `work` calls and in all threads:

- An allocation is each request for memory, also for a single small value, and each time an array or text has to grow.
- A copy is one of more than 16 bytes. Moving a value is none.
- What the functions of C libraries do inside does not count.
- Starting a task needs memory too, and how much depends on what others gave back in time. So with threads, leave some room.

If it is too much, the test fails with the limit, the actual number, and the line that was the first one over it. Each limit is
a check. A budget inside of the work of another one is a panic. If an error leaves `work`, what it needed until then is checked
as well. Tests are not optimized, so `amy build` can need less, but not more. Only programs with a `t.within` count anything;
ordinary programs are the same as without it.

A panic, a crash or `quit` ends the program. The test that did it fails, even with status 0, the file is reported as
incomplete, and the next file runs. The same goes for an error between two tests. A file that does not compile or cannot be read
fails the run, and so does one without tests.

What tests print themselves is shown between the results. Up to 20 tests that pass are listed by name, more are only
counted. Results go to standard output, mistakes in a program to standard error. There are colors if standard output
is a terminal, `NO_COLOR` is not set or empty, and `TERM` is not `dumb`. In names and values, characters that would control
the terminal are written as `\u{1b}`. Of texts over 240 bytes, only the part around the first difference is shown.

| Status | |
| --- | --- |
| 0 | there are tests, and all passed |
| 1 | a test failed, or a file did not compile, did not run to its end or has no tests |
| 2 | there is nothing to test, or the command is wrong |

Tests are compiled without optimizing. `amy test --sanitize` also checks them for mistakes in `unsafe` code. One process
runs many files, one after another. Safe code cannot notice, but what C functions change for the whole process, such as
the current folder, stays changed.

If that takes a while, others help it, one process for each fast processor. They only run files that calculate and print. As soon as
a file can reach files, the network, other processes, the terminal, sound, a window, the time, threads or a C function that
the compiler does not know, also through what it imports, it runs after the others of that kind and never next to them. So tests
can share a port or a file, and nothing has to be marked. What is printed is the same either way. `amy test --one-by-one` never runs
two files at the same time.

On macOS, the system makes sure of that too: it ends such a helper before that does anything that others could notice. If a file
fails next to others and that may be the reason, it runs again alone at the end. On macOS that is so if its process was killed, on
Linux after any failure. If all its tests pass then, they count as passed, and the report says so.

Tests run every time, and nothing stays on the disk. Only with `--sanitize`, and for files that use a C library or something else that needs
`clang`, are there executables. They are kept as those of `amy run` are.

## Models

A model for `amy tla` is a program with one difference: its functions can use and change the `let` variables at the top level.
Those are its state, exported functions are what can happen and what has to hold. [docs/tla.md](docs/tla.md) has the rules.

## Programs for the web

`amy build --wasm app.amy` makes a folder for a web server: `app.wasm`, `app.js`, which connects it with the page, and `index.html`. `amy run --wasm app.amy` runs
it in Node. Programs do and print the same as elsewhere, with these differences:

- There is no `"audio"`, `"bench"`, `"fs"`, `"http"`, `"net"` and `"terminal"`, and there are no functions of C. An import of one is an error of the compiler.
- **Tasks and `parallelMap` use all processors if the server allows it.** A page only has threads if it came with the headers `Cross-Origin-Opener-Policy: same-origin` and
  `Cross-Origin-Embedder-Policy: require-corp`. Without them, tasks run one after the other, each when somebody waits for it, with the same results.
- **A task that waits keeps its thread.** If all threads are busy, one that waits for a task, a channel, a `Mutex` or the time runs another task meanwhile, and goes on after that
  one. So tasks that wait for each other in turns need a thread each, and `group.thread` does not make one more. If none can go on, the program ends with "all tasks wait for one another".
  With `sleep` from `"clock"`, the thread runs nothing else.
- `sleep` lets the page go on if the browser can put a program aside (Chrome 137, Firefox 153, Safari 27 and later). In older ones it keeps the page busy.
- Calls can be nested less deep: 6,000 to 15,000 times, as the browser decides how large the stack is.
- Panics and errors nobody caught say what happened, but not where.

**A window fills a `<canvas>`** of the page, which `index.html` makes as large as the page. Everything in it is drawn by the same code as elsewhere: sizes, colors, motion and
shortcuts are the same, and only the letters are those of the browser. Copying, input methods, touch and screen readers work: a text field that nobody sees takes what is
typed, and there is an element with a role and a name for each control. While nothing happens, nothing runs. These are different:

- A page has one window. A second one at the same time fails with `EBUSY`, `tray` fails with `ENOSYS`, and options about the frame of a window do nothing.
- `closeWindow()` ends the program and leaves the canvas empty. What comes after `window(...) { }` only runs in browsers that can put a program aside.
- Without threads, tasks that were started before the window opened go on when it is closed.
- Some shortcuts belong to the browser, such as those for a new tab, and never arrive.
- It needs WebGL 2. Without it, `window` fails with `ENODEV`, as it does in Node.

For a page of one's own, `app.js` exports `start(source, { canvas, args, write, threads })`, where `source` is `fetch("app.wasm")`. `threads` is how many there may be, by default as many as there are
processors. In Node, `AMY_WORKERS` says it, as for other programs.

In WebAssembly, addresses have 32 bits, so a program has 4 GB at most. `i64` and the size of a `Ptr<T>` in a struct are the same as elsewhere.

## Not implemented

These do not exist yet: sets, `finally`, tasks without a group, HTTP requests to others, regular expressions, a formatter and a package manager.

Classes with inheritance, prototypes, `any`, `undefined` and `eval` are not planned.
