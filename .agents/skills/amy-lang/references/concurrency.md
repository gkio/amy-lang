# Concurrency, connections and servers

[Which one](#which-one) · [parallelMap](#parallelmap) · [Groups](#groups) · [Channels](#channels) ·
[Shared state](#shared-state) · [Web server](#web-server) · [TCP](#tcp) · [Traps](#traps)

There is no `async` or `await`. A function that waits looks like any other. Data races do not compile, and a block does not
end before the tasks it started.

## Which one

| For | Use |
| --- | --- |
| the same calculation for every item | `xs.parallelMap(f)` |
| different calculations next to each other | `group.run(f)` |
| something that keeps a thread waiting: files, C functions | `group.thread(f)` |
| many things that wait for connections, channels, other tasks or `sleep` | `group.task(f)`: light, thousands at once |
| work that finds more work, such as files that import others | a `group.task(f)` for each, which sends its result into a `Channel`; one loop receives them and starts the next |

Do not take the last one level by level with `parallelMap`: each level then waits for its slowest item. AmyBuild reads the modules of a
program, and went from 44 to 33 ms for 1,000 files when it stopped to do so.

`AMY_WORKERS=4` sets how many threads there are; otherwise it is one for each processor.

## parallelMap

`const sizes = paths.parallelMap(path => size(path))` returns the results in order. If `f` can fail:
`try paths.parallelMap(path => try size(path))`. `f` can read what is around it, but change nothing: return a value and
combine the results with a loop afterwards.

## Groups

```ts
import { readFile } from "fs"
import { Group } from "tasks"

function words(path: string): i64 throws { return try readFile(path).split(" ").length }

function both(left: string, right: string): i64 throws {
  const group = new Group()                    // always a `const` in a block; it cannot be passed on or stored
  const a = try group.thread(() => try words(left))
  const b = try words(right)                   // meanwhile
  return try a.join() + b
}                                              // waits here for all that is still running

let total = 0
[1, 2].parallelMap(x => { total += x; return x })        // error: `total` cannot change here, because several threads run
```

- `group.run`, `thread` and `task` take a function and at most **one** more argument, which then belongs to the task:
  `group.task(own => serve(own), socket)`. For more, make a struct of them. Without it, the task borrows what it uses.
- They need `try` if the function can fail. `task.join()` waits and returns the result; it needs `try` as well then.
- If one task fails, the group cancels the others, and the error comes out of `join` or of the end of the block. To handle
  it, put the whole group into a block with `try { ... } catch (e) { ... }`.
- `group.cancel()` asks all to stop. They do so where they wait, and at `try checkCancelled()`; a loop that never waits
  has to call that. What waits then fails with the code `CANCELLED`.
- A time limit for the whole block: `try group.limit(5000)`. The block then fails with the code `TIMEOUT`.
- `try restart(() => try work(), 3, 5000)` calls `work` again when it fails, at most 3 times in 5 seconds.
- To wait for one of several things, let all send into one channel, with a `type Event = Line | Tick`. There is no `select`.

## Channels

```ts
import { Channel, Sender } from "channels"
import { Group } from "tasks"

struct Worker { jobs: Channel<i64>, results: Sender<i64> }

function work(own worker: Worker) throws {
  while (true) {
    const n = try worker.jobs.receive()
    if (n == null) return                      // no sender is left
    try worker.results.send(n * n)
  }
}

let jobs = new Channel<i64>(16)                // up to 16 wait here; with 0, `send` waits until somebody receives
let results = new Channel<i64>(16)
const group = new Group()
const out = jobs.sender()
try group.task(own => try work(own), { jobs, results: results.sender() } as Worker)
try group.task(out => { for (let i = 1; i <= 100; i++) try out.send(i) }, out)
let sum = 0
while (true) {
  const n = try results.receive()
  if (n == null) break
  sum += n
}
print(sum)                                     // 338350
```

- One end receives, any number send: `channel.sender()` for each. What was sent belongs to whoever receives it.
- `receive()` returns `null` once every sender is gone, `send` fails with the code `CLOSED` once the channel is gone.
- `group.run` and `parallelMap` cannot use channels, connections and mutexes; use `task` or `thread`.

## Shared state

Several tasks cannot change one variable, unless a `Mutex` lets one of them in at a time:

```ts
import { Atomic, Mutex } from "shared"
import { Group } from "tasks"

const seen = new Mutex(new Map<string, i64>())
const calls = new Atomic(0)
{
  const group = new Group()
  for (let i = 0; i < 10; i++) group.task(() => {
    calls.add(1)
    seen.use(map => { map.getOrInsert("a", 0) += 1 })
  })
}
print(`${seen.use(map => map.get("a") ?? 0)} ${calls.load()}`)      // 10 10
```

- `use` returns what the function returns. The value cannot leave it, only a copy. Keep it short, and never use the same mutex inside.
- `Atomic` is for one `i64`: `load()`, `store(n)`, `add(n)`, `exchange(n)`; the last two return the number from before.
- Neither can be a constant that functions use: pass it, or let the task see it.

Or one task has the value, gets messages, and answers through a channel that comes with the question. The server below does that.

## Web server

`answer` handles all requests at the same time, one light task for each connection. A handler can read what is around it
and send into channels, but change nothing:

```ts
import { Channel, Sender } from "channels"
import { serve } from "http"
import { Group, sleep } from "tasks"

struct Get { key: string, reply: Sender<string> }
struct Set { key: string, value: string }
type Order = Get | Set

/// The only one that has the map.
function keep(own orders: Channel<Order>) {
  const values = new Map<string, string>()
  try {
    while (true) {
      const order = try orders.receive()
      if (order == null) return
      switch (order) {
        case Set: values.set(order.key, order.value)
        case Get: {
          const value = values.get(order.key)
          if (value != null) try order.reply.send(value)
        }
      }
    }
  } catch (e) { printError(e) }
}

/// If there is no such key, `reply` goes away without an answer, and `receive` returns `null`.
function ask(orders: Sender<Order>, key: string): string | null throws {
  const answer = new Channel<string>(1)
  try orders.send({ key, reply: answer.sender() })
  return try answer.receive()
}

/// `name` from `a=1&name=x`, as it was sent: for text that people type, use `decode` from below on it.
function parameter(query: string, name: string): string | null {
  for (const part of query.split("&")) if (part.startsWith(`${name}=`)) return part.slice(name.length + 1, part.length)
  return null
}

const orders = new Channel<Order>(64)
const store = orders.sender()
const group = new Group()
group.task(own => keep(own), orders)

const server = try serve(8080)
print(`http://127.0.0.1:${server.port}`)
try server.answer(request => {
  if (request.method() != "GET") return { body: "Only GET", status: 405 }
  const key = parameter(request.query(), "key") ?? ""
  if (request.path() == "/set") {
    try store.send({ key, value: parameter(request.query(), "value") ?? "" })
    return { body: "ok" }
  }
  if (request.path() == "/slow") { try sleep(500); return { body: "done" } }     // nobody else waits for this
  const value = try ask(store, key)
  if (value == null) return { body: "Not found", status: 404 }
  return { body: `{"value":${JSON.stringify(value)}}`, type: "application/json" }
})
```

Without waiting inside of requests, a loop is simpler, and it can change ordinary variables, since it answers one request
after the other:

```ts
import { serve } from "http"

let server = try serve(8080)
let visits = 0
while (true) {
  const request = server.next()
  visits += 1
  if (request.path() == "/") server.respond(request, `Visit ${visits}`)
  else server.respond(request, "Not found", 404)       // (request, body, status, type)
}
```

- `serve(port, address = "127.0.0.1")`: port 0 takes a free one, `"0.0.0.0"` lets others connect. `EADDRINUSE`: the port is taken.
- A `Request` has `method()`, `path()`, `query()`, `header(name): string | null` and `body()`, as they were sent:
  use `decode` from below for `%20` and `+`. A handler returns an `Answer`: `{ body, status: 200, type: "text/plain; charset=utf-8" }`.
- If a handler fails, the answer has the status 500 and the error is printed.
- `answer(handler, patience = 60000)` closes a connection whose client takes longer than this many milliseconds for its next request,
  or for 64 KiB of a longer one, or to take as much of an answer. The time of the handler does not count. `next` has no such limit.
- HTTP/1.1 only. No HTTPS, other headers in answers, or bodies in chunks: put another server in front.

```ts
function digit(byte: u8): i64 {
  if (byte >= "0" && byte <= "9") return (byte - "0") as i64
  const lower = byte | 32
  return lower >= "a" && lower <= "f" ? lower as i64 - 87 : -1
}

/// `a%20b+c` as `a b c`.
function decode(part: string): string {
  const bytes: u8[] = []
  for (let i = 0; i < part.length; i++) {
    const escaped = part[i] == "%" && i + 2 < part.length && digit(part[i + 1]) >= 0 && digit(part[i + 2]) >= 0
    if (escaped) {
      bytes.push((digit(part[i + 1]) * 16 + digit(part[i + 2])) as u8)
      i += 2
    } else bytes.push(part[i] == "+" ? 32 : part[i])
  }
  if (bytes.length == 0) return ""
  unsafe { return __text(__address(bytes[0]), bytes.length).clone() }      // the bytes as text
}
print(decode("caf%C3%A9+au%20lait"))                   // café au lait
```

## TCP

```ts
import { listen, Socket } from "net"
import { Group } from "tasks"

function echo(own socket: Socket) {
  let text = ""
  try {
    while (try socket.read(mut text) > 0) { try socket.write(text); text.clear() }
  } catch (e) { }                              // this connection is gone, which is no reason to end the others
}

let ear = try listen(8080)                     // `ear` is a `Listener`; `ear.port` says which port
const group = new Group()
while (true) {
  const socket = try ear.accept()
  group.task(own => echo(own), socket)
}
```

`connectTo(port, address = "127.0.0.1")` connects to an IPv4 address; names are not looked up. `socket.read(mut text)` adds to
`text` and returns the number of bytes, 0 at the end. A message can arrive in several parts, so read until it is complete.
`socket.finish()` says that nothing more comes. `watched(file)` makes a `Socket` of a descriptor from C.

## Traps

- **A channel stays open for as long as any sender exists.** A sender in a variable of the block that receives keeps
  `receive()` waiting for ever. Pass it on as the argument of the task, as above.
- **Tasks that calculate keep their thread.** Many of them in a `group.task` stop all others. Use `run` or `thread`.
- **`readFile` and C functions keep the thread as well.** In tasks and handlers, use `group.thread` and `join` for them. Otherwise a
  server answers only a few requests at a time.
- **`sleep` from `"clock"` waits to the end, also if the group is cancelled.** The one from `"tasks"` ends then. Both let others go on.
- A light task has 256 KiB of stack, so no deep recursion in it: `the stack of 256 KB is full`. A `group.thread` has 8 MB.
- If all tasks wait for each other, the program hangs without a message.
- A server does not end by itself. When you test one, start it in the background and stop it by its process number.
