# The command `amy`

[Commands](#commands) · [Tests](#tests) · [Every state](#every-state) · [Profiler](#profiler) · [What costs time and memory](#what-costs-time-and-memory) ·
[Sanitizers](#sanitizers) · [Mac apps](#mac-apps) · [Settings](#settings) · [Editors](#editors) · [Install](#install)

## Commands

| | |
| --- | --- |
| `amy -e 'print(2 + 3)' [args]` | runs a line of code; the best way to try something. Imports of files start in the current folder |
| `amy run file.amy [args]` | compiles if anything changed, and runs. All that comes after the file goes to `args()`. It compiles a large program in parts, after an edit only those that changed, which can cost it a few percent of its speed, so compare speed with `amy build` |
| `amy watch file.amy [args]` | runs again after each change; does not end by itself, so start it in the background |
| `amy test [file or folder]` | runs `*.test.amy` |
| `amy build file.amy -o out` | an optimized executable that needs nothing else; without `-o`, it is named like the file |
| `amy build --quick file.amy` | the same, on several processors. A large program is there two to four times sooner, but can be a few percent slower: for trying things out, not for releases or for measuring speed |
| `amy build --target=linux-x64 file.amy` | the program for another computer: `linux-arm64`, `linux-x64`, `macos-arm64`, `macos-x64`. A Mac makes all four; for Linux it needs `zig` as linker, and the program then runs from glibc 2.30 on. Linux makes both for Linux, the other processor needs the package `gcc-aarch64-linux-gnu`. C libraries for it are taken from the folders in `LIBRARY_PATH`. `--cpu` goes with it. Libraries, apps and `--recorded` are only for this computer |
| `amy build --wasm app.amy -o site` | a folder for any web server: `app.wasm`, `app.js`, `index.html`. `amy run --wasm app.amy` runs it in Node. Needs `wasm-ld` (`brew install lld`; Zig and Rust have it too). Windows of `"ui"` fill the page, with WebGL 2. No `"fs"`, `"net"`, `"http"`, `"terminal"`, `"audio"`, `"bench"` and no functions of C; tasks use all processors only if the server sends `Cross-Origin-Opener-Policy: same-origin` and `Cross-Origin-Embedder-Policy: require-corp`, and run one after the other if not; one that waits keeps its thread, so tasks that wait for each other in turns can end with "all tasks wait for one another"; 6,000 nested calls at least; no places in panics. See "Programs for the web" in SPEC.md |
| `amy build --cpu=native file.amy` | the same, with all that this processor can do. It does not run on older ones; `--cpu=x86-64-v3` is for those since about 2013 |
| `amy build --library file.amy` | a library for C, see [unsafe.md](unsafe.md#libraries-for-c) |
| `amy build --app file.amy` | a Mac app, and with `--dmg` a disk image with it, see [below](#mac-apps) |
| `amy record app.amy [args]` | runs and keeps what happens often; `--more` adds a run. Then `amy build --recorded app.amy -o out` needs up to a quarter fewer cycles, or a tenth more: measure. After any change of the program, record again |
| `amy profile ...` | what takes time and memory, as JSON |
| `amy bench app.amy` | which of two functions is faster, from a cycle on: `compare("a", n => ..., "b", n => ...)` of `"bench"` |
| `amy tla model.tla.amy` | checks what a model claims in every state it can reach, see [below](#every-state) |
| `amy ir file.amy` | LLVM IR, thousands of lines. Its status says whether the program compiles, without running it: `amy ir file.amy > /dev/null` |
| `amy lsp` | a language server on standard input and output |

There is no `amy help`, `amy fmt`, `amy check` or `amy --version`; `amy` alone prints how it is used.

Status of `run`: that of the program; 1 if it does not compile or an error was not handled, 101 after a panic, 2 if the command is
wrong. Output that is not a terminal is written in blocks of 64 KiB, when the program waits, and at its end.

## Tests

```ts
import { test, Test } from "test"

function add(a: i64, b: i64): i64 { return a + b }
function parse(text: string): i64 throws {
  const n = parseInt(text)
  if (n == null) throw new Error(`${text} is no number`, "BAD")
  return n
}

test("adds", t => {
  t.is(add(2, 3), 5)                                   // actual, expected
  t.ok(add(-4, 1) < 0)
})

test("compares arrays and structs as text", t => {
  t.is([1, 2].map(x => x * 2).join(), "2,4")           // `is` needs types that have `==`
  t.is(JSON.stringify(["a"]), `["a"]`)
})

test("fails as it should", t => {
  try { parse("x"); t.ok(false) } catch (e) { t.is(e.code, "BAD") }
})

function isSmall(t: Test, n: i64) { t.ok(n < 10) }     // a check of your own
for (const n of [1, 2]) test(`${n} is small`, t => isSmall(t, n))
```

- `t.within({ allocations: 0, copies: 0 }, () => work())` fails if `work` needs more, and says which line did. It runs once
  before to warm up (`warmUps = 1`). A limit that is left out is none. Called functions and all threads count, copies only over
  16 bytes. Tasks need some memory themselves, so leave room with threads. Budgets cannot be nested.
- There is only `test`, `t.is`, `t.ok` and `t.within`: no `describe`, `expect`, hooks or snapshots.
- A test file is an ordinary program that runs from top to bottom. A failed check does not end its test. A test fails too
  if an error leaves it, so `t.is(try parse("5"), 5)` needs no `catch`, or if it checks nothing. A panic ends the whole file, so it cannot be tested for.
- `name.test.amy` imports what `name.amy` exports. That file cannot have statements at the top level.
- Status: 0 all passed, 1 something failed, 2 there were no tests.
- Files that only calculate and print run next to each other. All others (files, network, processes, time, threads, C) run one after
  another, so they can share a port or a path. Nothing has to be marked. `amy test --one-by-one` runs all of them one after another.
- `amy test file.amy` runs one file. A single test cannot be chosen by name.

## Every state

`amy tla` finds what tests miss: orders of calls that nobody thought of, lost updates, deadlocks, panics. A model is Amy that imports the
real functions. In `stock.amy`:

```ts
export function ship(mut stock: i64) { stock -= 1 }
```

In `stock.tla.amy`:

```ts
import { ship } from "./stock"

const amount = [1, 2]                                  // what the parameter `amount` can be
let stock: i64 = 3                                     // state: every `let` at the top level, with its type

export function send(amount: i64) {                    // changes the state: an action, which is one step
  if (stock < amount) return                           // a call that changes nothing did not happen
  for (let i = 0; i < amount; i++) ship(mut stock)
}

export function enough(): bool { return stock >= 0 }   // a `bool` without parameters: has to be true in every state
export function done(): bool { return stock == 0 }     // where it may end; anywhere else, it is a deadlock
```

- Status 0: holds in every state. 1: the output has the calls that lead to each violation. **2: nobody knows, which is not a pass.**
- No text, floats, `Map`, `T[4]`, functions as values, `throw`, C or printing in a model. The message says where.
- What another thread or server can come between has to be two actions, with what each of them remembers in the state.
- `amy tla install` gets TLC once; it needs Java. `amy tla replay model.tla.amy 'send(1)'` runs calls with the compiled functions.

It only reads. Show the user every violation with all of its steps, and ask before you change code. Never change the model, its lists
of values or its properties to make it pass. Say within which values something holds, and what was not checked.

## Profiler

Made for agents: every command prints one line of JSON. **Do not guess what is slow.**

```sh
cp app.amy old.amy                                     # keep the version before
amy profile run app.amy -- arg1                        # which lines take the time: `findings`, the largest first
amy profile show latest --focus F1                     # callers and possible causes of the first; runs nothing
amy profile run --collect memory app.amy -- arg1       # allocations, copies, what was held at the peak
amy profile run --collect waste app.amy -- arg1        # which of it nobody needed, by line, and what a fix saves
amy profile run --collect path app.amy -- arg1         # with threads or tasks: what the end of the program waited for
amy profile without checks,frees,copies app.amy -- a   # how much could be gained at most, before you change anything
amy profile check old.amy app.amy -- arg1              # after a change: same output? faster? less work?
```

1. `run`, then `show` the first finding. `requested_by` is the line, `operation` what it was for.
2. Change one thing.
3. `check`. Only that says whether it helped, since it runs ordinary builds in turns. `verdict` is `improved`, `regressed` or
   unclear; status 30 is worse, and 31 means that the output differs.
   `amy profile compare` has the reason in `cause`: more work and in which function, the kernel, waiting, or `layout`, which
   means that code only moved. `--runs 0` says what changed in the machine code, `--before AMY` compares two compilers.
4. Try the input that your change could make slower: empty, very short, one item, nothing that passes a test. Undo what did not help.
5. Again from 1, until nothing stands out. Report the numbers before and after: `elapsed_ms`, `peak_resident_bytes`.

Compare `allocations`, `allocated_bytes`, `copied_bytes` and `peak_live_bytes` between two runs with `--collect memory`:
`amy profile diff app-1 app-2`. Times and `peak_resident_bytes` mean nothing there, only in `check`.

For CI, `amy profile export latest base.json` saves a run, and `amy profile diff base.json latest` compares with it: status 30 if
it needs more, 31 if arguments, input, output, settings or computer differ. With `--collect memory` and one thread, one more is
too many.

How to read the answers:

- `waste`: `enough` says what would have done, `borrow` or `move`, and `why` what made the compiler copy. That is what happened in
  this run, so look whether it always is. `untouched` is no waste. The finding `nothing` means: stop looking for memory here.
- `path`: `path_ms` of all lines adds up to `elapsed_ms`. In `path_work_ms` it worked, in `path_outside_ms` it waited for the clock, a
  file or a connection, in `path_ready_ms` it could go on but had no thread. Making something faster that is `beside` gains nothing.
- `without`: `found` is the most that a cost can be, not what you will win. `unclear` and `nothing`: leave that cost alone.
- `check` and `compare`: `inconclusive` or `busy-computer` is no result. Wait until the computer is quiet, and never run two at once.

The line is known, but not why it is slow? Go by what you see:

| What you see | `--collect` | Says | What helps |
| --- | --- | --- | --- |
| the line calculates | `counters` | how the processor spends its cycles: `useful`, `discarded`, `processing`, `delivery` | the rows below |
| `discarded` is large | `branches` | which line it guesses wrong | calculate instead of `if`, or first collect the indexes of what matters |
| `processing` is large | `misses` | which line waits for memory | smaller items (`u16` instead of `i64`), going through them in order |
| `peak_live_bytes` or `copies` are large | `waste` | which copies could be a borrow or a move, and why the compiler made them; which arrays have more than twice the room they use | `ref`, `own`, `Array.withRoom(n)`, no array for one item |
| it has threads or tasks, and `parallelism` is low | `path` | what the end waited for, by line: `path_ms`; `beside` is what nobody waited for | make that line faster or divide it; more threads if `path_ready_ms` is large |
| memory rises as long as it runs | `waste` | the container that only gets more entries, and the bytes for each: `only-grows` | a limit, or `delete` what is over |
| `useful` is large | `counts` | how often each loop runs | only less work |
| `cthread_yield` or `pthread_mutex_lock` is high up in `--focus functions --sort self_ms` | `time` | threads stand in line for one lock; the stack of that finding says which | ask before you lock, or give each thread its own |
| `system_cpu_ms` is large | `kernel` | what the system does inside of a call such as `open` | only fewer calls |

`amy profile help this_system` lists under `collect` what this version on this computer can do. `counters`, `branches`,
`misses` and `kernel` need Xcode on a Mac, and on Linux the right to use `perf_event_open`. Run one profile at a time, and on a
real computer: containers and virtual machines often have no such counters.

| Also | |
| --- | --- |
| `amy profile run --collect counts app.amy` | exact numbers of calls and rounds, for programs that run less than 30 ms |
| `amy profile grow app.amy -- small.txt -- large.txt` | loops that grow faster than the input |
| `amy profile run --repeat 20 app.amy` | why only some runs are slow |
| `amy profile build app.amy` | why compiling takes long, or the executable is large |
| `amy profile show latest --focus between`, after `build` | where `xs.map(f).filter(g)` still makes an array in between, and why |
| `amy profile show latest --focus lines`, `functions`, `waits`, `threads` | tables of the last run |
| `amy profile help`, `amy profile help copied_bytes` | what a word, a number or a status means |

`check`, `compare`, `without`, `grow` and `--repeat` run the program many times: not for programs that change something outside. A server does not
end by itself: `--timeout 10`.

## What costs time and memory

| Looks harmless | Instead |
| --- | --- |
| `out = part + out` in a loop: copies all of it each time | `out += part`, or `print` each part; output is collected anyway |
| `const old = m.get(k) ?? ""` and then `m.set(k, old + x)`: the same, and two lookups | `m.getOrInsert(k, "") += x`, or `m.set(k, (m.get(k) ?? "") + x)` in one line |
| `xs.values().reduce((out, x) => out + x, "")`, and `out = add(out, x)` if `add` only borrows `out`: the same | `xs.reduce(...)` of the array itself; `function add(own out: string, x: string): string { return out + x }` |
| `xs.find`, `xs.includes`, `xs.indexOf` inside a loop | a `Map` with an index |
| a loop of your own that leaves at the first number that fits, as in `if (x == 5) return i` | `indexOf`, `includes` and `==` look at 8 to 16 numbers at once: 3 times faster for `i64`, 15 for `u8` |
| a `Map` or a table of your own for fixed words, such as keywords | `switch (word) { case "if": ... }` looks at the length first: 52 words take 4 ns, and nothing is allocated |
| `const lines = text.split("\n")` of a large file: a copy of every line | `for (const line of text.split("\n"))`, which copies nothing |
| a large text made of another large one, as in `` `<${big}>` `` or `push(x.repeat(n))`: both exist at once, 202 MB for a text of 100 MB | `push` small parts to one text: 104 MB |
| a text that is stored in a struct or an array and used again afterwards, or that something else keeps: a copy (`implicit-copy`) | keep a number or an index; texts up to 23 bytes need no memory of their own, and the last use of a text, also as `out.push(person.name)`, moves it |
| a function that returns a text it was given, as in `source(): string { return this.text }`: a copy at each call, if it has a `mut` parameter, can fail or returns `string \| null`, or if what the text is in changes while the result is in use | `source(): ref string`. Others lend the text by themselves to callers that only look at it |
| `(Ping \| User)[]`: each item is as large as the largest member, 191 MB for a million `Ping` of 8 bytes | an array for each type |
| a list of more than 1 KB of constants inside of a function: made at each call | a `const` outside of functions, which is data in the program |
| `const text = this.text`, then a call that changes `this.text`: a copy (`implicit-copy`). A call that only does `this.at += 1` needs none | read what you need before that call |
| `rest = rest.slice(at, rest.length)` in a loop: a copy each time if `rest` is a field, or is also extended, passed as `mut` or used in an arrow function | a `let` that is only read otherwise copies nothing; or an index |
| all items in an array only to go over them once | handle each item where it is made |
| `push` of a known number of items: the array moves as it grows | `Array.withRoom(n)` |
| a text or array that grew by `push` and is kept for long: up to half of its room is empty | keep `text.clone()`, which takes only what it needs. In AmyBuild, 6,000 such texts held 8.6 MB for nothing. Not worth it for what is soon gone |
| `writeFile(path, text)` of everything after each small change, or `readFile` and `writeFile` to add a line: 6 ms for 16 MB | `appendFile(path, line)`: 0.03 ms at any size. Read the lines again at the start, and write everything now and then, as `apps/kanban` does |
| many files are opened on macOS: 10 to 14 µs each against 1 µs for `fileInfo`, and more threads do not help, they only burn time (`IORWLock` in `--collect kernel`) | open fewer: compare `size`, `modified` and `changed` of `fileInfo` with those of the last run, and keep the texts in one file. AmyBuild: 72 to 30 ms for 6,300 files. Fewer readers, as in Bun, gained nothing |
| files or folders are made, renamed or deleted while others are opened, or right before: opening takes twice as long for the next 100 ms | write at the end, all at once. In a benchmark, delete nothing between two runs |
| `i64` in millions of items | `u8`, `u16`, `u32`; Amy orders the fields itself |
| `i64 \| null` or `f64 \| null` in millions of items: 16 bytes each | a number that does not occur, such as -1. Texts, arrays, `bool`, enums, functions and structs with one of these need no more room for `null` |
| a loop that reads one field of millions of large structs: 1.02 ns an item with 64 bytes each | an array for that field alone: 0.10 ns. Not for structs up to 12 bytes, whole items or items in any order: that was as fast or slower |
| a new text or array in each round | one before the loop, and `clear()` |
| `xs.map(f)` with `f` from a field or an array | an arrow function written there is built into the loop |
| one processor for work on many items | `parallelMap` |
| counting from the start for each item: the line of a byte, the byte of a line | keep the last place and its number, and go on from there |
| looking for one of two bytes with two `indexOf`, if one of them never comes: each search reads up to the end | search in parts of 1 KB |
| a cache with a key that contains a place, a size or a time: each step adds an entry | leave out of the key what the result does not depend on, and tie the limit to how much is in use |

## Sanitizers

`amy run --sanitize file.amy` and `amy test --sanitize` stop at invalid memory accesses and report leaks. Needed after each
change in `unsafe`; in safe code, all it can find is recursion that is too deep. `--sanitize=thread` finds races in `unsafe`. The flag comes right after
the command.

## Mac apps

```sh
amy build --app counter.amy                            # Counter.app, next to the program or where `-o` says
amy build --dmg counter.amy                            # Counter.dmg: the app, and a link to drop it on
amy build --dmg --sign="Developer ID Application" --notarize=mine counter.amy     # for others, see below
```

Nothing has to be said first. `counter.app.json` next to `counter.amy` can say more. It is what always stays the same, so it belongs
into git. All of it can be left out:

```json
{
  "name": "Counter",
  "id": "com.example.counter",
  "version": "1.0.2",
  "icon": "icon.png",
  "menuBarOnly": true,
  "opens": ["csv", "txt"],
  "resources": ["sounds", "data/words.txt"],
  "macOS": "14.0",
  "plist": { "NSMicrophoneUsageDescription": "To record what you say" }
}
```

| | Without it |
| --- | --- |
| `name` | that of the file: `hello-server.amy` is `Hello Server` |
| `id` under which macOS keeps what someone allowed the app. Never change it later | `local.counter`; needed with `--sign` |
| `version`, one to three numbers | `1.0` |
| `icon`, a square PNG of 1024 pixels, or at least 512, drawn as it should look | the usual one of macOS |
| `menuBarOnly`: not in the Dock | in the Dock |
| `opens`: endings of files for which Finder offers the app. It sends an event, so the file is not in `args()` | none |
| `resources`: files and folders that come along | none |
| `macOS`, the oldest version it runs on | `14.0`, which `"ui"` needs; later if a library was made for a later one |
| `plist`: anything else for `Info.plist`. The microphone, camera and so on need a text here that says why | |

- The program finds its `resources` by the same path as after `amy run` in its folder: `readFile("data/words.txt")`. Never write there, since that
  makes the signature invalid.
- Libraries that `extern library` needs come along by themselves, from `LIBRARY_PATH` or where they say.
- Without `--sign`, the app runs on this Mac. Others get a warning, and have to allow it in the settings of macOS.
- `--sign` takes the name of a certificate from the keychain, `--notarize` the name under which `xcrun notarytool store-credentials` keeps
  the access to Apple. It sends the app to Apple and waits. Do both only if the user asks for it.
- It takes the place of the old app only when it is complete. An app is made for the processor of this Mac, not for both kinds.
- To try it without a click: `Counter.app/Contents/MacOS/Counter`, with `AMY_UI_BACKGROUND=1` if it must not come to the front.

## Settings

There is no project file, except that `counter.app.json` can describe a [Mac app](#mac-apps). Environment variables: `AMY_DEBUG=1` shows `debug(...)` of `"log"`, `AMY_WORKERS=n` is the number of
threads, `AMY_CLANG` another `clang`, `LIBRARY_PATH` folders with C libraries, `NO_COLOR` turns colours off. Compiled programs
and profiles are kept in `~/Library/Caches/amy` on a Mac and `~/.cache/amy` on Linux, or in `$XDG_CACHE_HOME/amy`.

## Editors

`amy lsp` shows errors, types and definitions, and completes names. The repository has an extension for VS Code in
`editors/vscode`; others start `amy lsp` for files that end in `.amy`.

## Install

macOS or Linux, with `clang` and [Rust](https://rustup.rs) 1.88 or later:

```sh
git clone https://github.com/gkio/amy-lang && cd amy-lang
cargo install --path crates/amy_cli --locked           # puts `amy` into ~/.cargo/bin; again after each update
```

If `amy` does not know a command from this page, such as `-e`, it is older than this page: install it again.
