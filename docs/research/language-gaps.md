# Gaps in the language: decisions and measurements

One section for each finished item of the list in issue 27. Baseline: `e8b87e0`.

**[C]** = counted exactly with `amy profile run --collect counts`, so the load of the machine does not matter.

## 2. Changing values in a map

**Decision.** What a function returns with `ref` can be changed if what it was called with can. The compiler makes a
second version of the function for that, so `get`, `getOrInsert`, `last` and `find` need no twins. The use decides, as in
[Hylo's subscripts](https://github.com/hylo-lang/hylo-lang.github.io/blob/f0ed03be3748a7feb03a3223373e5cea338cf51c/src/content/docs/docs/user/language-tour/subscripts.mdx?plain=1).

- `for (const [key, value] of map)` allows changing `value`. A key never changes: its place depends on it.
- `map.getOrInsert(key, value)` is named as in
  [JavaScript](https://github.com/tc39/proposal-upsert/blob/351528e4a6f47c557d141b8086fa4b9391cbef03/README.md?plain=1). `value` is
  always computed; one that is not needed is freed at once.
- `map.getOrInsert(word, 0) += 1` works, though JavaScript refuses a call on the left of `=`. What is returned is a place,
  like `counts[word]` would be.

**Not done.**

- A special case for `Map`: it would have left out `find`, `last` and every function that a program declares.
- `ref mut` as a return type: whoever writes the function would have to know what callers want.
- `m.get(k) ?? other` cannot be changed. As before, the program has to say which one it means.
- Uses are counted in the order of the text. So `if (done) { rows.pop(); return }` is refused while a borrow of `rows` is
  used further down, though that way never gets there. It was like this before, for all borrows, and is safe.

**Lookups [C].** 2,000,000 operations on 5,000 keys, and 1,000,000 on 5,000 players. 8,188 of the searches are from growing.

| | `_first`: searches for a key |
| --- | ---: |
| `counts.set(w, (counts.get(w) ?? 0) + 1)` | 4,008,187 |
| `counts.getOrInsert(w, 0) += 1` | 2,008,188 |
| `get`, a new player, `set` | 2,013,188 |
| `get`, then `player.health -= 1` | 1,013,188 |

So `getOrInsert` looks once, both for the 5,000 words that were missing and for the others.

**Programs without it.** Of 55 programs, those without a map have the same LLVM IR as before, except for the line numbers of
the library in the table for failures.
