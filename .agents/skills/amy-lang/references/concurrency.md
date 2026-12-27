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
- `Cache` is for what never changes once it was found out: `sizes.get(path) ?? sizes.add(path, sizeOf(path))` with a `new Cache<string, i64>()`. Reading takes no lock, so it is much
  faster than a map in a mutex if many threads read, and `parallelMap` can use it too. `add` returns what is there now. Only `deleteIf` removes something.
- None of them can be a constant that functions use: pass it, or let the task see it.

Or one task has the value, gets messages, and answers through a channel that comes with the question. The server below does that.

## Web server

`serve` handles all requests at the same time, one light task for each connection. A handler can read what is around it
and send into channels, but change nothing:

```ts
import { Channel, Sender } from "channels"
import { Response, serve } from "http"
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

struct Found { value: string }

const orders = new Channel<Order>(64)
const store = orders.sender()
const group = new Group()
group.task(own => keep(own), orders)

try serve(8080, app => {
  app.post("/keys/:key", request => {
    try store.send({ key: request.param("key"), value: request.body().clone() })
    return { status: 204 }
  })
  app.get("/keys/:key", request => {
    const value = try ask(store, request.param("key"))
    return value == null ? { status: 404 } : Response.json({ value } as Found)
  })
  app.get("/slow", () => { try sleep(500); return Response.text("done") })     // nobody else waits for this
}, { listening: port => print(`http://127.0.0.1:${port}`) })
```

Without waiting inside of requests, a loop is simpler, and it can change ordinary variables, since it answers one request
after the other:

```ts
import { Response, Server } from "http"

let server = try new Server(8080)
let visits = 0
while (true) {
  server.answer(app => {                               // waits for one request, and answers it
    app.get("/", () => { visits += 1; return Response.text(`Visit ${visits}`) })
  })
}
```

- An `App` has `get`, `post`, `put`, `patch`, `delete`, `all(path, handler)`, `on(method, path, handler)`, `files("/assets/*", "public")`,
  `use(request => allowed ? null : { status: 401 })` and `header(name, value)` for what comes after it. The first route that fits answers. 404 and 405 come by themselves.
- **The function with the routes runs for each request.** Open files, make a `Mutex` and count outside of it.
- `serve(port, routes, options = {})` with `ServeOptions`: `address: "0.0.0.0"` lets others connect, `patience: 60000` milliseconds for a client to send its next
  request or take an answer, `largestBody` in bytes, `listening: port => ...` once it is ready. Port 0 takes a free one. `EADDRINUSE`: the port is taken.
- A `Request` has `param("id")` for the route `/users/:id`, and `param("*")` for `/files/*`. `query(name)`, `form(name)`, `cookie(name)` and
  `header(name)` return a text or `null`, `const user: User = try request.json()` the body as a type. `method()`, `url()`, `path()` and `body()` are as they were sent, and
  `address()` is that of the client.
- A handler returns a `Response`: `{ body: "", status: 200, type: "text/plain; charset=utf-8", headers: [["x-name", "value"]] }`, of which all can be left out, or
  `Response.text(text)`, `Response.json(value, 201)`, `Response.html(text)`, `Response.redirect("/login")`, `try Response.file("a.pdf")`, or `files("public", request.param("*"))` for a folder.
- `headers: [cookie("session", id, { maxAge: 86400, secure: true })]` sets a cookie, see `CookieOptions`.
- If a handler fails, the answer has the status 500 and the error is printed. `throw new Error("no such column", "BAD_REQUEST")` gives 400 with that message.
- In pieces, such as events: `(request, reply) => { try reply.start({ type: "text/event-stream" }); try reply.write("data: 1\n\n"); return {} }`. `reply` is a `Reply`.
- `encodeURIComponent(text)` and `decodeURIComponent(text)` are for parts of addresses.
- HTTP/1.1 only. The server has no HTTPS or compression: put another server in front.

## Asking other servers

```ts
import { fetch, get, post } from "http"

struct Release { tag_name: string }

let answer = try get("https://api.github.com/repos/gkio/amy-lang/releases/latest")
if (answer.ok()) { const release: Release = try answer.json(); print(release.tag_name) }

try post("https://example.org/reports", "{}", { headers: [["content-type", "application/json"]] })
let gone = try fetch("https://example.org/reports/1", { method: "DELETE", patience: 5000 })
print(gone.status)
```

- **`answer` has to be `let`:** `text()`, `json()` and `read(mut text)` take the body from the connection. A 404 is no error, so look at `answer.ok()`.
- For a large body, call `answer.read(mut text)` until it returns 0, and `text.clear()` in between. That needs little memory whatever its size.
- `patience` is for how long the server can be silent, 30 s if left out. For the whole request, use `group.limit`.
- Connections are kept and shared by all tasks. For many requests at once, start a `group.task` for each: they wait without a thread.
- Certificates are always checked. For those of a company, give `trust: try readFile("ca.pem")`.
- Codes: `TIMEOUT`, `ENOTFOUND`, `ECONNREFUSED`, `ECONNRESET`, `CERTIFICATE`, `TLS`, `BAD_ANSWER`, `REDIRECTS`, `EINVAL`.
- No HTTP/2, compression, proxies or cookies that are kept.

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

`connectTo(port, address = "127.0.0.1")` connects to an address or a name, over IPv6 or IPv4. `socket.read(mut text)` adds to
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
- **100,000 waiting tasks are fine:** each takes about 1 KB. But it is 17 KB if the task can wait inside of a function that calls itself, or of one that was kept, or if it uses `run` or `parallelMap`.
- If all tasks wait for each other, the program hangs without a message.
- A server does not end by itself. When you test one, start it in the background and stop it by its process number.
