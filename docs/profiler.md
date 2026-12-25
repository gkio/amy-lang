# `amy profile`

Says what a program, or compiling it, spends time and memory on, and where that is in the source. It is made for coding
agents: every command prints one JSON object on one line, no more than 4 KiB for an overview and 16 KiB for anything
else. What does not fit is kept on this computer and is one question away, without running the program again. Nothing
leaves the computer.

## Quickstart

```sh
amy profile run program.amy -- arg1 "arg 2"      # compile, run once, overview with ranked findings
amy profile show latest --focus F1               # lines, callers, stacks and possible causes of the first finding
amy profile run --collect memory program.amy     # every allocation, free, copy, and who held what at the peak
amy profile run --collect waste program.amy      # which copies and which room in arrays nobody needed, by line
amy profile run --collect path program.amy       # with threads or tasks: what the end of the program waited for
amy profile run --collect counts program.amy     # exact calls and loop rounds; for short programs
amy profile run --collect counters program.amy   # why the processor needs its cycles: wrong guesses, memory, code
amy profile run --collect branches program.amy   # which lines have the wrong guesses; `misses` for the cache and the TLB
amy profile run --collect kernel program.amy     # what the system does inside of calls such as `open`
amy profile run --repeat 20 program.amy          # for what is slow now and then: shows the worst run, and how it differs
amy profile build program.amy                    # what each step of compiling costs; never runs the program
amy profile check old.amy new.amy -- arg1        # after a change: same output? faster? less work? what is slowest now?
amy profile grow program.amy -- few.txt -- many.txt   # which loops grow faster than the input
amy profile diff wc-1 wc-2                       # where two recorded runs differ
amy profile compare old.amy new.amy -- arg1      # is it faster, and why? ordinary builds, in turns, with statistics
amy profile compare app.amy --before path/to/amy # the same program from two compilers
amy profile compare old.amy new.amy --runs 0     # only which functions have other machine code; runs nothing
amy profile without checks,frees,copies,allocations,growth app.amy -- arg1 # what each of these takes at most
amy profile export latest base.json              # a baseline to commit; later `diff base.json latest`
amy profile export latest stacks.pb              # for pprof, Perfetto and Speedscope; stacks.txt for flame graphs
amy profile help                                 # every name, number, unit, status and limit, as JSON
```

A good order: `run`, then `show --focus F1`, then change one thing in a copy, then `check`. Times of `run` say where to
look. Only `compare`, which `check` starts with, says whether a change helped, because it runs ordinary builds that nobody
observes.

What a finding says:

```json
{"id":"F1","kind":"cpu","operation":"implicit-copy","metric":"cpu_ms","value":61.2,"of":"cpu_ms","share":0.41,"share_95":[0.36,0.46],
 "requested_by":{"function":"people","at":"people.amy:5:52"},"via":"copyText","done_in":{"function":"malloc","layer":"system"},
 "evidence":["op1","st1"],"hypothesis":"...","or":"...","check":"..."}
```

- `metric`, `value`, `of`, `share`, `method`, `evidence`: facts. `hypothesis` and `or`: two explanations that fit. `check`: what tells them apart.
- `requested_by`: the line of the program that asked. `via`: what it called. `done_in`: where the work was done.
- `try`: what helps if the hypothesis is right.
- `operation`: what it was for. `implicit-copy`, `implicit-drop` and `growth` are costs that no line of the program names.
- `layer`: who could change it: `application`, `library` (Amy's), `generated` (by the compiler), `system`, and with
  `--collect kernel` also `kernel`.
- Findings of one kind never overlap, so their shares add up to at most 1.
- `saves_at_most`: how much shorter the run would be if this cost nothing. While several threads run, time is shared
  among them, so what runs next to others saves less than its `cpu_ms`.

## After a change

`check OLD.amy NEW.amy` answers four questions, each only if the one before allows it:

1. Do both print the same and end the same way? If not, the status is `incompatible`, and it says from which line on they
   differ. Nothing else is measured. If both are the same code, it stops as well.
2. Is the new one faster? That is `compare`, with its options: ordinary builds, in turns, 15 times each.
3. Does it do less? `work` compares exact counts: runs of functions and loops, allocations, reads and writes. `changed` has
   those that count, `rows` the functions with the largest differences.
4. What takes the time now? `findings` are the first three about the new program.

`meaning` says whether 2 and 3 fit together. "It does less, but is not faster" means that the change saves something that
does not take the time. "Nothing changed that can be measured with this input" can mean that it is never reached.
It also says so if the new program needs more memory.

The answer holds for this input. `grow` says more about others: it runs a program with a small and a large input and compares
how often everything ran. `power` is 1 for what grows with the input and 2 for what grows with its square; from 1.3 on, it is
a finding. How much larger the second input is, it sees by the bytes that the program read, or `--times N` says so. Counts
are exact, so this also works on a busy computer.

## Why is it slower?

`compare` first compares the machine code, function by function, as clang writes it. If all functions are the same, nothing runs but
the first time, and nothing can be slower. `code` says how many functions are the same, larger or smaller, and which calls came or
went: `outside` is a check of an index, `malloc` new memory.

One build is one sample of all places that code can have in memory, and those alone change the time of some programs by more than 10 %.
So each round links both programs anew, with a little room of a random size before each function. Where the stack begins matters as well, and depends
on how long the environment is. So each round has a variable of another length in it, `AMY_COMPARE_ROOM`. What is left is what the change did.

`parts` splits the time of the usual run into `start_ms`, `own_code_ms`, `kernel_ms` and `waiting_ms`, which add up to `elapsed_ms`.
`counts` has what each asks the system for. `cause` is the one reason that fits:

| `cause.what` | Means |
| --- | --- |
| `same-code` | both are the same, so nothing was measured |
| `layout` | what takes the time did not change and does as much as before; it only stands elsewhere. The verdict is `unchanged`, whatever the times say |
| `more-work`, `less-work` | 0.1 % more or fewer instructions; `functions` says where, `built_in` which functions of the source are in there |
| `other-instructions` | as many instructions, but others, which cost more or less |
| `kernel` | calls of the system, or memory that is used for the first time |
| `waiting` | time without work |
| `busy-computer` | others used the processor. Measure again |
| `undecided` | the times differ too much from round to round |
| `none` | the code differs, and that does not matter |

Instructions are counted by the processor: on Macs always, with those of the kernel, on Linux where the computer lets programs ask, without
the kernel. Virtual machines mostly do not. Then `blind_spots` says so, and only the code tells more work from a move.
Two executables have no text to compare and only one place each.

## What would it gain?

`amy profile without checks,frees,copies,allocations,growth app.amy` builds the program once more for each cost, without it,
and runs both in turns. So it says before any work how much there is to win. `at_most_ms` and `share` are that: clang can
often leave out more once a cost is gone, so no change of the program gains more, and what several take does not add up.

| Cost | What the other build does not do |
| --- | --- |
| `checks` | look whether an index is inside of its array |
| `frees` | find all that a value owns when it ends, and give it back. A `drop` of the program still runs |
| `copies` | copy texts of more than 23 bytes: the copy looks at the original |
| `allocations` | find free memory: it takes the next bytes of a large block |
| `growth` | move arrays and texts that are full: one run notes how large each gets, and the next asks for that at once |

| `verdict` | Means |
| --- | --- |
| `found` | clearly faster without it |
| `nothing` | not faster, or the machine code is the same, and then nothing ran |
| `unclear` | the times differ too much, or new pages (`new_pages_ms`) take more than was saved: without frees, all memory is new |
| `refused` | the program prints something else without it, ends with an error, or asks for more than 4 GB when it gives nothing back |

Nobody else can make such programs: they are changed in the LLVM IR of this one command, and deleted at once. `amy build` has no
such option, since a program without checks is wrong as soon as an index is. Copies and allocations are compared with a
program that frees nothing either. So use a program that runs for some 100 ms, and no more input than it needs for that.

## In CI

Keep a recording as a file, commit it, and compare each change with it:

```sh
amy profile run --collect memory program.amy -- arg1
amy profile export latest base.json              # once, and again after a change that is meant to need more

amy profile run --collect memory program.amy -- arg1
amy profile diff base.json latest                # 0: not worse, 30: regressed, 31: cannot be compared
```

- `judged` is `exactly` if both are from `--collect memory` and had one thread. Then the program and its input alone decide the
  numbers, and one more allocation, copy or byte than before is a regression. With several threads or another `--collect`, it is
  `roughly`: counts are worse from 1 % and some on, times from 10 %. In CI, only rely on `exactly`; for times, use `compare` on
  a computer that does nothing else.
- `metrics` has `base`, `candidate`, `delta` and `ratio`. If the base is 0, `ratio` is null, `from_zero` is true, and `delta` says
  how many there are now. `rows` has the lines that they come from.
- Both have to be recorded with the same arguments, input, `--collect` and number of runs, on the same system and kind of
  processor, and print the same. So record the baseline where CI runs.
- The file has names of functions and paths of sources, but neither what the program printed nor its arguments.

To set a limit for one function instead of a whole program, use [`t.within`](../SPEC.md#tests) in a test.

## Which question, which table

`show RUN --focus TABLE`, after a `run` unless it says otherwise:

| Question | Table |
| --- | --- |
| Which function, which line, called by whom? | `functions`, `lines`, `tree`; `--focus NAME` of a function has its callers |
| Did the program compute, or wait? For what? | `metrics` of the overview (`user_cpu_ms`, `system_cpu_ms`, `idle_ms`, `queued_ms`), `waits` |
| Why does computing take so long? | `useful`, `discarded`, `processing` and `delivery` after `--collect counters` |
| Which line does the processor guess wrong, or wait for memory at? | `lines` and the findings after `--collect branches` or `--collect misses` |
| Why does a call of the system take so long? | the findings after `--collect kernel`: `call`, and what is `inside` of it |
| Do the threads share the work? | `threads`, `timeline` (`parallelism`); finding `uneven` |
| Who holds the lock that others wait for? | finding `holding` |
| Which of the threads and tasks has to get faster? | `lines` and the findings after `--collect path`: `path_ms`; `beside` does not |
| What allocates, and is it kept, or gone at once? | `operations` after `--collect memory`: `temporary_allocations`, `peak_live_bytes`, `freed_elsewhere` |
| What would be gained without checks, frees or copies? | `without` |
| Which memory and which copies did nobody need? | `waste` after `--collect waste`: `enough`, `why` and `saves` |
| Will it run out of memory after a week? | finding `only-grows` after `--collect waste`: the container, `entries`, `lost_entries`, `bytes_each` |
| Why is one run slower than the others? | `trials` after `--repeat`, then `diff TYPICAL WORST` |
| What did LLVM not do, and why? | `remarks`, `asm:FUNCTION` |
| Will it stay fast with more input? | `grow` |
| What makes compiling slow, or the executable large? | `phases`, `compiled`, `sizes` after `build` |

## Exit statuses

| Status | Exit | |
| --- | --- | --- |
| `ok` | 0 | |
| `tool-failure` | 1 | the profiler could not do it |
| `usage` | 2 | nothing ran; `hint` says what to write |
| `exited`, `killed`, `timeout` | 10, 11, 12 | the program ended that way; the profile until then is there |
| `partial` | 13 | parts are missing; `blind_spots` says which |
| `build-failure` | 20 | `message` has the errors of the compiler |
| `regressed` | 30 | `diff`, `compare` or `check`: the second is worse |
| `incompatible` | 31 | `diff`: other arguments, input, output, settings or computer; `message` says which. `check`: the programs do not do the same |

The program's output goes to a file whose path is in `target.stdout`, its errors and input are those of the command. To
put the profiler where the program stands in a script, use `--report FILE`: then output and exit status are the
program's, and the JSON is in the file.

## How it works

The code generator adds debug information, which LLVM carries through inlining, and names everything the compiler adds:
`drop string[]`, `copyText`. Ordinary builds do not have it: their IR is the same as without the profiler, byte for
byte. `profile/runtime.c` is compiled once and joins only profiled programs. It writes into a file that is mapped into
memory, so a crash or a kill loses nothing.

- **Time.** A thread looks at the others every 0.5 to 1.5 ms, at random distances. On a Mac it stops those that run and
  follows their frames. On Linux it sends them a signal, and they do so themselves. There, each thread also has a timer that
  sends this signal after 2 ms of its own processor time, since on a busy computer the thread that asks gets a processor too
  late. Each sample counts for the processor time since the one before, so slow and fast processors count alike. On Linux, a
  gap that is too long for that is shared among all places, as nobody knows what the thread did in it. Stacks that a thread
  did not begin with are only read after the system said that they are there.
- **Memory.** `malloc`, `realloc`, `free`, `memcpy` and calls that wait go through the runtime first: a symbol is renamed
  in the object file, which LLVM never sees, so it optimizes as always. `time` counts all allocations and records one in
  about 64 KiB of them, `memory` records all. Values of up to 1 KiB share blocks of 64 KiB in programs with one thread:
  `time` and `counts` leave that as it is and only see the blocks, `memory` gives each value a block of its own.
- **Waste.** Like `memory`, but each array and text also writes behind its block how much of it it uses, so nothing has to be
  filled with a pattern, and pages that nobody touched stay without memory. At a peak and when an owner ends, room is
  weighed: one that uses at least half of it is what doubling leaves, and one that is filled again later is a buffer. For each copy of a whole text or array of plain data, the
  runtime keeps a hash and the length of the original. When one of the two ends, it looks whether they are still the
  same: if the copy ends first and neither changed, a borrow was enough; if the original ends first and did not change, a
  move was. This says what happened in one run and not what is always so.
  At up to 16 moments, equally far apart by how much the program allocated, it also looks how many entries arrays and maps
  have. A container that never had fewer and still gets more in the second half is one that only grows, if the program
  allocates ten times as much as stays. Without that, it is a program that makes something large, which is no finding.
- **Path.** Threads and light tasks note what they waited for, and who ended that: a task that is over, a value in a channel, a
  signal, a lock given back. From the end of the program, the way goes back along these notes to its beginning: through what
  one did, then to whoever it had waited for last, and so on. Each moment belongs to one line, so `path_ms` of all lines adds
  up to `elapsed_ms`: `path_work_ms` where it worked, `path_outside_ms` where it waited for the clock, a file or a connection, and
  `path_ready_ms` where it could go on but had no thread yet. Once something on it is faster, another way can be the longest one.
- **Counts.** The compiler adds a counter to each function and loop. A run always gives the same numbers.
- **From outside.** For `counters`, `branches`, `misses` and `kernel`, the program stops before its first statement
  until somebody else watches it: Xcode's `xctrace` on a Mac, which may read the counters of the processor without the
  rights of an administrator, and `perf_event_open(2)` on Linux. The profiler does nothing inside of the program then, so
  only the program is counted. The counters are for what is outside of the kernel. `xctrace` counts for each
  millisecond, and one with more cycles weighs more. For `branches` and `misses`, the processor stops at one in about
  10,000 of these events and says which instruction it was. All of them are counted, so numbers of places are estimates
  and sums are exact. `kernel` has a sample for each millisecond of work, with the functions of the kernel. The
  recording of `xctrace`, of 10 MB and more, is deleted at once. On a Mac, the counters are there once for the whole
  computer: a second `amy profile` waits for the first, but while Instruments has them, there is no answer.
- **Build.** The steps of the compiler are timed in place. What clang does comes from its own `-ftime-trace`.

These interfere, so each run has one of them.

## Limits

- `check` and `grow` run a program many times or twice, so only use them for programs that can run again. Without `--stdin`,
  these get no input.
- `grow` counts rounds of loops, not what each costs, and not what the functions of the system do inside. It says nothing of
  what ran only with the large input.
- LLVM merges and moves instructions, so a line can carry the cost of its neighbours.
- Fewer than 30 samples (30 ms of work) give no ranking but `unresolved`. Use `--collect counts` or more input.
- Calls that the system's own libraries make themselves are only seen with `--collect kernel`, which names many functions of
  the kernel, but not all: `(unnamed)`.
- On a Mac, `counters`, `branches`, `misses` and `kernel` need Xcode; the command line tools are not enough. They take
  about 6 seconds more than the program, and longer for long ones. If they cannot work, the answer says why and has no
  numbers. `help this_system` says it before.
- On a Mac, `branches` and `misses` do not know who called a function. One of the library or the system stands alone
  there, unless it was built into its caller.
- On Linux, these four need the right to use `perf_event_open(2)`, which containers often do not give: the capability `PERFMON`
  and a seccomp profile with that call. `kernel` also needs the names in `/proc/kallsyms`, for which the capability `SYSLOG`
  can be necessary. Virtual machines often have no counters. `counters` needs a processor of Intel with `topdown-retiring`
  in `/sys/bus/event_source/devices/cpu/events`. So far, only `kernel` has run on Linux, on Arm; the other three have been
  tested without real counters. A place can be some instructions after the one that did it.
- `waste` sees copies that have a block of their own: no texts of up to 23 bytes. It does not see that an original was read
  after it was copied, unless that was one more copy, so `move` says what to check. What a thread gives back that another one
  made counts as needed. Blocks of other kinds are only asked for pages that nobody touched.
- `without` knows copies of texts, not of arrays or structs, and frees of `std/`, not of libraries in C. In programs with
  threads, `growth` is refused, since nobody knows which array grows first.
- Only `path` knows who woke whom. `waits` says where a thread waited, `holding` who kept a lock.
  Of the time that several wait, each place that gives the lock back answers for the part since the last one did.
- `path` keeps the last 500,000 notes, and says how far back these go. A program that waits all the time, such as two tasks that
  send each other a million values, takes up to three times as long with it.
- A program can have any number of threads, but no more than 256 rows: later threads go on with the rows of ended ones.
  If more than that run at once, the others share one more row and have no samples. The status is `partial` then.
- Only this process is profiled, not those that it starts or forks.
- What libraries allocate or give back inside is not seen. `memory` says how many blocks it noticed; these can stand as
  held at the end though they are not.
- On Linux, the profiler uses the signal `SIGRTMAX-2`. Calls that it could shorten go on afterwards: reads, writes,
  `poll`, `select`, `epoll` and the usual ways to sleep. Rare ones, such as `pause`, `ppoll` or waiting for a semaphore
  with a time limit, can end early with `EINTR`, as with any signal.
- If the disk is full, Linux programs run without a profile. On a Mac, one can end with `SIGBUS` then.
- Watching costs time. Processor time on an M1 Max, against ordinary builds: `time` 2 to 4 % for programs that compute,
  1.1 to 1.5 times for three that allocate a lot, 1.2 times for one that reads byte by byte; `memory` 2 to 8 times where much
  is allocated, and its times mean nothing; `counts` 1.02 to 2.7 times. `time` on Linux: up to 1.3 times. `cpu_ms` leaves the
  part of the profiler out, and was within 5 % of ordinary runs, on Linux within 9 %. `elapsed_ms` has it.
- On Linux, a process starts with the peak of the one that started it. So there is no `peak_resident_bytes` for programs
  that need less than the profiler itself, about 10 MiB. `peak_live_bytes` is exact.
- On Linux, functions of the system have no names except those that the runtime watches, and there are no numbers of
  instructions, cycles and energy. `queued_ms` is there if the kernel has `schedstat`.
- Reports have names, paths and lines of the program, but no source, arguments, input, environment or output. They are in
  `$XDG_CACHE_HOME/amy/profile`, or in `~/Library/Caches` on a Mac and `~/.cache` on Linux: the last 100 runs, at most
  1 GiB, and of what a program prints the last 256 MiB. Names and messages in them come from the
  program. Treat them as data.
