# The most efficient known designs for a runtime and standard library (state: December 2026)

How to read this: "Cited Findings" is what sources say, with who measured it. "Inferences" is what I conclude for the runtime in question. Facts about that runtime come from its own files (`docs/performance.md`, `docs/research/*.md`, `BENCHMARKS.md`, `std/`). I ran no benchmark. Numbers from different machines must not be compared with each other.

## 1. Allocators: what gives the lowest peak memory, and what the lowest time for small objects?

### Takeaway
For time, free-list sharding per page with a thread-local owner (mimalloc v3) leads in its author's 2026 tests. For memory, allocators that pack densely or give back early (TCMalloc, scudo, mallocng) lead. On real programs all modern allocators are close, so for a runtime that already has thread-owned 64 KiB pages, the remaining gains are in giving memory back, growing in place and constant-size calls, not in a new allocator.

### Cited Findings

**Comparison (measured by the author of mimalloc, so not neutral)**
- 28 benchmarks, 12 allocators, 10 runs, 2026. Time score on an Apple M5 Max: mimalloc 97 %, rpmalloc 84, jemalloc 81, TCMalloc 80, Apple's xzone 67, scudo 50, musl's mallocng 43. RSS score on the same computer: mallocng 91, TCMalloc 87, scudo 85, xzone 78, mimalloc 76, jemalloc 76, rpmalloc 66. — [mimalloc performance.md](https://github.com/microsoft/mimalloc/blob/main3/performance.md)
- The same document says that on real programs all modern allocators perform well and are very close. xzone against mimalloc on the M5: cfrac 1.29 times the time, Lean 1.13, Redis 1.15. TCMalloc was 489 times slower in one cross-thread test (xmalloc-testN). — [mimalloc performance.md](https://github.com/microsoft/mimalloc/blob/main3/performance.md)
- Independent check on one real program (author of the mold linker, Firefox debug link, Threadripper 7980X): mimalloc 0.89 s, jemalloc 1.03, TCMalloc 1.09, tbbmalloc 1.12, glibc 1.15. A bump allocator that never frees was slower (1.00 s) and took 2 % more peak memory. — [arXiv 2608.23228, §5.3](https://arxiv.org/html/2608.23228)

**What each one does**
- mimalloc v3 is recommended over v2 because it shares memory better between threads and may use much less. v3.7.3 (22 December 2026) grows large blocks in place with `mremap`, can reserve address space to grow into where there is no `mremap`, frees blocks of other threads in batches, and has light guard regions on Linux. v3.5.1 added `mi_free_small` and constant-size `mi_malloc_csize`/`mi_free_csize`. — [mimalloc readme](https://github.com/microsoft/mimalloc/blob/main3/readme.md)
- mimalloc gives memory back after a delay (1,000 ms by default in v3). It does not split transparent huge pages by default, which raises RSS; building with `MI_ALLOW_THP=OFF` lowers RSS significantly. — [mimalloc readme](https://github.com/microsoft/mimalloc/blob/main3/readme.md)
- TCMalloc has 60 to 80 size classes and caches per processor using restartable sequences (rseq). Its page size (4, 8, 32 or 256 KiB) trades memory for speed. — [TCMalloc design](https://github.com/google/tcmalloc/blob/master/docs/design.md)
- TCMalloc's Temeraire packs into huge pages and gives back whole huge pages. — [Temeraire](https://github.com/google/tcmalloc/blob/master/docs/temeraire.md)
- snmalloc sends remote frees as messages: thousands of remote frees can be handed over with a single atomic operation, and its malloc fast path has two branches. — [snmalloc README](https://github.com/microsoft/snmalloc)
- jemalloc was archived in June 2025 ([post-mortem](https://jasone.github.io/2025/06/12/jemalloc-postmortem/)). Meta unarchived it and renewed its commitment on 2 March 2026, with plans for huge pages, packing and purging, and AArch64. — [Meta](https://engineering.fb.com/2026/03/02/data-infrastructure/investing-in-infrastructure-metas-renewed-commitment-to-jemalloc/)
- Zig's `SmpAllocator` has only power-of-two classes, 64 KB slabs, at most 128 free-list sets guarded by a try-lock, and frees into the list of the freeing thread. — [SmpAllocator.zig](https://codeberg.org/ziglang/zig/src/branch/master/lib/std/heap/SmpAllocator.zig)
- Go 1.27 (August 2026) has an own malloc function for each size up to 80 bytes: 20 to 30 % faster allocation, up to 1 % for programs that allocate a lot. They stopped at 80 bytes because of the instruction cache; the largest gain is clearing a constant size. — [Go blog](https://go.dev/blog/size-specialized-allocations), [Go 1.27 notes](https://go.dev/doc/go1.27)
- Go's "Green Tea" collector is the default since 1.26: 10 to 40 % less collector overhead, plus about 10 % with vector instructions. — [Go 1.26 notes](https://go.dev/doc/go1.26)
- Apple's typed allocation puts types with pointers and pure data into different zones by a descriptor the compiler computes. The stated purpose is security. — [Apple](https://developer.apple.com/documentation/xcode/adopting-type-aware-memory-allocation)

**Giving memory back**
- macOS: mimalloc uses `MADV_FREE_REUSABLE`, because it lowers the counted memory at once; its comments say `MADV_DONTNEED` does not release memory there, and that leaving out `MADV_FREE_REUSE` afterwards is safe, since the kernel treats written pages as reused. — [mimalloc prim.c](https://github.com/microsoft/mimalloc/blob/main3/src/prim/unix/prim.c)
- Go does the same on macOS and says this advice is like `MADV_FREE`, but also passes the accounting on to `task_info`. — [mem_darwin.go](https://github.com/golang/go/blob/master/src/runtime/mem_darwin.go)
- XNU source: `vm_map_reusable_pages` (behind `MADV_FREE_REUSABLE`) takes the map lock **shared**. `vm_map_protect` (`mprotect`) and `vm_map_enter` (`mmap`) take it **exclusively**. — [vm_map.c](https://github.com/apple-oss-distributions/xnu/blob/main/osfmk/vm/vm_map.c)
- Linux: `munmap` serializes on the exclusive address-space lock, `madvise(MADV_DONTNEED)` does not. — [arXiv 2608.23228, §5.5](https://arxiv.org/html/2608.23228)

**Growing arrays**
- 1.5 instead of 2 for the value array of a hash map: memory 10 % lower (13 % for 64-byte values), peak 7 % lower, building 14 % slower. 1.25: 16 % lower, building 14 to 46 % slower. Measured by the author of `unordered_dense`, Zen 4. — [index-design.md](https://github.com/martinus/unordered_dense/blob/main/notes/index-design.md)

### Inferences
- Peak memory and speed pull apart mainly through how long free pages are kept. Lowest peak: dense classes and early return. Lowest time: keep pages and return them late. A delay of about a second is the usual compromise.
- The runtime's allocator (64 KiB pages, one owner thread, classes with at most 1/8 waste, one remote list per owner) already has the mimalloc/snmalloc structure. Swapping it for another design has no support in these numbers.
- Worth taking over, in this order:
  1. Growth in place for large arrays: `mremap` on Linux, reserved address space on macOS. This removes the moment in which old and new copy both exist, which is the peak for programs that build one large array.
  2. Growth of 1.5 above some size (for example 1 MiB), 2 below. Small arrays keep the speed, large ones lose up to a quarter of the slack.
  3. Constant-size allocation and free where the compiler knows the type. One owner per value means it always knows the size, so no size lookup is needed. Go stopped at 80 bytes because of code size; the same limit is a good start.
- A page of 16 KB on Apple silicon means one small live object pins four times as much as on x86 Linux. That favours 64 KiB allocator pages (four system pages) over larger ones there.

### Gaps
- No neutral 2026 comparison of all allocators was found; the best one is by the author of the winner.
- No measurement was found for the cost of Apple's typed allocation in time or memory, nor for Mojo's allocation.
- No measurement of `malloc_size`/`nallocx` slack use was found.

## 2. Freeing large structures

### Takeaway
Clang skips freeing at exit by default, and mold hides even the kernel's part of it. Deep trees are freed without recursion by using the dying objects themselves as the to-do list, which costs no memory.

### Cited Findings
- Clang's driver passes `-disable-free` to the compiler by default, except when it generates crash diagnostics. — [Clang.cpp](https://github.com/llvm/llvm-project/blob/main/clang/lib/Driver/ToolChains/Clang.cpp)
- LLD normally ends with `_exit()`, so what the program still owns is not cleaned up. The reason its source gives is crashes while shutting down, not speed; it still flushes its streams and stops its thread pool first. — [ErrorHandler.cpp](https://github.com/llvm/llvm-project/blob/main/lld/Common/ErrorHandler.cpp)
- Even `_exit` costs time, since the kernel tears down the address space in a single thread before the parent hears of it. mold drops its file mappings in parallel with `MADV_DONTNEED` first; the same trick in LLD saved 0.3 s on a Firefox debug link. — [arXiv 2608.23228, §5.5](https://arxiv.org/html/2608.23228)
- mold also lets a child do the work, so that the waiting parent returns at once: another 10 % of the time the user sees. — [arXiv 2608.23228, §5.5](https://arxiv.org/html/2608.23228)
- Lean frees with a to-do list whose link is stored inside the dead object, so no recursion and no extra memory. — [object.cpp](https://github.com/leanprover/lean4/blob/master/src/runtime/object.cpp)
- Koka keeps the parent pointer in the first field of the visited object plus an 8-bit field index. Its source says this is faster than a recursive version, so only the stackless one exists. — [refcount.c](https://github.com/koka-lang/koka/blob/master/kklib/src/refcount.c)
- The order matters: a dense map with text keys was torn down in 15 ns per entry in insertion order, against 64 to 71 ns for flat maps. Measured by the author, Ryzen 7950X. — [unordered_dense benchmarks](https://github.com/martinus/unordered_dense/blob/main/doc/benchmarks.md)

### Inferences
- "Safe to skip" has a precise meaning in a language with one owner: a value may be skipped at exit if nothing it owns has an effect other than freeing memory. The compiler knows this for each type (no file, socket, lock, group or user-written cleanup inside). So decide per type, at compile time: values owned by `main` or by globals and of a "memory only" type are not freed when the program ends normally.
- What must still run: writing the buffered output, joining threads that use the data, closing what has effects. Leak checkers and tests need a switch that brings the freeing back.
- Freeing a large structure in the middle of a program is a different case. Handing it to another thread moves the time but adds remote frees, so it only helps latency. No source with a measured gain was found.

### Gaps
- No source measures how much of the total time typical programs spend freeing at exit. The only number is the project's own (14 to 57 % on top for programs that only build data, `docs/performance.md`, 15).

## 3. Texts

### Takeaway
A 24-byte text with 23 bytes inline is already the best layout for texts that one owner changes. The 16-byte "German" layout is better only for immutable columns that are compared and sorted much. The gains left are in writing directly into the output and in SIMD for searching bytes.

### Cited Findings
- German strings: 16 bytes, up to 12 bytes inline; longer ones keep a 4-byte prefix, a 32-bit length and a pointer to exactly sized data. They save a third of the struct and fit two registers, and comparisons often need no pointer. The price stated by the authors: appending is expensive, and texts are limited to 4 GiB. Used by Umbra, CedarDB, DuckDB, Arrow, Polars and Velox. — [CedarDB](https://cedardb.com/blog/german_strings/)
- Two bits of the pointer mark who owns the data: persistent, transient or temporary. — [CedarDB](https://cedardb.com/blog/german_strings/)
- Search for a word of about 5 bytes, GB/s on an M5 Pro: StringZilla 34.6, libc++ `find` 10.2, `strstr` 3.3. On a Sapphire Rapids: StringZilla 19.6, glibc `strstr` 19.8. Measured by StringZilla's author, who calls it a first impression, not a benchmark. — [StringZilla](https://github.com/ashvardanian/StringZilla)
- Splitting lines at `\n` or `\r`, M5 Pro: StringZilla 22.1 GB/s, `strcspn` 3.5. — [StringZilla](https://github.com/ashvardanian/StringZilla)
- memchr's "packed pair" compares two bytes of the needle at once and picks the pair by a table of how frequent bytes usually are, not just the first and last byte. — [packedpair.rs](https://github.com/BurntSushi/memchr/blob/master/src/arch/generic/packedpair.rs)
- simdutf validates and converts with SIMD; its authors claim more than a billion characters per second. — [simdutf](https://github.com/simdutf/simdutf)
- Rust now formats integers directly into a caller's buffer (`format_into`). — [Rust release notes](https://github.com/rust-lang/rust/blob/main/RELEASES.md)
- simdjson reserves the size plus 1/16 for escapes instead of six times the size, and escapes short texts on the stack first. — [json_string_builder-inl.h](https://github.com/simdjson/simdjson/blob/master/include/simdjson/generic/builder/json_string_builder-inl.h)
- V8 replaced a growing contiguous buffer with segments for `JSON.stringify`, so nothing is copied while growing. — [V8](https://v8.dev/blog/json-stringify)
- Rust's `BufWriter` writes a text at least as large as its buffer directly to the file, without copying it. — [bufwriter.rs, Rust 1.90](https://github.com/rust-lang/rust/blob/1.90.0/library/std/src/io/buffered/bufwriter.rs)

### Inferences
- Do not change the 24-byte layout. Texts here are owned and appended in place, which is exactly the case German strings give up.
- One cheap idea from them is worth a trial: when sorting texts, keep the first 8 bytes as a big-endian number beside the index. That gives the prefix gain only where it pays, without a new layout.
- `print(text)` of a whole file needs twice the memory because the text is copied into the output buffer. The rule of `BufWriter` fixes it: if the text is at least as large as the buffer, flush and write it from where it is, with the newline added by `writev`.
- A search in `aaaa…` that is 4 to 10 times slower is the known weakness of packed-pair filters. A two-way fallback after too many false candidates is the usual cure; the project calls the case linear already, so it has low priority.

### Gaps
- No independent measurement of simdutf's or StringZilla's numbers was found.
- No study was found that compares 24-byte inline texts and German strings in a general-purpose language.

## 4. Maps: lowest memory for each entry while keeping insertion order

### Takeaway
Best known design: a dense array of entries in insertion order plus a separate index, as the runtime has. Its index is loose (at most half full). Going to three quarters or 0.8 full would save about a third of the index, and small maps can use 1- or 2-byte positions as CPython does.

### Cited Findings

**Dense and ordered**
- `unordered_dense` 5.0 (2026): values in a vector in insertion order, index in groups of 16 slots with 16 fingerprints, 8 overflow counters and 16 32-bit positions = 88 bytes, or 5.5 bytes per slot, at most 0.8 full, no tombstones. That is 6.88 to 13.75 bytes of index per entry, 9.72 on average. — [design.md](https://github.com/martinus/unordered_dense/blob/main/doc/design.md), [index-design.md](https://github.com/martinus/unordered_dense/blob/main/notes/index-design.md)
- Its erase moves the last entry into the hole, so order is lost on erase. — [design.md](https://github.com/martinus/unordered_dense/blob/main/doc/design.md)
- Its author's numbers (Ryzen 7950X, 1 to 2 million `u64` entries): build and destroy 23.2 ns, find 29.7, iterate 0.20, peak 48.6 bytes per entry. The variant with segmented values has the lowest peak of all maps tested, 28.2 bytes, builds 1.9 times faster, finds 4 % slower and iterates 51 % slower. — [benchmarks.md](https://github.com/martinus/unordered_dense/blob/main/doc/benchmarks.md)
- ihtab, a dense map in insertion order with an index at most half full, is quick because a lookup nearly always ends in its first group. But deleted entries stay until a rebuild: memory per entry rose from 35.3 to 70.6 bytes under churn. — [Ankerl, September 2026](https://martin.ankerl.com/2026/09/09/hash-map-index-structures/)
- The same article: checking a "deleted" bit for each entry stops vectorizing, so ihtab iterates 7.95 times slower than a dense array of live entries only. — [Ankerl, September 2026](https://martin.ankerl.com/2026/09/09/hash-map-index-structures/)
- CPython's dict stores positions as `int8`, `int16` or `int32` depending on the table size, and is at most two thirds full. — [dictobject.c](https://github.com/python/cpython/blob/main/Objects/dictobject.c)
- `indexmap` keeps a hashbrown table of positions and a vector of entries. — [indexmap](https://github.com/indexmap-rs/indexmap)
- A lower bound: with visible insertion order the index needs log2(n) − 1.44 bits per entry. The author concludes that at most about 9 % of the memory is still to be had. — [index-design.md](https://github.com/martinus/unordered_dense/blob/main/notes/index-design.md)

**Flat maps, for comparison**
- Boost's `unordered_flat_map` needs 1.07 bytes of metadata per slot (16 bytes for 15 slots), at most 0.875 full. It finds in 0.73 times the time of `unordered_dense`, since a dense map always waits for one more load. — [Ankerl](https://martin.ankerl.com/2026/09/09/hash-map-index-structures/), [benchmarks.md](https://github.com/martinus/unordered_dense/blob/main/doc/benchmarks.md)
- Go 1.24 uses groups of 8 and splits a map into tables of at most 1,024 entries, so growing never stops the program for long. Up to 60 % faster in small tests, about 1.5 % less processor time in whole programs. — [Go blog](https://go.dev/blog/swisstable)

**Hash functions**
- foldhash, geometric mean over its benchmark on an M2 (ns): foldhash-fast 4.41, foldhash-quality 4.86, fxhash 5.39, aHash 5.71, SipHash 21.94. Measured by its author. — [foldhash](https://github.com/orlp/foldhash)
- Folded multiplication gives zero if one half is zero, so each input is mixed with a secret first. — [foldhash](https://github.com/orlp/foldhash)
- A 2026 paper shows that a random seed together with public constants does not protect such hashes against chosen keys. — [arXiv 2609.06022](https://arxiv.org/abs/2609.06022)

### Inferences
My calculation for the runtime's index (one 32-bit place per slot holding position and hash bits, 2 to 4 slots per entry):

| Index | Bytes per entry, from full to just grown | Average | 10 million entries |
| --- | --- | --- | --- |
| Today: 4 B, at most 1/2 full | 8 to 16 | 11.1 | 128 MiB (2^25 places) |
| 4 B, at most 3/4 full | 5.3 to 10.7 | 7.4 | 64 MiB (2^24) |
| 4 B, at most 0.8 full | 5 to 10 | 6.9 | 64 MiB |
| Group of 16 with 88 B, at most 0.8 | 6.9 to 13.8 | 9.5 | 88 MiB |

- So the fuller 4-byte index beats the group index in memory. With 10 million entries it would lower 286 MiB to about 222 MiB. This is not "Swiss tables": the layout stays, only the limit moves. The cost is longer probing, mostly for keys that are missing. It must be measured; the project's rejection of Swiss tables was about time, not about this limit.
- A middle way that keeps today's speed for small maps: 1/2 up to about 32,000 entries (the index fits in the cache), 3/4 above.
- Maps with up to 8 entries need no index: compare the entries, for texts the length and first bytes first. Up to 255 entries 1-byte positions, up to 65,535 2-byte ones. For programs with many small maps this is the larger saving.
- Peak while growing: free the old index before making the new one (done today), grow the entries in place (section 1), and store no hash unless the key is long.
- Keep `_deleted` out of the loop when nothing is deleted: one test before the loop, then a loop without checks.
- Growth in one step makes one insert slow. Go's splitting bounds this, at the price of order kept elsewhere. For a server with maps of millions of entries, rebuilding the index in parallel is simpler, since only the index is rebuilt, not the entries.

### Gaps
- No source measures a dense 4-byte index with hash bits in the spare bits at 3/4 or 0.8 on Apple silicon.
- No independent repetition of Ankerl's benchmarks was found.

## 5. Sorting

### Takeaway
driftsort is the best general stable sort whose source is open and small enough: it finds runs anywhere, merges lazily and falls back to a stable quicksort. Its outer loop is about 100 lines and fits on top of an existing quicksort and merge.

### Cited Findings
- driftsort walks the array once, tries once per region to find a sorted or strictly falling run, and otherwise makes an unsorted run. Neighbouring unsorted runs are joined logically and sorted later in one quicksort. The merge order is that of powersort. The minimum length of a run is about the square root of n (64 up to 4,096 items). — [drift.rs](https://github.com/rust-lang/rust/blob/main/library/core/src/slice/sort/stable/drift.rs), [driftsort write-up](https://github.com/Voultapher/sort-research-rs/blob/main/writeup/driftsort_introduction/text.md)
- Code size of one instance, thin LTO, `u64` / `String`: old stable sort 2,339 / 2,858 bytes, driftsort 5,240 / 6,500, glidesort 25,656 / 30,983. With `opt-level=s` driftsort takes 3,890 / 5,493. Measured by its authors. — [driftsort write-up](https://github.com/Voultapher/sort-research-rs/blob/main/writeup/driftsort_introduction/text.md)
- Up to 20 items only an insertion sort of less than 200 bytes of code runs. — [driftsort write-up](https://github.com/Voultapher/sort-research-rs/blob/main/writeup/driftsort_introduction/text.md)
- Both sorts have been in Rust since 1.81. — [Rust 1.81](https://blog.rust-lang.org/2024/09/05/Rust-1.81.0/)
- ipnsort (unstable) promises O(n) comparisons for rising and falling input and O(n log k) for k different values, without architecture-specific code. Its authors say vqsort is faster for plain numbers with AVX2 or better, and that radix or counting sort is almost certainly faster for very small types. — [ipnsort write-up](https://github.com/Voultapher/sort-research-rs/blob/main/writeup/ipnsort_introduction/text.md)
- vqsort against `std::sort` for a million floats on AVX-512: 1,143 against 54 MB/s in its own example. Its sorting networks alone take 10.8 KiB of code. — [vqsort README](https://github.com/google/highway/blob/master/hwy/contrib/sort/README.md)

### Inferences
- Port the loop of `drift.rs` (`drift::sort`, `merge_tree_depth`, `create_run`), keep the existing stable quicksort and merge as the two building blocks.
- For `i64` and `f64` without a comparison function, stability cannot be seen, so any algorithm is allowed. That is where the 1.5 times gap to Rust is. A radix sort for large arrays (from about 10,000 numbers) is the smallest code for the largest gain. It needs n of room and is not adaptive, so look for runs first. vqsort is a poor fit: much code, and least gain with 128-bit NEON.
- To limit code size, share one instance between types of the same size when the comparison is a call anyway.

### Gaps
- No vqsort or radix number for Apple M-series was found in a source I could read.
- driftsort's timings are published as pictures; I did not take numbers from them.

## 6. Numbers

### Takeaway
Shortest float printing is solved at 6 to 7 ns by zmij and xjb. Reading is solved by Eisel-Lemire. With 7 to 70 ns the runtime is near this; the one open case (small numbers with leading zeros) has a fix of a few lines in `fast_float`.

### Cited Findings
- Shortest printing, mean ns per number on an M1 Pro: zmij 6.45, xjb64 6.99, yy 24.63, Dragonbox 28.95, fmt 36.84, uscale 45.86, Ryū 46.07, `to_chars` 51.35, Schubfach 53.62, double-conversion 87.43, `sprintf` 744.72. Run by the author of zmij. — [dtoa-benchmark](https://github.com/fmtlib/dtoa-benchmark)
- zmij is formally verified in Lean, supports fixed precision, and is used by serde_json, JavaScriptCore (so also Bun), Odin and simdjson. — [zmij](https://github.com/vitaut/zmij)
- **Conflict:** Russ Cox reports that "unrounded scaling" (January 2026) is faster than all other known algorithms on an M4 and an AMD processor, whereas the table above puts his method (uscale) at 45.86 ns. Different ports and digit writers; both authors measured their own work. Its strength is one shared table and one multiplication for printing, reading and fixed precision. — [research.swtch.com/fp](https://research.swtch.com/fp)
- V8 went from Grisu3 to Dragonbox in 13.8. — [V8](https://v8.dev/blog/json-stringify)
- Reading: `fast_float` reaches 1,042 MB/s or 50 million floats per second, against 191 MB/s for `strtod`. Measured by its authors. — [fast_float](https://github.com/fastfloat/fast_float)
- `fast_float` counts all digits first. Only if there are more than 19 does it subtract the zeros at the start, with a comment naming the case `0.0000somenumber`. — [ascii_number.h](https://github.com/fastfloat/fast_float/blob/main/include/fast_float/ascii_number.h)
- jeaiii's integer printing: its README shows 4.1 ns processor time against 10.5 for fmt, and warns that this is not a good benchmark. — [jeaiii/itoa](https://github.com/jeaiii/itoa)

### Inferences
- Floats below 0.01 with 17 digits: copy the rule of `fast_float`. Do not count zeros before the first other digit, and test for it only after the count exceeds 19, so the usual case pays nothing. Up to 19 significant digits fit in 64 bits, so 17 digits then stay on the fast path.
- If the size of tables matters, uscale's single table for both directions is the reason to look at it, not its speed.

### Gaps
- Exact table sizes of zmij and xjb were not confirmed.
- No neutral benchmark of zmij against uscale was found.

## 7. JSON

### Takeaway
The fastest libraries win by knowing the types while compiling: keys already escaped, fields found by a perfect hash, no tree. The runtime does most of this. Two pieces are missing: walking the full mask of escapes, and a hash for fields in another order.

### Cited Findings
- simdjson with C++26 reflection, twitter.json into structs: reading 5.11 GB/s against serde 1.85, Glaze 1.67, yyjson 1.18. Writing 11.2 GB/s against Glaze 6.72, serde 1.85, yyjson 1.55. Measured by simdjson's authors. — [simdjson](https://github.com/simdjson/simdjson)
- yyjson's own numbers (A14, 2020): reading 2.39 GB/s, 3.51 in place, against 2.19 for simdjson's tree API. — [yyjson](https://github.com/ibireme/yyjson)
- **Escapes:** simdjson's current escaper loads 16 bytes, stores them if nothing is special, and otherwise calls `escape_block`, which walks **all** set bits of the mask: copy the clean bytes before, write the escape, clear the bit. On NEON the mask has 4 bits per byte (`vshrn_n_u16`). The tail reloads the last 16 bytes. — [json_escape.h](https://github.com/simdjson/simdjson/blob/master/include/simdjson/internal/json_escape.h)
- sonic-rs copies an 8-byte entry from a table for each escape and goes on through neighbouring escapes, but loads again after each such run. — [string.rs](https://github.com/cloudwego/sonic-rs/blob/main/src/util/string.rs)
- V8 13.8 made `JSON.stringify` more than twice as fast: a path without side effects and without recursion, separate code for one-byte and two-byte texts, SIMD for long and word tricks for short texts, and a flag that keys of a shape need no escaping. — [V8](https://v8.dev/blog/json-stringify)
- JavaScriptCore first tries an 8 KB buffer on the stack, then a heap buffer sized by the smaller of the last two results. — [JSONObject.cpp](https://github.com/WebKit/WebKit/blob/main/Source/JavaScriptCore/runtime/JSONObject.cpp)
- serde_json: faster escaping in 1.0.141 (July 2025), zmij in 1.0.147 (December 2025), 50 % less generated code and 8 % faster reading of arrays and objects in 1.0.132. — [releases](https://github.com/serde-rs/json/releases)
- **Fields:** Glaze chooses a perfect hash while compiling, the cheapest that works: one character at a fixed place, the first bytes, one character plus the length, or the whole key. — [reflect.hpp](https://github.com/stephenberry/glaze/blob/main/include/glaze/core/reflect.hpp)
- Glaze's documentation says reading fields out of order has little to no effect on its speed. — [Glaze](https://github.com/stephenberry/glaze/blob/main/docs/optimizing-performance.md)

### Inferences
- Fields: keep the guess "the next field in order" as the first test, since it needs one comparison. If it fails, use a perfect hash chosen by the compiler instead of a search through all fields. That turns the 9 times of 200 fields into a constant. Order of tries: one distinguishing byte at a fixed place, then byte and length, then the first 8 bytes multiplied by a constant; always compare the key afterwards.
- After a miss, guess again from the field behind the one found. Senders with another order usually keep it.
- Escapes: `escape_block` is the published form of the C prototype in `docs/performance.md`, 10. Two changes make it better for text full of escapes: copy a fixed 8-byte table entry and add its length instead of branching on the character, and copy a fixed 16 bytes for the clean stretch as long as the output has room.

### Gaps
- No published measurement was found for text in which every second byte needs an escape.
- Most speeds above are by the authors of the library that wins.

## 8. Light tasks: what does a waiting task cost, and how do others avoid asking the system for each stack?

### Takeaway
All fast runtimes take stacks from lists in their own memory and move them between threads in batches; the system is asked for many at once and given memory back late. The runtime in question asks once when a stack is first opened and once more when it is put away beyond 64 per thread, and both calls take an exclusive lock of the whole process on macOS. That fits the 45 µs. A waiting task below one system page needs stacks that are not made of whole pages.

### Cited Findings

**How others avoid it**

| Runtime | Stacks | Calls to the system | What is kept |
| --- | --- | --- | --- |
| Go | 2 KB at first, grown by copying | none per goroutine | finished goroutines **with their stacks**, per processor; from 64 on, 32 go to a global list in one batch |
| Tokio | none (state machine) | none | the allocation of the future |
| folly fibers | 100 stacks per `mmap`, writable from the start | `mprotect` of the guard page only, at first use, never again | a list; the flag "protected" stays |
| wasmtime | one mapping for all, guards set up at the start | batched `madvise` | keeps the top N bytes and gives back the rest |
| Crystal | 8 MB, pooled | `munmap` from a loop every 5 s | frees half of the idle ones each time |
| OCaml 5 | small heap blocks | none | per domain, 5 sizes, 128 each |
| Java | copied into heap objects while waiting | none | nothing, never pool |

- Go: [stack.go](https://github.com/golang/go/blob/master/src/runtime/stack.go) (32 KB of stack cache per size), [proc.go](https://github.com/golang/go/blob/master/src/runtime/proc.go) (`gfput`, `gfget`).
- folly: at most 100 guarded stacks in each of 100 allocators, because each stack with a guard page makes two memory mappings. — [GuardPageAllocator.cpp](https://github.com/facebook/folly/blob/main/folly/fibers/GuardPageAllocator.cpp)
- wasmtime: its comments explain the split between clearing and giving back: clearing all is expensive, giving all back costs page faults later, and most stacks are hardly used. — [config.rs](https://github.com/bytecodealliance/wasmtime/blob/main/crates/wasmtime/src/config.rs), [unix_stack_pool.rs](https://github.com/bytecodealliance/wasmtime/blob/main/crates/wasmtime/src/runtime/vm/instance/allocator/pooling/unix_stack_pool.rs)
- Crystal: [stack_pool.cr](https://github.com/crystal-lang/crystal/blob/master/src/fiber/stack_pool.cr). Java: [JEP 444](https://openjdk.org/jeps/444).
- OCaml: fibers are small and grow by copying; C functions run on the system stack, because they have no overflow check. Functions without calls and with small frames skip the check thanks to a red zone of 16 words. Overhead 1 % over a large set of programs. Making a fiber and switching to it takes 23 ns, performing an effect 5, resuming 11, returning and freeing 7. — [arXiv 2104.00250](https://arxiv.org/abs/2104.00250), [fiber.c](https://github.com/ocaml/ocaml/blob/trunk/runtime/fiber.c)
- A waiting Java virtual thread's frozen stack was a 2.2 KB object in a Quarkus server; pooling the threads cost about 6 KB of live heap for each. — [Quarkus](https://quarkus.io/blog/to-cache-or-not-to-cache-virtual-threads/)

**Switching**
- corosensei, resume and yield: 1.8 ns on an M3 Max, 3.9 on an M1 Max, 4.3 on a Ryzen 3950X. — [corosensei](https://github.com/Amanieu/corosensei)
- Boost.Context: 9 ns with its own switch, 547 ns with `ucontext`, which calls the kernel (Xeon E5 v4). — [Boost](https://www.boost.org/doc/libs/release/libs/context/doc/html/context/performance.html)

**Guards and mappings**
- Linux since 6.13: `MADV_GUARD_INSTALL` marks guard pages in the page table without a mapping of their own, and the marks survive `MADV_DONTNEED`. — [cover letter](https://lkml.rescloud.iu.edu/2410.2/11241.html), [LWN](https://lwn.net/Articles/1011366/)
- A process may have 65,530 mappings by default (`vm.max_map_count`). — [kernel](https://docs.kernel.org/admin-guide/sysctl/vm.html)

**Deep stacks and waiting threads**
- folly gives back the unused part of the stack of a thread that has waited long: everything more than 1 KiB below the stack pointer, after 5 s by default, varied at random by up to half so that not all do it at once. — [MemoryIdler.h](https://github.com/facebook/folly/blob/main/folly/detail/MemoryIdler.h)

**State of others in 2026**
- Zig's `std.Io` has evented versions for io_uring and Dispatch with stackful fibers, 60 MB of address space each, reused from a list. They are described as experimental. — [Uring.zig](https://codeberg.org/ziglang/zig/src/branch/master/lib/std/Io/Uring.zig), [overview](https://ziggit.dev/t/std-io-overview/14994)
- Tokio 1.51 let idle workers steal the newest task of others and took it back for performance reasons. — [changelog](https://github.com/tokio-rs/tokio/blob/master/tokio/CHANGELOG.md)
- Java 24 lets a virtual thread leave its system thread inside `synchronized`. — [JEP 491](https://openjdk.org/jeps/491)

### Inferences

**Why 45 µs.** In the benchmark all tasks wait at the same time, so the lists of 64 spare stacks per thread are empty at the start and overflow at the end. Each task then costs one `mprotect`, one page fault and one `mmap(MAP_FIXED)`. The project's own single costs (0.9 to 1.7 µs) add up to about 5 µs, not 45. The rest is probably waiting for the map lock: `mprotect` and `mmap` take it exclusively, and page faults of the 8 threads need it too. **Test this first, it is cheap:** the same benchmark with one thread. If the cost falls to about 5 µs, the lock is the cause.

**Fix in this order, each step measured alone:**
1. *No call when opening.* Map a chunk of 64 stacks writable at once. Untouched pages cost nothing. Protect only guards: on Linux with one `MADV_GUARD_INSTALL` per stack, or `mprotect` where it is missing; on macOS either one `mprotect` per guard at first use, never undone, as folly does, or no guard at all if the compiler checks the stack limit itself.
2. *No call when finishing.* Put finished stacks, with their memory, into a list per thread. From 64 on, move 32 at once to a shared list; take 32 at once from there. This is Go's `gfput`/`gfget`.
3. *Give back late and little.* An idle thread frees half of the shared list every few seconds, joining stacks that lie side by side into one call. On macOS use `MADV_FREE_REUSABLE`, which takes the map lock only shared and lowers the counted memory at once. The comment in `std/threads/system.macos.amy` against `madvise` describes `MADV_FREE`; the project's own earlier measurement of `MADV_FREE_REUSABLE` (footprint 1,653 → 15 MB) agrees with mimalloc and Go.
4. *Keep the top page* when giving back, so the next start has no page fault.

**Below 17 KB for a waiting task.** Stacks here cannot move, because children may borrow from them. So copying as in Go or Java is out. Two ways remain:
- *Small stacks and one large one per thread* (as OCaml does for C). The compiler knows which functions can wait. Only those run on the task's own stack, which can be a 2 or 4 KB box of the normal allocator. Everything that cannot wait, and all C, runs on the thread's large stack. Needs a call that changes stacks (a few ns) at the border and a limit check in functions that can wait. This gets close to Go's 2.8 KB. It is a change in the compiler, not only in `std/`.
- *Shared stacks copied out and back to the same address* (as [libco](https://github.com/Tencent/libco) can). No compiler change, but impossible for tasks whose stack somebody borrows, so it only helps some.

**Processor time to expect:** steps 1 to 4 remove all calls to the system in the steady state. What remains is queue, timer and switch, which is what Go and Tokio pay (6 to 7 µs in the project's benchmark). I would not promise a number before the test with one thread.

### Gaps
- No source measures how long `mprotect` or `mmap(MAP_FIXED)` takes on Apple silicon while other threads take page faults.
- No nanosecond figures for freezing and thawing Java virtual threads were found.
- `MADV_GUARD_INSTALL` was measured by its author only on Android and in a prototype (5 times faster mapping calls, 13 % fewer mappings), not for fibers.

## 9. Work stealing

### Takeaway
The cheapest fork makes nothing visible to others until a heartbeat asks for it (Spice, chili: about 1 ns or a few). Queues belong to threads, not to tasks. Waking is throttled by one rule: wake another thread only if none is searching.

### Cited Findings
- Spice: a fork is two stores and a register, less than 1 ns. About every 100 µs a heartbeat sets a flag, and only then is work handed over, under a lock. No idle thread spins. Rayon costs about 15 ns per node in the same test and was up to 60 times slower on a tree of 1,000 nodes with 32 threads. Measured by its author. — [Spice](https://github.com/judofyr/spice)
- chili, the same idea in Rust, on an M1: 1,023 nodes take 1.6 µs without threads, 3.5 with chili, 29.2 with Rayon. 16.7 million nodes take 39.4, 11.2 and 40.5 ms. Measured by its author. — [chili](https://github.com/dragostis/chili)
- Go's rule: when work appears, wake a thread only if a processor is idle **and** no thread is searching. The last searching thread that finds work wakes the next one. Its source lists three rejected designs: one central state, handing over directly, and always waking. — [proc.go](https://github.com/golang/go/blob/master/src/runtime/proc.go)
- Tokio does the same with one atomic word that holds the numbers of searching and of awake workers. — [idle.rs](https://github.com/tokio-rs/tokio/blob/master/tokio/src/runtime/scheduler/multi_thread/idle.rs)
- Rayon packs sleeping threads, idle threads and an event counter into one atomic word. The counter only changes parity, because counting each job was too expensive. — [sleep/README](https://github.com/rayon-rs/rayon/blob/main/rayon-core/src/sleep/README.md)
- **Tasks that wait with work left in their queue:** proactive work stealing gives each suspended context its own queue and hands it to a random worker. Queues without ready work are marked and not searched; those that can go on and are empty are freed. — [arXiv 1906.08239](https://arxiv.org/abs/1906.08239)

### Inferences
- **Item 1 and item 9 have one cause:** a place for work belongs to a task instead of a thread. In Go and Tokio a task never has a queue; what it starts goes into the queue of the thread it runs on. If the light tasks here do the same, `parallelMap` in a handler has a real queue from the first call, and there is no list of dead places to search.
- What makes this possible here: light tasks have stacks of their own. A thread that takes a foreign item from its own queue runs it on another stack, so nothing gets buried under it.
- If a queue per group must stay, lend places from a free list per thread when a group first offers work, and return them when the group ends. The searching list then has at most as many entries as there are *open* groups with work. Mark a place without work as not searchable, as in the paper above. Readers without a lock need a version number in the place against reuse, so the TLA+ model planned in `docs/performance.md` is right.
- For tiny forks (Rayon is 1.2 to 1.4 times faster today) the heartbeat is the known way past both. The compiler can add the check to loops and forks itself, which is the part Spice users must write by hand. It is a new design for `Group.run`, not a tuning step.

### Gaps
- Spice's and chili's numbers are their authors' own. No large program with heartbeats was found.
- No measurement of false sharing in parallel maps was found beyond common advice.

## 10. I/O and servers

### Takeaway
The lowest memory per idle connection comes from holding no buffer while waiting: wait until it is readable, then borrow one, or on Linux let the kernel pick from a shared ring. io_uring cannot be the only way, since Docker blocks it by default.

### Cited Findings
- io_uring buffer rings: the application registers a pool, and the kernel takes a buffer only when data has arrived. The wiki gives hundreds of thousands of requests as the case for it. Together with multishot receive and accept, one request serves many events. — [liburing wiki](https://github.com/axboe/liburing/wiki/io_uring-and-networking-in-2023)
- Since Linux 6.12 a buffer of the ring can be used up in parts (`IOU_PBUF_RING_INC`). — [liburing manual](https://github.com/axboe/liburing/blob/master/man/io_uring_setup_buf_ring.3)
- Docker's default profile blocks `io_uring_setup`, `_enter` and `_register`, citing breakouts from containers. — [Docker](https://docs.docker.com/engine/security/seccomp/), [moby #46762](https://github.com/moby/moby/pull/46762)
- Zero-copy receive needs a network card with header split, flow steering and queues of its own. — [kernel](https://docs.kernel.org/networking/iou-zcrx.html)
- Zero-copy send (`MSG_ZEROCOPY`) pays from about 10 KB per write. — [kernel](https://docs.kernel.org/networking/msg_zerocopy.html)
- Go's HTTP server keeps buffered readers and writers in shared pools. — [server.go](https://github.com/golang/go/blob/master/src/net/http/server.go)
- hyper starts with 8 KiB per connection to read into and adapts up to about 400 KiB. — [io.rs](https://github.com/hyperium/hyper/blob/master/src/proto/h1/io.rs)
- µWebSockets sends status, headers and body in one call and one TLS record ("corking"). Its author calls this the most important trick for speed. — [READMORE](https://github.com/uNetworking/uWebSockets/blob/master/misc/READMORE.md)
- **TLS:** OpenSSL's `SSL_MODE_RELEASE_BUFFERS` saves about 34 KB for each idle connection. — [OpenSSL](https://docs.openssl.org/master/man3/SSL_CTX_set_mode/)
- A rustls session takes about 13 KiB at its peak, OpenSSL about 69. 10,000 connections: 132 against 688 MiB. Published by the project behind rustls. — [ISRG](https://www.memorysafety.org/blog/rustls-performance/)
- An older test by a rustls author found 27 against 59 KB. — [Birr-Pixton, 2019](https://jbp.io/2019/07/02/rustls-vs-openssl-memory-usage/)
- Kernel TLS lets `sendfile` go directly to the card without a copy, but only with hardware support. — [kernel TLS](https://docs.kernel.org/networking/tls.html)

### Inferences
- The project's 0.3 KB per idle connection with `next` is already the result of this design. The 19.7 KB with `answer` are one page of stack plus little else, so section 8 (small stacks) is the way down, not the buffers.
- A second way for `answer`: end the task between requests. When a connection waits for its next request and the handler holds nothing, keep only the connection's state and start a task from the pool when data arrives. This needs no compiler change and brings idle connections near 0.3 KB. With pooled stacks (section 8, step 2) starting a task then costs no call to the system.
- Linux: use epoll as the base and io_uring with buffer rings only when setup succeeds. Whether that is worth two paths must be measured against the floor test in `CLAUDE.md`.
- macOS: kqueue has no counterpart to buffer rings. Pass several changes and take several events in one `kevent` call.

### Gaps
- No trustworthy independent comparison of io_uring and epoll for small HTTP answers in 2026 was found. HttpArena ranks 119 frameworks ([HttpArena](https://http-arena.com/)), but I did not find its figures per connection.
- No figures for idle (not peak) TLS memory of rustls or BoringSSL were found.
- The part about `sendfile` and `splice` in general rests on no new source.

## 11. Start of a program

### Takeaway
Near the floor already (6.6 to 7.5 against 6.1 million cycles for empty C). What is left is few libraries, no work before `main`, and small relocations on Linux.

### Cited Findings
- Chained fixups (macOS) store only the first place per page and link the others inside the data itself, so the binary is smaller and the kernel can apply them when a page is first read. In Apple's example, launch took 15 ms and fixups 1 ms; most of the rest were static initializers. — [WWDC 2022](https://developer.apple.com/videos/play/wwdc2022/110362/)
- dyld 4 uses prepared loaders for programs of the system and can save one for others; otherwise it reads the files at each start. — [dyld4.md](https://github.com/apple-oss-distributions/dyld/blob/main/doc/dyld4.md)
- Linux: RELR stores relative relocations in less than 3 % of the usual space. They made up 7.9 % of the programs in `/usr/bin` of an Arch system. — [MaskRay](https://maskray.me/blog/2021-10-31-relative-relocations-and-relr)

### Inferences
- macOS: link only what the program uses, and open frameworks such as AppKit or Security at first use. Everything beyond `libSystem` adds loading and its initializers.
- Linux: `static-pie` with RELR for programs that need no shared library; no dynamic linker runs then.
- Tables of constants with pointers cause relocations. Offsets of 32 bits instead need none and are half as large.

### Gaps
- No trustworthy measurement of the smallest possible start on Apple silicon was found. One post in Apple's forum was seen only as a search excerpt, so I left it out.
- No measurement for `static-pie` against a dynamic program was found.

## 12. Locks and atomics

### Takeaway
A lock of 4 bytes with three states, a short spin and a wait in the kernel is the common best design. On Apple systems a lock that others may wait for long should be `os_unfair_lock`, because only it raises the priority of the holder.

### Cited Findings
- Rust's mutex on Linux: unlocked, locked, locked with waiters. It looks 100 times without writing, stops at once if there are waiters, and wakes one. — [futex.rs](https://github.com/rust-lang/rust/blob/main/library/std/src/sys/sync/mutex/futex.rs)
- On Apple systems Rust uses the pthread mutex. — [mod.rs](https://github.com/rust-lang/rust/blob/main/library/std/src/sys/sync/mutex/mod.rs)
- Apple says `os_sync_wait_on_address` (macOS 14.4) does not avoid priority inversion, and recommends `os_unfair_lock` or pthread mutexes for locks. — [os_sync_wait_on_address.h](https://github.com/apple-oss-distributions/libplatform/blob/main/include/os/os_sync_wait_on_address.h)
- `os_unfair_lock` is 32 bits large, and the system tries to resolve priority inversions. — [lock.h](https://github.com/apple-oss-distributions/libplatform/blob/main/include/os/lock.h)
- WebKit's lock needs 2 bits; waiting threads stand in a shared table. It spins 40 times with `sched_yield`, on a broad plateau. WebKit became 10 % faster on JetStream with it than with pthread locks (2016). — [WebKit](https://webkit.org/blog/6161/locking-in-webkit/)
- Arm says programs without LSE atomics usually run slower on Neoverse servers, and that LSE is fairer with many processors. — [Arm](https://learn.arm.com/learning-paths/servers-and-cloud-computing/lse/intro/)
- Go tests for LSE at the start of a program and keeps both forms. — [proc.go](https://github.com/golang/go/blob/master/src/runtime/proc.go)

### Inferences
- Apple silicon always has LSE, so build for it there. For Linux on Arm, a baseline of Armv8.1 excludes Cortex-A72 (first Graviton, Raspberry Pi 4); a test at the start is the safe way.
- Locks inside the runtime that light tasks hold across threads of different priority (user interface against background) are the ones that need `os_unfair_lock` on macOS. The depot of the allocator, which spins with `sched_yield`, is the first candidate: with a holder of low priority such a loop can wait long.

### Gaps
- Whether Rust's change to Apple's futex calls ([#122408](https://github.com/rust-lang/rust/pull/122408)) was merged was not confirmed; the current `mod.rs` still names pthread for the mutex.

## 13. Which parts are worth taking over, and what is the best known fix for each open item?

### Takeaway
The largest gains are in light tasks (sections 8 and 9), then escapes and field order in JSON (7), sorting with runs (5) and a fuller map index (4). The allocator, texts, number printing and program start are near the best known designs.

### Cited Findings
The sources are those of the sections named; the most direct one is repeated here.

| Open item in `docs/performance.md` | Best known fix | Source |
| --- | --- | --- |
| Start of a waiting task, 45 µs | Stacks from a list with their memory, moved in batches of 32; chunks writable from the start; give back late with `MADV_FREE_REUSABLE` | [Go proc.go](https://github.com/golang/go/blob/master/src/runtime/proc.go), [folly](https://github.com/facebook/folly/blob/main/folly/fibers/GuardPageAllocator.cpp), [vm_map.c](https://github.com/apple-oss-distributions/xnu/blob/main/osfmk/vm/vm_map.c) |
| 1. `parallelMap` in a light task | What a task starts goes into the queue of its thread, never into one of its own. Solves 9 too | [Go proc.go](https://github.com/golang/go/blob/master/src/runtime/proc.go) |
| 6. `sort` and parts in order | Port the loop of driftsort onto the existing quicksort and merge | [drift.rs](https://github.com/rust-lang/rust/blob/main/library/core/src/slice/sort/stable/drift.rs) |
| 9. Tasks that used `group.run` | As 1. If queues per group stay: lend them, do not search empty ones, free them at the end of the group | [arXiv 1906.08239](https://arxiv.org/abs/1906.08239) |
| 10. Texts with many escapes | Walk all bits of the mask, as `escape_block` does, with a table of 8-byte entries | [json_escape.h](https://github.com/simdjson/simdjson/blob/master/include/simdjson/internal/json_escape.h), [string.rs](https://github.com/cloudwego/sonic-rs/blob/main/src/util/string.rs) |
| 15. Unions as large as the largest member | Put large members behind a pointer. Rust's linter suggests exactly this; a compiler that owns the layout can do it alone | [large_enum_variant.rs](https://github.com/rust-lang/rust-clippy/blob/master/clippy_lints/src/large_enum_variant.rs) |
| 15. A waiting task keeps its deepest stack | After some seconds of waiting, give back all pages below the stack pointer but one | [MemoryIdler.h](https://github.com/facebook/folly/blob/main/folly/detail/MemoryIdler.h) |
| 15. Freeing at the end | Do not free what only holds memory, decided by type while compiling | [Clang.cpp](https://github.com/llvm/llvm-project/blob/main/clang/lib/Driver/ToolChains/Clang.cpp), [LLD](https://github.com/llvm/llvm-project/blob/main/lld/Common/ErrorHandler.cpp) |
| 15. `print(text)` of a whole file | A text as large as the buffer is written from where it is | [bufwriter.rs](https://github.com/rust-lang/rust/blob/1.90.0/library/std/src/io/buffered/bufwriter.rs) |
| Main thread and light task, 12,000 cycles | Run `main` itself as a light task, as Go does. Tokio documents the same slowness for code outside its workers | [Go asm_arm64.s](https://github.com/golang/go/blob/master/src/runtime/asm_arm64.s), [Tokio](https://github.com/tokio-rs/tokio/blob/master/tokio/src/runtime/runtime.rs) |
| Inserting into the middle of an array | `insert` in the library: make room, then one `memmove` | [Vec::insert](https://github.com/rust-lang/rust/blob/main/library/alloc/src/vec/mod.rs) |
| JSON fields in another order | Guess the next field, then a perfect hash chosen while compiling | [Glaze](https://github.com/stephenberry/glaze/blob/main/include/glaze/core/reflect.hpp) |
| JSON floats below 0.01 | Take zeros at the start out of the count, only when it exceeds 19 | [ascii_number.h](https://github.com/fastfloat/fast_float/blob/main/include/fast_float/ascii_number.h) |
| `log.info` with 200 KB | The same scan of 16 bytes as for JSON: copy clean blocks whole | [json_escape.h](https://github.com/simdjson/simdjson/blob/master/include/simdjson/internal/json_escape.h) |

### Inferences

**Suggested order, by gain against risk:**
1. JSON escapes, `log.info`, floats below 0.01, `insert`, `print` of large texts. Small, local, a published model for each.
2. Stacks: first the test with one thread, then steps 1 to 4 of section 8. High gain, only in `std/threads`.
3. Queues of threads instead of tasks (1 and 9 together), with the TLA+ model first.
4. driftsort's loop.
5. Perfect hash for fields; no freeing at exit. Both need the compiler.
6. Map index up to 3/4 full, 1- and 2-byte positions, no index up to 8 entries. Memory only, so time must not get worse.
7. Small stacks with a large one per thread. The only way found to waiting tasks of about 3 KB with stacks that cannot move, and the largest change.

**Notes on single items:**
- *Main as a light task:* on macOS, windows must be handled on the first system thread. So `main` has to stay tied to it in programs with windows; Go has `LockOSThread` for such cases.
- *Unions:* boxing costs one allocation for each large member, so it must depend on the sizes. A limit such as "largest member more than 4 times the second largest" is my suggestion, without a source.
- *Deep stacks:* a mark at the depth of 32 KB, checked when a task starts to wait, tells cheaply whether there is anything to give back.

**Not worth taking over, by these sources:** Swiss tables or groups for the map (less dense than a fuller 4-byte index), German strings, vqsort, a different allocator, caches per processor with rseq (Linux only, for programs with far more threads than processors), zero-copy receive, `ucontext`.

### Gaps
- The `css` items of "Smaller ones" (a number that changes inside a `css()` text, more than 2,000 inline styles) belong to the user interface and were not researched here.
- No source was found for a language that boxes large union members automatically and reports the effect.
- None of the expected gains above is measured. The only measured ones are the project's own prototypes: escapes (0.21 to 0.43 instead of 1.0 to 2.5 ns per byte) and runs at the start in `sort` (47 → 2.4 ns).
