# What a terminal game needs: decisions

23 December 2026. Two designs were written apart from each other for tables, panics, functions for C, libraries and sound,
and then compared. This says what was chosen and what spoke for it. How to use each of them is in [SPEC.md](../../SPEC.md),
the numbers are in [BENCHMARKS.md](../../BENCHMARKS.md#what-a-game-needs).

| | Chosen | Instead of | Because |
| --- | --- | --- | --- |
| Constant tables | a read-only global that every use borrows | a copy per use; a variable filled in before `main` | costs nothing at the start, and nothing has to run in some order. Rules for borrows already refuse changes |
| | only if a function uses it or it is exported | always | an array that the statements around it change keeps working |
| Field defaults | checked where the struct is, filled in where a record is | a hidden constructor | same machine code as writing them out; a default may differ per type argument |
| Panics | a list of what is to be done | unwinding, as in Rust and Go | no tables, no second exit from calls, and nothing at all in programs without `atEnd` |
| | actions first, then the message | the message first | the terminal still shows another screen, which would take the message with it |
| | two seconds for all actions, by `alarm` | no limit | a program that hangs with the keyboard switched off is worse |
| Functions for C | an arrow or a named function that uses nothing around it | a library that makes code when the program runs | needs no memory that is writable and executable; a C interface that wants more hands a pointer back |
| Libraries | names in the source, for each file | flags of the command | `amy run game.amy` needs no instructions. Names only, so that a source file cannot pass options to the linker |
| Sound, macOS | `AudioQueue`, three blocks of 512 frames | an audio unit | one C interface with one callback. An audio unit could be some milliseconds faster |
| Sound, Linux | ALSA, with a thread that writes | PulseAudio or PipeWire directly | both of them offer ALSA as well |
| | ring with one writer and one reader | a lock | the device must never wait for the game |
| Mathematics | the C library of the system | functions of our own | same results as Rust, and LLVM can turn some into one instruction |
| `round` | away from 0 in the middle | as `Math.round` | what C, Rust and Go do. Said in the spec |
| `\xNN` | the character with that number, as in JavaScript | a byte, as in Go | a text in Amy is always valid UTF-8 |

## What was measured on the way

- A call of C took 12 ns in programs with callbacks, since each took the lock of the output to see whether something
  is waiting. One atomic flag brought that to 1.3 ns, as in Rust.
- `atEnd` took 31 ns, then 23 with one round of the lock less. A program that C does not call back takes no lock, and 14 ns.
- `nanosleep` and `mach_wait_until` end 16 ms on macOS half of the time more than 3.4 ms late, since the system lets several timers fall
  together. A critical timer of `kevent` ends them 0.05 ms late. `readKey` waits for one next to the terminal, because `poll` is late as well.
- One text per row of the screen made 24 of 29 allocations a frame in the example. `number.format(mut text)` needs none.
- `round`, `floor`, `sqrt`, `min` and `max` become vector instructions in loops. `sin` and `cos` of the same number become one call.
- Go computes `x * y + z` in one step and rounds once, so its game took another turn after some hundred frames until the
  products were wrapped in `float64(...)`. Amy, Rust and Bun round twice.

## What is known to be missing

- Sounds from files, other rates, input from a microphone, a mixer for groups of sounds
- The mouse, keys with Alt or Shift, and noticing a new window size without asking
- Extra arguments of a variadic function are not compared with its format
- A `kill`, a crash and `_exit` in C code skip what `atEnd` should do; nothing in the process can help there
