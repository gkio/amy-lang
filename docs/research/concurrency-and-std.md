# Concurrency, async I/O, std data structures: source notes

Focus: Rust implementations, speed **and** memory. Go and Erlang only for scheduling and message passing.

**Corrections, 23 December 2026.** A second round of research found these. The text below is unchanged.

- **A random seed does not protect a hash map (section 4).** With public constants, sets of 256 texts collide for all 1,020 seeds tried in the hashes wyhash and rapidhash ([Ahle and Knudsen](https://arxiv.org/abs/2609.06022)). The constants have to be random too. Node was attacked this way ([Node](https://nodejs.org/en/blog/vulnerability/march-2026-hashdos)).
- **`poll` on macOS builds a temporary `kqueue` for every call** and registers every socket with it. The server uses a permanent one since then.
- **`io_uring` is not two to three times faster for small requests.** Servers by the same authors differ by about 1 % in processor time ([HttpArena](https://github.com/http-arena/HttpArena/tree/9d5f33d1a3648fb3050158f9ca5affd5a589796b/site/data/results)). TechEmpower's comparison [ended in March 2026](https://github.com/TechEmpower/FrameworkBenchmarks/issues/10932).
- **Rejecting two-stage JSON parsing (section 6)** is right for building a tree, not for [simdjson On-Demand](https://github.com/simdjson/simdjson), which fills structs from the index.

**How to check a citation.** `tokio:tokio/src/task/coop/mod.rs#L116` = base URL of `tokio` in the table + path + line. All clones were read at these commits.

| key | base URL |
|---|---|
| go | https://github.com/golang/go/blob/e580d345730fd53d8e8a2c660a9b8b91a781632a/ |
| otp | https://github.com/erlang/otp/blob/297479a5012a973030594a3118fa7289b26c5e33/ |
| tokio | https://github.com/tokio-rs/tokio/blob/5215cd5653846f36a767c8a8e3da9801a5fc750a/ |
| mio | https://github.com/tokio-rs/mio/blob/b6b7167781c1e6627d68896793782ed19d4064fe/ |
| rust | https://github.com/rust-lang/rust/blob/df72f21ebbce200bb5f5756c920b7ee4d6122756/ |
| zig | https://codeberg.org/ziglang/zig/src/commit/82a9aa7f718e7e299a0ebf52e3770620e010a27f/ |
| may | https://github.com/Xudong-Huang/may/blob/ca9cf14f4295a4b999fe996428421ac3cc29efaf/ |
| may_minihttp | https://github.com/Xudong-Huang/may_minihttp/blob/45d0ac9da9ebb9ccdbb00da58814ec8717a9027a/ |
| generator | https://github.com/Xudong-Huang/generator-rs/blob/702b9d1a9754f3531c09e26ccd0cdebf056485bd/ |
| faf | https://github.com/errantmind/faf/blob/2b1456d3fb492811c173c1c467f656df543ffdc6/ |
| tfb | https://github.com/TechEmpower/FrameworkBenchmarks/blob/57d92fbec6f8fd7431bc77326dd0484e60c96e20/ |
| xnu | https://github.com/apple-oss-distributions/xnu/blob/f6217f891ac0bb64f3d375211650a4c1ff8ca1ea/ |
| dyld | https://github.com/apple-oss-distributions/dyld/blob/fd8d0c4d52320ebf64db34f3cb280310d905c5ae/ |
| hashbrown | https://github.com/rust-lang/hashbrown/blob/b904f429334da7da91aa10e3cabf43889e3cfc11/ |
| foldhash | https://github.com/orlp/foldhash/blob/77d8e3dae0d43abe65753e888b9e74efbe4ee3f7/ |
| rapidhash | https://github.com/Nicoshev/rapidhash/blob/1ae7842f59f25929a338e5a76e3fa350673e48e1/ |
| ahash | https://github.com/tkaitchuck/aHash/blob/b3d007e115940a613879601fab677a49055f52bb/ |
| serdejson | https://github.com/serde-rs/json/blob/fb0e0849a5f39efdf2847519d762fd130ec9f290/ |
| fastfloat | https://github.com/fastfloat/fast_float/blob/59cafef0c72a1d341484d89675eb97ef39efb370/ |
| monoio | https://github.com/bytedance/monoio/blob/8675e9406ea7943c441d969e38c3f5fc198ef6d1/ |
| compio | https://github.com/compio-rs/compio/blob/e7bde856039aaf1de5a8488ec9342fec6073fe28/ |
| sonicrs | https://github.com/cloudwego/sonic-rs/blob/c143c0e7138ae0fe1d4e1ecb928d0d42c108880d/ |
| simdjsonrs | https://github.com/simd-lite/simd-json/blob/00a71f6a931f7f365c23d7fc8d1f84ad693304d3/ |
| memchr | https://github.com/BurntSushi/memchr/blob/9a179612d1a534ccd33546b9b21b44cc4ab3dfa6/ |
| zmijrs | https://github.com/dtolnay/zmij/blob/35355256734db2c69a19aba4cae98c7fd8e14adf/ |
| zmij | https://github.com/vitaut/zmij/blob/7eb583a5db763438a6e69ef9a4afc5a224fddd10/ |
| ryurs | https://github.com/dtolnay/ryu/blob/75f9e707e77c89717ffb9c2a01fe2c28a016cc82/ |
| plb | https://github.com/hanabi1224/Programming-Language-Benchmarks/blob/ad18b203dd1769724f4eea94fc3ac1e99f6593e0/ |

- **[M]** = measured here with our own C/C++/Rust test code; no code from the repos was run. Apple M1 Max, macOS 27.0, Apple clang 21, rustc 1.100, optimised builds, best of several runs. The machine was busy (load average 7-20): differences under about 10% are noise.
- Numbers without [M] come from the cited party's machine. **UNVERIFIED** = neither sourced nor measured. "Inference" = our reasoning.

## 0. Hypothesis verdicts

### H1. Structured concurrency only, tasks may borrow from the parent: HOLDS, with 5 conditions
- Rust shows why the join must not live in a destructor. `mem::forget` is safe because Rust's guarantees "do not include a guarantee that destructors will always run" (rust:library/core/src/mem/mod.rs#L88). The 2015 `JoinGuard` API was unsound for that reason (https://github.com/rust-lang/rust/issues/24292).
- The fix was a closure API: `scope(f)` itself waits for a counter to reach 0, also after a panic (rust:library/std/src/thread/scoped.rs#L158, #L161). Leaking a handle is then harmless (#L52).
- **1. Join.** The compiler emits it at lexical scope exit on every path (return, break, error). A handle whose task borrows cannot be stored, returned, sent or leaked. No lifetime syntax for users.
- **2. Data races.** Child and parent run in parallel, so a borrow must be read-only on both sides or exclusive to one child. Rust demands `Send` for the closure and its result (rust:library/std/src/thread/scoped.rs#L203). We need the same rule in the ownership checker.
- **3. Cancellation.** Scope exit can block forever unless children can be cancelled. Every blocking runtime call needs a "cancelled" error result. No unwinding (see H2).
- **4. Accept loops.** A scope that lives for the whole program must free finished children at once, or memory grows per connection. O(1) unlink per child, not a list joined at the end.
- **5. Channels (inference).** Parent joins a producer that is blocked on a full channel nobody reads: deadlock. Dropping the receiver must close the channel and fail the senders.

### H2. Stackful fibers: HOLDS on speed, LOSES on memory per task. Decide with open eyes
- **Speed is fine.** may-minihttp (Rust, blocking-style code on stackful coroutines) is level with the hand-written epoll servers in TechEmpower round 23 (section 3).
- **Memory is the price.** A Tokio task is one allocation: header + a state machine of exactly the needed size + cold trailer, rounded up to 128 bytes (tokio:tokio/src/runtime/task/core.rs#L125, #L68). A fiber costs at least one 16 KB page. **[M]** 16.4 KB per fiber after touching one page, 100,000 fibers = 1.65 GB. 10k connections = 165 MB.
- **H1 x H2: stacks can never move.** Go starts at 2 KB (go:src/runtime/stack.go#L78) because it can copy a stack and rewrite all pointers into it (#L956, #L701), with special care when a channel holds stack pointers (#L987). If children borrow parent locals, other stacks point into this one. So growth by copying is out and 16 KB is a hard floor on Apple hardware (4 KB pages elsewhere).
- **Switch cost [M], round trip:** save only sp/fp/pc and declare all other registers clobbered, inline: **2.2-2.4 ns**. Save 20 callee-saved registers: 15.6 ns inline, 15.9 ns as a function ending in `br`, 27.5 ns ending in `ret` (return prediction misses). Best case for all: two fixed call sites.
- The cheap form is Zig's (zig:lib/std/Io/fiber.zig#L29, aarch64 #L31): LLVM spills only live values. Never touch x18.
- **Setup [M]:** mmap + guard 0.9 us, first touch 1.2 us, munmap 1.7 us. So pool the stacks. `MADV_FREE_REUSABLE` returns the memory of pooled stacks: 1.6 us each, footprint 1653 -> 15 MB.
- **Offset the stack tops [M].** Touching 2 lines on each of 512-2048 stacks: 11.3 ns if all tops have the same page offset, **2.7 ns** if shifted by `(i % 32) * 256` bytes. Likely cause: cache-set conflicts (hypothesis). One line of code, worth keeping if it repeats on real load.
- **Stack size:** may 64 KB, Zig 4 MB on kqueue and 60 MB on GCD (zig:lib/std/Io/Kqueue.zig#L90, zig:lib/std/Io/Dispatch.zig#L196). This is address space only: macOS accepted 2,000,000 guarded 1 MB stacks **[M]**. Take 256 KB-1 MB + guard page.
- **No unwinding on fiber stacks.** may raised its default from 32 to 64 KB because the macOS arm64 unwinder alone can use about 43 KB (may:src/config.rs#L11).
- **Linux:** default `max_map_count` is 65530 (https://docs.kernel.org/admin-guide/sysctl/vm.html); an mprotect guard splits a mapping. `MADV_GUARD_INSTALL` (6.13+) is a lightweight guard (https://man7.org/linux/man-pages/man2/madvise.2.html); that it avoids the split is UNVERIFIED.
- **Function colouring returns as "blocks the OS thread"**: file I/O, getaddrinfo, any FFI. Go hides it by taking the P away from the stuck thread (go:src/runtime/proc.go#L3235, #L6792). compio makes it explicit: an operation can answer `Blocking` and goes to a thread pool (compio:compio-driver/src/sys/driver/poll/op.rs#L18). Adopt the compio way.
- **Thread-locals across a switch.** A TLS value folded into the caller is wrong after resuming on another thread. Real bug, fixed with `inline(never)` (generator:src/rt.rs#L261); Zig does the same (zig:lib/std/Io/Uring.zig#L110). Inference for our LLVM backend: the accessor must return the loaded worker pointer, not the TLS address, or LLVM may merge two calls.
- **Locks owned by a thread.** `os_unfair_lock` must be unlocked by the locking thread (SDK `os/lock.h`). Std mutexes must be fiber-aware.

### H3. Channels move ownership: HOLDS, but copying was never the main cost
- Go already copies the value once, straight into the waiting receiver's stack (go:src/runtime/chan.go#L310, #L384). Its cost is one mutex plus one wake-up.
- Erlang copies the whole term (otp:erts/emulator/beam/erl_message.c#L698), charges the sender for big ones (#L881) and shares only binaries over 64 bytes (otp:erts/emulator/beam/erl_bits.h#L167). Move semantics give every type that sharing case.
- Claim to publish: "the payload is never copied; the value itself (pointer, length, struct bytes) is moved once or twice".
- Memory: Tokio stores messages in linked blocks of 32 slots (tokio:tokio/src/sync/mpsc/mod.rs#L140) and re-links a drained block instead of freeing it, giving up after 3 tries (tokio:tokio/src/sync/mpsc/list.rs#L200). So an unbounded channel does not allocate per message, and an idle one holds one block. For our bounded channel: one ring allocated at creation.
- Consequence: memory is often freed on another thread than it was allocated on. The allocator needs a cheap remote free.
- A sent value may contain no borrows, unless both ends are inside the scope that owns the data.

### H4. kqueue/epoll before io_uring: HOLDS
- may has both backends and measured them (its own numbers: i7-12700K, kernel 5.15, loopback echo). io_uring with batched submission was **3.7% slower**, with one submit per operation 11.5% slower (may:docs/io_uring_benchmark.md).
- monoio's authors saw higher latency than Tokio at one core and very few connections, and blame io_uring vs epoll (monoio:docs/en/benchmark.md#L41).
- Counter-evidence: Zig picks io_uring on Linux and GCD on macOS, kqueue only on the BSDs (zig:lib/std/Io.zig#L31).
- **Make the internal interface completion-shaped** ("submit, suspend, resume with result"). io_uring then fits later without changing std.
- **Fibers + structured join solve io_uring's buffer problem.** Rust futures can be dropped while the kernel still writes, so monoio must take ownership of the buffer (monoio:docs/en/why-async-rent.md#L24) and box it when an operation is dropped (monoio:monoio/src/driver/uring/lifecycle.rs#L212). Its docs say plain references would work if Rust had async drop (monoio:docs/en/why-async-rent.md#L28). A fiber cannot vanish mid-call, so `read(borrowed buffer)` is sound if a cancelled operation returns only after the kernel confirms.
- **Idle connections must not hold a read buffer.** A completion read needs its buffer up front; a readiness wait does not. compio's answer is `read_managed`: buffers come from a pool when data arrives (compio:compio-io/src/read/managed.rs#L25). Ours: wait for readable, borrow the worker's buffer, parse, give it back.

## 1. Schedulers

| | Go | Tokio | monoio | compio | may |
|---|---|---|---|---|---|
| Model | stealing | stealing | one loop per thread, tasks never move | same as monoio | stealing (default feature) |
| Local queue | 256 ring + `runnext` | 256 ring + LIFO slot | plain `VecDeque` | linked list (compio:compio-executor/src/queue.rs#L15) | block queue |
| Fairness | preempt at 10 ms | LIFO max 3 polls, 128 operations per poll | 2x queue length per round | not checked | 64 tasks, then poll I/O |

**Go: fast because**
- `runnext`: a goroutine made ready by the current one runs next and inherits its time slice (go:src/runtime/runtime2.go#L910). Ping-pong pairs stay on one core.
- Steals half a victim's queue (go:src/runtime/proc.go#L7833). At most half of the busy Ps' worth of threads spin (#L3628). The design comment explains why direct handoff and waking a thread per ready goroutine fail (#L45).

**Go: weak because** `runnext` starves others without preemption: with no sysmon thread Go turns it off (go:src/runtime/proc.go#L7649). Preemption (#L6790) needs signals and stack maps.

**Tokio: fast because**
- Same LIFO idea (tokio:tokio/src/runtime/scheduler/multi_thread/worker.rs#L125), but bounded by a **counter of 3** (#L272) instead of a monitoring thread.
- Cooperative budget: 128 operations per poll (tokio:tokio/src/task/coop/mod.rs#L116). Always-ready sockets and channels still yield.
- Steal limit: no new searcher if half the workers search already (tokio:tokio/src/runtime/scheduler/multi_thread/idle.rs#L110). Fixed ring, two-phase steal (tokio:tokio/src/runtime/scheduler/multi_thread/queue.rs#L63, #L417).

**Tokio: costs**
- Every cross-task field is atomic, and tasks and I/O slots are aligned to 128 bytes (tokio:tokio/src/runtime/io/scheduled_io.rs#L45). Good for speed, bad for a million idle sockets.
- Generic code per future type. Tokio now avoids a second copy of the harness because it doubled generated code (tokio:tokio/src/runtime/mod.rs#L655). Fibers avoid this class of bloat: one runtime, function pointer + argument.

**monoio: fast because it does less.** Task queue without atomics (monoio:monoio/src/scheduler.rs#L19), no `Send` needed, at most twice the queue length per round, then I/O (monoio:monoio/src/runtime.rs#L156). Authors claim about 2x Tokio at 4 cores and almost 3x at 16 (monoio:docs/en/benchmark.md#L45; 2021, uniform echo load: the best case for pinned tasks). **Slow when** connections are uneven: nothing can move.

**Adopt**: per-worker ring + LIFO slot with the limit of 3; a budget checked inside every runtime call that can suspend; "one searcher at a time wakes the next". **Improve**: one intrusive `next` pointer in the fiber header instead of growable queues, so queues need no memory. **Reject**: signal preemption, Future/Waker/vtable machinery.
**Open: stealing or pinned.** Pinned removes the TLS and lock hazards and most atomics. Stealing handles uneven load. Suggestion: start pinned with explicit placement on `spawn`, measure a real server, add stealing of not-yet-started fibers first (no TLS hazard, stack still empty).

## 2. Erlang: supervision
- Fair through 4000 reductions per slice (otp:erts/emulator/beam/erl_vm.h#L47). 233 words of start memory per process (#L60): far below our 16 KB.
- Supervisor (otp:lib/stdlib/src/supervisor.erl#L1477, #L2265): restart one, all, or the rest; more than `intensity` restarts within `period` seconds kills the supervisor, so failure moves up.
- **Adopt** the escalation rule as a small library on scopes. **Limit**: we have one shared heap, so restart only makes sense for returned errors, not after memory corruption or a panic. **Reject** reductions (a counter in every loop of AOT code).

## 3. Event loop and HTTP servers
**TechEmpower round 23 raw data** (https://www.techempower.com/benchmarks/results/round23/ph.json; our calculation: best totalRequests / duration, million req/s; sources read at a later commit than the run)
- Plaintext: faf (Rust) 28.03, libreactor (C) 28.03, **may-minihttp (Rust fibers) 27.91**, h2o (C) 9.5. JSON: libreactor-server 3.12, **may-minihttp 3.10**, h2o 2.92.
- The leaders sit within 2%: probably the network limit (inference). Do not rank them.
- Plaintext sends **16 pipelined requests** (tfb:toolset/test_types/plaintext/plaintext.py#L78), so it measures syscall batching. JSON is the honest target.

**What the fast ones do**
- Read until EWOULDBLOCK, parse all requests, encode all answers into one buffer, one write, then wait (may_minihttp:src/http_server.rs#L215). Runs with 32 KB stacks (tfb:frameworks/Rust/may-minihttp/src/main.rs#L285).
- faf: one pinned thread per core, SO_REUSEPORT with a CPU-matching filter (faf:src/epoll.rs#L109), private fd table (#L79), one `sendto` per batch (#L245). Busy polling and static buffers are benchmark tricks.

**Readiness done right**
- monoio's epoll/kqueue driver keeps a ready bit per direction, does the syscall while it is set, and clears it only on EWOULDBLOCK (monoio:monoio/src/driver/legacy/mod.rs#L283, #L295). No re-arming syscall per wait.
- mio registers edge-triggered once (mio:src/sys/unix/selector/kqueue.rs#L127), wakes with a user event (#L260). As a layer it adds nothing we need above raw kevent/epoll.
- Remote wake-ups are merged behind one flag per worker (may:src/scheduler.rs#L204).

**macOS facts [M]**
- Zero-timeout poll: `kevent64` with a zero timespec 12-36 us, with `KEVENT_FLAG_IMMEDIATE` **0.21 us**. Without the flag the kernel goes through a real thread block (xnu:bsd/kern/kern_event.c#L8028, #L8039). mio passes a plain timespec (mio:src/sys/unix/selector/kqueue.rs#L96).
- **SO_REUSEPORT does not balance**: 4 listeners, 200 loopback connections, accepts 0/0/0/200. macOS needs one acceptor that hands out fds; Linux gets one listener per worker.
- Adding or removing one filter: 0.30-0.47 us. Thread-to-thread wake with `os_sync`: 2.4-9 us round trip, 1000 times a fiber switch.

**Adopt**: one loop per worker, edge-triggered, syscall first, batch per connection. **Reject**: CPU-matching filters, busy polling, a mio-like portability layer.

## 4. Hash tables (hashbrown)
**Fast because**: one control byte per slot (7 hash bits), a whole group tested at once, keys touched almost only on a real match, entries inline.

**Memory-efficient because**
- Load up to 7/8. One extra byte per slot. For 16-byte entries: 19.4 bytes per entry when full, 38.9 right after growth (calculated).
- An empty map allocates nothing (static empty group, hashbrown:src/raw.rs#L1505). Small sizes 4 and 8 instead of a full group (#L104, bytes-per-item table #L115).
- Many deletes: rehash in place instead of growing when at most half full (#L2763).
- **Code size**: the growth path takes the hasher as `&dyn Fn` (#L2750), so it is compiled once and not per key type. Copy this trick in std: size, alignment and function pointers in the cold path, inlined generics only in `get`.
- foldhash keeps its global seed in a zero-sized type so that a map does not get bigger (foldhash:src/seed.rs#L205); one u64 seed per map remains.

**Unnecessary for us**: unaligned groups with mirrored tail bytes, three SIMD back ends, 4633 lines in `raw.rs`.

**8-byte or 16-byte groups?** hashbrown uses 8 bytes on ARM (hashbrown:src/control/group/neon.rs#L15) and 16 on SSE2. Own test **[M]**, u64 -> u64, aligned groups, separate control array, triangular probing, one folded multiply; ns for insert / hit / miss:

| variant | N = 1,700 | N = 110,000 | N = 3,500,000 |
|---|---|---|---|
| 8-byte integer code (SWAR) | 11.1 / 3.7 / 12.1 | 11.6 / 4.5 / 12.8 | 15.9 / 15.2 / 16.9 |
| 8-byte NEON | 11.1 / 3.8 / 13.7 | 12.0 / 4.5 / 14.3 | 15.1 / 12.8 / 16.3 |
| 16-byte NEON | 12.4 / 3.4 / 12.9 | 12.7 / 4.3 / 13.1 | 16.5 / 13.6 / 14.2 |
| SWAR, control word stored beside its 8 slots | 11.8 / 4.2 / 13.9 | 13.8 / 5.5 / 17.4 | 25.9 / 20.2 / 40.0 |
| linear probing, load 1/2, no control bytes | 17.6 / 3.9 / 8.7 | 20.4 / 5.1 / 11.4 | 27.8 / 10.5 / 19.8 |
| **SWAR, insertion-ordered** (dense entries + u32 index), separate run | 13.9 / 4.0 / 13.4 | 12.7 / 5.4 / 14.0 | 25.4 / 27.5 / 24.3 |

- **Answer for M1**: 16-byte NEON is not clearly better, mostly within 20%. SWAR needs no intrinsics and works the same on x86.
- Keep the control bytes apart from the slots: at 3.5M entries a miss then reads from 4 MB instead of 70 MB.
- **`Map` order is a layout decision.** JS `Map` iterates in insertion order (https://tc39.es/ecma262/multipage/keyed-collections.html). The ordered layout costs little up to 100k entries and about 1.5-1.8x beyond the cache. It iterates as a plain array, and growth moves no entries, only 5 bytes per slot.
- Memory per 16-byte entry (calculated): unordered 19.4 to 38.9 bytes. Ordered 21.7 to 27.4 with an exactly sized entry array, up to 43 if that array doubles. **About equal**; the larger the entry, the better for ordered, because empty slots cost 5 bytes instead of a whole entry.

**Recommendation**: `Map` = insertion-ordered layout, 8-slot aligned SWAR groups. One core for both layouts, so an unordered `HashMap` can follow if a workload needs it.
- `EMPTY=0x80`, `DELETED=0xFE`, full = 7 hash bits; h2 = low 7 bits, group = `(h >> 7) & mask`, steps +1, +2, +3.
- match: `x = ctrl ^ LSB*h2; (x - LSB) & ~x & MSB` (rare false hits are caught by the key compare). empty: `ctrl & ~(ctrl << 6) & MSB`. free: `ctrl & MSB`.
- Load 7/8. Delete writes EMPTY if the group still has an EMPTY, else DELETED; ordered layout also marks a hole in the entry array and compacts at half holes. Deletion is not tested here.
- Start with one group of 8. Size: 74 formatted C++ lines for init/find/insert/grow (ordered: 63) plus about 20 for group operations and hash; about 150 with delete and iteration (estimate).

**Hash function (foldhash)**
- Integer: one folded multiply = low half xor high half of `(key ^ seed) * constant` (foldhash:src/lib.rs#L143, foldhash:src/fast.rs#L35).
- Up to 16 bytes: two overlapping loads, one multiply (foldhash:src/lib.rs#L240). Longer: out of line (#L279), so the inlined part stays small.
- rapidhash is the same family with more unrolling (rapidhash:rapidhash.h#L426). aHash uses AES rounds if available (ahash:src/operations.rs#L101), else the same multiply (ahash:src/fallback_hash.rs#L122). **Reject** AES: a CPU-feature split for no clear gain.
- Adopt about 40 lines, one random seed per process. Not a cryptographic defence against hash flooding.

## 5. Searching bytes (memchr) and strings
- Fast because: 16-byte vectors, unrolled 4x (memchr:src/arch/generic/memchr.rs#L107), aligned after the first chunk. All in one loop shape (#L143). One generic algorithm, with a small vector trait per CPU.
- NEON has no movemask; memchr uses `shrn #4` to get 4 bits per byte (memchr:src/vector.rs#L356) and `umaxp` for the any-match test in the loop (#L392). Copy both.
- Substring search: compares the two rarest needle bytes first, chosen from a fixed 256-byte frequency table (memchr:src/arch/all/packedpair/default_rank.rs#L1), then verifies. Two-Way guarantees linear time.
- Memory: no allocation, constant state. Code: the files used on aarch64 have about 6,700 lines, comments included.
- **[M]** find end of a JSON string (quote, backslash or control byte), ns per string: average length 8: bytewise 14.4, SWAR 5.6, **NEON 1.4**; 100: 90.6 / 16.9 / 13.7; 1000: 816 / 103 / **49**.
- **Adopt**: `indexOf(byte)` and the JSON string scan on 16-byte vectors with `shrn`; substring = rare pair + verify, with a linear-time fallback. This is where SIMD pays; the hash map is where it does not. Needs a portable 16-byte vector type in the language.

## 6. JSON into structs

| | serde_json | sonic-rs | simd-json |
|---|---|---|---|
| Passes | 1 | 1 | 2: index of all structural bytes, then tape |
| Extra memory | none for borrowed strings, one scratch buffer | same; its document type adds a padded copy of the input | full copy of input + string buffer of input size + u32 per structural byte + tape |
| Typed parse | direct | direct | through the tape |

**What matters for typed parsing (order is inference)**
1. **No tree, one pass**: straight into the struct with code generated from the type. simd-json builds buffers of more than twice the input first (simdjsonrs:src/lib.rs#L95, #L977; input limited to 4 GB, #L986) and a tape node per value (simdjsonrs:src/value/tape.rs#L76).
2. **Keys**: remember the index of the next expected field, compare length + bytes, fall back to a switch. Inference: serializers emit fields in a fixed order, so the guess is nearly always right.
3. **Whitespace**: sonic-rs tests two bytes by hand first ("most JSON is like ` "name": "x" `") and uses a 64-byte bitmap only for long gaps, which it keeps for the next call (sonicrs:src/parser.rs#L1401, #L1416). Best trick here: SIMD only where the scalar guess fails.
4. **Strings**: scan as in section 5; borrow from the input when there is no escape (serdejson:src/read.rs#L546), copy to a scratch buffer only otherwise. serde_json scans with 8-byte SWAR (#L459); sonic-rs with vectors (sonicrs:src/parser.rs#L954).
5. **Numbers**: digits in the same pass, then Eisel-Lemire (section 7).
6. **Errors**: keep only a byte offset; compute line and column when an error is reported (serdejson:src/read.rs#L448).
- Padding: 64 readable bytes after the input remove bounds checks (sonicrs:src/reader.rs#L315, used for its document type), but force a copy if the caller's buffer has none. Our own read buffers can always reserve the padding, so it is free for HTTP bodies.
- **Reject**: two-stage index and tape, runtime reflection, visitor layers (they exist only because serde is generic over formats).
- **Ownership**: copy strings by default; a field typed as borrowed string ties the struct to the input buffer. One buffer instead of n small strings is also the largest memory saving.

## 7. f64 -> shortest string, string -> f64
**State in Rust**: serde_json prints with zmij (serdejson:src/number.rs#L192). `zmij` is a line-by-line port of the C++ original (zmijrs:src/lib.rs#L11).

**Published**, ns per value with text, 1-17 digits, Apple M1 Pro, by the zmij author (https://github.com/fmtlib/dtoa-benchmark/blob/5c3e325f9b100d4207fbee105fbd704588dcd87e/README.md): zmij 6.45, Dragonbox 28.95, Ryu 46.07, std::to_chars 51.35, Schubfach 53.62, sprintf 744.72.

**Own test [M]**. Digits and exponent identical to `std::to_chars` for 20 million values (random bits, powers of two, subnormals, ratios).

| ns per value | random bits | 2 decimals | uniform [0,1) | table |
|---|---|---|---|---|
| Schubfach, number only | 13.3 | 6.7 | 11.8 | 10.7 KB |
| yy/zmij method, number only | **5.6** | 5.6 | 5.6 | 10.7 KB |
| same, compressed table | 8.6 | 8.4 | 8.6 | **692 B** |
| yy/zmij + SWAR digits + JS layout | **19.7** | 20.0 | 20.6 | 10.7 KB |
| std::to_chars (libc++) | 37.2 | 40.8 | 27.5 | - |
| snprintf %.17g | 836 | 310 | 330 | - |

- **Memory**: the compressed table (28 minor + 24 major powers + 1 correction bit per power) costs 3 ns of about 20 and saves 10 KB of cold data. The Rust port does this only for `opt-level = "s"` (zmijrs:src/lib.rs#L427) and otherwise uses 618 x 16 = 9,888 B (#L429) plus a table of exponent strings (#L585).
- Text layout costs more (14 of 20 ns) than the conversion. The rest of zmij's lead comes from SIMD digits and lookup tables (inference).
- Ryu: tables of 342 + 326 entries x 16 B = 10,688 B (ryurs:src/d2s_full_table.rs#L21), or small tables with more work (ryurs:src/d2s_small_table.rs#L23). Slower and bigger: superseded.

**Recommendation: print**
- yy/zmij method in its small form (readable source: zmij:zmij.h#L643): one 64x128 multiply by 10^-k, then pick between the shorter candidate and its two neighbours by comparing the fraction with half an ulp. No loop. 29 formatted C++ lines + 7 for digits + 73 for sign, JS layout and exponent.
- **One table for print and parse**, 692 B compressed, generated by the compiler from big integers. Switch to the full 667 x 16 = 10,672 B only if a benchmark asks for it.
- Digits: 8 at a time with three multiply-shift steps, OR `0x30`; trailing zeros by counting leading zero bits.
- JS layout: plain digits for 1e-6 <= |x| < 1e21, else exponent form.

**Recommendation: parse**
- Up to 19 digits -> Eisel-Lemire (rust:library/core/src/num/imp/dec2flt/lemire.rs#L26, 167 lines; 38 in our dense form without subnormals). **[M]** with the digit loop: 25 ns for 17 digits, 11 ns for 2 decimals; macOS strtod 40 and 18.
- **Trap found by testing**: the printing table is rounded down, but parsing needs the entries for 10^-27..10^-1 rounded **up**. rust:src/etc/dec2flt_table.py and fast_float (fastfloat:script/table_generation.py) both add 1 there. With the plain table we got 107,553 wrong results in 19 million near-halfway inputs; after adding 1 to the low word for those 27 exponents, **0 wrong in 39 million**. Values we print ourselves (17 digits at most) never showed the bug.
- Fallback for more than 19 digits, subnormals and undecided cases: libc `strtod` first. It depends on LC_NUMERIC, so never call `setlocale`. Rust's own fallback is 491 more lines. `toFixed` and `toPrecision` need separate code.

## 8. Sorting (ipnsort, driftsort)
**Fast because**
- Branchless partition: no mispredicted branch per element (rust:library/core/src/slice/sort/unstable/quicksort.rs#L245; stable: rust:library/core/src/slice/sort/stable/quicksort.rs#L89).
- Good pivots from a recursive median of 3 (rust:library/core/src/slice/sort/shared/pivot.rs#L13). Many equal keys: split off "equal to pivot".
- Runs that are already sorted are found and merged (rust:library/core/src/slice/sort/stable/drift.rs#L37).
- Small inputs: insertion sort up to 20 elements, inlined (rust:library/core/src/slice/sort/unstable/mod.rs#L49).

**Memory**: ipnsort works in place. driftsort uses n elements of scratch up to 8 MB, then n/2 (rust:library/core/src/slice/sort/stable/mod.rs#L111), and 4 KB of stack for small inputs (#L121). A 4 KB stack buffer is a quarter of a page for a fiber: acceptable.

**Code size**, authors' numbers for u64, release: ipnsort 3456 B, driftsort 5294 B (https://github.com/Voultapher/sort-research-rs/blob/8d3eae46244e527554a302dce8358966d1cf7f22/writeup/driftsort_introduction/text.md, and `ipnsort_introduction`). Repeated for every element type.
**Complexity**: `smallsort.rs` (sorting networks, merges) is 861 of 2518 lines.

**Own test [M]**, n = 1,000,000, ns per element; `ipnsort`/`driftsort` = installed Rust std:

| input | type | std::sort (C++) | ipnsort | ours in place | driftsort | ours stable | ours stable + prefix |
|---|---|---|---|---|---|---|---|
| random | u64 | 21.8 | **12.6** | 16.9 | 16.6 | 20.1 | 20.2 |
| 16 distinct values | u64 | 5.3 | 2.7 | 2.7 | 3.1 | 3.1 | 3.1 |
| 90% sorted + random tail | u64 | 20.2 | 13.1 | 15.1 | **4.7** | 13.8 | 5.3 |
| random | 24-byte struct | 60.4 | 30.9 | **29.2** | 34.2 | 30.3 | 31.0 |
| 16 distinct values | 24-byte struct | 13.4 | 6.6 | 6.5 | 11.7 | 7.7 | 7.5 |
| 90% sorted + random tail | 24-byte struct | 27.1 | 26.2 | 27.1 | **6.9** | 24.2 | 7.0 |

- Without sorting networks we lose 20-35% on random integers and nothing on structs. "Prefix" = 27 formatted lines that keep one long sorted beginning and merge the sorted rest: driftsort's gain for append-then-sort, without its merge tree. Results checked against `std::stable_sort`.

**Recommendation**: one stable algorithm (`Array.prototype.sort` must be stable: https://tc39.es/ecma262/multipage/indexed-collections.html), 105 formatted C++ lines in our test, plus the fallback:
1. already sorted: return; strictly descending: reverse; sorted prefix of at least n/2: sort the tail, merge;
2. insertion sort up to 20; pivot by recursive median of 3; branchless stable partition into scratch; equal split when the pivot equals its left neighbour's pivot;
3. depth limit 2*log2(n), then merge sort with the same scratch (our test used the C++ library there).
- Scratch: n elements. Use a 4 KB stack buffer first.
- Add in-place `sortUnstable` (branchless Lomuto, 23 + 18 lines, heapsort fallback) for callers that must not allocate. Skip networks until integer sorting shows up in a profile.
- The comparator must be inlined; through a function pointer the gain is lost (inference).

## 9. Programming-Language-Benchmarks
Workloads: plb:bench/bench.yaml. Times from the project site (August 2025, EPYC 7763, 4 cores), largest input.

| workload | result | what decides it |
|---|---|---|
| binarytrees, merkletrees | java 460 ms, **rust 1259 ms** (binarytrees); dart 324 ms (merkletrees) | allocation: malloc per node loses to bump allocation. **Our weak spot without arenas** |
| nbody, spectral-norm, mandelbrot, fannkuch | rust, c++, c, d lead | SIMD types, threads |
| nsieve, fasta, lru, knucleotide | odin, rust, zig, c lead | bounds checks, buffered output, hash map |
| coro-prime-sieve | rust/tokio 540 ms, nim 571, go 660, rust on one thread 1139 | channel + switch cost; chain of filters, best case for a LIFO slot |
| http-server | go 119 ms, rust 219 | client and server in one process |
| json-serde | rust 29-33 ms best, serde 60-101 | typed parse (section 6) |
| pidigits, edigits, regex-redux, secp256k1 | library quality | big integers, regex |

- Implication: arena/pool type, vector type, buffered stdout and `Map` come before other tuning.

## 10. macOS arm64
- **16 KB pages**: minimum cost per fiber (H2). **128-byte cache lines** (`sysctl hw.cachelinesize`): pad per-worker data to 128, as Tokio does.
- **x18**: "The platforms reserve register x18. Don't use this register" (https://developer.apple.com/documentation/xcode/writing-arm64-code-for-apple-platforms). The kernel's entry code zeroes it (xnu:osfmk/arm64/locore.s#L125).
- **TLS**: an access is an indirect call to `__tlv_get_addr` (dyld:libdyld/threadLocalHelpers.s#L66). **[M]** 1.7-1.9 ns through a noinline accessor (an empty call alone: 1.3-1.5 ns); raw `mrs TPIDRRO_EL0` + load 0.35 ns; `pthread_getspecific` 2.1 ns. Cheap enough: read the worker pointer once per runtime call.
- **Futex**: `os_sync_wait_on_address`, public since macOS 14.4 (SDK `os/os_sync_wait_on_address.h`); 4- or 8-byte values, SHARED flag must match on both sides, EINTR and EFAULT mean retry. **[M]** wake without a waiter 0.15 us, so check a waiter bit first.

## 11. Memory rules collected from the sources
- Idle things own nothing: no read buffer per idle connection (compio), no allocation for an empty map (hashbrown), no scratch until an escape appears (serde_json).
- One allocation per object: task header + state + cold trailer (Tokio); control bytes + slots (hashbrown).
- Reuse blocks before freeing them (Tokio channel), give pooled pages back with madvise (fibers).
- Type-erase cold paths, inline only the hot path (hashbrown `&dyn Fn`, foldhash long hash).

## 12. Still open
- Stealing vs pinned on a real server. Fiber switch and red zone on x86-64. Everything [M] on Linux and on an idle machine.
- Delete-heavy maps, string keys, parse speed with the compressed table.
- Bytes per idle connection for Tokio/monoio were read from the layout, not measured.
- Licence: our test function `yy()` follows zmij's MIT-licensed `to_decimal` closely; keep the notice if it is published.
