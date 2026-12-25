# Amy

## When you see a bug

Any bug counts, also one that is not part of your task or that `main` has too.

1. Make the smallest program that shows it.
2. Look whether it is known: `gh issue list -R gkio/amy-lang --state all --search "<words>"`.
3. Find references: how do the projects that do this best solve it? Read their source, do not guess.
4. Then do one of these:
   - **Fix it yourself**, if you can. Fix the cause, not the symptom, and add a test that fails without the fix.
   - **Otherwise write an issue**, one per bug. Use the skill `opus-prompt` (inline, no file) for its text, with the
     program from step 1, what you found out and links to the references. If the issue exists, add what is new as a
     comment instead.

## Whenever you write code

Profile it with `amy profile` and get its memory as low as you can. Works for Amy programs, `std/` and the compiler.

1. Before the change: `amy profile run --collect memory case.amy`. For the compiler, also `amy profile build case.amy`.
2. `amy profile show latest --focus F1` says which line the largest cost comes from. Change one thing.
3. Profile again, then `amy profile diff BEFORE AFTER`. Look at `peak_live_bytes`, `allocated_bytes`, `allocations` and
   `copied_bytes`.
4. `amy profile compare old.amy new.amy` checks ordinary builds: `peak_resident_bytes` should fall, time must not get
   worse, and the output must stay the same.
5. **It got better? Go back to step 2** and take the next largest cost. Stop only when further tries bring no gain that
   repeats. Undo what did not help.

If a number has to stay that low, keep it so: with `t.within({ allocations: 0, copies: 0 }, () => work())` in a test for one function,
or with `amy profile export RUN base.json` and later `amy profile diff base.json latest` for a whole program (30 is worse, 31
cannot be compared).

Report the numbers before and after, also when nothing could be gained. `amy profile help` explains every name.

## When something should get faster

Measure, never guess. Each step says in `next` what to run after it.

1. `amy profile run case.amy` says which line takes the time.
2. Ask why, as `next` suggests. The skill `amy-lang` has the table of what to collect when, in `references/tools.md`.
3. Change one thing. `amy profile check old.amy new.amy` says whether the output is the same, and whether it is faster
   and does less. Undo what did not help.
4. After a change of the compiler or `std/`: `benchmarks/compare.py BEFORE` runs nine programs with both versions in
   turns. None may get slower. If only the profiler or a test changed, compare `amy ir` before and after instead: it
   must be the same.

- Measure time on a real computer, not in a container or a virtual machine. These often have no counters either; the
  answer says so then.
- Do not run two of these at the same time. If the computer is busy, only trust programs that ran in turns, as `check`
  and `compare.py` do.
- Say how large a gain is and how it was measured. "Same" is a result too.

## When it is still slower than the others

Profiling finds what is expensive inside the design we have, not that the design is wrong. So before tuning, and again
when a gap stays:

1. **Find the floor.** Measure what the same work costs with our code taken out: a server that hands out bytes from
   memory, a loop that only reads the files. If we are near that floor and still behind, tuning our code cannot close the
   gap.
2. **Then question the architecture.** What do we do that the fastest one does not do at all: more requests, more passes,
   more copies, asking instead of being told? Read their source, do not guess. AmyBuild sent every module as a file of its
   own, so 90 % of its first page was the browser asking for 1,000 files (526 ms against 46 ms for one file).
3. **Then the code itself:** the data structures, the algorithm, what is computed again although nothing changed.
4. **Then** memory and hot lines, as above.

**Before you build a new architecture, try its output by hand.** Let a script write three or four variants of the result
and measure those. For AmyBuild that took minutes, and showed that exports nobody uses cost a third of the time the browser
needs to run the page.

**Before you believe a gain, compare like with like:** both versions built the same way, in turns. Never a profiled run with
an ordinary one: relative paths seemed to bring AmyBuild from 264 to 160 ms that way, and brought nothing (332 and 323 ms in
turns). A large share in the profiler is no gain yet either: `Checker.exports` looked like half of the parsing, and rewriting
it changed nothing in an ordinary build.

**If only the slowest runs are bad (p95, p99), look for a bug before tuning.** AmyBuild sometimes believed that a half
written file was empty. Fixing that brought p95 from about 2.4 to 1.3 ms.

Say which of these the gap comes from. If it is the architecture, say so early, with the numbers and what a change would
cost, instead of reporting small gains.

### Traps

- **Try the output of a new architecture by hand before you build it.** A script writes three or four variants of the
  result, and you measure those. For AmyBuild that took minutes, and showed that exports which nobody imports cost a third
  of the time that the browser needs to run a page.
- **Compare only what was built the same way, in turns.** A profiled run against an ordinary one showed 264 ms against
  160 ms for a change that brought nothing (332 against 323 ms in turns).
- **A large share in the profiler is not a gain yet.** `Checker.exports` seemed to be half of the time for parsing. Written
  anew, an ordinary build took as long as before.
- **If only the slowest runs are bad (p95, p99), look for a mistake before you tune.** AmyBuild sometimes believed that a
  file was empty while another program was writing it. Without that, p95 fell from 2.4 to 1.3 ms.

### Look for these first

Found by measuring `apps/usage`, which reads 14 GB of logs, if nothing else is said. "Tried" means measured, but not built yet.

| What costs | Instead | Before | After |
| --- | --- | ---: | ---: |
| Making what nobody asked for: `JSON.parse` built texts that the struct has no field for | go over it, and still report its mistakes | 4.9 million allocations | 2.0 million |
| `malloc` for something small that ends at once | room on the stack, up to 512 bytes: more is slower, since it is cleared first (#67) | 102 cycles | 71 |
| Reading the same data twice: logs that were copied under another name | compare a few places, then read one of them | 17.2 s of processor time | 13.8 s |
| Asking again although nothing changed: listing 3,700 folders at each start | keep the list, and ask only when each folder changed (tried) | 0.15 s | 0.10 s |
| Answering only when everything is read | the newest first, the rest while that is shown (tried) | 2.3 s | 0.12 s |
| Room behind each text that is kept: 64 KiB for each of 1,000 files (AmyBuild) | read it with its exact size | 45 MiB | 9 MiB |
| Checking everything now and then, in case the system did not report a change (AmyBuild, 10,000 files) | a few each time | 0.5 % of a core | 0.1 % |
| Copying the input to have room behind its end | read it where it is (#66) | 200 MB for 100 MB | open |
| Room behind each text that is kept: 64 KiB for each of 1,000 files | read it with its exact size | 45 MiB | 9 MiB |
| Looking at everything regularly, only to be sure | at a few each time, if the system reports changes | 0.5 % of a core | 0.1 % |

- **These brought nothing:** more threads than processors, larger reads, the largest files first, `mmap` instead of `read` into one
  buffer that is used again (1.4 s against 1.15 s of processor time), and longer texts without `malloc` (5 to 9 cycles).
- **Doubt the tool too.** The profiler said 3.4 GB were copied out of 1.2 GB: it counted each reading of 8 bytes. If a
  number cannot be true, make the smallest program that shows it.

All of it together, for the first run of `amyusage` (medians of 5 runs in turns on a busy M1 Max, same output):

| Logs | Before | After | ccusage |
| --- | ---: | ---: | ---: |
| Claude Code, 8 GB | 0.55 s | 0.49 s | 0.56 s |
| with Codex, 14 GB | 3.06 s | 2.33 s | 4.12 s |

## Testing

Test behavior, not implementation details. Write the minimum number of tests needed to cover the change and prevent regressions.

- Prefer small, meaningful tests over exhaustive coverage.
- Do not add redundant, trivial, or speculative tests.
- Run relevant tests once after the change and the full suite once before finishing.
- Do not rerun passing tests unless relevant code has changed.
- For complex bugs or risky changes, test as thoroughly as necessary.
- If the real thing exists, compare with it. The same modules in AmyBuild and directly in Chrome showed three mistakes that
  its own tests had missed.
- Run a test that depends on timing four times at once. It soon shows whether a failure is chance or a mistake.
- If the real thing exists, compare with it. Running the same modules in AmyBuild and directly in Chrome found three
  mistakes that our own tests had missed.
- Run a test that depends on timing four times at once. It shows quickly whether a failure is chance or a bug.

Stop when correctness is established. More tests do not necessarily mean better code. Required profiling and performance checks still apply.
