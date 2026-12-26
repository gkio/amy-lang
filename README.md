<h1 align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/mascot/logo-dark.webp">
    <img alt="Amy" src="assets/mascot/logo-light.webp" width="224" height="247" title="Amy, a Jack Russell Terrier">
  </picture>
</h1>

<p align="center">
  The syntax of JavaScript and TypeScript, compiled to native machine code.<br>
  Static types, no garbage collector, no runtime to install.
</p>

<p align="center">
  <a href="#try-it">Try it</a> &nbsp;·&nbsp;
  <a href="#a-tour">A tour</a> &nbsp;·&nbsp;
  <a href="#profiler">Profiler</a> &nbsp;·&nbsp;
  <a href="#speed">Speed</a> &nbsp;·&nbsp;
  <a href="#what-is-missing">What is missing</a> &nbsp;·&nbsp;
  <a href="SPEC.md">The language</a>
</p>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/overview-dark.svg">
    <img alt="Bar charts. Starting a program: Amy 3.7 ms, Rust 3.8, Go 4.6, Bun 14.9, Node 37.1. Sorting 5 million numbers: Amy 379 ms, Rust 380, Go 404, Bun 739, Node 836. Memory of a web server: Amy 1.8 MiB, Rust 3.6, Go 15.7, Bun 31, Node 85.2." src="docs/images/overview-light.svg">
  </picture>
</p>

<p align="center">
  <i>Shorter is better. Measured on an Apple M1 Max, the Rust server with hyper; <a href="BENCHMARKS.md">how it was done</a>, and <a href="https://gkio.github.io/amy-lang/">what each version costs</a>.</i>
</p>

```ts
import { readFile } from "fs"
import { args } from "process"

struct Word { text: string, count: i64 }

const counts = new Map<string, i64>()
for (const path of args()) {
  for (const text of try readFile(path).replaceAll("\n", " ").split(" ")) {
    if (text != "") counts.set(text, (counts.get(text) ?? 0) + 1)
  }
}

const words: Word[] = []
for (const [text, count] of counts) words.push({ text, count })
words.sort((a, b) => b.count - a.count)
for (let i = 0; i < words.length && i < 3; i++) print(`${words[i].count} ${words[i].text}`)
```

That is a whole program. It compiles to an executable of about 70 KB, and all its memory is freed without a line about it.

> [!NOTE]
> **Amy is an early experiment.** It runs real programs, but [a lot is missing](#what-is-missing) and anything may change.

## Try it

<img align="right" alt="Amy waves with a big paw" src="assets/mascot/wave.webp" width="133" height="150">

You need [Rust](https://rustup.rs) 1.88 or later and `clang`, on macOS or Linux.

```sh
git clone https://github.com/gkio/amy-lang && cd amy-lang
cargo build --release
export PATH="$PWD/target/release:$PATH"
```

Write `hello.amy`, and run it:

```sh
echo 'print("Hello")' > hello.amy
amy run hello.amy
```

| Command | |
| --- | --- |
| `amy -e 'print(2 + 3)'` | run a snippet once and print `5`. Relative imports start in the current directory. Arguments after the code go to `args()`. |
| `amy run file.amy [args]` | compile if anything changed, and run: about 50 ms after a change, 8 ms without one |
| `amy watch file.amy [args]` | run again whenever a file of the program changes; does not optimize, to start sooner |
| `amy test [file or folder]` | [run tests](#tests-in-amy): a file, or every `*.test.amy` in a folder and those inside it |
| `amy build file.amy -o out` | make an executable that needs nothing else |
| `amy build --app file.amy` | make [an app for the Mac](.agents/skills/amy-lang/references/tools.md#mac-apps), and with `--dmg` a disk image to give to others |
| `amy record file.amy [args]` | run, and keep what the program does often, so that `amy build --recorded file.amy` can [make it faster](#faster-with-a-recorded-run) |
| `amy ir file.amy` | show the generated LLVM IR |
| `amy profile run file.amy` | [say what is slow](#profiler) and which line causes it, as JSON for coding agents |
| `amy bench file.amy` | [say which of two functions is faster](#which-of-two-is-faster), also if they take less than a nanosecond |
| `amy tla model.tla.amy` | [check every state](#every-state) that a model of your code can reach, with TLA+ |
| `amy lsp` | answer an editor while you type |

`--sanitize` after the command makes the program report invalid memory accesses and leaks, and `--sanitize=thread` data races.
`amy build --cpu=native` makes a program for this processor, which can be faster but does not run on older ones.
`amy build --target=linux-x64` makes one for another computer:

| | macOS, ARM | macOS, Intel | Linux, ARM | Linux, x86-64 |
| --- | --- | --- | --- | --- |
| **`--target=`** | `macos-arm64` | `macos-x64` | `linux-arm64` | `linux-x64` |
| **on a Mac** | yes | yes | with `zig` | with `zig` |
| **on Linux, x86-64** | no | no | with `gcc-aarch64-linux-gnu` | yes |

### In a browser

`amy build --wasm file.amy` writes a folder with the program as WebAssembly, a small script and a page. Any web server can serve it, and there is nothing to install:

```sh
amy run --wasm examples/scores.amy    # runs in Node, to try it
amy build --wasm app.amy -o site      # site/app.wasm, site/app.js, site/index.html
```

Programs with windows work too: `amy build --wasm examples/ui/todo.amy` makes a page that looks and behaves like the window on a Mac. Tasks and `parallelMap` run on all processors
if the server sends `Cross-Origin-Opener-Policy: same-origin` and `Cross-Origin-Embedder-Policy: require-corp`, and one after the other if not.

It needs `wasm-ld`, which comes with LLVM (`brew install lld`), with Zig and with Rust. What a page cannot do, such as opening files or connections, is an error of the compiler
with the line of the import. [SPEC.md](SPEC.md#programs-for-the-web) says what else is different.

### In VS Code

The extension shows errors, types and definitions, and completes names while you type. It needs [Node.js](https://nodejs.org) to build.

```sh
cargo install --path crates/amy_cli --locked     # puts `amy` where VS Code finds it
cd editors/vscode && npm ci && npm run package
code --install-extension ../../target/amy.vsix
```

[Language server](docs/language-server.md) has the setup for other editors, and what to do if something does not work.

### With a coding agent

No model has learned Amy, so there is a [skill](.agents/skills/amy-lang/SKILL.md) that teaches it: the language, the library, the
tools, and what to do about each message of the compiler. A link keeps it as new as this folder:

```sh
ln -s "$PWD/.agents/skills/amy-lang" ~/.claude/skills/amy-lang     # Claude Code
ln -s "$PWD/.agents/skills/amy-lang" ~/.agents/skills/amy-lang     # Codex
```

### More

There is more to run in [`examples`](examples): `wc.amy` counts words, `tree.amy` shows what is in a folder, `hello-server.amy`
is a web server, and `dungeon.amy` is a game for the terminal. Larger programs are in [`apps`](apps):
[`jsonfmt`](apps/jsonfmt/README.md) formats JSON, [`calls`](apps/calls/README.md) shows what a function in a TypeScript
project uses, [`jsparse`](apps/jsparse/README.md) reads JavaScript and TypeScript, [`jsmodel`](apps/jsmodel/README.md) knows what each name in it means, [`problems`](apps/problems/README.md) shows what is wrong in a file, [`files`](apps/files/README.md) finds files as Git would, [`data`](apps/data/README.md) reads JSON and YAML with the place of every value, [`resolve`](apps/resolve/README.md) finds the file that an import means and [`jsprint`](apps/jsprint/README.md) changes code and reads, writes and joins source maps, all for other programs to import, and
[`amyusage`](apps/usage/README.md) adds up what Claude Code and Codex cost. [`amygit`](apps/git/README.md) answers `git status` and
`git log` on all processors. [AmyShrink](apps/amyshrink/README.md)
makes videos smaller at top quality and measures every frame of the result. [AmyRepo](apps/amyrepo/README.md) runs the tasks of
a repository with many projects that are not done yet, and says what a change means. [`kanban`](apps/kanban/README.md) is a board for people
and agents: a web server without accounts, where the address is the key.

### AmyBuild

<img align="right" alt="Amy with a blue helmet holds a thumb up" src="assets/mascot/build.webp" width="97" height="150">

[AmyBuild](apps/amybuild/README.md) serves a web app while you write it, shows each edit in the browser without loading the page
again, and builds the app when it is done. It reads JavaScript, TypeScript, JSX, CSS and packages of npm:

```sh
amy build apps/amybuild/amybuild.amy -o amybuild
./amybuild dev my-app
./amybuild build my-app
```

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="apps/amybuild/images/dev-dark.svg">
  <img alt="Bar charts for 1,000 React components. First page: AmyBuild 105 ms, Bun 166 ms, Rsbuild 395 ms, Vite 1,013 ms. From an edit to the changed page: AmyBuild 1.4 ms, Bun 2.7 ms, Rsbuild 74 ms, Vite 65 ms. Memory of the server: AmyBuild 26 MiB, Bun 115 MiB, Rsbuild 392 MiB, Vite 345 MiB." src="apps/amybuild/images/dev-light.svg">
</picture>

### AmyBrew

<img align="right" alt="Amy raises a mug of beer" src="assets/mascot/cheers.webp" width="136" height="150">

[AmyBrew](apps/amybrew/README.md) does the everyday commands of Homebrew without the wait, and leaves the others to `brew`. It
needs a Mac with Apple silicon and Homebrew, but not Amy:

```sh
curl -fsSL https://raw.githubusercontent.com/gkio/amy-lang/main/apps/amybrew/install.sh | sh
amybrew install ripgrep
```

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="apps/amybrew/images/speed-dark.svg">
  <img alt="Bar charts. Searching for wget: AmyBrew 11 ms, Homebrew 501 ms. Installing jq: AmyBrew 80 ms, Homebrew 4.8 s. Installing an app, Sloth: AmyBrew 81 ms, Homebrew 2.1 s." src="apps/amybrew/images/speed-light.svg">
</picture>

### amyrm

<img align="right" alt="Amy holds a green shovel" src="assets/mascot/shovel.webp" width="128" height="150">

[amyrm](apps/rm/README.md) deletes folders without the wait: with 50,000 files you can go on after 9 ms instead of 4.2 s. The space
follows in the background, and `--bury` keeps what you may want back:

```sh
target/release/amy build apps/rm/main.amy -o ~/.local/bin/amyrm
amyrm node_modules
amyrm --bury old-project && amyrm --undo
```

### Amy Equalizer

<img align="right" alt="Amy plays an electric guitar" src="assets/mascot/rocker.webp" width="135" height="150">

[Amy Equalizer](apps/equalizer/README.md) gives every app on a Mac its own volume, ten bands and an output, from the menu bar. The
window, its leather and brass, and the filters that work on the sound are all written in Amy:

```sh
amy build --dmg apps/equalizer/main.amy -o AmyEqualizer.dmg
```

<img alt="The equalizer: rows for Output, Boost and Input, and one for each app with a brass slider, red lamps and an output. The ten bands of Music are open." src="apps/equalizer/images/music.webp" width="520">

### Amy Edit, PR Diff and System Status

<img align="right" alt="The panel of System Status: storage, battery, processors, memory, network and other disks" src="apps/stats/images/panel.webp" width="190">

[Amy Edit](apps/edit/README.md) is a text editor with many cursors and 56 themes that opens 100 MB in 19 ms.
[PR Diff](apps/pr-diff/README.md) reads pull requests of GitHub, and scrolls through 5,394 files with 120 pictures a second.
[System Status](apps/stats/README.md) shows in the menu bar how a Mac is doing, down to the free space of each disk. All are
small apps:

```sh
amy build --dmg apps/edit/main.amy -o AmyEdit.dmg
amy build --dmg apps/pr-diff/main.amy -o PRDiff.dmg
amy build --dmg apps/stats/main.amy -o SystemStatus.dmg
```

<img alt="Amy Edit: the files of a project with their icons, three tabs, colored text, and a small picture of the file" src="apps/edit/images/window.webp" width="520">

## A tour

**A value can be one of several types**, and `switch` has to handle all of them. Add a `Triangle` to `Shape`, and the
compiler shows every place that does not know about it.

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

const shapes: Shape[] = [{ radius: 1.0 }, { side: 2.0 }]
print(shapes.map(shape => area(shape)).join(" and "))     // 3.14 and 4
```

**A generic function can say what it needs**, and is then checked where it is written. Having the methods is enough. It is
compiled for each type, so the calls cost nothing extra.

```ts
interface Named { name(): string }
extend i64 { name(): string { return `number ${this}` } }

function greet<T extends Named>(who: T): string { return `Hello, ${who.name()}` }
print(greet(5))     // Hello, number 5
```

**A generator hands out values one by one**, and a chain of steps goes through them without storing anything in between. Both cost
what a loop written by hand costs.

```ts
function* powers(): Generator<i64> {
  let n = 1
  while (true) { yield n; n *= 2 }
}

print(powers().filter(n => n > 10).take(3).toArray())     // [16, 32, 64]
for (const n of powers()) if (n > 1000) { print(n); break }     // 1024
```

**Memory is freed when its owner goes out of scope.** Text can be used wherever you like. For arrays and structs, the
compiler stops you from using what may be gone:

```ts
const rows = [["ann"], ["bo"]]
const first = rows[0]
rows.push(["cy"])      // error: cannot change `rows` here
print(first)
```

Without that check, `push` could move the array and leave `first` pointing at freed memory. The message shows both places:

```text
error cannot change `rows` here
  rows.amy:3:1
  3 │ rows.push(["cy"])
    │ ^^^^

  this still borrows it
  rows.amy:2:15
  2 │ const first = rows[0]
    │               ^^^^^^^
```

Unlike in Rust, there are no lifetimes, `&` or `&mut` to write. The price is that borrows cannot be
stored in arrays, maps and ordinary structs, only in a `ref struct`, which nothing can keep.

**Functions are values.** One that is only passed on uses the variables around it directly and costs nothing. One that is
stored or returned takes them along:

```ts
struct Route {
  path: string
  run: (name: string) => string
}

const greeting = "Hello"
const routes: Route[] = [
  { path: "/", run: name => `${greeting} ${name}` },
  { path: "/bye", run: name => `Bye ${name}` },
]
for (const route of routes) print(route.run("Ada"))     // Hello Ada, then Bye Ada
```

**Errors cannot be forgotten.** A call that can fail needs a `try`, in front of it or around it:

```ts
import { readFile } from "fs"

function readPort(path: string): i64 {
  const port = parseInt(try readFile(path).trim())
  if (port == null) throw new Error(`${path} contains no port`)
  return port
}

try {
  print(readPort("port.txt"))
} catch (e) { print(e) }                     // cannot open port.txt: No such file or directory

const port = try readPort("port.txt") catch 8080
```

**Work runs on all processors** with `parallelMap`, and different things at the same time with a `Group`. The block waits for
its tasks, so they can use the variables around them. A program with a data race does not compile:

```ts
import { readFile } from "fs"
import { Group } from "tasks"

function words(path: string): i64 throws { return try readFile(path).split(" ").length }

function wordsOf(paths: string[]): i64 throws {
  let total = 0
  for (const count of try paths.parallelMap(path => try words(path))) total += count
  return total
}

{
  const group = new Group()
  const spec = try group.run(() => try words("SPEC.md"))
  print(try wordsOf(["README.md", "BENCHMARKS.md"]))   // meanwhile
  print(try spec.join())
}

let total = 0
[1, 2, 3].parallelMap(x => { total += x; return x })   // error: `total` cannot change here
```

**Thousands of tasks can wait at once**, like goroutines, and without `async` or `await`. A task that waits for a connection, a
channel or the clock leaves its thread to others:

```ts
import { Channel } from "channels"
import { Group, sleep } from "tasks"

let results = new Channel<string>(16)                  // up to 16 can wait here
const group = new Group()
for (let i = 0; i < 1000; i++) {
  try group.task(out => { try sleep(100); try out.send(`task ${i}`) }, results.sender())
}
for (let i = 0; i < 1000; i++) print(try results.receive() ?? "")
```

**JSON is read into types**, so what comes out is known to have the right shape:

```ts
struct User { name: string, age: i64 | null, tags: string[] }

const user: User = try JSON.parse(`{ "name": "Ann", "tags": ["admin"] }`)
print(user.age ?? 0)             // 0
print(JSON.stringify(user))      // {"name":"Ann","age":null,"tags":["admin"]}
```

**A web server** is in the library:

```ts
import { Response, serve } from "http"

struct User { name: string, age: i64 }

try serve(8080, app => {
  app.get("/", () => Response.html("<h1>Hello</h1>"))
  app.get("/users/:name", request => Response.json({ name: request.param("name"), age: 31 } as User))
  app.post("/users", request => {
    const user: User = try request.json()
    return Response.json(user, 201)
  })
  app.files("/assets/*", "public")
})
```

It answers many requests at the same time. One that waits, for a channel or another server, keeps no other waiting. JSON, forms, cookies, redirects,
files and answers in pieces are there too.

**A failure says where it was** and which calls led there, also in an optimized program whose source is gone:

```text
error Index 3 is outside an array of length 3
  src/scores.amy:8:10
  8 │ return scores[index];
    │        ^^^^^^^^^^^^^

  at scoreAt  src/scores.amy:8:10
  at bestOf   src/rank.amy:14:19
  at main     main.amy:4:7
```

**Messages** go to standard error, so that they do not mix with what the program prints. `debug` shows any value, and
only if `AMY_DEBUG=1` is set:

```ts
import { info, debug, warn, error } from "log"

const scores = [8, 13, 21]
info("Loaded scores")
debug(scores)
print(scores)
warn("Using cached scores")
error("Could not save scores")
```

```text
$ AMY_DEBUG=1 amy run examples/scores.amy >/dev/null
info  Loaded scores
debug [8, 13, 21]
warn  Using cached scores
error Could not save scores
```

**A window**, drawn by the graphics processor. The body runs again whenever something happened, so there is no state to
keep in step. [`settings.amy`](examples/ui/settings.amy) shows groups, inputs and a slider; tests need no screen.
[`examples/studio`](examples/studio/main.amy) is a video editor with keyframes, animations and a mixer:
`examples/studio/footage.sh` gets clips from an open film and starts it. [`apps/edit`](apps/edit) is a text editor for
files of any size, [`apps/equalizer`](apps/equalizer) changes the sound of all other programs, and
[`apps/stats`](apps/stats) shows in the menu bar what the computer does. Only on macOS so far:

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

`amy build --app counter.amy` makes `Counter.app` of it, and `amy build --dmg counter.amy` a disk image from which people drag it to
their applications. What else can be said, such as the icon, is in [Mac apps](.agents/skills/amy-lang/references/tools.md#mac-apps).

**A game for the terminal**, with everything from the library. To build it, Linux needs the package `libasound2-dev`.
[`dungeon.amy`](examples/dungeon.amy) is a larger one, with sprites and a replay:

```ts
import { Audio } from "audio"
import { now, sleepUntil } from "clock"
import { quit } from "process"
import { Key, Terminal } from "terminal"

struct Weapon { name: string, damage: i64, cooldown: i64 = 12 }
const weapons: Weapon[] = [{ name: "knife", damage: 9, cooldown: 7 }, { name: "pistol", damage: 8 }]
function describe(i: i64): string { return `${weapons[i].name} ${weapons[i].damage}` }

let terminal = try Terminal.open()         // given back however the program ends, also by a panic
let audio = try Audio.open() catch Audio.offline()
const click = try audio.add([0.5, -0.5, 0.25, -0.25])
let next = now()
let x = 0
while (true) {
  for (let press = terminal.readKey(); press != null; press = terminal.readKey()) {
    if (press.key == Key.Right) { x += 1; audio.play(click) }
    if (press.key == Key.Closed || press.text == "q") quit(0)
  }
  terminal.clear()
  terminal.moveTo(x, 5)
  terminal.write(`@ ${describe(1)}`)
  terminal.flush()
  next += 16666667
  sleepUntil(next)
}
```

### Tests in Amy

A test file needs nothing but this. Save it as `math.test.amy` and run `amy test`:

```ts
import { test } from "test"

function add(a: i64, b: i64): i64 { return a + b }

test("adds two numbers", t => {
  t.is(add(2, 3), 5)
})

test("keeps the sign", t => {
  t.ok(add(-4, 1) < 0)
})
```

With a wrong number in line 6:

```text
  ✖ adds two numbers
    math.test.amy:6:3
    t.is(add(2, 3), 6)

    Expected   6
    Actual     5

  ✔ keeps the sign

  1 passed   1 failed   2 total   7 ms
```

`t.is(actual, expected)` compares as `==` does, `t.ok(condition)` takes a `bool`, and
`t.within({ allocations: 0, copies: 0 }, () => work())` fails with the line that [needs more](SPEC.md#tests). A test fails if one of its checks does, if an
error leaves it, and if it checks nothing.

```sh
amy test                      # every `*.test.amy` in this folder and those inside it
amy test shop                 # those in the folder `shop`
amy test shop/cart.test.amy   # one file
amy test --sanitize           # also looks for mistakes in `unsafe` code; slower
amy test --one-by-one         # never two files at the same time, also if they only calculate
```

To test your own code, `export` it and import it like anywhere else. In `shop/cart.amy`:

```ts
export function pay(price: i64, wallet: i64): i64 throws {
  if (wallet < price) throw new Error(`${price - wallet} euros missing`)
  return wallet - price
}
```

And in `shop/cart.test.amy`:

```ts
import { test } from "test"
import { pay } from "./cart"

test("gives change", t => {
  t.is(try pay(7, 10), 3)
})

test("refuses a wallet that is too thin", t => {
  const change = try pay(15, 10) catch -1
  t.is(change, -1)
})
```

`amy test` ends with status 0 if all tests passed, 1 if something failed and 2 if there was nothing to test, so a script or CI needs
no more than that line. Nothing is kept on the disk, and there is nothing to configure. [SPEC.md](SPEC.md#tests) has the rules,
[BENCHMARKS.md](BENCHMARKS.md#running-tests) a comparison with the test runners of Rust, Go, Bun and Node.

[SPEC.md](SPEC.md) describes the rest: generics, methods, `extend`, enums, `null`, arrow functions, and what goes
to C and back.

### Which of two is faster

```ts
import { compare } from "bench"

const words = ["a", "list", "of", "words"]

compare("join", n => words.join(" "), "template", n => `${words[0]} ${words[1]} ${words[2]} ${words[3]}`)
```

`amy bench file.amy` runs both millions of times in turns and says what a call of each needs, how much that varies, and how sure
the difference is:

```
bench join and template words.amy:5:1
  join      30.0 cycles a call, 9.89 ns (half of 101 batches of 131072 calls: 30.0 to 30.2)
  template  23.0 cycles a call, 7.58 ns (half of 101 batches of 131072 calls: 23.0 to 23.1)
  template needs 23.3 % less (-23.3 % to -23.3 %, 95 % sure)
```

### Faster with a recorded run

LLVM does not know what a program does often. Show it, with input like that of every day:

```sh
amy record app.amy small.json            # runs it, and keeps which way its branches went
amy record --more app.amy large.json     # adds another run
amy build --recorded app.amy -o app
```

Formatting JSON takes up to a quarter fewer cycles then. But some programs get slower, mostly those with a single busy loop,
so [measure](BENCHMARKS.md#another-clang-and-recorded-runs) with `amy profile compare`. After a change of the program, the recording does not fit any
more: `amy build --recorded` says so and builds nothing. It also has to run in the same folder. It needs `llvm-profdata`, which comes with Xcode, or on Linux with the package
`llvm`. A program that is stopped, as with Ctrl+C, leaves nothing recorded.

## Every state

`amy tla` checks what you claim about functions in every state that a small model can reach, and shows the calls that break it.
The model is Amy, and imports the real functions. In `stock.amy`:

```ts
export function ship(mut stock: i64) {
  stock -= 1
}
```

What can happen, and what has to be true, in `stock.tla.amy`:

```ts
import { ship } from "./stock"

let stock: i64 = 1

export function send() { ship(mut stock) }

export function enoughStock(): bool { return stock >= 0 }
```

```text
$ amy tla stock.tla.amy
violation  enoughStock()  stock.tla.amy:7:17
0  start   stock = 1
1  send()  stock = 1 → 0   stock.amy:2:3
2  send()  stock = 0 → -1  stock.amy:2:3
   stock >= 0 is false
```

It uses [TLA+](https://lamport.azurewebsites.net/tla/tla.html): `amy tla install` downloads its checker, which needs Java.
[docs/tla.md](docs/tla.md) says how to write a model, what it can have, and what a coding agent should do with the answer.

## Profiler

<img align="right" alt="Amy looks up and thinks" src="assets/mascot/think.webp" width="117" height="120">

`amy profile` says what a program spends time and memory on, and which line causes it. It is made for coding agents: every
command prints one JSON object, small enough to read whole, and says what to ask next. For people, `| jq` makes it readable.

```ts
struct Person { name: string, age: i64 }

function people(name: string, count: i64): Person[] {
  const all: Person[] = []
  for (let i = 0; i < count; i++) all.push({ name: name, age: i })
  return all
}

for (let i = 0; i < 500; i++) print(people("x".repeat(100), 10000).length)
```

```sh
amy profile run people.amy                       # runs it once: the most expensive places, and what to do next
amy profile show latest --focus F1               # lines, callers and possible causes of the first one, without a new run
```

Every person owns their name, so the compiler copies the text 10,000 times in each round. No line says so, but the profiler
does. This is the first finding on a Linux server, shortened:

```json
{
  "id": "F1", "kind": "cpu", "operation": "implicit-copy", "value": 118.649, "of": "cpu_ms", "share": 0.797,
  "requested_by": { "function": "people", "at": "people.amy:5:52" }, "via": "copyText",
  "hypothesis": "a borrowed text is stored or returned, so each time it is copied",
  "or": "the copy is needed, and the cost is only that of many allocations",
  "check": "`--collect memory` counts copies and their bytes at this line"
}
```

| To find out | |
| --- | --- |
| what takes the time | `amy profile run app.amy -- its arguments` |
| what allocates and copies, and what is still held | `amy profile run --collect memory app.amy` |
| exactly how often each function and loop runs | `amy profile run --collect counts app.amy` |
| why the processor is slow: wrong guesses, memory, or too much code | `amy profile run --collect counters app.amy` |
| which line has the wrong guesses | `amy profile run --collect branches app.amy` |
| which line waits for memory | `amy profile run --collect misses app.amy` |
| what the system does inside of calls such as `open` | `amy profile run --collect kernel app.amy` |
| why only some runs are slow | `amy profile run --repeat 20 app.amy` |
| whether a change is right, faster and does less, and what is slowest now | `amy profile check old.amy new.amy` |
| what gets slow with more input | `amy profile grow app.amy -- few.txt -- many.txt` |
| only whether one of two programs is faster | `amy profile compare old.amy new.amy` |
| what changed between two runs, or since a saved one | `amy profile diff app-1 app-2`, [`diff base.json latest`](docs/profiler.md#in-ci) |
| why compiling takes long, or the executable is large | `amy profile build app.amy` |
| what a word, a unit or an exit status means | `amy profile help` |

**`run` says where to look, only `check` says whether it helped.** Watching a program costs time: a few percent where it
computes, up to half more where it allocates a lot. So `check` first runs ordinary builds in turns, without watching them, and
says so if the difference is too small to know. Then it counts what both do: a change can be faster for another reason than you
think, or save something that never took the time.

**It also sees what the program itself cannot.** A program that opens a small file 20,000 times spends 82 % of its time in
`open` on a Mac. `--collect kernel` looks inside: 85 % of that is the sandbox of macOS, which checks each time whether the
file is allowed. No faster code helps there, only fewer calls, and the finding says so.

**For an agent**, one line in `AGENTS.md` or `CLAUDE.md` is enough:

```text
To find out why an Amy program is slow or needs much memory, start with `amy profile help`. After each change, run `amy profile check OLD.amy NEW.amy`.
```

Ordinary builds have nothing of this in them, and nothing leaves your computer. It works on macOS and Linux; on Linux it knows
no numbers of instructions and energy. `counters`, `branches`, `misses` and `kernel` need Xcode on a Mac, and on Linux the
right to use `perf_event_open`, which containers often do not give. The first three also need the counters of a real
processor, and have not been tried with those on Linux yet. If something cannot be measured, the answer says why.
[docs/profiler.md](docs/profiler.md) explains the findings, how it works and what it cannot see.

## Speed

<img align="right" alt="Amy runs" src="assets/mascot/run.webp" width="119" height="110">

Every program uses the same algorithm in all languages and has to print the same result before it is measured. The bars
are processor cycles compared with Amy, and each picture has its own scale. **Shorter is better.**

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/programs-dark.svg">
    <img alt="Nine bar charts of processor cycles compared with Amy for Rust, C++, Go, Bun and Node. The table below has the same numbers." src="docs/images/programs-light.svg">
  </picture>
</p>

<details>
<summary>The same numbers as a table</summary>

| | Rust | Rust, tuned | C++ | Zig | Nim | Go | Mojo | Bun | Node |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Calling functions | 1.00 | – | 1.00 | 1.03 | 1.98 | 1.13 | 1.08 | 1.75 | 3.47 |
| Arithmetic | 1.00 | – | 1.00 | 1.00 | 1.54 | 1.43 | 2.67 | 3.65 | 15.02 |
| Finding primes | 1.21 | – | 1.46 | 1.30 | 1.76 | 1.31 | 1.33 | 1.69 | 2.09 |
| Sorting numbers | 1.01 | – | 1.03 | 1.02 | 1.22 | 1.14 | 1.09 | 1.94 | 2.22 |
| Searching and replacing | 3.52 | – | 3.25 | 9.65 | 6.50 | 3.69 | 2.35 | 3.28 | 6.48 |
| Multiplying matrices | 11.79 | 0.99 | 1.00 | 9.62 | 24.39 | 15.52 | 13.47 | 8.75 | 10.31 |
| Building 3 million texts | 5.65 | 3.14 | 3.43 | 4.64 | 5.78 | 9.50 | 3.00 | 12.67 | 23.85 |
| Printing 2 million lines | 30.88 | 2.33 | 11.41 | 1.28 | 39.45 | 33.07 | 31.54 | 38.50 | 54.64 |
| Counting words in 100 MB | 8.06 | 2.09 | 8.52 | 8.13 | 10.71 | 10.77 | 6.00 | 12.83 | 15.28 |

</details>

- **Calculating is as fast as in Rust and C++**, since LLVM compiles all three.
- **Large leads are about how code is usually written.** Rust looks up the rows of a matrix again in every round, and
  `println!` calls the system for every line. "Rust, tuned" is what an expert would write instead. It is as fast as Amy
  in multiplying matrices, and needs 2.1 to 3.1 times the cycles in the other three programs.
- **Some of it is work that other compilers leave to you.** Texts of up to 23 bytes need no memory of their own. Amy checks once before a simple loop, not in every round, that it
  stays inside of its arrays. A loop that only counts bytes uses counters of one byte, so that the processor handles
  16 at a time. [What each program gains](BENCHMARKS.md#what-explains-the-differences).
- **It is not a thousand times faster than Bun**, and for code like this nothing can be: Bun compiles hot loops to machine
  code too.

### JSON

Reading three files that JSON libraries are often compared with, in cycles for each byte. **Shorter is better.**

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/json-dark.svg">
    <img alt="Bar charts of cycles per byte. twitter: Amy 1.43, simdjson 1.79, sonic-rs 2.40, serde 2.80, Bun 2.77, Node 4.67. citm_catalog: Amy 0.98, simdjson 1.30, sonic-rs 2.12, serde 2.50, Bun 2.51, Node 3.59. canada: Amy 3.03, simdjson 6.38, sonic-rs 5.36, serde 8.02, Bun 4.91, Node 7.96." src="docs/images/json-light.svg">
  </picture>
</p>

That is 1.1 to 3.3 GB a second on one core. Writing is measured [as well](BENCHMARKS.md#json): there, Amy needs less than
half of the cycles of the best Rust library for texts and objects, and 18 % less for numbers.

[A formatter for JSON](apps/jsonfmt/README.md) that is written in Amy and has the layout of Oxfmt takes
1.49 cycles for a byte of `twitter`, Oxc 12.75 and Biome 44.74 ([more](BENCHMARKS.md#formatting-json)).

[A parser for JavaScript and TypeScript](apps/jsparse/README.md), written in Amy as well, needs 154 ms and 25 MiB to read all of VS Code,
SWC Next 158 and 31, Oxc 202 and 45 ([more](BENCHMARKS.md#parsing-javascript-and-typescript)).

### Web server

One thread, 64 connections, one request at a time on each:

| | Requests per second | Memory | First answer after |
| --- | ---: | ---: | ---: |
| **Amy** | **96,512** | **1.8 MiB** | **4.0 ms** |
| Rust, hyper | 89,424 | 3.6 MiB | 4.1 ms |
| Bun | 75,872 | 31.0 MiB | 15.1 ms |
| Go | 67,744 | 15.7 MiB | 6.4 ms |
| Node | 54,064 | 85.2 MiB | 56.2 ms |

About 95 % of a request is the operating system, so do not read much into the first column: of three other tools for
measuring, two put Amy first and one Bun.

### Messages and failures

What `log` costs next to `log/slog` in Go, `eprintln!` in Rust and `console` in Bun, each used the normal way:

| | Amy | Rust | Go | Bun |
| --- | ---: | ---: | ---: | ---: |
| A message | **0.53 µs** | 1.30 µs | 1.08 µs | 0.66 µs |
| A `debug` that is turned off | **0.8 ns** | 2.2 ns | 21.2 ns | 1.1 ns |
| A nested value as text | **2.3 µs** | 6.5 µs | 2.7 µs | 5.5 µs |
| A failure, 100 calls deep, from start to report | **4.4 ms** | 8.7 ms | 8.8 ms | 16.5 ms |
| An error that is caught | 19 ns | **14 ns** | 16 ns | 242 ns |

If all of them write exactly the same message, Amy needs 0.53 µs and the others 0.61 to 0.69. Amy pays for caught errors because each one
[notes where it came from](BENCHMARKS.md#messages-and-failures).

### A larger program

[What does a function use?](apps/calls/README.md) is 2,400 lines of Amy. It reads the 4,821 files of VS Code and connects
their functions in 0.52 s, on one core and with 69 MiB. TypeScript 7, in Go, takes 0.49 s only to read and parse them, on several
cores and with 956 MiB. `tsrs`, in Rust, does that in 0.18 s with 513 MiB.

[BENCHMARKS.md](BENCHMARKS.md) has the method, the causes behind the differences, more languages and the raw data. The authors of
Amy wrote all programs: if one can be better in your language, please open an issue. [docs/performance.md](docs/performance.md) says what
made Amy faster and smaller, what is still slow, and what was tried without a gain.

## What is missing

| | Works | Missing |
| --- | --- | --- |
| **Values** | numbers, strings, arrays, structs, tuples, enums, `A \| B`, `T \| null`; taking values apart, patterns in a `case` | copying and printing whole structs; defaults and `...others` when taking apart |
| **Functions** | generics, methods, `extend`, arrow functions that are passed, stored or returned | arrow functions that change what they took along; methods as values |
| **Errors** | `throw`, `try`, `catch` | `finally`; errors that leave the function of a `map` |
| **Memory** | owners and borrows, checked when compiling; arrays of a fixed length, stored in place; constant tables, also made by functions while compiling; `ref struct` for structs that borrow; `atEnd` for what has to be undone also after a panic | |
| **Text** | searching, splitting, replacing, by bytes; characters; upper and lower case of A to Z | other rules of Unicode; regular expressions |
| **Collections** | arrays, `Map`, sorting | sets |
| **JSON** | into and out of known types | reading enums; `A \| B` |
| **Messages** | levels, any value as text, where a failure was and what called it | levels other than `debug` cannot be turned off; the cause of an error |
| **Files** | whole files, reading in pieces, folders, standard input | writing in pieces, making folders, renaming |
| **Numbers** | mathematics, a clock that only goes forward | date and time of day, random numbers |
| **Terminal** | keys, drawing, size | mouse, pasted text, being told of a new size |
| **Sound** | up to 32 at once, from memory | reading sound files, recording |
| **C libraries** | structs, functions with any number of arguments, functions for C, linking, making libraries for C | making bindings from headers, and headers for libraries |
| **Network** | a server for HTTP/1.1 with routes, JSON, forms, cookies, files, answers in pieces and time limits for clients, connections over TCP | HTTPS, requests to others, IPv6 |
| **Concurrency** | `parallelMap`, groups of tasks and threads, light tasks, channels, mutexes, atomics, time limits; no data races | |
| **Tools** | `run`, `watch`, `test`, `build`, `profile`, `--sanitize`, a language server | formatter, packages; renaming and finding uses in an editor |
| **Systems** | macOS, Linux | Windows |

Not planned: classes with inheritance, prototypes, `any`, `undefined` and `eval`.

## How it works

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/steps-dark.svg">
    <img alt="hello.amy, then types are worked out, then ownership is checked, then LLVM IR with every free, then clang -O3, then machine code." src="docs/images/steps-light.svg">
  </picture>
</p>

The compiler is written in Rust, the standard library in Amy. The only dependency is `serde_json`, for the language
server. Checking takes a few milliseconds, and almost all the rest is `clang`.

- [SPEC.md](SPEC.md): the language
- [ARCHITECTURE.md](ARCHITECTURE.md): how the compiler works, and why
- [Language server](docs/language-server.md): editors, how it works, and [how fast it is](benchmarks/lsp/README.md)
- [RESEARCH.md](RESEARCH.md): what was learned from other compilers and libraries
- [BENCHMARKS.md](BENCHMARKS.md): measurements
- [docs/performance.md](docs/performance.md): what costs time and memory, what was decided, what is still open

### Before you change anything

**Always read [docs/performance.md](docs/performance.md) first**, and [ARCHITECTURE.md](ARCHITECTURE.md) for the part you change. They say what is slow and why, and what was tried without a gain.

**Found something that makes Amy faster or smaller? Update [docs/performance.md](docs/performance.md) in the same commit**, also if it did not work. Describe the software, not
only the computer: which work was repeated, copied or kept, which data structure or algorithm replaced it, what you rejected, and what it costs others. That stays true when the numbers are old.

`cargo test` compiles and runs the programs in `crates/amy_cli/tests/cases`, most of them a second time with memory checks. It sends a web
server split, malformed, oversized and randomly damaged requests, runs programs on
pseudo-terminals and hundreds of random programs that move, borrow and free values, on several threads too, and compiles the code blocks in this file and the spec.

<p align="center">
  <img alt="Amy wants you to throw the ball" src="assets/mascot/bow.webp" width="176" height="160">
</p>

<p align="center">
  <i>Amy is a Jack Russell Terrier: small, fast, and she does not let go. <a href="assets/mascot/README.md">More of her</a>.</i>
</p>

MIT licensed. The function that finds the digits of a float follows code under the
[Boost Software License](LICENSES/Drachennest.txt), the parser for JavaScript in `apps/jsparse` has
[notices of its own](LICENSES/jsparse.txt), and so have the [layout of style sheets](LICENSES/taffy.txt), and the
[lists of globals](LICENSES/globals.txt) and the [ways through code](LICENSES/eslint.txt) in `apps/jsmodel`.
