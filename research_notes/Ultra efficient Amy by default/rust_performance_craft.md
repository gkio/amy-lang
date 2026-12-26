# Ultra fast, memory-lean Rust for a compiler and its tools (state: December 2026)

How to read this:

- **Cited Findings** hold what a source says. **Inferences** hold what I conclude, the code, and costs or pitfalls that no source states.
- Pull requests are merged unless marked **[open]** or **[closed]** (checked on 2026-12-26). Numbers in open or closed ones are the author's own and were not repeated by anybody else.
- `[old]` marks sources from before 2024.
- "instr" is retired instructions, "RSS" peak resident memory. Changes are relative, minus is better.
- The arena, the index vector and the other complete functions were compiled and tested on the public Rust playground (stable). The arena and the index vector also passed Miri with Stacked Borrows and with Tree Borrows (the arena with fewer rounds than in the ordinary test). Nothing was benchmarked. Lines marked "fragment" were not compiled.

## 1. Data layout: smaller types, ids, columns, bit sets

### Takeaway

Layout is the change with the best evidence behind it in 2026: rustc and Ruff both gained mostly through fewer cache misses, partly while instructions went **up**. So judge it by cycles, cache misses and time, never by instructions alone.

### Cited Findings

**Smaller nodes, large variants in a box**

- rustc's AST `Expr` went from 72 to 64 bytes by boxing `ForLoop`. It "reduced wall-time on a small number of AST-heavy benchmarks, some by more than 10%. Cache miss rates … fell by as much as 29%". It once had 104 bytes. [Nethercote, July 2026](https://nnethercote.github.io/2026/07/31/how-to-speed-up-the-rust-compiler-in-july-2026.html)
- The benchmark run in that PR shows instr **up** by 0.4% (mean of 3 primary) and 0.6% (25 secondary), but cycles −1.6% (primary) and −7.1% (mean of 13 secondary, best −13.0%). [rust#158720](https://github.com/rust-lang/rust/pull/158720)
- rustc's `Span` went from 16 to 8 bytes with a new scheme: about 1% of spans need the side table in incremental builds, 20-40% before. Mean instr −1.0% (239 primary, best −3.9%), cycles −3.8% (69 primary, best −12.1%), RSS −1.8% (33). [rust#163857](https://github.com/rust-lang/rust/pull/163857)
- Ruff's `Expr` went from 64 to 56 bytes with `ThinVec` and boxed slices. The part of the PR I read has no number. [ruff#28335](https://github.com/astral-sh/ruff/pull/28335)

**The 128-byte limit for moves**

- LLVM calls `memcpy` for values above 128 bytes and copies smaller ones inline. The Rust Performance Book names DHAT's copy profiling and `-Zprint-type-sizes` as the ways to find them. [Type sizes](https://nnethercote.github.io/perf-book/type-sizes.html)
- rustc shrank one hot `Vec` element from 136 to 104 bytes and made two thirds fewer moves: −40% wall time on the two worst crates. [rust#160005](https://github.com/rust-lang/rust/pull/160005), [July 2026](https://nnethercote.github.io/2026/07/31/how-to-speed-up-the-rust-compiler-in-july-2026.html)

**Ids, fixed rows and columns instead of `Box`**

- Ruff's flat AST: one arena per file, 4-byte row ids instead of `Box<Expr>`, rows of 16 bytes (15 bytes of fields and a tag), source ranges of 8 bytes in a **separate column**, child lists and overflow in one `Vec<u32>`, ids from 1 so that 0 means absent. Children come before parents, and the builder checks ids so that reads need no check. [ruff#29817](https://github.com/astral-sh/ruff/pull/29817) **[open]**
- Its results (64 random pairs, Rust 1.100.0): 15 lint benchmarks −7.1% CPU (95% interval −7.36% to −6.80%); Home Assistant 4.97 s → 4.63 s (−6.8%). Simulated, in the order instr / L1i misses / L1d misses: parser −7.29% / −42.99% / −40.67%, formatter −4.00% / **+13.71%** / −18.13%, linter −5.06% / +1.72% / −21.72%. [same PR](https://github.com/astral-sh/ruff/pull/29817) **[open]**
- A lookup by AST row (2 bytes per row) instead of a hash of the source offset: checker instr −3.28%, L1d misses −9.89%. [ruff#30625](https://github.com/astral-sh/ruff/pull/30625) **[closed]**
- rustc's metadata tables with a sparse encoding: metadata up to −37%, RSS up to −7%, instr slightly up. [rust#164484](https://github.com/rust-lang/rust/pull/164484)
- rustc keeps results for dense ids in a segmented vector (`VecCache`). A shorter path for its first segment gave more than 4% in the best case. [rust#142095](https://github.com/rust-lang/rust/pull/142095), [December 2025](https://nnethercote.github.io/2025/12/05/how-to-speed-up-the-rust-compiler-in-december-2025.html)

**ThinVec, small vectors, exact sizes**

- `ThinVec` for rustc's `PredicateObligation`: "small (0.2-0.7%) performance gain". [rust#131422](https://github.com/rust-lang/rust/pull/131422)
- One inline value and a `ThinVec` for longer lists in ty: instr −0.06%, RSS −0.14%. [ruff#31168](https://github.com/astral-sh/ruff/pull/31168)
- uv tried a small vector in `Version::release`; it "didn't bare any fruit". [uv#399](https://github.com/astral-sh/uv/pull/399) `[old]`
- Ruff sizes the token vector ahead and shrinks it: most benchmarks 1-2% faster, one 10% faster, one 5% slower. Later it shrank only the buffers that are kept. [ruff#25354](https://github.com/astral-sh/ruff/pull/25354), [ruff#31441](https://github.com/astral-sh/ruff/pull/31441)

**Bit sets**

- oxc goes over a bit set by words with `trailing_zeros`, so the cost is words plus set bits and no longer all bits. The PR shows assembly, no time. [oxc#30825](https://github.com/oxc-project/oxc/pull/30825)

**What did not help**

- A niche so that `Option<Span>` stays 8 bytes "worked but didn't help performance". [rust#164291](https://github.com/rust-lang/rust/pull/164291) **[closed]**, [November 2026](https://nnethercote.github.io/2026/11/04/how-to-speed-up-the-rust-compiler-in-november-2026.html)
- Rust 1.97 changed how some enums are encoded. [rust#155473](https://github.com/rust-lang/rust/pull/155473)

### Inferences

**Split what is read rarely into its own column.** A cache line has 64 bytes on x86-64 and 128 on Apple silicon. A 24-byte node that holds an 8-byte span wastes a third of each line in every pass that never reports anything. Ruff's result fits this.

```rust
// fragment
pub struct Exprs {
    kinds: Column<Expr, ExprKind>, // 16 bytes each, read by every pass
    spans: Column<Expr, Span>,     // 8 bytes each, read for messages and debug information
}
```

- *Does not pay* when nearly every visit reads both columns: that is two misses instead of one.
- *Costs* a wide change of code, and pattern matching on nested nodes becomes a lookup for each level.
- Children before parents makes a bottom-up pass a plain loop over the rows, which the prefetcher likes.

**The typed index vector.** No `unsafe`, about 80 lines with everything below.

```rust
use std::iter::repeat_with;
use std::marker::PhantomData;
use std::num::NonZeroU32;
use std::ops::{Index, IndexMut};

/// Which `T`. It is the index plus one, so that `Option<Id<T>>` has 4 bytes too.
pub struct Id<T>(NonZeroU32, PhantomData<fn() -> T>);

impl<T> Id<T> {
    #[inline]
    pub fn new(index: usize) -> Id<T> {
        let next = u32::try_from(index + 1).expect("more than 4 billion of one kind");
        Id(NonZeroU32::new(next).expect("one more than an index is not 0"), PhantomData)
    }

    #[inline]
    pub fn index(self) -> usize {
        self.0.get() as usize - 1
    }
}

// By hand, since derived ones would ask the same of `T`.
impl<T> Clone for Id<T> {
    fn clone(&self) -> Id<T> {
        *self
    }
}
impl<T> Copy for Id<T> {}
impl<T> PartialEq for Id<T> {
    fn eq(&self, other: &Id<T>) -> bool {
        self.0 == other.0
    }
}
impl<T> Eq for Id<T> {}

/// A value for each `K`, found by the number of the `K` and not by a hash.
pub struct Column<K, V> {
    values: Vec<V>,
    marker: PhantomData<fn(Id<K>)>,
}

impl<K, V> Column<K, V> {
    pub fn new() -> Column<K, V> {
        Column { values: Vec::new(), marker: PhantomData }
    }

    pub fn with_capacity(count: usize) -> Column<K, V> {
        Column { values: Vec::with_capacity(count), marker: PhantomData }
    }

    pub fn push(&mut self, value: V) -> Id<K> {
        let id = Id::new(self.values.len());
        self.values.push(value);
        id
    }

    pub fn get(&self, id: Id<K>) -> Option<&V> {
        self.values.get(id.index())
    }

    /// Makes room up to `id`, for a column that is filled in any order.
    pub fn set(&mut self, id: Id<K>, value: V)
    where
        V: Default,
    {
        if id.index() >= self.values.len() {
            self.values.resize_with(id.index() + 1, V::default);
        }
        self.values[id.index()] = value;
    }

    pub fn iter(&self) -> impl ExactSizeIterator<Item = (Id<K>, &V)> {
        self.values.iter().enumerate().map(|(index, value)| (Id::new(index), value))
    }
}

impl<K, V: Default> Column<K, V> {
    pub fn filled(count: usize) -> Column<K, V> {
        Column { values: repeat_with(V::default).take(count).collect(), marker: PhantomData }
    }
}

impl<K, V> Index<Id<K>> for Column<K, V> {
    type Output = V;
    #[inline]
    fn index(&self, id: Id<K>) -> &V {
        &self.values[id.index()]
    }
}

impl<K, V> IndexMut<Id<K>> for Column<K, V> {
    #[inline]
    fn index_mut(&mut self, id: Id<K>) -> &mut V {
        &mut self.values[id.index()]
    }
}
```

- *Why it is fast:* 4 bytes instead of 8, neighbours in one line, one allocation for all, and freeing is one call. `Option<Id<T>>` uses the niche of `NonZeroU32`.
- *Pitfalls:* an id used with the wrong vector of the same type gives a wrong value and no error. `index as u32` cuts off silently, hence `try_from`. Deriving `Copy` would demand `T: Copy`. `PhantomData<fn() -> T>` keeps the id `Send` and `Sync` whatever `T` is.
- *Costs:* a bounds check for each access (see section 5), and nothing is freed one by one.
- A side table `Column<Expr, X>` is the cheapest replacement for a hash map keyed by a node. If only a few nodes have a value, a sorted `Vec<(Id, X)>` or a map stays smaller.

**A bit set of one's own** is about 40 lines without `unsafe`:

```rust
/// One bit for each number below a limit.
#[derive(Clone, Default)]
pub struct Bits(Vec<u64>);

impl Bits {
    /// Whether it was not there yet.
    pub fn insert(&mut self, at: usize) -> bool {
        let (word, bit) = (at / 64, 1 << (at % 64));
        if word >= self.0.len() {
            self.0.resize(word + 1, 0);
        }
        let new = self.0[word] & bit == 0;
        self.0[word] |= bit;
        new
    }
    pub fn has(&self, at: usize) -> bool {
        self.0.get(at / 64).is_some_and(|word| word >> (at % 64) & 1 == 1)
    }
    /// Skips 64 at once where there are none.
    pub fn ones(&self) -> impl Iterator<Item = usize> {
        self.0.iter().enumerate().flat_map(|(index, word)| {
            let mut left = *word;
            std::iter::from_fn(move || {
                let bit = left.lowest_one()?;
                left &= left - 1;
                Some(index * 64 + bit as usize)
            })
        })
    }
    pub fn add_all(&mut self, other: &Bits) -> bool {
        self.0.resize(self.0.len().max(other.0.len()), 0);
        // No early exit, so that it is one loop over vectors.
        self.0.iter_mut().zip(&other.0).fold(0, |new, (a, b)| {
            let before = *a;
            *a |= b;
            new | (before ^ *a)
        }) != 0
    }
}
```

- *Does not pay* for few members with large numbers. Then use a sorted `Vec<u32>`.

**Own versions of the usual crates (my estimates)**

| Crate | Own size | Pitfalls |
| --- | --- | --- |
| `smallvec` | 150-250 lines, `unsafe` | `MaybeUninit`, a panic while elements are moved, `Drop`, each access asks where the data is |
| `thin-vec` | 120-200 lines, `unsafe` | alignment of the header against `T`, the shared empty header must never be written, `Send`/`Sync` by hand |
| bit set, index vector | 40-80 lines, safe | none beyond the above |

With pools of ids, `List { start, len }` already gives 8 bytes without `unsafe`, so neither of the first two seems worth it. `Box<[T]>` and `Box<str>` save the capacity (24 → 16 bytes); they copy when the capacity does not match the length.

**Keep the assertions on sizes** (`const _: () = assert!(size_of::<Expr>() == 24)`), since rustc may change encodings, as 1.97 did.

### Gaps

- No measurement found for ripgrep or hashbrown on this subject, and for Bevy only one about generated code (section 6).
- No measurement found that isolates struct of arrays from the other changes in Ruff's PR, nor one for interned strings against owned ones.
- No direct measurement of the 128-byte limit on Apple silicon.

## 2. Allocation: arenas, reuse, formatting, leaving without freeing

### Takeaway

The largest documented gains come from not making the value at all. An arena helps where many small values die together. With a fast allocator below it the gain is smaller than its reputation, and the fine points (what stays in registers, how chunks grow) decide.

### Cited Findings

**Arenas**

- Biome's green tree in an arena: "~20% performance improvement on my machine". [biome#12940](https://github.com/biomejs/biome/pull/12940) **[open]**
- oxc keeps the arena's pointers in `Arena` itself and not in the chunk's footer: "0.3% - 0.5% perf improvement in parser benchmarks", while "allocation itself gets a 2x speed-up". [oxc#21483](https://github.com/oxc-project/oxc/pull/21483)
- Using that sizes never exceed `isize::MAX` saves instructions on the fast path, 7 → 5 on x86-64. [oxc#21510](https://github.com/oxc-project/oxc/pull/21510)
- Writing the value first and moving the cursor afterwards lets the pointers stay in registers across several allocations, 7 → 5 instructions for each further one. [oxc#25337](https://github.com/oxc-project/oxc/pull/25337) **[open]**
- Chunks that grow to 32 KiB at most and are used again: three.js ×4 in Wasm 170.5 → 129.1 MiB; native peak RSS −4.2%, build time +0.6% (noise of the same build +0.2%). [oxc#31048](https://github.com/oxc-project/oxc/pull/31048) **[open]**
- Extending an arena vector from copied slices became 4.33× faster on an M4 Pro once it was vectorized. [oxc#31672](https://github.com/oxc-project/oxc/pull/31672)
- bumpalo is maintained (3.20.3, 2026-05-22). Recent releases fixed rewinding after a failure or panic, the variance of `Box<T>` and lost `Send`/`Sync`. [bumpalo changelog](https://github.com/fitzgen/bumpalo/blob/main/CHANGELOG.md)
- `Allocator` is stable since Rust 1.100, with `Box::new_in`, `Vec::new_in` and `Vec::with_capacity_in`. [rust#156882](https://github.com/rust-lang/rust/pull/156882), [release notes](https://github.com/rust-lang/rust/blob/main/RELEASES.md)
- Its contract: blocks are disjoint and stay valid until invalidated, no method that allocates or frees may unwind, and the allocator must not touch memory that is handed out. [`Allocator`](https://doc.rust-lang.org/stable/std/alloc/trait.Allocator.html)

**Allocations that are not made**

- rustdoc's JSON output with fewer allocations: wall up to −10%, peak memory up to −8%. [rust#142335](https://github.com/rust-lang/rust/pull/142335)
- A value that only a `debug!` needed was computed always. Without it: more than 3% in the best case. [rust#147293](https://github.com/rust-lang/rust/pull/147293)
- A cheaper type for the parser's list of expected tokens: 2.5% in the best case. [rust#133793](https://github.com/rust-lang/rust/pull/133793)
- Pushing into the caller's vector instead of returning one: 2% in the best case. [rust#160473](https://github.com/rust-lang/rust/pull/160473)
- Ruff's diagnostics reserve room for 1 element instead of the default 4. [ruff#28951](https://github.com/astral-sh/ruff/pull/28951)

**Formatting**

- `fmt::Arguments` takes 2 words instead of 6 since a rewrite of `format_args!`; it gave "a couple of enormous (30-38%) wins for the large-workspace stress test" in compile time. [rust#148789](https://github.com/rust-lang/rust/pull/148789), [December 2025](https://nnethercote.github.io/2025/12/05/how-to-speed-up-the-rust-compiler-in-december-2025.html)
- Integers have `format_into` with a `NumBuffer` on the stack since 1.98, "without involving the dynamic dispatch that using Display would". [`u32::format_into`](https://doc.rust-lang.org/stable/std/primitive.u32.html#method.format_into)
- Four-digit blocks in integer formatting went from 78 to 59 instructions. [rust#159130](https://github.com/rust-lang/rust/pull/159130)

**Reuse and freeing**

- Wild reuses one buffer for elements with another lifetime (an in-place `collect` of an empty vector), and frees large buffers on another thread, a "measurable reduction in runtime" in one place, without a figure. [Wild performance tricks](https://davidlattimore.github.io/posts/2025/09/02/rustforge-wild-performance-tricks.html)
- mold leaves through `_exit`, and does its work in a child so that the parent can return before memory is given back: another 10%, or 0.10 s. [mold paper §5.5](https://arxiv.org/html/2608.23228v1)
- Wild links clang (release, tmpfs) in 0.11 s with the fork and 0.14 s without. [Wild vs Mold](https://davidlattimore.github.io/posts/2026/09/18/benchmarking-wild-vs-mold.html)
- rustc raised its stack to 16 MiB and dropped the checks that grow it: instr −0.5% (183 primary), up to −2.9% (secondary). [rust#160535](https://github.com/rust-lang/rust/pull/160535)

### Inferences

**The bump arena.** About 85 lines without comments. It allocates downwards, so rounding to the alignment is one `and`.

```rust
use std::alloc::{AllocError, Allocator, Layout, alloc, dealloc, handle_alloc_error};
use std::cell::{Cell, RefCell};
use std::ptr::{NonNull, null_mut};

/// Memory that is freed all at once. It never drops what is in it.
pub struct Arena {
    /// The free part of the newest chunk. It is used from its end down.
    start: Cell<*mut u8>,
    end: Cell<*mut u8>,
    chunks: RefCell<Vec<(NonNull<u8>, Layout)>>,
}

// SAFETY: an arena can only move while nobody borrows from it, and it never touches its values again.
// It is not `Sync`: two threads would cut the same piece.
unsafe impl Send for Arena {}

impl Arena {
    pub const fn new() -> Arena {
        Arena { start: Cell::new(null_mut()), end: Cell::new(null_mut()), chunks: RefCell::new(Vec::new()) }
    }

    #[inline(always)]
    fn take(&self, layout: Layout) -> NonNull<u8> {
        if layout.size() == 0 {
            return layout.dangling_ptr();
        }
        let (start, end) = (self.start.get(), self.end.get());
        // A layout has at most `isize::MAX` bytes including its padding, and so has a chunk. So the
        // difference below cannot overflow, and its sign says whether there is room.
        let at = end.addr().wrapping_sub(layout.size()) & !(layout.align() - 1);
        if (at.wrapping_sub(start.addr()) as isize) < 0 {
            return self.take_from_new_chunk(layout);
        }
        let at = end.with_addr(at);
        self.end.set(at);
        // SAFETY: it is not below the start of a chunk, which is not null.
        unsafe { NonNull::new_unchecked(at) }
    }

    #[cold]
    #[inline(never)]
    fn take_from_new_chunk(&self, layout: Layout) -> NonNull<u8> {
        let mut chunks = self.chunks.borrow_mut();
        let size = (4096 << chunks.len().min(6)).max(layout.size());
        let Ok(whole) = Layout::from_size_align(size, layout.align().max(16)) else { handle_alloc_error(layout) };
        // SAFETY: the size is not 0.
        let Some(start) = NonNull::new(unsafe { alloc(whole) }) else { handle_alloc_error(whole) };
        chunks.push((start, whole));
        drop(chunks);
        self.start.set(start.as_ptr());
        // SAFETY: this is the end of what was just allocated.
        self.end.set(unsafe { start.as_ptr().add(size) });
        self.take(layout)
    }

    #[inline(always)]
    #[allow(clippy::mut_from_ref)] // Each call gives out other memory.
    pub fn alloc<T>(&self, value: T) -> &mut T {
        const { assert!(!std::mem::needs_drop::<T>(), "an arena never drops what is in it") };
        let at = self.take(Layout::new::<T>()).cast::<T>();
        // SAFETY: there is room for a `T`, aligned for it, and nobody else has it until `reset` or `drop`,
        // which both need the arena for themselves.
        unsafe {
            at.write(value);
            &mut *at.as_ptr()
        }
    }

    #[allow(clippy::mut_from_ref)]
    pub fn copy<T: Copy>(&self, values: &[T]) -> &mut [T] {
        let at = self.take(Layout::for_value(values)).cast::<T>();
        // SAFETY: as above, and new memory cannot overlap `values`.
        unsafe {
            at.copy_from_nonoverlapping(NonNull::from(values).cast(), values.len());
            std::slice::from_raw_parts_mut(at.as_ptr(), values.len())
        }
    }

    pub fn copy_str(&self, text: &str) -> &str {
        // SAFETY: these are the bytes of a `str`.
        unsafe { std::str::from_utf8_unchecked(self.copy(text.as_bytes())) }
    }

    /// Forgets everything, but keeps the newest chunk to use it again.
    pub fn reset(&mut self) {
        let chunks = self.chunks.get_mut();
        let Some(newest) = chunks.pop() else { return };
        chunks.drain(..).for_each(free);
        self.start.set(newest.0.as_ptr());
        // SAFETY: this is the end of the chunk.
        self.end.set(unsafe { newest.0.as_ptr().add(newest.1.size()) });
        chunks.push(newest);
    }
}

fn free((start, whole): (NonNull<u8>, Layout)) {
    // SAFETY: each chunk was allocated with this layout, and is in the list once.
    unsafe { dealloc(start.as_ptr(), whole) }
}

impl Drop for Arena {
    fn drop(&mut self) {
        self.chunks.get_mut().drain(..).for_each(free);
    }
}

// Only for `&Arena`: while somebody has one, nobody can call `reset` or drop the arena.
// SAFETY: blocks do not overlap and stay valid for as long as the reference. Nothing here unwinds:
// without memory, `handle_alloc_error` ends the process.
unsafe impl Allocator for &Arena {
    fn allocate(&self, layout: Layout) -> Result<NonNull<[u8]>, AllocError> {
        Ok(NonNull::slice_from_raw_parts(self.take(layout), layout.size()))
    }

    unsafe fn deallocate(&self, _: NonNull<u8>, _: Layout) {}
}
```

*Why it is written this way:*

- **Stacked and Tree Borrows:** chunks are kept as raw pointers. A `Box<[u8]>` or `Vec<u8>` for a chunk is the classic mistake: touching it again asserts unique access and invalidates every reference handed out before.
- **Provenance:** `with_addr` moves within the pointer it came from. A cast from `usize` would lose that.
- **Alignment:** a chunk is aligned for the largest request it is made for, so the second `take` always fits.
- **Drop:** nothing is dropped, so `alloc` refuses types that need it at compile time. Otherwise a `String` in the arena would leak silently. `Vec<T, &Arena>` drops its elements itself and is fine.
- **Send:** sound only because the arena never reads its values. `Sync` would be a data race on `end`.
- **`&Arena` is the allocator, not `Arena`:** `reset` needs `&mut`, which cannot exist while a `Vec` holds the reference.
- **Unwinding:** `handle_alloc_error` instead of `expect`, since `allocate` must not unwind.

*Does not pay*

- when the allocator below is already a bump with free lists per thread. The arena then only saves writing free lists and freeing one by one (oxc: 2× on the allocation is 0.3-0.5% on the parser);
- for vectors that grow: each growth leaves the old block behind. Collect in a reused `Vec`, then `copy` it at its exact size;
- for std's `HashMap` and `String`: the release notes for 1.100 name only `Box` and `Vec`.

*Costs* a lifetime on every type that points into it. Ids avoid that, which is why ids in a `Vec` and not references are the better default for an AST.

**Reuse one buffer:**

```rust
// fragment: the vector keeps its room between two rounds
let mut found = Vec::new();
for item in items {
    found.clear();
    collect(item, &mut found);
    out.extend_from_slice(&found);
}
```

```rust
/// The vector is empty before and after, so only its memory is passed on.
pub fn reuse<T, U>(mut old: Vec<T>) -> Vec<U> {
    const { assert!(size_of::<T>() == size_of::<U>() && align_of::<T>() == align_of::<U>()) };
    old.clear();
    old.into_iter().map(|_| unreachable!()).collect()
}
```

- `clone_from` keeps the target's room, `mem::take` moves a buffer out without a copy, and `Vec::into_iter().map().collect()` works in place if the new element fits.
- *Trap:* an in-place `collect` also keeps the **old capacity**. A result that is kept needs `shrink_to_fit` or a fresh `Vec`.

**Write into one buffer.** `format!` and `to_string` allocate, then copy, then free. `write!(out, …)` does not allocate, but still calls through `dyn Write`. For hot numbers:

```rust
use std::fmt::NumBuffer;

pub fn number(out: &mut String, n: u64) {
    out.push_str(n.format_into(&mut NumBuffer::new()));
}
```

`format!` in an error path costs no time, only code. Look at calls that run on the good path.

**Leaving without freeing.** `mem::forget` on the large structures, or `process::exit` after an explicit flush. *Pitfalls:* `BufWriter` loses its content, temporary files stay, and leak checkers complain. *Costs* nothing in a run that ends at once; never do it in a language server.

### Gaps

- No measurement found for `mem::forget` at exit in rustc or Ruff; only the linkers publish one.
- No measurement found for `Cow`, `clone_from` or `with_capacity` alone in a large program.
- Whether an arena is faster than this compiler's own allocator is unknown. It must be measured there.

## 3. Global allocators

### Takeaway

Replacing the system allocator gives about 8-12% of wall time in comparable tools, but often costs memory. The next step is huge pages: in rustc's 2026 experiment they made 69-81% of the gain. An allocator that never frees is **not** the fastest.

### Cited Findings

**Who ships what (December 2026)**

| Tool | Allocator | Source |
| --- | --- | --- |
| uv | jemalloc, on Windows mimalloc v2 | [source](https://github.com/astral-sh/uv/blob/main/crates/uv-performance-memory-allocator/src/lib.rs) |
| Ruff | jemalloc, on Windows mimalloc | [source](https://github.com/astral-sh/ruff/blob/main/crates/ruff/src/main.rs) |
| ty | jemalloc on Linux; changes to use one on Apple silicon were closed | [ruff#21975](https://github.com/astral-sh/ruff/pull/21975), [ruff#31013](https://github.com/astral-sh/ruff/pull/31013) **[closed]** |
| oxc (oxlint, oxfmt) | mimalloc, as `mimalloc-safe` | [source](https://github.com/oxc-project/oxc/blob/main/apps/oxlint/src/lib.rs) |
| mold | mimalloc | [paper §5.3](https://arxiv.org/html/2608.23228v1) |
| rustc | jemalloc (the baseline of sigmalloc below), chosen by the option `override-allocator`; mimalloc on Windows is still open | [rust#168069](https://github.com/rust-lang/rust/pull/168069) **[open]**, [rust#155617](https://github.com/rust-lang/rust/pull/155617), [rust#138764](https://github.com/rust-lang/rust/pull/138764) **[open]** |

**State of the projects**

- jemalloc is alive: 5.3.1 (2026-04-13) and 5.4.0 (2026-09-17), after a pause since 5.3.0 in 2022. [Releases](https://github.com/jemalloc/jemalloc/releases)
- mimalloc recommends v3 (3.7.3, 2026-12-22) and calls v2 "stable, legacy". [Readme](https://github.com/microsoft/mimalloc)

**Gains**

- uv, jemalloc against glibc: 974.2 → 883.1 ms, 1.10 ± 0.04×. [uv#399](https://github.com/astral-sh/uv/pull/399) `[old]`
- ty on Apple silicon, jemalloc against the system's: −7.8% wall, −10.6% CPU, −3.7% RSS. [ruff#31013](https://github.com/astral-sh/ruff/pull/31013) **[closed]**
- ty on Apple silicon, mimalloc 2.3.2 that gives nothing back at once: −12% wall, −11.1% CPU, RSS +1.4%. [ruff#30963](https://github.com/astral-sh/ruff/pull/30963) **[closed]**
- ty on Linux, mimalloc against jemalloc: 3.05-3.90% fewer instructions. [ruff#30090](https://github.com/astral-sh/ruff/pull/30090) **[closed]**
- uv with mimalloc v3: memory +26.59% to +33.37%. [uv#21014](https://github.com/astral-sh/uv/pull/21014) **[open]**
- uv with jemalloc 5.4.0: 8.4-9.2% less time, 9.8-13.9% more memory in cold installs. [uv#21838](https://github.com/astral-sh/uv/pull/21838) **[closed]**
- oxc, mimalloc v2 against v3: within noise. [oxc#22495](https://github.com/oxc-project/oxc/pull/22495) **[closed]**

**Never freeing**

- mold on Firefox: glibc 1.15 s, tbbmalloc 1.12, tcmalloc 1.09, jemalloc 1.03, **a bump pointer per thread that never frees 1.00 s and +2% memory**, mimalloc 0.89 s. lld went from 7.04 to 5.97 s with mimalloc. [paper §5.3](https://arxiv.org/html/2608.23228v1)

**Huge pages and a purpose-built allocator: sigmalloc**

All from [rust#168069](https://github.com/rust-lang/rust/pull/168069) **[open]**, marked "DO NOT MERGE", one Zen 4 machine, without PGO; no run on rustc's own benchmark machine yet. Compared with jemalloc on 4 KiB pages:

| | wall | instr | RSS |
| --- | --- | --- | --- |
| jemalloc + huge pages | −10.2% | −3.7% | +19.8% |
| mimalloc 3.5.3 + huge pages | −8.6% | −6.5% | +29.5% |
| sigmalloc + huge pages | −12.5% | −7.7% | +18.1% |

- Huge pages alone make 69-81% of the gain; L1 dTLB misses fall by 75-82%.
- Design: 48 size classes up to 8,448 bytes, per thread and class a stack of 62 pointers, **no free list inside freed blocks**, descriptors of 64 bytes kept elsewhere, 2 MiB segments in a reservation of 64 GiB. `malloc(64)` takes 13 instructions, `free` 21 (jemalloc 26 and 37).

ty measured huge pages as well: 10.4% less time on one 32-CPU host, but 1.8% and 0.9% on another; page faults −58 to −63%, memory +0.6 to +2.1%. [ruff#30945](https://github.com/astral-sh/ruff/pull/30945) **[closed]**

- The global allocator may use thread-locals and `std::thread` since 1.93. [rust#144465](https://github.com/rust-lang/rust/pull/144465)

### Inferences

- **An allocator with size classes and a free list per thread is the right shape.** mold's never-freeing one lost, probably since reused blocks are still in the cache and fresh pages cost a fault each. I would not remove reuse.
- **Huge pages are the one large idea left there.** On Linux it is one call after a piece is reserved. It only works if pieces are aligned to 2 MiB:

```rust
// fragment, Linux on x86-64 or arm64 with 4 KiB pages
const MADV_HUGEPAGE: i32 = 14;
// SAFETY: this range was reserved by `mmap` and belongs to nobody else. It is only advice.
unsafe { madvise(piece, 2 << 20, MADV_HUGEPAGE) };
```

  - *Why:* one fault and one TLB entry for 2 MiB instead of 512.
  - *Does not pay* for small runs that touch a fraction of a piece: the kernel clears all 2 MiB. Ask only from the second or third piece of a thread on.
  - *Costs* memory (+18-20% in rustc, +0.6-2.1% in ty), and time when memory is fragmented.
  - macOS has 16 KiB pages on Apple silicon and no such advice, so expect nothing there.
- **A free list inside the freed block** (the usual design) reads the block again when it is handed out, which is a miss if it went cold. sigmalloc avoids it with an array of pointers per class. For LIFO reuse the block is usually still warm, so I would measure this second. Cost: about 500 bytes per class and thread.
- **Own version:** 200-400 lines. *Pitfalls:* a block freed by another thread than the one that allocated it; `realloc` across classes; alignments above 16; thread-locals with a destructor while a thread ends; and memory that one thread frees and only another could use.
- `with_capacity`, shrinking and size classes interact: a request just above a class wastes the rest of the next one. Choose block sizes that fill a class.

### Gaps

- The story that jemalloc was archived in 2025 and continued by Meta was not verified. The releases above show the state now.
- No numbers found for snmalloc in a Rust tool (0.7.6 is from 2026-10-02).
- No measurement found for huge pages or "superpages" in a compiler on macOS.

## 4. Hashing and maps

### Takeaway

First replace maps by columns where keys are dense. Then hash once instead of twice, size tables ahead, and use a fast hash with a proper finish. Changing the hash function alone gives well below 1% in rustc.

### Cited Findings

- rustc-hash 2 replaced the old rotate-xor-multiply by a polynomial `hash = (hash + i) * K` with a final rotation, and hashes strings like wyhash, with overlapping loads. Reasons given: version 1 is "relatively slow for longer strings" and has "no finalization". [rustc-hash#37](https://github.com/rust-lang/rustc-hash/pull/37), [source](https://github.com/rust-lang/rustc-hash/blob/master/src/lib.rs)
- In rustc it gave mean instr −0.1% (between −0.5% and +0.2%) on primary benchmarks. [rust#131949](https://github.com/rust-lang/rust/pull/131949)
- rustc's string interner was rewritten on a raw `HashTable` to avoid hashing twice: primary −0.5% (6), secondary −0.4% (best −1.8%). [rust#157252](https://github.com/rust-lang/rust/pull/157252)
- Keeping a 32-bit hash in rustc's interners: −1.24% wall locally, +0.65% RSS, but instr +0.4% in the official run. [rust#168202](https://github.com/rust-lang/rust/pull/168202) **[open]**
- foldhash's own table, in ns, Rust 1.80.1 on a Xeon. [foldhash](https://github.com/orlp/foldhash)

| | fxhash | foldhash-f | SipHash (std) |
| --- | --- | --- | --- |
| u64, lookup that hits | 2.64 | 3.04 | 12.65 |
| English word, hash only | 3.24 | 2.63 | 11.87 |
| string, lookup that hits | 8.28 | 8.62 | 21.35 |
| geometric mean of all | 7.56 | 6.21 | 28.70 |

- hashbrown uses foldhash by default since 0.15 (0.2 since 0.16). [#563](https://github.com/rust-lang/hashbrown/pull/563), [#641](https://github.com/rust-lang/hashbrown/pull/641)
- A full table is slow for misses: 2,844 ns at low load against 11,827 ns near the limit. [hashbrown#639](https://github.com/rust-lang/hashbrown/pull/639)
- Growing a small map rehashes needlessly; the fix saves 21-51% for maps of 4-14 entries. [hashbrown#779](https://github.com/rust-lang/hashbrown/pull/779) **[open]**
- std's `raw_entry` will not come: its tracking issue was closed on 2025-03-13. [rust#56167](https://github.com/rust-lang/rust/issues/56167)
- Queries keyed by a local id without hashing: mean wall −1.20%. [rust#119977](https://github.com/rust-lang/rust/pull/119977), [March 2024](https://nnethercote.github.io/2024/03/06/how-to-speed-up-the-rust-compiler-in-march-2024.html)
- One remembered entry in front of the table for parent spans: more than 4% in the best case. [rust#163628](https://github.com/rust-lang/rust/pull/163628)
- **Removing** a cache that no longer paid: 3% in the best case. [rust#166384](https://github.com/rust-lang/rust/pull/166384), [December 2026](https://nnethercote.github.io/2026/12/22/how-to-speed-up-the-rust-compiler-in-december-2026.html)
- mold estimates the number of distinct strings first and sizes the shared table once. [paper §4.3](https://arxiv.org/html/2608.23228v1)

### Inferences

**Hash once.** `get` followed by `insert` hashes and probes twice for each new key. With a key that is `Copy`, std's `entry` is enough:

```rust
// fragment
match self.ids.entry(text) {
    Entry::Occupied(at) => *at.get(),
    Entry::Vacant(at) => *at.insert(add(&mut self.names, text)),
}
```

- *Pays* where most keys are new. In an interner most lookups hit, so expect little, as in rustc.
- For keys that must be built first (`String`), std has no way around it. An own table that stores `(hash: u32, id: u32)` and compares through the id is about 60 safe lines, and has 8 bytes per entry instead of 24 for `(&str, u32)`.

**An own string hash, about 40 lines**, in the design of rustc-hash 2. Its quality was not measured, only that lengths 0-69 give different values:

```rust
pub fn hash(bytes: &[u8]) -> u64 {
    fn mix(a: u64, b: u64) -> u64 {
        let full = a as u128 * b as u128;
        full as u64 ^ (full >> 64) as u64
    }
    let (mut a, mut b) = (0x243f6a8885a308d3, 0x13198a2e03707344);
    if let (Some(first), Some(last)) = (bytes.first_chunk::<8>(), bytes.last_chunk::<8>()) {
        let mut rest = bytes;
        while let Some((block, after)) = rest.split_first_chunk::<16>()
            && !after.is_empty()
        {
            let (words, _) = block.as_chunks::<8>();
            let [x, y] = [words[0], words[1]].map(u64::from_le_bytes);
            (a, b) = (b, mix(a ^ x, 0xa4093822299f31d0 ^ y));
            rest = after;
        }
        if let Some(end) = bytes.last_chunk::<16>() {
            let (words, _) = end.as_chunks::<8>();
            a ^= u64::from_le_bytes(words[0]);
            b ^= u64::from_le_bytes(words[1]);
        } else {
            a ^= u64::from_le_bytes(*first);
            b ^= u64::from_le_bytes(*last);
        }
    } else if let (Some(first), Some(last)) = (bytes.first_chunk::<4>(), bytes.last_chunk::<4>()) {
        a ^= u32::from_le_bytes(*first) as u64;
        b ^= u32::from_le_bytes(*last) as u64;
    } else if let [first, .., last] | [first @ last] = bytes {
        a ^= *first as u64;
        b ^= (*last as u64) << 8 | bytes[bytes.len() / 2] as u64;
    }
    mix(a, b) ^ bytes.len() as u64
}
```

- *Why:* a tail copied with a variable length is a call to `memcpy` or a byte loop. Two overlapping loads of fixed size cover it without a branch on each byte. A 64×64→128 multiplication mixes 16 bytes at once.
- *Pitfall:* hashing a `str` through `Hash` also calls `write_u8(0xff)`. Without an own `write_u8`, that is one more pass through the general `write`.
- *Pitfall:* hashbrown takes the group from the low bits and a 7-bit tag from the top ones. After a multiplication only the high bits are good, hence the final rotation. Keys that are multiples of 2ⁿ show this first.
- *Do not use* for keys that an attacker chooses, such as names in requests.

**Column, sorted vector or map?**

| Keys | Use |
| --- | --- |
| dense ids, most have a value | `Column<K, V>` |
| dense ids, only membership | bit set |
| up to about 8 entries | a `Vec` and a linear search |
| built once, then only read | sorted `Vec` with `binary_search` |
| anything else | map with a fast hash and `with_capacity` |

A scope can be one `Vec` of names with a mark per level instead of a map per scope: leaving a scope is `truncate`, and nothing is allocated.

### Gaps

- No measurement found for sorted vectors against maps in a compiler from 2024-2026. The limits in the table are my rule of thumb.
- No measurement found for `entry_ref`.

## 5. Bounds checks and vectors in safe Rust

### Takeaway

Bounds checks rarely matter as such, about 0-5% for whole programs. They matter where they stop a loop from being vectorized. Sentinels and fixed-size blocks remove them without `unsafe`.

### Cited Findings

- Readyset removed all bounds checks: "the cost of pervasive runtime bounds checking is negligible". Explicit `get_unchecked` was not faster (28.583 → 33.271 ms), and neither was a patched compiler (30.858 ms). [Readyset, 2022-11-30](https://readyset.io/blog/bounds-checks) `[old]`
- `slice::Iter::next`, simplified so that it inlines: mean cycles −0.34%. [rust#136771](https://github.com/rust-lang/rust/pull/136771)
- oxc pads sources with 64 NUL bytes, so that the lexer reads ahead without checks and 0 marks the end. [oxc#29765](https://github.com/oxc-project/oxc/pull/29765) **[open]**, [oxc#31125](https://github.com/oxc-project/oxc/pull/31125) **[open]**
- oxc's SIMD lexer (AVX2, Neon, Wasm) classified bytes on demand: `checker.js` 0.605 → 0.576 ns per byte on an M4 Pro. [oxc#31390](https://github.com/oxc-project/oxc/pull/31390) **[open]**. Writing spans with shuffles gave about 3%, one table for keywords about 2%. [oxc#32104](https://github.com/oxc-project/oxc/pull/32104), [oxc#32231](https://github.com/oxc-project/oxc/pull/32231)
- `include_str!` got "big wins" from `memchr` and a loop that vectorizes. [rust#167666](https://github.com/rust-lang/rust/pull/167666), [December 2026](https://nnethercote.github.io/2026/12/22/how-to-speed-up-the-rust-compiler-in-december-2026.html)
- oxc copies pointer, length and capacity into locals before a loop, and passes slices to a helper to get `noalias`. [oxc#30827](https://github.com/oxc-project/oxc/pull/30827)

**State of SIMD**

- `std::simd` is still nightly only. [std::simd](https://doc.rust-lang.org/std/simd/), [tracking issue](https://github.com/rust-lang/rust/issues/86656)
- Stable, from the [release notes](https://github.com/rust-lang/rust/blob/main/RELEASES.md): `#[target_feature]` on safe functions (1.86), `as_chunks` (1.88), AVX-512 (1.89), `array_windows` (1.94), Neon dot product and `algebraic_*` floats (1.98).
- `#[inline(always)]` together with `#[target_feature]` came with 1.101. [rust#162460](https://github.com/rust-lang/rust/pull/162460)
- `str::contains` has a Neon path since 1.95. [rust#152176](https://github.com/rust-lang/rust/pull/152176)

### Inferences

**Fixed-size blocks.** The length is in the type, so there is nothing to check and LLVM can use whole vectors:

```rust
pub fn newlines(text: &[u8]) -> usize {
    let (blocks, rest) = text.as_chunks::<64>();
    let count = |bytes: &[u8]| bytes.iter().map(|b| (*b == b'\n') as u8).sum::<u8>() as usize;
    blocks.iter().map(|block| count(block)).sum::<usize>() + count(rest)
}
```

- A sum of at most 64 in a `u8` cannot overflow and lets one vector hold 16 counters instead of 2.

**Say the length once:**

```rust
pub fn dot(a: &[f32], b: &[f32]) -> f32 {
    let b = &b[..a.len()];
    let mut sum = 0.0;
    for i in 0..a.len() {
        sum += a[i] * b[i];
    }
    sum
}
```

- One check ahead of the loop replaces one per round. `assert!(b.len() >= a.len())` does the same.
- The sum of floats is still not vectorized, because that would change the rounding. `algebraic_add` and `algebraic_mul` (1.98) allow it, with a result that may differ between builds.

**What stops vectorizing:** an early exit, a call that is not inlined, a panic whose order matters, and a pointer that is read again since a write could have changed it.

**A sentinel in the lexer.** With at least one 0 behind the text, `peek` needs no "is this the end" question: 0 has its own class in the table.

- *In safe Rust* the check stays (`bytes[at]`), and only the `Option` disappears. Without a check it needs `unsafe` and the invariant that no path goes past a 0.
- *Costs:* a real NUL in a source must still be told from the end, and the buffer must be padded. So read into a buffer with room for it; do not copy the text for this.
- Skipping blanks, comments, names and string bodies in blocks of 16 or 32 is where SIMD pays. A complete bitmap lexer only makes sense if lexing has a real share of the time.

**Runtime dispatch:** ask `is_x86_feature_detected!` once per large job, not per call. On Apple silicon Neon is always there, so none is needed.

**`get_unchecked`:** use it only where a profile shows the check and a safe form does not remove it. *Costs* a proof that every later change must keep.

### Gaps

- No measurement found for the padded lexer in oxc's PRs, nor for Biome's bulk lexer ([#12759](https://github.com/biomejs/biome/pull/12759) **[open]**).
- A widely shared article on avoiding bounds checks (Shnatsel, on Medium) could not be read.

## 6. Code layout, generics, build settings

### Takeaway

If fat LTO, `codegen-units = 1` and `panic = "abort"` are already on, **PGO is the largest step left**: 8.3% on macOS ARM64 and 14.0% on Linux x86-64 in Ruff. BOLT on top was not worth shipping.

### Cited Findings

**PGO**

| Tool | Gain | Size | Source |
| --- | --- | --- | --- |
| Ruff, Linux x64 | check 14.0%, format 8.3% faster | −6.2% | [ruff#27570](https://github.com/astral-sh/ruff/pull/27570) |
| Ruff, macOS ARM64 | check 8.3%, format 5.4% faster | −1.1% | [ruff#27572](https://github.com/astral-sh/ruff/pull/27572) |
| Biome, M1 Max | JS 7.18%, TS 6.85%, mixed 14.63% faster | −22.04% | [biome#13837](https://github.com/biomejs/biome/pull/13837) **[open]** |
| Clippy | up to 18% | | [rust#159642](https://github.com/rust-lang/rust/pull/159642) |
| rustdoc | mean −2.85% | | [rust#159091](https://github.com/rust-lang/rust/pull/159091) |
| rustc, ARM64 Linux | 10-20% | | [rust#133807](https://github.com/rust-lang/rust/pull/133807) |

- Cost in Ruff: the pipeline went from 7m22s to 15m14s. [ruff#27570](https://github.com/astral-sh/ruff/pull/27570). Thin LTO for the training build cut one from 738.02 to 338.26 s at the same speed. [ruff#29271](https://github.com/astral-sh/ruff/pull/29271)
- Biome saw that short training slows workloads that were not trained. [biome#13837](https://github.com/biomejs/biome/pull/13837) **[open]**
- uv ships PGO for macOS ARM64 since August 2026. [uv#21002](https://github.com/astral-sh/uv/pull/21002)
- BOLT after PGO and fat LTO in Ruff: x64 1.24% wall at +4.93% size [ruff#27588](https://github.com/astral-sh/ruff/pull/27588) **[closed]**; ARM64 0.08% wall at +11.2% size [ruff#27575](https://github.com/astral-sh/ruff/pull/27575) **[closed]**.

**Settings**

- The Performance Book: LTO "can improve runtime speed by 10-20% or more", PGO "10% or more", `panic = "abort"` "slightly". [Build configuration](https://nnethercote.github.io/perf-book/build-configuration.html)
- One codegen unit for rustc: mean wall −1.57%, RSS −1.96%. [rust#115554](https://github.com/rust-lang/rust/pull/115554) `[old]`
- LLVM 23 in rustc: mean wall −1.2%. [rust#158734](https://github.com/rust-lang/rust/pull/158734)

**Inlining, cold code, dispatch**

- `#[inline]` on derived `Debug`: mean wall −1.33%, binary −1.32%. [rust#117727](https://github.com/rust-lang/rust/pull/117727) `[old]`, numbers from [March 2024](https://nnethercote.github.io/2024/03/06/how-to-speed-up-the-rust-compiler-in-march-2024.html)
- The opposite for large ones: one `#[inline(never)]` formatter per rule group saves Biome 746 KB (0.99%). [biome#13835](https://github.com/biomejs/biome/pull/13835) **[open]**
- One shared JSON reader instead of one per crate: −3.62 MB (4.82%). [biome#13834](https://github.com/biomejs/biome/pull/13834) **[open]**
- Clippy called 230 lints through `dyn` for every node, mostly to run empty functions. [rust#157762](https://github.com/rust-lang/rust/pull/157762) **[closed]**. Combining them statically ([#17124](https://github.com/rust-lang/rust-clippy/pull/17124), [#17132](https://github.com/rust-lang/rust-clippy/pull/17132)) took 10-30% off the time and 20-80% off the mispredicted branches. [Measurement](https://github.com/rust-lang/rust/pull/157762#issuecomment-4689980052)
- `cold_path` is stable since 1.95, `#[optimize(size)]` since 1.101 ([rust#157273](https://github.com/rust-lang/rust/pull/157273)). `likely` and `unlikely` are not; their issue is open. [rust#151619](https://github.com/rust-lang/rust/issues/151619)

**Compile time of the compiler itself**

- lld is the default linker on x86-64 Linux since 1.90: ripgrep's incremental link 7× shorter, −40% in total. [Rust blog](https://blog.rust-lang.org/2025/09/01/rust-lld-on-1.90.0-stable/)
- The parallel front end is on by default on nightly with 2 threads (`check` −21.95%); with 8 threads −44.23%. Stable is still sequential. [Rust blog, 2026-11-16](https://blog.rust-lang.org/2026/11/16/enabling-parallel-frontend-on-nightly/)
- Making Cranelift ready for production was closed as a goal without funding; a new goal aims at 2× in the backend. [#397](https://github.com/rust-lang/goals/issues/397), [#639](https://github.com/rust-lang/goals/issues/639)
- `build-std` is still nightly. [goals#274](https://github.com/rust-lang/goals/issues/274)
- 39% less code from Bevy's `Reflect` derive: `cargo check` −16%, peak memory −5%. [December 2025](https://nnethercote.github.io/2025/12/05/how-to-speed-up-the-rust-compiler-in-december-2025.html)
- macOS scans each new binary at its first start. With the terminal set as a developer tool, rustc's `tests/ui` took 3m33s instead of 9m42s. [Nethercote, 2025-09-04](https://nnethercote.github.io/2025/09/04/faster-rust-builds-on-mac.html)

### Inferences

**PGO for a compiler.** The profile tells LLVM which branches are taken, what to inline and what to move out of the way. A compiler has a flat profile and many branches, so it gains more than a program with one hot loop.

```sh
# fragment; llvm-profdata must fit rustc's LLVM (rustup component `llvm-tools`)
RUSTFLAGS="-Cprofile-generate=/tmp/pgo" cargo build --release --target aarch64-apple-darwin
# run the training programs with target/aarch64-apple-darwin/release/<tool>, then:
llvm-profdata merge -o /tmp/merged.profdata /tmp/pgo
RUSTFLAGS="-Cprofile-use=/tmp/merged.profdata" cargo build --release --target aarch64-apple-darwin
```

- `--target` keeps the flags away from build scripts.
- Train with what users do: check, build, run, and **errors** too. Measure with other programs than the trained ones.
- A profile is written when the process ends. A tool that leaves through `exec` or `_exit` writes none, so training needs a normal end.
- *Costs* a second build, a training set to look after, and a profile per target. Cross-compiled targets cannot be trained on the build machine.

**Cold code out of the way:**

```rust
use std::hint::cold_path;

pub fn parse(digits: &[u8]) -> Option<u32> {
    digits.iter().try_fold(0u32, |n, d| {
        if !d.is_ascii_digit() {
            cold_path();
            return None;
        }
        n.checked_mul(10)?.checked_add((d - b'0') as u32)
    })
}
```

- For building a message, a separate `#[cold] #[inline(never)]` function is better: it also removes the stack room and saved registers from the hot function. PGO finds most of this by itself, so do PGO first.

**The inner function** keeps one copy of the body, however many types call it:

```rust
pub fn read<P: AsRef<std::path::Path>>(path: P) -> std::io::Result<Vec<u8>> {
    fn inner(path: &std::path::Path) -> std::io::Result<Vec<u8>> {
        std::fs::read(path)
    }
    inner(path.as_ref())
}
```

**`dyn` or generics?** Generic where the callee is tiny and in a loop; `dyn` where it does much work or has many types. Clippy shows the third way: do not call what does nothing.

**`target-cpu`:** the default for Apple silicon already assumes an M1. For x86-64 a distributed binary must stay with the base level; use runtime dispatch in the few places that gain.

**`opt-level = "s"`** for crates that only talk to people (help, messages) can be set by `[profile.release.package.<name>]`. With fat LTO, the attribute of each function stays in force.

### Gaps

- No measurement found from 2024-2026 for `target-cpu`, `-Zshare-generics` or `opt-level = 2` against `3` in such tools.
- No measurement found for `cold_path` in a real program.

## 7. Threads

### Takeaway

For independent files, a shared counter over the largest files first is enough, and needs neither a crate nor locks. Expect small gains from cleverer schedulers: Ruff's came out at 1.6-1.9% and were not merged.

### Cited Findings

- ty handed out files by size through one atomic counter: 1.9% and 1.6% less wall time on two 32-CPU machines; the wait for the last file fell from 67 to 4 ms and from 31 to 3 ms. [ruff#30985](https://github.com/astral-sh/ruff/pull/30985) **[closed]**
- The same by a clever order for Rayon: "no reliable speedup". [ruff#31069](https://github.com/astral-sh/ruff/pull/31069) **[closed]**
- Up to 16 files per task instead of one: CPU time −1.2% to −1.7%. [ruff#25947](https://github.com/astral-sh/ruff/pull/25947) **[closed]**
- mold, Firefox, 0.91 s in parallel. Doing one pass serially costs: copying the output +542%, symbols +125%, garbage collection +114%, build id +62%, parsing +52%, relocations +43%, strings +40%. "No single optimization dominates". It uses 32 threads at most. [mold paper](https://arxiv.org/html/2608.23228v1)
- Wild compared three ways to walk a graph with Rayon. Scoped spawning allocates for each task but composes; a channel with `par_bridge` allocates less and can deadlock when nested. It went back to scoped spawning, without numbers. [Graph algorithms in Rayon](https://davidlattimore.github.io/posts/2025/11/27/graph-algorithms-in-rayon.html)
- Wild gives each thread its own part of one output with `split_off_mut`, and turns a `Vec<Id>` into a `Vec<AtomicId>` in place for the parallel phase. [Performance tricks](https://davidlattimore.github.io/posts/2025/09/02/rustforge-wild-performance-tricks.html)
- crossbeam pads to 128 bytes on x86-64 and aarch64: Intel fetches lines in pairs, and large ARM cores have lines of 128 bytes. [`CachePadded`](https://github.com/crossbeam-rs/crossbeam/blob/master/crossbeam-utils/src/cache_padded.rs)

### Inferences

**A queue without a crate:**

```rust
pub fn fan_out<T: Sync, R: Send>(items: &[T], work: impl Fn(&T) -> R + Sync) -> Vec<(usize, R)> {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let next = AtomicUsize::new(0);
    let count = std::thread::available_parallelism().map_or(1, |n| n.get()).min(items.len());
    let run = || {
        let mut own = Vec::new();
        while let at = next.fetch_add(1, Ordering::Relaxed) && let Some(item) = items.get(at) {
            own.push((at, work(item)));
        }
        own
    };
    let mut all = std::thread::scope(|s| {
        let others: Vec<_> = (1..count).map(|_| s.spawn(run)).collect();
        let mut all = run();
        others.into_iter().for_each(|other| all.extend(other.join().unwrap()));
        all
    });
    all.sort_unstable_by_key(|(at, _)| *at);
    all
}
```

- Sort `items` by size first, the largest in front, as ty did.
- Each thread has its own `Vec`, so nobody writes into the line of another. The final sort makes the output independent of the order of work, which a compiler needs for repeatable builds.
- *Does not pay* below some hundred microseconds of work: starting a thread costs tens of microseconds. Start as many as there is work for.
- `Relaxed` is enough: the counter only hands out numbers, and joining the threads makes their results visible.

**False sharing:** `#[repr(align(128))] struct Padded<T>(T);` for counters and queue heads that different threads write. *Costs* 128 bytes each. Do not use it for data that is only read.

**Per-thread pools, merged at the end:** ids of thread *n* get an offset, or an id carries the thread's number. Merging copies everything once. The better cut is by module, with one pool per file that is never merged.

**Sharded maps:** take the shard from hash bits that the table does not use itself, or each shard clusters. They help only when many threads *write*. For names, a table per thread and one shared, read-only start has no contention at all.

### Gaps

- `parking_lot` against std's locks: only results before 2024 or without a date found, and they [contradict each other](https://users.rust-lang.org/t/which-mutex-to-use-parking-lot-or-std-sync/85060). Without a crate, std's locks are the choice anyway.
- No measurement found for false sharing on Apple silicon, nor for sharded maps in a compiler.

## 8. Reading and writing files

### Takeaway

For many small files in the page cache: `read` into a buffer of exact size, on a few threads. `mmap` pays for single large files, io_uring for cold disks with many requests at once. When writing large outputs on Linux, `fallocate` and huge pages matter more than either.

### Cited Findings

**`mmap` or `read`**

- ripgrep uses memory maps only for at most 10 paths that are all files, and by default never on macOS: "I guess memory maps on macOS aren't great." [`hiargs.rs`](https://github.com/BurntSushi/ripgrep/blob/master/crates/core/flags/hiargs.rs), [`mmap.rs`](https://github.com/BurntSushi/ripgrep/blob/master/crates/searcher/src/searcher/mmap.rs)
- For one explicit file on an M1, maps were faster: 0.0658 → 0.0572 s, and 0.0421 → 0.0271 s without a match. [ripgrep#3340](https://github.com/BurntSushi/ripgrep/pull/3340) **[closed]**
- ripgrep's comments name the danger: `SIGBUS` if the file is cut while it is read. [`hiargs.rs`](https://github.com/BurntSushi/ripgrep/blob/master/crates/core/flags/hiargs.rs)

**io_uring**

- Reads from the page cache: threads with `pread` about 46 GB/s, one thread about 8, io_uring about 7. Random 4 KiB reads past the cache: io_uring with 128 requests 34.3× one `pread` thread; 24 threads 19.9×. [io-uring-bench](https://github.com/nazq/io-uring-bench)
- Hashing 328,155 files: a Rayon pool 38,295 ms, io_uring 39,651 ms, batched 45,088 ms with one thread; 19,548 / 21,022 / 23,976 ms in the second setup. [Rust forum](https://users.rust-lang.org/t/help-understanding-why-io-uring-io-performs-worse-than-stdlib-in-a-thread-pool/97853) `[old]`

**Writing**

- `MADV_HUGEPAGE` on mold's output: the copy 3.1× faster, 1.46 → 0.89 s in total. `fallocate` ahead of mapping: the copy 3.5× faster, 1.46 → 0.89 s. Overwriting an existing output saves about 0.3 s for 4.5 GiB. [mold paper](https://arxiv.org/html/2608.23228v1)
- Many renames over existing files in one ext4 folder contend: 500 files took 534.7-603.9 ms, and 19.8-21.1 ms with the write-back moved out of the rename. [uv#22057](https://github.com/astral-sh/uv/pull/22057) **[open]**

### Inferences

- **`read` with the known size:** `fs::read` asks for the size, allocates once and reads. If the size is known already, one buffer per thread saves the allocation too; add the padding for the lexer there.
- **Why maps lose for small files:** two more system calls, a fault per page, and an unmap that must tell the other cores.
- **Metadata often costs more than content.** Ask `metadata` on the open file instead of the path, read folders once, and keep "not found" too.
- **A cache of compiled files** hits the uv case if it replaces files in one folder: write new names (such as the content's hash) rather than over old ones.
- io_uring is not worth its complexity for a compiler that reads a few hundred cached files, and does not exist on macOS.

### Gaps

- No use or measurement of io_uring found in the titles of pull requests of rustc, Ruff or uv.
- No measurement found for `open` and `stat` through io_uring, nor for `fallocate`-like calls on APFS.

## 9. What changed in Rust, late 2024 to December 2026

### Takeaway

For this subject the important ones are the stable `Allocator` (1.100), `format_into` (1.98), `cold_path` (1.95), `as_chunks` (1.88) and the new sorts (1.81). Polonius, the new trait solver, `std::simd` and `likely` are not stable.

### Cited Findings

All from the [release notes](https://github.com/rust-lang/rust/blob/main/RELEASES.md) unless another link is given.

| Version | Date | What matters here |
| --- | --- | --- |
| 1.81 | 2024-09-05 | new sorts [#124032](https://github.com/rust-lang/rust/pull/124032); they may panic if `Ord` is not a total order |
| 1.82 | 2024-10-17 | new binary search without unpredictable branches [#128254](https://github.com/rust-lang/rust/pull/128254); `is_sorted`, `Box::new_uninit` |
| 1.84 | 2025-01-09 | strict provenance (`with_addr`) |
| 1.85 | 2025-02-20 | edition 2024 |
| 1.86 | 2025-04-03 | `get_disjoint_mut` for slices and `HashMap`; `#[target_feature]` on safe functions |
| 1.87 | 2025-05-15 | `Vec::extract_if` |
| 1.88 | 2025-06-26 | `as_chunks`, `HashMap::extract_if`, let chains |
| 1.89 | 2025-08-07 | AVX-512 |
| 1.90 | 2025-09-18 | lld by default on x86-64 Linux |
| 1.93 | 2026-01-22 | thread-locals in the global allocator; std no longer specializes on `Copy`, which "may result in some performance regressions" |
| 1.94 | 2026-03-05 | `array_windows` |
| 1.95 | 2026-04-16 | `cold_path`, `Layout::dangling_ptr`, `Vec::push_mut`, Neon in `str::contains` |
| 1.97 | 2026-07-09 | `lowest_one`, `highest_one`, `bit_width`; v0 symbol names; other enum encodings |
| 1.98 | 2026-08-20 | `format_into`, `algebraic_*` floats, `Atomic::from_mut_slice` |
| 1.99 | 2026-10-01 | LLVM 23; loops over `a..=b` are optimized [#155114](https://github.com/rust-lang/rust/pull/155114) |
| 1.100 | 2026-11-12 | `Allocator`, `Vec::new_in`, `Box::new_in`; `-Cprofile-sample-use` |
| 1.101 | 2026-12-24 | `#[optimize]`; `#[inline(always)]` with `#[target_feature]`; `into_boxed_slice` in place if full |

- The new sorts: more than 2× on random data, and about 13× to 17× on inputs with many equal values. [Design document of driftsort](https://github.com/Voultapher/sort-research-rs/blob/main/writeup/driftsort_introduction/text.md)
- Polonius Alpha is on in nightly since August 2026. [Rust blog](https://blog.rust-lang.org/2026/08/04/enabling-polonius-alpha-on-nightly/). Its stabilization was proposed on 2026-12-21. [rust#167995](https://github.com/rust-lang/rust/pull/167995) **[open]**
- The new trait solver is on in nightly since 2026-08-21. [Rust blog](https://blog.rust-lang.org/2026/08/21/enabling-next-solver-on-nightly/)
- Work on exact float formatting (up to −64.61% in one benchmark) and fixes to float parsing are not merged. [rust#166696](https://github.com/rust-lang/rust/pull/166696) **[open]**, [rust#164331](https://github.com/rust-lang/rust/pull/164331) **[open]**

### Inferences

- **1.93 is worth one check:** `extend` or `collect` from an iterator of `Copy` values may have lost its `memcpy`. `extend_from_slice` and `copy_from_slice` say it directly.
- `sort_unstable` needs no memory. Use the stable one only where equal keys must keep their order.
- `get_disjoint_mut` and `split_off_mut` replace many cases of "take it out, change it, put it back".
- With Polonius, "look it up, or insert and return a reference" will compile without a second lookup. Until then: ids instead of references, or `entry`.
- v0 names mean that old profilers may show mangled ones.

### Gaps

- No change to the shortest float printing or to the speed of float parsing was found in the release notes since 1.81.
- I found no list of the std functions that lost their `Copy` specialization in 1.93.

## 10. Measuring

### Takeaway

Instructions are repeatable and right for "less work"; they mislead for layout, allocators and huge pages. There, use cycles, cache misses and time in alternating pairs, as the newest changes of rustc and Ruff do.

### Cited Findings

- rustc-perf calls a result significant if its change lies beyond the third quartile plus a multiple of the interquartile range of earlier changes. The formula in the text has 3, the prose 1.5. [comparison-analysis.md](https://github.com/rust-lang/rustc-perf/blob/main/docs/comparison-analysis.md)
- Instruction counts are "our most reliable metric", wall time "the true metric" but noisy. [Nethercote, December 2025](https://nnethercote.github.io/2025/12/05/how-to-speed-up-the-rust-compiler-in-december-2025.html)
- Cases where the two disagree: `Expr` in 64 bytes (instr +0.4%, cycles −1.6%) [rust#158720](https://github.com/rust-lang/rust/pull/158720); cached hashes (instr +0.4%, local wall −1.24%) [rust#168202](https://github.com/rust-lang/rust/pull/168202) **[open]**.
- rustc's profile is "incredibly flat", with 1-2% for the hottest functions. [March 2024](https://nnethercote.github.io/2024/03/06/how-to-speed-up-the-rust-compiler-in-march-2024.html)
- Large single gains still came from algorithms: another order in data-flow analysis cut 1.5 million calls to 90,000 and about 30% of the time for one crate. [rust#160193](https://github.com/rust-lang/rust/pull/160193). Sorting by a short key instead of rendered HTML gave more than 6% in rustdoc. [rust#157179](https://github.com/rust-lang/rust/pull/157179)
- Results can depend on the machine: the same huge-page change gave 10.4% on one host and 0.9-1.8% on another. [ruff#30945](https://github.com/astral-sh/ruff/pull/30945) **[closed]**
- Miri checks Stacked Borrows by default and Tree Borrows with `-Zmiri-tree-borrows`. [Miri](https://github.com/rust-lang/miri)

**Tools (December 2026)**

| Tool | For | State |
| --- | --- | --- |
| [gungraun](https://github.com/gungraun/gungraun) (was iai-callgrind) | instructions and cache of one function, stable in CI | 0.20.2, 2026-12-22 |
| [criterion](https://github.com/criterion-rs/criterion.rs) | time of one function, with statistics | 0.8.2, 2026-02-04, new home |
| [divan](https://github.com/nvzqz/divan) | the same, smaller; counts allocations | last change 2026-07-19 |
| [samply](https://github.com/mstange/samply) | sampling on macOS and Linux, shown in Firefox's profiler | 0.13.1, 2025-02 |
| [cargo-show-asm](https://github.com/pacak/cargo-show-asm) | assembly of one function | active |
| [cargo-pgo](https://github.com/Kobzol/cargo-pgo) | PGO and BOLT | 0.3.0, 2026-01-25 |

### Inferences

- **Which number for which change:**

| Change | Judge by |
| --- | --- |
| less work, fewer calls | instructions |
| size of types, columns, ids | L1d misses, cycles |
| allocator, huge pages | time, page faults, RSS |
| inlining, PGO | cycles, L1i misses, time |
| threads | time and CPU time together |

- These tools run beside the compiler, so they do not break the rule against dependencies. Valgrind-based ones (gungraun, DHAT) need Linux in practice; on a Mac with Apple silicon use samply and the project's own profiler.
- With a flat profile, ten changes of 0.5% are normal. Each needs a measurement that can show 0.5%, or it is a guess.

**Order I suggest for this compiler (conclusion, to be checked by measurement)**

It already has typed pools, small nodes with size assertions, interned names, an own allocator, a large stack, LTO, one codegen unit and `panic = "abort"`. What is left, by expected gain against effort:

1. **PGO in the release build.** 5-14% in tools of the same kind, no change of code.
2. **Huge pages on Linux** for the allocator's 2 MiB pieces, from the second or third on. Up to 10% there, nothing on macOS.
3. **Columns instead of maps** where the key is a dense number. Several maps of the checker are keyed by `usize` or a type id.
4. **Fewer `format!` calls on the good path** of code generation: `write!` and `format_into` into one buffer.
5. **Spans in their own column**, nodes of 16 bytes. About 7% in Ruff together with everything else in that change, and the largest effort here.
6. **The interner:** hash once, overlapping loads for the tail, own `write_u8`. About 0.5% in rustc.
7. **The lexer:** a sentinel, then blocks for blanks, comments and strings, if lexing shows up in the profile.

Not worth it by this evidence: BOLT, small vectors, an allocator that never frees, io_uring, `get_unchecked` everywhere, `mmap` for sources.

### Gaps

- None of these gains was measured on this compiler.
- No source found that gives the smallest change Ruff's or uv's benchmarks can reliably show.
