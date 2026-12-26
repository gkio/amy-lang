# `amy tla`

Tests try some ways through a program. `amy tla` tries all of them: it checks what you claim about Amy functions in every state
that a small model of the program can reach, and shows step by step how it comes to one in which that is not true. The model is
Amy as well. [TLA+](https://lamport.azurewebsites.net/tla/tla.html) and its checker TLC do the search; you need to know neither.

## Install

The search needs Java 8 or newer, and TLC, which is one file of 2 MB:

```sh
amy tla install        # downloads TLC 1.7.4 from github.com/tlaplus/tlaplus and compares its SHA-256
```

Nothing else in Amy needs them. `AMY_TLC` can say where the `tla2tools.jar` is, which has to be the same release, and `AMY_JAVA`
which Java to use.

## An example that fails

`stock.amy` is part of a program:

```ts
export function ship(mut stock: i64) {
  stock -= 1
}
```

`stock.tla.amy` says what can happen, and what has to be true:

```ts
import { ship } from "./stock"

let stock: i64 = 1

export function send() {
  ship(mut stock)
}

export function enoughStock(): bool {
  return stock >= 0
}
```

```text
$ amy tla stock.tla.amy
violation  enoughStock()  stock.tla.amy:9:17
0  start   stock = 1
1  send()  stock = 1 → 0   stock.amy:2:3
2  send()  stock = 0 → -1  stock.amy:2:3
   stock >= 0 is false
replay  amy tla replay stock.tla.amy 'send()' 'send()'

holds         no panic, no deadlock
not checked   what comes after a state in which enoughStock() fails
assumed       each action happens as a whole, one after another, and only actions change the state
searched      3 states, 4 generated, 3 deep, in 3.3 s with TLC 1.7.4
result        1 violation
```

There is no way to a violation with fewer steps. Each step has the call, what it changed, and the line that did.

## And one that passes

```ts
export function send() {
  if (stock > 0) {
    ship(mut stock)
  }
}

export function done(): bool {
  return stock == 0
}
```

```text
holds         enoughStock(), no panic, no deadlock
assumed       each action happens as a whole, one after another, and only actions change the state
searched      2 states, 3 generated, 2 deep, in 1.6 s with TLC 1.7.4
result        passed: all of that holds in every state within these bounds
```

A pass says something about this model and the values in it, and about nothing else: not about larger numbers, other callers, or
a claim that nobody wrote down.

## What a model is

A file, by habit with the ending `.tla.amy`. It imports the functions it is about, which stay as they are.

| In the model | What it is |
| --- | --- |
| `let stock: i64 = 1` at the top level | a part of the **state**. It needs a type, unless it is a plain `i64` or `bool`. All statements at the top level run once and make the first state |
| an exported function that changes the state | an **action**: something that can happen at any time, as often as you like |
| an exported function without parameters that returns a `bool` | a **property**: it has to be `true` in every state |
| `export function done(): bool` | says where the model may **end** |
| a function without `export` | only a helper |

Only in a model can functions use the variables at the top level. Something exported that is none of these is an error.

- **Guards.** A call that changes nothing did not happen. So an action begins with `if` or `return` where it cannot run.
- **Deadlock.** If no action can change anything any more, that is a violation, unless `done()` is `true` there.
- **Panics** are violations too, each place in the source once: an index out of bounds, a division by zero, `panic(...)`.
- **Parameters** of actions take every value of a list, in all combinations. A `bool` and an enum have such a list already, with
  `null` for `| null`. For everything else, the model has a constant with the name of the parameter, which can also shorten the
  list of a `bool` or an enum:

  ```ts
  const amount = [1, 2, 5]

  export function take(amount: i64) { ... }
  ```

- **One action is one step.** Nothing happens in the middle of it. If two threads or two servers can get between two lines, these
  lines have to be two actions, with what each side remembers in the state:

  ```ts
  enum At { Idle, Read, Done }
  struct Client { at: At, seen: i64 }

  const who = [0, 1]
  let counter: i64 = 0
  let clients: Client[] = [{ at: At.Idle, seen: 0 }, { at: At.Idle, seen: 0 }]

  export function read(who: i64) {
    if (clients[who].at == At.Idle) {
      clients[who].seen = counter
      clients[who].at = At.Read
    }
  }

  export function write(who: i64) {
    if (clients[who].at == At.Read) {
      counter = clients[who].seen + 1
      clients[who].at = At.Done
    }
  }
  ```

  Both read 0, both write 1, and one update is lost. `amy tla` finds that; it does not find out by itself where threads could
  take turns.

[`crates/amy_cli/tests/tla`](../crates/amy_cli/tests/tla) has the rest of this model, and one of a queue in a ring.

## The answer

| Status | |
| --- | --- |
| 0 | all states were seen, and everything holds in all of them |
| 1 | something does not hold |
| 2 | nobody knows: the time or the number of states ran out, a number got too large, TLC or Java is missing, or the model has a mistake, no action or no property |

The search ends after 1,000,000 different states or 300 seconds. `--states` and `--seconds` change that. After a violation it
goes on without what comes after such states, so one run finds every property that fails. The same model always gets the same
answer, except for the seconds.

`searched` counts different states, all that the actions led to, and the longest of the shortest ways to a state.

## Is it true?

```sh
amy tla replay stock.tla.amy 'send()' 'send()'   # runs these calls with the compiled functions, and prints each state
amy tla export stock.tla.amy out                 # writes out/Model.tla and out/Model.cfg
cd out && java -cp path/to/tla2tools.jar tlc2.TLC -config Model.cfg Model
```

Before you see a violation, `amy tla` goes the whole way itself, with a second implementation of Amy that shares nothing with the
translation to TLA+. If the two do not come to the same states, or if it does not find anything wrong at the end, the answer is
status 2 and not a violation. The specification has the names of the program and says where each function comes from.

TLC knows states again by 64 bits of them. Two different ones with the same bits would hide what follows; it says itself how
unlikely that is, if you run it as above.

## What a model can have

`bool`, all integers, enums, `null`, structs, tuples, `==` on all of these, arrays with `push`, `pop`, `clear`, `length`, `includes` and `indexOf`, constants,
`if`, `?:`, `&&`, `||`, `??`, `switch`, loops, `break`, `continue`, `return`, recursion, `mut` parameters, methods and generic functions.

Small integers wrap around as they do in Amy, and `/` rounds towards 0. TLC computes with 32 bits: if a number gets larger, the
answer is status 2, never a wrong one.

Everything else is refused where it is written: floats, text, `Map`, arrays of a fixed length, structs that contain themselves, functions as values, `throw` and `try`, `break` and `continue` with a label, operations on bits,
functions of C and all that uses them, such as files, time and printing. Nothing of a model runs outside of `amy tla`, so it can
do no harm.

Not there yet: that something happens at some point (liveness, fairness), and finding by itself where threads take turns. Editors
do not know models, and mark the variables in their functions as unknown.

## Speed

The same two models, in Amy, in TypeScript for [TLA-ts](https://tla-ts.com) 0.0.24, and in TLA+ by hand for TLC 1.7.4. All find the
same number of different states and the same depth, with one thread each. Medians of 5 rounds in turns, with the fastest and
slowest, on 4 processors of a Linux server that others use too. So the last column says more than the seconds: it compares
with TLC in the same round.

| Model | | First state | All | Processor time | Peak memory | Time of TLC by hand |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| queue: 44,044 states, 15 deep | `amy tla` | 1.8 s | 3.4 s (2.6 to 4.5) | 7.3 s | 182 MB | × 1.0 |
| | TLA-ts | 14.4 s | 26.4 s (20.4 to 32.6) | 40.3 s | 722 MB | × 6.8 |
| | TLC, by hand | 1.2 s | 3.9 s (3.2 to 4.8) | 7.7 s | 183 MB | × 1.0 |
| clients: 118,509 states, 13 deep | `amy tla` | 1.8 s | 6.1 s (5.9 to 6.7) | 10.3 s | 208 MB | × 1.6 |
| | TLA-ts | 14.8 s | 29.5 s (26.4 to 33.9) | 42.4 s | 802 MB | × 7.9 |
| | TLC, by hand | 1.0 s | 3.9 s (3.6 to 4.0) | 7.2 s | 203 MB | × 1.0 |

"First state" is everything until the search begins: starting Java or Node, reading the model and TLC's own modules. Making the
specification is 0.04 s of that. From Java 19 on, `amy tla` keeps the classes of TLC in a file, so that Java starts a fifth faster; TLC
by hand has none here.

What was tried and did not help: compiling only with the fast compiler of Java (38 % longer for `clients`), its parallel collector and
more room for new objects (up to twice the memory), and leaving out checks of an index that was checked before. A model
with a violation takes about twice as long as one without, since Java starts again to check the rest.

[`benchmarks/tla`](../benchmarks/tla) has the models, and `run.py` there measures again.

## For coding agents

`amy tla` only reads. Put this into `AGENTS.md` or `CLAUDE.md`:

```text
To check that Amy code is right in every state, write a model as docs/tla.md says and run `amy tla MODEL.tla.amy`.
1. Name what has to hold before you read how the code does it. Ask if you are not sure what is intended.
2. Import the real functions. Never copy or simplify them in the model. Say what the model leaves out.
3. Show every violation with all of its steps, and run its `replay` line. Then ask before you change any code.
4. Fix the code in a change of its own. Do not touch the model, its lists of values or its properties to make it pass.
5. Status 2 is not a pass. Say within which bounds something holds, and what was not checked.
```

## How it works

The model goes through the ordinary parser and checker. Before the checker, every function gets the variables that it uses as `mut`
parameters, and every call passes them on, so the rest of the compiler sees an ordinary program. From its typed functions come
operators of TLA+: each assignment gives a new name, and what follows an `if` or a loop is an operator that gets the values the
variables have by then. A panic is a number that says where. The operator of an action gives a set, which is empty where the call
changes nothing, so TLC goes on at once.

| File in `crates/amy_tla/src` | Job |
| --- | --- |
| `model.rs` | makes the ordinary program, and finds the state, the actions, the properties and the lists of values |
| `facts.rs`, `translate.rs` | what functions change and whether they can panic; typed functions to operators |
| `spec.rs` | the whole specification, and what TLC should check |
| `tlc.rs` | downloads TLC, runs it and reads what it says |
| `machine.rs`, `trace.rs` | the second implementation, and going through a violation with it |
| `value.rs`, `lib.rs` | values in Amy and in TLA+; the command and its report |
