# The library

[Everywhere](#everywhere) · [Arrays](#arrays) · [Text](#text) · [Maps](#maps) · [JSON](#json) · [`"fs"`](#fs) ·
[`"process"`](#process) · [`"programs"`](#programs) · [`"log"`](#log) · [`"math"`](#math) · [`"bits"`](#bits) · [`"clock"`](#clock) · [`"terminal"`](#terminal) ·
[`"audio"`](#audio) · [`"ui"`](ui.md) · [Other modules](#other-modules) · [Not there](#not-there)

This is all there is. A name in quotes is a module: `import { readFile } from "fs"`. What `throws` needs a `try`.

## Everywhere

| | |
| --- | --- |
| `print(value)` | one value and a line break, to standard output. Numbers, text, `bool`, `null`, arrays, maps, and structs that have `format` |
| `printError(value)` | the same to standard error |
| `parseInt(text, radix = 10)`, `parseFloat(text)` | `i64 \| null` and `f64 \| null`; `null` if there is anything else in the text, also spaces or `0x` |
| `parseUnsigned(text, radix = 10)` | `u64 \| null`: for all numbers of a `u64`, without a `-` |
| `value.toString()` | what `print` would write. `n.toString(16)` for a whole number in base 2 to 36, with small letters |
| `x.toFixed(digits = 0)` | an `f64` with this many digits after the point, rounded as in JavaScript; `(n as f64).toFixed(1)` for a whole number |
| `panic(message)` | ends the program with status 101 |
| `new Error(message, code = "")` | has `.message` and `.code` |

Floats print with the fewest digits that say the same number, and without `.0`: `print(5.0)` is `5`.
Very large and small ones look as in JavaScript: `1e+21`, `1e-7`. `parseFloat` reads them all.

## Arrays

`T[]`. `xs[i]` and `xs[i] = x` stop the program if there is no item `i`; assigning never adds an item.

| | |
| --- | --- |
| `xs.length` | cannot be assigned |
| `xs.push(x)`, `xs.pop(): T \| null` | at the end |
| `xs.insert(i, x)`, `xs.remove(i): T` | anywhere; all items after it move, and it stops the program if there is no such place. There is no `shift`: count up the index of the first item instead, or `xs.remove(0)` if there are few. No `unshift` and `splice` either |
| `xs.truncate(n)` | drops all but the first `n`, and keeps the memory |
| `xs.at(i): T \| null` | borrows; `-1` is the last one |
| `xs.slice(from, to)`, `xs.slice(from)` | borrows a part, both numbers from 0 to `length`; copy it with `.map(x => x)` |
| `xs.indexOf(x, from = 0): i64 \| null`, `xs.lastIndexOf(x)`, `xs.includes(x)` | for types that have `==` |
| `xs.find(test)`, `xs.findIndex(test)` | the item, borrowed, or `null`; its index or `null` |
| `xs.some(test)`, `xs.every(test)` | |
| `xs.map((x, i) => ...)`, `xs.forEach((x, i) => ...)` | |
| `xs.filter((x, i) => ...)` | copies, so only for text and types without memory of their own |
| `xs.keep((x, i) => ...)` | the same in place, for all types: drops the others, returns nothing |
| `xs.concat(others): T[]` | a new array with copies of both, as with `filter` |
| `xs.reverse()` | in place, returns nothing |
| `xs.reduce((sum, x, i) => ..., start)` | `start` is needed |
| `xs.sort((a, b) => ...)` | in place and stable, returns nothing; the result is a number below 0 if `a` comes first. `string[]` can do without a function. For `u8[]` and other unsigned items write `a as i64 - b as i64` |
| `xs.join(separator = ",")` | |
| `xs.swap(i, j)`, `xs.fill(x)`, `xs.clear()`, `xs.reserve(more)` | `clear` keeps the memory; `fill` only changes items that exist |
| `Array.withRoom(n)` | empty, with memory for `n` items: `const xs: i64[] = Array.withRoom(1000)` |
| `xs.parallelMap(f)` | `map` on all processors, see [concurrency.md](concurrency.md) |

`n` zeros: `const xs: i64[] = []`, then a loop with `push`. If `n` is known when compiling: `let xs: i64[64]`, without memory of its own.

## Text

Positions and lengths are bytes. What borrows costs nothing; a text that you store or return is copied when needed.

| | |
| --- | --- |
| `s.length`, `s[i]: u8`, `s.bytes()` | `bytes()` borrows them as `u8[]` |
| `s.slice(from, to)`, `s.slice(from)` | borrows; `0 <= from <= to <= length`, otherwise the program stops |
| `s.characters()` | for a loop or a [chain](language.md#newer-parts): each character as a borrowed text. A flag or a letter with an accent can be several. Bad bytes give U+FFFD |
| `s.indexOf(part, from = 0): i64 \| null`, `s.lastIndexOf(part)`, `s.includes(part)`, `s.startsWith(part)`, `s.endsWith(part)` | |
| `s.trim()`, `s.trimStart()`, `s.trimEnd()` | borrow; without spaces, tabs and line ends, also `\r` |
| `s.split(separator): string[]` | the separator cannot be empty; `"".split(",")` has one empty text. `for (const part of s.split(x))`, `s.split(x)[i]` and `s.split(x).length` make no array and copy nothing |
| `s.replace(part, other)`, `s.replaceAll(part, other)`, `s.repeat(n)`, `s.clone()` | new text; `replace` changes the first one. `$&` means nothing special |
| `s.padStart(length, fill = " ")`, `s.padEnd(length, fill = " ")` | new text with at least so many bytes, so `é` counts as two |
| `s.toUpperCase()`, `s.toLowerCase()` | new text; only a to z change |
| `s += other`, `s.push(other)`, `s.clear()` | change a `let` |

## Maps

`new Map<K, V>()`, or `new Map()` where the type is known. Keys are text, whole numbers, `bool`, enums, or structs, arrays and tuples
of these, such as `Map<[i64, i64], string>`; no floats. They keep their order. A field cannot have a map as its default.

| | |
| --- | --- |
| `m.size`, `m.has(k)`, `m.clear()` | |
| `m.get(k): V \| null` | borrows; what is in it can be changed there |
| `m.getOrInsert(k, v)` | borrows the value, and adds `v` first if there is none |
| `m.set(k, v)`, `m.delete(k): bool` | |
| `for (const [k, v] of m)`, `m.forEach((v, k) => ...)` | the map cannot change meanwhile. There is no `keys`, `values` or `entries` |

Counting: `m.getOrInsert(k, 0) += 1`. Adding to a text: `m.getOrInsert(k, "") += part`. Grouping: `m.getOrInsert(k, []).push(x)` for a `Map<string, i64[]>`.

## JSON

```ts
struct User { name: string, age: i64 | null, tags: string[] }

const user: User = try JSON.parse(`{ "name": "Ann", "tags": ["a"], "more": 1 }`)
const numbers = try JSON.parse<i64[]>("[1, 2]")
print(JSON.stringify(user))      // {"name":"Ann","age":null,"tags":["a"]}
print(numbers.length)
```

- The type says what the text has to look like: structs, arrays, `Map<string, T>`, `T | null`, text, numbers, `bool`.
- A missing field is `null` if its type allows that. Otherwise it is an error, **even if the struct has a default for it**:
  declare such a field as `T | null`, and use `??` when you read it.
- The text is read where it is, so only the value needs memory: a text of 100 MB with one number in it needs 104 MB, not 204.
  Fields that the struct does not have cost nothing but the time to read over them, so leave out what you do not need.
- Unknown fields are skipped. Comments and a comma at the end are allowed. The error code is `BAD_JSON`, and the message
  has the line and column.
- Enums can be written, as numbers, but not read. A `type` with several members can do neither: use a struct with fields
  that can be `null`.

## `"fs"`

| | |
| --- | --- |
| `embedText(path): string`, `embedBytes(path): u8[]` | a file that becomes a part of the program while compiling: `const page = embedText("./page.html")`. The path is written out, begins with `./` or `../`, and stays inside of the project (the folder with `.git`). Bytes are borrowed: `.clone()` to keep or change them |
| `readFile(path): string throws`, `writeFile(path, text) throws` | whole files; `writeFile` replaces what was there, and a crash in the middle leaves half a file |
| `replaceFile(path, text) throws` | for data that matters: the file, which has to exist, has all of the old content or all of the new one, also after a crash. Its rights and links to it stay. Waits for the disk, so it takes some milliseconds |
| `appendFile(path, text) throws` | adds to the end of a file, or creates it. If the program stops in the middle, a part of the text is there: end each line with `\n`, and leave out a last one without it |
| `copyFile(from, to) throws` | the same as reading and writing the whole file, without having it in memory. On the disk of a Mac, a new copy of a large file shares the content and takes no time or room |
| `exists(path): bool`, `remove(path) throws` | |
| `fileInfo(path): FileInfo \| null` | `info.size` in bytes and `info.modified`, nanoseconds since 1970, without opening the file; `null` if there is none. `info.changed` is a date that no program can set: a cache of what is in files compares all three, since npm gives all files the same `modified` |
| `fileKind(path): FileKind \| null`, `readLink(path): string \| null` | whether there is a `File`, a `Folder` or a `Link`, without following it: the cheapest question about a path. `readLink` says where one leads |
| `watchFiles(): FileWatcher throws` | `watcher.add(path): i64` for a file and `addFolder(path)` for a folder give a number, or -1 if the system refuses or, on macOS, too few files would be left to open (from about 60,000 on): look at those yourself now and then; `const signal = watcher.signal()` gives a `ChangeSignal`, then `signal.wait(ms, mut changed: i64[]): bool` waits for a change and puts those numbers into `changed`; `add` again after a change |
| `readFolder(path): FolderEntry[] throws` | `entry.name` without the folder, `entry.isFolder`; sort them yourself |

| `openFile(path): File throws`, `file.read(mut text): i64 throws` | for large files: adds up to 64 KiB to `text`, returns how many bytes, 0 at the end; `text.clear()` in between |
| `readInput(): string throws` | all of standard input |
| `writeOutput(text) throws` | to standard output as it is, without a line break; fails at once if that does not work |

Error codes are those of C, such as `ENOENT` and `EACCES`.

## `"process"`

`args(): string[]`, without the name of the program. `quit(status)` ends it at once, after `atEnd` and after what was
printed is written. `env("HOME"): string | null`, `currentFolder(): string throws`.

## `"programs"`

| | |
| --- | --- |
| `run(name, words, input, options): Output throws` | runs a program to its end; `output`, `errors`, and `code`, which is not 0 if the program complains: look at it, since that is no error. Never a shell: `run("git", ["log", "-n", "1"])` |
| `start(name, words, options): Program throws` | one that goes on: `const { input, output, errors } = try program.takePipes()`, its `Pipes`, are sockets with `read` and `write`, `wait()` returns its code, `stop()` sends SIGTERM. Dropping it kills it |
| `ProgramOptions` | `{ folder: "/x", env: ["LANG=C"], onlyEnv: true, shared: true, group: true }`: `shared` uses the terminal of this program, `group` also ends what it started itself |

Read `output` and `errors` in two tasks, or the program can get stuck when one of them is full. `run` does.

## `"log"`

| | |
| --- | --- |
| `info(value)`, `warn(value)`, `error(value)` | a line on standard error; they change neither the flow nor the status |
| `debug(value)` | only if `AMY_DEBUG=1` is set; shows any value, also structs |
| `inspect(value): string` | any value as text: `P { x: 1, tags: ["a"] }`; use it to look at structs, arrays and enums |

## `"math"`

All for `f64`: `PI`, `E`, `sqrt`, `cbrt`, `pow(x, y)`, `hypot(x, y)`, `exp`, `log` (natural), `log2`, `log10`, `sin`, `cos`, `tan`, `asin`, `acos`,
`atan`, `atan2(y, x)`, `floor`, `ceil`, `round` (`round(-2.5)` is -3), `trunc`, `abs`, `min(a, b)`, `max(a, b)`, `isNaN(x)`.

`fma(x, y, z)` is `x * y + z`, rounded once.

Whole numbers have methods instead: `n.abs()`, `a.min(b)`, `a.max(b)`. To get one: `floor(x) as i64`. They wrap around: `a.checkedAdd(b)`, `checkedSub` and
`checkedMul` return `null` instead, `saturatingAdd`, `saturatingSub` and `saturatingMul` the largest or smallest number. Bits: `countOnes()`,
`rotateLeft(places)`, `rotateRight(places)`, `leadingZeros()`, and `trailingZeros()`, the position of the lowest bit that is 1. For 0, both are the width of the type.
`n.bits(from, count)` is the number in these bits, from the lowest on and with a sign if the type has one, and `n.withBits(from, count, value)` puts
one in, or stops if it does not fit. A header of 3 and 5 bits is a struct with a `u8` and methods that use them: as fast as masks by hand and as
Zig's `packed struct`. Reading a field of a few bits takes 2 to 3 times as long as one of its own, so do it for formats, or for millions of records.
To visit only the bits that are 1: `while (mask != 0) { use(mask.trailingZeros()); mask &= mask - 1 }`.

## `"bits"`

`new Bits<u64[]>(limit)` is a set of whole numbers from 0 up to `limit`, with a bit for each; `new Bits<u64[4]>(256)` is the same in place, without
memory of its own. `add(n)`, `delete(n)`, `has(n)`, `count()`, `clear()`, `values()` (a generator, smallest first), and in place `unionWith(other)`,
`intersectWith(other)`, `differenceWith(other)`. For a million flags, against a `bool[]`: an eighth of the memory, counting and combining about 100 times as fast, going
through the set ones 24 times if one of 1,000 is, but slower if half of them are. For up to 64, a `u64` is enough.

## `"clock"`

`now()` is nanoseconds since some moment, for measuring: `(now() - start) / 1000000` are milliseconds. `sleep(ms)` and
`sleepUntil(time)` wait. In light tasks they let others go on, but a cancelled group does not end them: `sleep` from `"tasks"` does.

## `"terminal"`

For programs that draw their screen. The terminal is given back however the program ends.

```ts
import { Key, Terminal } from "terminal"

let terminal = try Terminal.open()             // fails with ENOTTY if input or output is not a terminal
let x = 0
while (true) {
  const press = terminal.readKey(16)           // waits up to 16 ms; 0 does not wait, -1 waits for ever
  if (press != null) {
    if (press.key == Key.Escape || press.key == Key.Closed || press.text == "q") break
    if (press.key == Key.Right) x += 1
  }
  terminal.clear()
  terminal.moveTo(x, 0)                        // column, row; from 0
  terminal.write("@")
  terminal.flush()                             // nothing shows before this
}
```

`press.key` is one of `Text`, `Up`, `Down`, `Left`, `Right`, `Enter`, `Tab`, `Backspace`, `Escape`, `Interrupt` (Ctrl-C, which
does not end the program), `Closed`, `Unknown`; with `Text`, `press.text` is the character. A `Press` is what `readKey`
returns. `terminal.size()` is a `Size` with `columns` and `rows`. `showCursor(visible)`, `close()`. `isTerminal()` says whether `open` can work.

## `"audio"`

```ts
import { Audio, RATE } from "audio"
import { PI, sin } from "math"

const beep: f32[] = []
for (let i = 0; i < RATE / 10; i++) beep.push(sin(i as f64 / RATE as f64 * 440.0 * 2.0 * PI) as f32)
let audio = try Audio.open() catch Audio.offline()       // `offline` where there is no device
const sound = try audio.add(beep)                        // takes the array; also (samples, channels, rate)
const voice = audio.play(sound, 0.5, -1.0)               // volume, pan from -1 to 1, and `true` to repeat
if (voice != null) audio.stop(voice)
```

Only 48,000 frames a second, 1 or 2 channels, samples from -1 to 1. `play` returns at once, so the program has to go on
for as long as the sound should last. `Sound` and `Voice` are what `add` and `play` return. `audio.mix(mut block)` fills an
`f32[]` when offline; `mixed()` and `late()` count frames and gaps; `close()`.

## Other modules

- `"ui"`: windows with text, buttons and inputs, see [ui.md](ui.md).
- `"test"`: `test(name, t => { t.is(actual, expected); t.ok(condition) })`, `t.within(budget, work)` with a `Budget`, see [tools.md](tools.md#tests).
- `"tasks"`: `Group`, `sleep`, `checkCancelled`, `restart`; `"shared"`: `Mutex`, `Atomic`, `Cache`; `"channels"`: `Channel`, `Sender`; `"net"`: `listen`, `connectTo`, `Listener`,
  `Socket`, `watched`; `"http"`: `serve`, `App`, `Server`, `Request`, `Response`, `Reply`, `files`, `cookie`, and `get`, `post`, `fetch`, `Answer`, `FetchOptions` for asking other servers: see [concurrency.md](concurrency.md).
- `"bench"`: `compare("a", n => ..., "b", n => ...)` for `amy bench`, see [tools.md](tools.md#commands).
- `"cleanup"`: `atEnd(data, action)` returns a `Cleanup` with `run()` and `disarm()`, see [language.md](language.md#panics).
- `"system"`: `systemError("cannot open", path)` makes an `Error` right after a C function has failed, and `errorFor(number, "cannot open", path)` if the function returned the number of the reason; see [unsafe.md](unsafe.md).

## Not there

Copy what you need:

```ts
import { systemError } from "system"

extern function rename(from: Ptr<u8>, to: Ptr<u8>): i32
extern function getenv(name: Ptr<u8>): Ptr<u8>
extern function strlen(text: Ptr<u8>): i64
extern function time(at: Ptr<i64>): i64
extern function getentropy(to: Ptr<u8>, size: i64): i32

/// An environment variable.
function environment(name: string): string | null {
  const key = `${name}\0`                              // text for C ends with \0 and needs a variable
  const bytes = key.bytes()
  unsafe {
    const value = getenv(__address(bytes[0]))
    return value == null ? null : __text(value, strlen(value)).clone()
  }
}

/// Gives a file another name, and replaces a file that has it already.
function renameFile(from: string, to: string) throws {
  const a = `${from}\0`
  const b = `${to}\0`
  const old = a.bytes()
  const next = b.bytes()
  unsafe { if (rename(__address(old[0]), __address(next[0])) != 0) throw systemError("cannot rename", from) }
}

/// Seconds since 1970.
function unixTime(): i64 { unsafe { return time(null) } }

/// Random numbers from one start: `let random: Random = { state: seed() }`, then `random.below(6)`.
struct Random {
  state: u64
  mut next(): u64 {
    this.state += 0x9e3779b97f4a7c15
    let z = this.state
    z = (z ^ (z >> 30)) * 0xbf58476d1ce4e5b9
    z = (z ^ (z >> 27)) * 0x94d049bb133111eb
    return z ^ (z >> 31)
  }
  mut below(limit: i64): i64 { return (this.next() % limit as u64) as i64 }
}
function seed(): u64 {
  let n: u64 = 0
  unsafe { getentropy(__address(n) as Ptr<u8>, 8) }
  return n
}

let random: Random = { state: seed() }
print(random.below(6) < 6 && unixTime() > 1700000000 && environment("NO_SUCH_NAME") == null)     // true
```

- A set is a `Map<string, bool>`. A queue is an array and an index of its first item.
- Regular expressions: go through the bytes with an index, or use `indexOf` and `split`.
- Dates, sockets by name, TLS: call C, see [unsafe.md](unsafe.md), or do that part outside of Amy.
