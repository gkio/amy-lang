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

Report the numbers before and after, also when nothing could be gained. `amy profile help` explains every name.

## Testing

Test behavior, not implementation details. Write the minimum number of tests needed to cover the change and prevent regressions.

- Prefer small, meaningful tests over exhaustive coverage.
- Do not add redundant, trivial, or speculative tests.
- Run relevant tests once after the change and the full suite once before finishing.
- Do not rerun passing tests unless relevant code has changed.
- For complex bugs or risky changes, test as thoroughly as necessary.

Stop when correctness is established. More tests do not necessarily mean better code. Required profiling and performance checks still apply.
