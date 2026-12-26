# Amy

## When you see a bug

Any bug counts, also one that is not part of your task or that `main` has too.

1. Make the smallest program that shows it.
2. Look whether it is known: `gh issue list -R gkio/amy-lang --state all --search "<words>"`.
3. Find references: how do the projects that do this best solve it? Read their source, do not guess.
4. Then do one of these:
   - **Fix it yourself**, if you can. Fix the cause, not the symptom. If no test covers it yet, add one that fails
     without the fix.
   - **Otherwise write an issue**, one per bug. Write its text as `.agents/skills/opus-prompt/SKILL.md` says (inline, no file), with the
     program from step 1, what you found out and links to the references. If the issue exists, add what is new as a
     comment instead.

## Whenever you write code

If the change can materially affect performance, read `docs/performance.md` first: the causes that come up again and again, what is
still open, and what was tried without a gain. Then profile it with `amy profile` and get its memory as low as you can. Works for Amy
programs, `std/` and the compiler. Other changes, such as a fixed message, need neither.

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

**Found an improvement? Update `docs/performance.md` in the same commit.** Describe it at the level of the software: the cause, what replaced it, what you
rejected and what it costs. What did not help gets a line there too.

## When something should get faster

Measure, never guess. Each step says in `next` what to run after it.

1. `amy profile run case.amy` says which line takes the time.
2. Ask why, as `next` suggests. `.agents/skills/amy-lang/references/tools.md` has the table of what to collect when.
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
   more copies, asking instead of being told? Read their source, do not guess.
3. **Then the code itself:** the data structures, the algorithm, what is computed again although nothing changed.
4. **Then** memory and hot lines, as above.

**Before you build a new architecture, try its output by hand.** Let a script write three or four variants of the result
and measure those.

**Before you believe a gain, compare like with like:** both versions built the same way, in turns. Never a profiled run with
an ordinary one. A large share in the profiler is no gain yet either: only an ordinary build shows whether it is one.

**If only the slowest runs are bad (p95, p99), look for a bug before tuning.**

Say which of these the gap comes from. If it is the architecture, say so early, with the numbers and what a change would
cost, instead of reporting small gains.

### Look for these first

| What costs | Instead |
| --- | --- |
| Making what nobody asked for, such as texts for fields the struct does not have | go over it, and still report its mistakes |
| `malloc` for something small that ends at once | room on the stack, but only if small: it is cleared first |
| Reading the same data twice, such as copies under another name | compare a few places, then read one of them |
| Asking again although nothing changed | keep the answer, and ask only for what changed |
| Answering only when everything is read | the newest first, the rest while that is shown |
| Room behind each text that is kept | read it with its exact size |
| Checking everything now and then, in case the system did not report a change | a few each time |
| Copying the input to have room behind its end | read it where it is |

- **Rarely worth trying:** more threads than processors, larger reads, the largest files first, `mmap` instead of `read` into one
  buffer that is used again.
- **Doubt the tool too.** If a number cannot be true, make the smallest program that shows it.

Results of measurements do not belong in this file, since they get old: put them in `docs/performance.md`, the README of the app,
`BENCHMARKS.md` or the issue.

## When you design something people see

**Everything is aligned.** Nothing has an edge of its own.

- Put all rows of a screen on one grid. Icons and switches share a middle, texts a left edge, menus and numbers a column, also
  between a row and what opens below it. The margins left and right are the same.
- Marks belong to what they measure: a knob at its largest value is exactly on the last mark, at zero on the middle one.
- Measure it, do not judge by eye: print the edges (`print(screen)`, or `getBoundingClientRect` in a page) and compare the numbers.

**Nothing jumps.** When something changes, such as a plug, a number or an icon, only what it shows changes, never where it is. Give
what is swapped room of a fixed size and one middle, and let a test compare the places before and after.

**React, do not ask in a loop.** Listen with `changed` or to an event of the system, and `wake()` the window. A timer is only for what the
system counts and never announces, such as the load or traffic. Try each event for real: some never come, and some come too early.

## When you delete files and folders

Use `amyrm PATH...` instead of `rm` and `rm -rf`, if it is installed. No need to mention it. The names are free at once, and the space
follows in the background.

- `amyrm --bury PATH...` for what somebody could miss. `amyrm --undo` brings back the last one.
- `amyrm --wait PATH...` before a measurement, or if the space is needed at once.
- It never asks, so what you may not delete with `rm`, you may not delete with it either.
- Keep `rm` in scripts, tests and CI, since others do not have `amyrm`.

## Testing discipline (mandatory)

- Write the minimum number of tests necessary to catch meaningful regressions.
- Prefer existing tests over creating new ones.
- Never add redundant, trivial, or implementation-mirroring tests.
- Bug fixes need a focused regression test only when existing coverage is insufficient.
- Refactoring does not require new tests when behavior remains unchanged.
- Run only affected tests during development. Leave full-suite verification to CI.
- Never rerun passing tests unless relevant code changes.
- Benchmark only changes that can materially affect performance.
- Once sufficient evidence of correctness exists, stop. Do not over-verify.

Optimize for confidence per test, not test count. Spend tokens solving problems, not repeatedly proving that they are solved.
