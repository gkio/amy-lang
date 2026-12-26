# Faster and leaner defaults: what others do where Amy still loses

26 December 2026. Only what is new. What `speed.md`, `memory.md`, `codegen.md`, `concurrency-and-std.md` and `../performance.md` already
say is not repeated. What was built from it is in `../performance.md`.

How sure each statement is:

- **[S]** read in the source or paper that is linked.
- **[M]** measured for this file on an M1 Max with 10 processors, busy with other work (load 11 to 22). Trust the ratios, not the last digit.
- **[A]** read in Amy's code of today. Light tasks were rewritten since.
- **[I]** concluded, not tested.
- **[?]** second hand, or the source could not be opened.

Numbers without a mark are those of the authors of the project, on their computers.

## Short answer

1. **A waiting task.** Tasks that keep what they need in place fit Amy better than copying stacks: others can go on borrowing from them. LLVM's coroutines for that are **not safe**:
   the kind of C++ gives wrong code with Apple's clang in a shape that Amy produces, and that of Swift copies the task for each wait (1.2). So Amy now makes the state machines itself, as Rust does.
   Copying stacks has worse pitfalls, among them a deadlock (1.4).
2. **The gap in the size of scripts is one rule.** Bun turns the CommonJS files of React into modules. Without that rule it is as large as
   AmyBuild: 223.2 against 224.2 kB **[M]**.
3. **`parallelMap` pays about 37 ns for each call even if there is nobody to share with [M].** Going straight to `map` then should be at least level with Rayon in
   the row that Amy loses.
4. **Mixing sound:** two voices in one pass take 22 to 30 % less time **[M]**.
5. **`atEnd`:** three short locks and a box for each call. The locks are not needed as long as no panic happens.

## 1. Memory of waiting tasks

### 1.1 What the known designs need

| Design | Memory | May others borrow from it? | What it needs |
| --- | --- | --- | --- |
| Coroutine from the compiler: Rust, C++, Swift | exactly what lives across a wait. Tokio: 0.26 KB for a task (`BENCHMARKS.md`) | yes, it stays in place | all functions on the way are known |
| Copy the stack out: libco, libaco, Loom | the used part | **no** | no address into the stack from anywhere |
| Grow and move the stack: Go | 2 KB and more | only if every address can be found and changed | exact maps of all pointers |
| Pieces of stack: old Go, old Rust, libfork | small pieces | yes | a check in each function |
| Small stack with a proven limit | the limit | yes | the whole call graph; no recursion |

- **libaco** says what a copy costs: a switch takes 20.6 ns with nothing to copy, 38 with 120 bytes, 91 with 488, 211 with 1,000. Ten million
  tasks with 120 bytes each took 2.8 GB ([README](https://github.com/hnes/libaco)) **[S]**.
- **Loom** copies too. Its header gives 100 to 150 ns for each direction as the budget. Up to 500 words are copied back at once, beyond that one frame at a time
  ([`continuationFreezeThaw.cpp`](https://github.com/openjdk/jdk/blob/master/src/hotspot/share/runtime/continuationFreezeThaw.cpp), `threshold`) **[S]**. That
  works since Java has no addresses of variables.
- **Go** has Amy's problem: others write into a parked stack through the queue of a channel. So `copystack` locks these channels and
  corrects the addresses (`syncAdjustWaitingGChan`), and a stack never shrinks in a system call, or between parking and the mark `activeStackChans`
  ([`stack.go`](https://github.com/golang/go/blob/master/src/runtime/stack.go), `isShrinkStackSafe`) **[S]**.
- **Why Go dropped pieces of stack:** a loop at the edge of a piece took 5.37 instead of 1.26 s
  ([design](https://docs.google.com/document/d/1wAaf1rYoM4S4gtnPh0zOlGzWtrZFQ5suE8qr2sD8uWQ/pub)) **[S]**. Rust's reasons were in a mail of November 2013 that is no longer
  online **[?]**.
- **The state machines of Rust** can get too large as well: before variables shared room, one in Fuchsia had over 400 kB
  ([Mandry](https://tmandry.gitlab.io/blog/posts/optimizing-await-1/)) **[S]**.

**Resuming a copied stack [M]**, a small C program, tasks in random order, all frames touched once. In place / copied out and back, in ns:

| Used | 16 tasks | 256 | 4,096 | 32,768 |
| --- | ---: | ---: | ---: | ---: |
| 512 bytes | 32 / 23 | 37 / 24 | 37 / 46 | 40 / 154 |
| 1 KB | 21 / 42 | 21 / 58 | 39 / 108 | 78 / 265 |
| 2 KB | 33 / 75 | 43 / 148 | 89 / 257 | 159 / 425 |
| 4 KB | 75 / 175 | 89 / 507 | 236 / 864 | 275 / 809 |

So copying is cheap only for little data. A task that sleeps today has about 1 KB on its stack, by adding up the frames in the machine code.

**What is left after the stack [M].** 20,000 tasks in `sleep` take 337 MB: 313 for stacks, 21 for small blocks, 3 for page tables. So about **1.1 KB per task
stays** whatever happens to the stack, four times all of Tokio's task. Without stacks, a waiting task now takes 0.9 KB in all; see 1.5 for the rest.

### 1.2 Why Amy makes its state machines itself, and not LLVM

Three ways were built and run on the same eleven tasks of `benchmarks/light` **[M]**:

| | Size of the program | Right? |
| --- | ---: | --- |
| All tasks with a stack | 178 KB | yes |
| LLVM, "returned continuations" (`retcon`, Swift's) | 599 KB | yes, but each clang wants it declared in another way |
| LLVM, "switch" (C++) | 264 KB | **not with Apple's clang 21** |
| **Own state machines** | 196 KB | yes, with any clang |

How the last one works is in [performance](../performance.md#a-light-task-that-waits-has-no-stack). What was learned about the other two:

1. **The switch kind can give wrong code [M].** The case: a loop with a wait; in it, a function that is built in, has a variable, and hands a view of it,
   `{ ptr, i64 }`, to one that is not. LLVM moves the view out of the loop, since the address of a variable does not change. Then `CoroSplit` sees by the lifetime marks that the variable is dead at the wait and
   leaves it on the stack, but keeps the view in the frame. After the wait, the task is on another stack, and the view points to the old one: old data, or somebody else's.
   - Homebrew's clang 23.1.8 was right with the same input, but wrong as well once the view had been moved by hand. Amy writes no lifetime marks, but LLVM adds them to variables of functions that it builds in.
   - It is known and open: [#236815](https://github.com/llvm/llvm-project/issues/236815),
     [#253387](https://github.com/llvm/llvm-project/issues/253387), and a similar one, [#241269](https://github.com/llvm/llvm-project/issues/241269) **[S]**. So no released version is safe.
   - `collectFrameAlloca` in [`SpillUtils.cpp`](https://github.com/llvm/llvm-project/blob/main/llvm/lib/Transforms/Coroutines/SpillUtils.cpp) does not use the marks for `Retcon` **[S]**. That is why this kind is right.
   - All of Amy's tests passed with it. Tests prove little here.
2. **Versions.** The author of a C++ library reports a different failure in every clang from 14 to 23 ([#241762](https://github.com/llvm/llvm-project/issues/241762)) **[S]**. `retcon` has few users: 15 of LLVM's 184
   coroutine test files.
3. **Both need everything between the task and its wait in one function,** once for each task and each call. State machines that call each other need each function once.

What stays true for state machines of any kind:

4. **The address of a variable must not outlive a wait outside of the frame.** Amy's own version puts every variable whose address is taken into the frame before LLVM sees the code, so LLVM can move the address wherever it wants. The price
   is room for variables that are dead at the wait. Two buffers of 4 KB in a task cost 8 KB, unless they are in a function that cannot wait.
5. **Alignment.** A frame that holds a variable aligned to 16 bytes must be aligned itself. clang for x86-64 writes such a one with `movaps` **[M]**, which crashes otherwise; on arm64 nothing happens, so a Mac does not show it.
6. **All or nothing, and silent.** One recursion or one unknown call on the way, and the task takes 17 KB again. Two ways on, neither is built:
   - *Known lists for kept functions.* Amy knows all functions that a kept type can be. A `switch` over that list with direct calls would make them part of the task. Zig accepted a proposal for just this,
     "restricted function types" ([#23367](https://github.com/ziglang/zig/issues/23367)) **[S]**. For a server, borrowing a stack for each request does the same job today.
   - *Say it.* `amy profile` should name the function that forced a stack.
7. **Addresses of a thread's own variables.** LLVM may use them again after a wait, when the task is on another thread
   ([#98479](https://github.com/llvm/llvm-project/issues/98479), "not a bug" for stacks) **[S]**. In a state machine the function returns at the wait, so this cannot happen.
8. **Order at a wait.** Another thread may wake a task before it has returned. So it only counts as away after that. C++ has open bugs where this went wrong
   ([#209521](https://github.com/llvm/llvm-project/issues/209521)) **[S]**.

### 1.3 L1 sets: a cheap gain for tasks that keep a stack

- **What:** all stacks begin at the same offset in their page, so their hot ends fall into the same few sets of the L1 cache. Shift each by a different amount.
- **Evidence:** Photon measured 13 to 16 % L1 misses with equal tops and almost none with shifted ones; a yield went from 8.97 to 4.70 ns
  ([paper](https://photonlibos.github.io/blog-20241014/Stackful_Coroutine_Made_Fast.pdf)) **[S]**. In the C program above, 1 KB in place: 21 to 15 ns with 256 tasks, 39 to 34
  with 4,096; copied: 58 to 44 and 108 to 66 **[M]**. `layOut` puts all at `STACK - 192` **[A]**.
- **Fit:** good. A few lines. **Risk:** 1 to 4 KB less stack, and a second page for a task that uses nearly all of its first.
- **Experiment:** `used` minus `(number % 16) * 128`, then the rows "two tasks, a value there and back" and "many tasks".

### 1.4 If stacks are ever shared and copied

For tasks that need a stack and do not fit 1.2. **I would not build it.** All of this is concluded from Amy's code and the sources above **[I]** unless marked:

1. **Deadlock by slot.** A copied stack only works at its old address, so a task belongs to a slot. If the one in the slot waits, cannot be moved, and what it waits for needs
   the same slot, nothing goes on. Loom had this shape: tasks that could not leave their thread held all threads while the one with the lock had none (Netflix,
   [analysis](https://surfingcomplexity.blog/2024/08/01/reproducing-a-java-21-virtual-threads-deadlock-scenario-with-tla/)) **[?]**. So a task that may ever wait with a loan
   must never enter a shared slot. A counter at run time is not enough.
2. **Amy's own library lends stacks,** also for tasks whose code lends nothing **[A]**: `Sending` in `channels.amy` has the *value* on the stack of the sender; `Waiting` in
   `shared.amy` is linked into the door; `State` lies in the frame that opens a group; `Range` and `Mapping` in `parallelMap`; `inFrame` children. A proof about user code alone is wrong.
3. **Late readers see another task,** not old data. Today a stack is never used again while its task lives.
4. **Moving races with waking.** It needs states (runs, in place, being copied, saved) that threads claim by a swap. Copying cannot run on the slot itself.
5. **Libraries break silently.** libco's own `co_poll` had to avoid its stack if stacks are shared (`cIsShareStack`,
   [`co_routine.cpp`](https://github.com/Tencent/libco/blob/master/co_routine.cpp)) **[S]**.
6. **Tools.** ASan has to forget the shadow of a slot at each change; TSan sees two tasks at one address without order. Valgrind's false alarms with copied stacks are open since
   2018 ([396053](https://bugs.kde.org/show_bug.cgi?id=396053)) **[S]**. If the sanitizers switch the feature off, they do not test it. Then a mode is needed that always moves and fills the slot with
   garbage, as Go has with `stackPoisonCopy`.
7. **Move only when somebody else needs the slot,** as libco does with `occupy_co`. Otherwise each switch pays the table in 1.1 twice.

**Better for the rest:** small stacks with a proven limit. Amy has the whole call graph, and recursion and C are already found by `Tasks`. Such a stack stays in place, so all borrowing keeps working. On macOS
several would share a page, so without a guard page: the limit has to be a proof. LLVM reports frame sizes with `-fstack-usage`. In Zig, a builtin for it is still open ([#157](https://github.com/ziglang/zig/issues/157)); embedded Rust has [cargo-call-stack](https://docs.rs/cargo-call-stack/). *Experiment:* how many tasks that `fits` refuses have a limit below 2 KB? If few, stop.

### 1.5 The other kilobyte, and starting a task

- **Make `Fiber` small.** It has about 760 bytes; 384 of its `Worker` are gaps between groups of fields, and 64 a condition variable that no light task uses **[A]**. Tokio aligns the whole
  task to 128 bytes on arm64 and has no gaps inside (`Cell` in [`task/core.rs`](https://github.com/tokio-rs/tokio/blob/master/tokio/src/runtime/task/core.rs)) **[S]**. A task without a
  stand needs neither. *Gain:* 1.4 to about 0.8 KB per task **[I]**, more than the whole frame. *Risk:* false sharing for tasks that share work; so the gaps
  belong to the stand. *Experiment:* remove the gaps, run the 20,000 tasks above and `fork-join`.
- **Fibers without a stack are never freed [A].** A server with one peak of 100,000 connections keeps their fibers. The reason is late news about old waits. The numbers of waits could
  live in a table with generations, as handles do.
- **Begin a task as a call.** Threads that start on the stack of the scheduler and get their own only at the first wait made creation up to 1.75 times cheaper
  ([Iwasaki et al., SC'18](https://shintaro-iwasaki.github.io/pdfs/papers/SC2018_paper.pdf)) **[S]**. Flat tasks now do that. Bun's 6.3 µs against 45 for a task that waits come from the same
  idea; most of Amy's time was the page **[I]**. Measure again before anything else is done.

## 2. Fork-join

### 2.1 `parallelMap` without helpers: go straight to `map`

- **What:** `mapRange` always fills in a `Range` and a `State`, about 30 words, links them, and looks at the clock for long ranges, also if `pool.most == 0`.
- **Evidence [M]:** a million leaves in arrays of ten, one thread, best of 200, three rounds the same: `parallelMap` 6.5 ms, the same program with `map` **2.3**, a plain loop 2.1. That is
  about 37 ns for each of the 111,111 calls, and the array itself costs about 2. Rayon's 2.7 ms in `BENCHMARKS.md` sums without making arrays.
- **Fit:** good. **Cost:** one test for one thread. **Risk:** none that I see.
- **With several threads:** chili skips its queue if three jobs wait already, and calls both sides directly (`join_seq` in
  [`lib.rs`](https://github.com/dragostis/chili/blob/main/src/lib.rs)) **[S]**. The same here: inside of another `parallelMap`, if nobody is hungry and earlier parts are still open, run a short range by
  `map` and fill in nothing. *Risk:* a short range with one very long item cannot be shared any more, so only do it if the outer range has parts left.
- **Experiment:** both, one after the other, with `skynet-map` for 1 and 8 threads and with the uneven map.

### 2.2 The own half of a fork as a direct call

- **What:** Rayon calls the second half directly if nobody took it: the closure is part of the type (`run_inline` in
  [`join/mod.rs`](https://github.com/rayon-rs/rayon/blob/main/rayon-core/src/join/mod.rs)) **[S]**. Amy goes through a pointer (`runOwn`, `amy_call`).
- **Evidence:** Spice generates the local case separately, and needs two stores and a register for a fork ([README](https://github.com/judofyr/spice)) **[S]**. Amy: 0.65 against Rayon's 0.52 ms.
- **Fit:** `Task` would have to carry the function in its type, or the compiler matches `run` and `join` in one block. **Cost:** medium. The pointer is known where `run` and `join` are in one function,
  so first look why LLVM does not see through it: the block is reachable by thieves, so its `code` is loaded again.
- **Experiment:** in `finishTask`, compare the loaded address with the constant one and call that directly. LLVM can build it in then.

### 2.3 Heartbeat: not now

- **For it:** TPAL has 13.8 times lower cost per task than Cilk ([PLDI'21](https://users.cs.northwestern.edu/~pdinda/Papers/pldi21-tpal.pdf)). HBC reached 21.7 times on 64 processors where OpenMP had 14.2,
  for uneven loops ([ASPLOS'24](https://users.cs.northwestern.edu/~pdinda/Papers/asplos24-hbc.pdf)) **[S]**.
- **Against it:** TPAL was 9.8 % slower on programs that are not recursive. HBC cost 58 and 22 % on two loops with tiny bodies. chili needs 3.5 µs for a tree of 1,023 nodes that takes 1.6 without it **[S]**. And
  with a beat every 100 µs, nothing shorter is ever shared, while Amy's first `parallelMap` takes 137.
- **Amy already splits lazily:** only if someone asks. That is the main idea of lazy binary splitting (38.9 % better than TBB's default,
  [PPoPP'10](https://doi.org/10.1145/1693453.1693479), only the summary read).

### 2.4 Waking, and the first `parallelMap`

- **Rayon keeps one atomic word** with the number of idle and of sleeping threads and a counter of events. A thread that offers work reads it, and wakes nobody if someone still searches. Threads search 32 rounds
  with `yield`, then sleep ([`sleep/README.md`](https://github.com/rayon-rs/rayon/blob/main/rayon-core/src/sleep/README.md)) **[S]**.
- **The row "first `parallelMap`"** compares starting threads with waking them. The floor is the start of threads. What can be tried: the first helper starts the next one, so the caller pays for one start, not for
  seven **[I]**. *Experiment:* time from the call to the first item on each thread. If the first helper begins after 60 µs or more, only fewer threads for short work can help.

### 2.5 Continuation stealing: no

Nowa is 1.17 times as fast as Fibril and 3.84 times as TBB with 256 threads. But a thief goes on with the *parent*, which leaves stacks behind that have to be managed; giving their pages back made it 0.73 times as fast on average and saved
hardly any memory ([IPDPS'21](https://www.aspectix.cs.fau.de/Publications/2021/schmaus2021nowa.pdf)) **[S]**. Amy lets groups lie in frames and threads own their stacks, so this would be a new runtime.

## 3. Allocation

`memory.md` and `speed.md` have the comparison of allocators. Little to add:

- **Many small objects, 168 against 142 M cycles.** The tuned Rust version uses an arena. An allocator with a free list per page cannot get there, since each `free` writes to the object. What helps is knowing that a
  whole tree dies at once. *Experiment before any design:* the benchmark with `freeBox` doing nothing. That is the floor. If it is above 155, leave it **[I]**.
- **Pages on macOS:** Ruby found that giving stacks back at each reuse cost 6 to 10 times in its benchmark ([#15997](https://bugs.ruby-lang.org/issues/15997)) **[?]**, and Nowa saw the same. Flat tasks remove most of these calls.

## 4. What the compiler tells LLVM

### 4.1 Mixing sound: two voices per pass

- **What:** Amy adds one voice at a time to two buffers and loads and stores the sums each time. Two at once save half of that.
- **Evidence [M]**, C with the same loops, 8 voices, 256 frames, no fused multiply-add:

| | One by one | Two at once | Four at once |
| --- | ---: | ---: | ---: |
| mono | 239 ns | **167** | 168 |
| stereo | 331 ns | **257** | – |

- **Fit:** good. Voices with equal shape in pairs, the last alone. Results stay the same bit for bit only if the additions keep their order, `(sum + a) + b`; the C code did that.
- **Cost:** one more loop per pair of shapes. Pairs of mono and stereo can go one by one. **Risk:** loops of voices end at different places, so the pair runs up to the nearer end.
- **What it would bring:** the row is 1,167 against 959 ns. A quarter less in the adding part would be level with Rust **[I]**.
- **No gain:** `noalias` for the two sides. LLVM checks once per loop: 40.0 against 39.1 ns **[M]**.

### 4.2 Clamping

- `x > 1 ? 1 : x < -1 ? -1 : x` becomes two comparisons and two selections per vector on arm64; Rust's form too: 68.6 and 68.1 ns for 256 frames, with `fmaxnm` and `fminnm` **53.6 [M]**. LLVM may not do that itself, since
  NaN would become a number.
- **Fit:** `llvm.maximum` and `llvm.minimum` keep NaN and are one instruction each on arm64 (`fmax`, `fmin`) **[M]**. With limits other than zero the result is the same but for the bits inside a NaN **[I]**. On x86-64 they cost more than the
  comparison, so only for arm64. **Gain:** 15 ns of a part of 256 frames, 1 to 3 % of the row. Do 4.1 first.

### 4.3 Attributes

rustc now also says `captures(none)`, `captures(address, read_provenance)` for shared references without inner changes, `nofree`, `noundef`, `dead_on_unwind` with `writable` for results in memory, and `allockind` with
`alloc-variant-zeroed` for its allocator ([`abi.rs`](https://github.com/rust-lang/rust/blob/main/compiler/rustc_ty_utils/src/abi.rs), `CAPTURES_ATTRIBUTES` in
[`rustc_codegen_llvm`](https://github.com/rust-lang/rust/blob/main/compiler/rustc_codegen_llvm/src/abi.rs)) **[S]**.

- `writable` for `&mut` is behind an option there, `llvm_writable`, with an attribute to switch it off for a function. So it is not safe to copy without thinking.
- `dead_on_unwind`: useless for Amy. Its functions are `nounwind`.
- `captures`: now worth more than before. It decides what is in the frame of a task of LLVM, but not of Amy, which decides that before.

## 5. The compiler itself: memory of `amy test`

- **Where it goes:** each thread reads and checks the part of the standard library that it needs again, with memory of its own (`BENCHMARKS.md`). Bun uses one core. rustc's parallel front end also takes up to 35 % more memory
  ([Rust blog, 2023](https://blog.rust-lang.org/2023/11/09/parallel-rustc/)) **[S]**.
- **What others do:** Carbon and Zig keep each phase as flat arrays with numbers instead of addresses ([Carbon](https://github.com/carbon-language/carbon-lang/blob/trunk/toolchain/docs/README.md)) **[S]**. Such a result can be shared by all threads without
  a lock once it is finished. Sharing, not the size of a node, is what Amy lacks here **[I]**.
- **Fit:** parse the standard library once before the threads start, and share it read-only. Names are interned per thread, with a shared part for keywords; the names of `std` would go into that part. Sharing the *checked* form is harder, since checking makes
  copies for types as they are asked for.
- **Cost:** medium for parsing, high for checking. Time could get worse: the threads now wait for one. Reading takes 1.5 ms.
- **Experiment:** peak memory with 1, 2, 4 and 10 threads. The slope is the most that sharing can bring. Then count how much of a thread's memory is alive after reading `std`. If below 1 MiB, only fewer threads for small projects help.
- **Also:** each thread takes pieces of 2 MiB (`heap.rs`). Untouched pages cost nothing, so this matters only if pieces are filled badly. Check it with the same run.

## 6. Size of scripts

### 6.1 CommonJS files of React as modules: this is the whole gap

- **What:** React, its DOM part and `scheduler` are CommonJS: `exports.preinit = function …`. AmyBuild keeps them in a function that fills `exports`, so nothing in there can go. Bun has a list of packages for which it is safe to turn each `exports.x` into a variable:
  `react`, `react-is`, `react-dom`, `scheduler`, `react-client`, `react-server`, `react-refresh` (`DEFAULT_UNWRAP_COMMONJS_PACKAGES` in
  [`options.rs`](https://github.com/oven-sh/bun/blob/main/src/bundler/options.rs)). It gives up if `exports` is used in another way (`deoptimize_common_js_named_exports`) **[S]**.
- **Evidence [M]:** a page with one button, React 19, Bun 1.5.0:

| | Bytes | gzip |
| --- | ---: | ---: |
| AmyBuild | 224,164 | 69,561 |
| Bun | **211,701** | 65,587 |
| Bun, the same packages under other names | 223,203 | 68,887 |
| AmyBuild, then oxc-minify 0.164 | 218,515 | 67,406 |
| Bun, then oxc-minify | 207,547 | 64,259 |

  Without its list, Bun is 0.4 % smaller, not 5.6. The gap in AmyBuild's README is 12 kB with 1,000 components and 12 kB with 10,000: the same constant.
- **Fit:** very good. AmyBuild already removes statements that nobody needs. **Rule:** the file only has `exports.name = …` at its top level, never uses `exports`, `module` or `this` in another way, and all who ask for it use known names. A rule instead of a list also covers other packages, but then the
  order in which files run has to be kept: `require` inside of a function runs late, an import early. Bun uses a list for that reason. Begin with the same list.
- **Risk:** medium: order, and two copies if one file is asked for in both ways.
- **Experiment:** rewrite the three files by hand as modules and build. Expect about 12 kB less.

### 6.2 What is left after that

oxc still takes 2.5 % off AmyBuild's result (3.1 % with gzip), and 2.0 % off Bun's **[M]**. Of these 5.6 kB, 2.1 are names, 1.2 printing and 4.8 rewriting; they overlap. oxc runs its passes until nothing changes, and gives a name to variables of the
outer scope again in functions that do not see them ([mangler](https://github.com/oxc-project/oxc/blob/main/crates/oxc_mangler/src/lib.rs)) **[S]**.

Terser on the same file, with one pass left out each time, says which rewrites matter: `conditionals` 927 bytes, `comparisons` 768, `collapse_vars` 653, `unused` 575, `dead_code` 515, `switches` 514, `if_return` 476. `sequences` brings 155, `loops` 54, `evaluate` 22, and
`inline` makes it larger **[M]**.

So: names of outer variables first, since that helps gzip most (1.3 of 2.2 kB), then conditions and comparisons. **Risk:** each rewrite can break a program. oxc keeps a list of what it assumes
([ASSUMPTIONS.md](https://github.com/oxc-project/oxc/blob/main/crates/oxc_minifier/docs/ASSUMPTIONS.md)); have one too.

**Vite's lead with gzip** (8 to 22 %) is not explained by this. Not looked into.

## 7. `atEnd`

- **What it costs:** a box, a lock to enter the list, a lock to mark it, a call through a pointer, two calls of `amy_stay`, a lock to leave the list, the free **[A]**. All that so that a panic on *any* thread can do it.
- **Others:** Rust's `Drop` is code at the end of the block and nothing else; with `panic=abort`, nobody runs it. Go writes `defer` as code at the exits and a byte that says which are open; only a panic reads tables to find them. Before that, a `defer` cost 35 ns
  ([design](https://github.com/golang/proposal/blob/master/design/34481-opencoded-defers.md)) **[S]**. But Go runs only those of its own goroutine, while Amy promises all threads.
- **Step 1, small:** put the node into the frame of the function, as `run` does with its place, if the `Cleanup` never leaves the block. No box. A task that was copied out could not do that; a flat one can.
- **Step 2:** a list per thread or task instead of one for all, with a lock of its own that nobody else touches until a panic. The swap stays, but on a line that is in the cache.
- **Step 3:** no swap at all. The owner only writes and reads a flag; whoever panics sets the flag and makes all processors pass a barrier: `membarrier` on Linux, `thread_get_register_pointer_values` for each thread on macOS, as
  [Wine does](https://list.winehq.org/mailman3/hyperkitty/list/wine-gitlab@winehq.org/thread/S3C254K2RT6VC4LNY3RKCITV36SQPF3B) **[?]**. That takes thousands of cycles, which nobody minds in a panic. Hard to test. Only if step 2 is not enough.
- **Experiment:** time `atEnd` without `__threaded()`. That is what steps 2 and 3 can reach at best. The rest is the box and the call.

## Order

Gain times likelihood, divided by cost.

| | What | Gain | Likely? | Cost | Risk |
| ---: | --- | --- | --- | --- | --- |
| 2 | React's files as modules (6.1) | 12 kB, 5 % of a small page | measured with Bun | medium | medium |
| 3 | `parallelMap` without helpers is `map` (2.1) | 6.5 to 2.3 ms in that row | measured | one test | low |
| 4 | Two voices per pass (4.1) | 22 to 30 % of the adding | measured in C | small | low |
| 5 | Known lists for kept functions (1.2) | tasks with handlers of their own need no stack | good | medium | medium |
| 6 | Small `Fiber`, gaps only with a stand (1.5) | about 0.5 KB per task | good | small | false sharing |
| 7 | Frame sizes: name what forced a stack, leave out what is dead at each wait (1.2) | whole buffers per task | good | small | low |
| 8 | `atEnd` in the frame, list per thread (7). A shorter way is done: 28 → 14.4 ns with threads | 14 to perhaps 5 ns | fair | medium | medium |
| 9 | Shifted stack tops (1.3) | up to a quarter of a switch | fair | a few lines | low |
| 10 | Short names again in functions (6.2) | 1.9 % with gzip | measured with oxc | medium | low |
| 11 | Own half of a fork called directly (2.2) | up to 20 % of `fib` | fair | medium | low |
| 12 | Read `std` once for all threads (5) | unknown, measure the slope | fair | medium | time |
| 13 | Clamping with `llvm.minimum` on arm64 (4.2) | 1 to 3 % of mixing | measured in C | small | low |

## Do not do

- **Copy stacks,** unless 1.2 and proven small stacks leave many tasks over (1.4).
- **Use LLVM's coroutines** (1.2).
- **Pieces of stack with a check in each function:** Go left them because of loops at an edge, and C needs a large stack anyway.
- **Move stacks as Go does:** needs exact maps of all addresses, also in LLVM's registers.
- **Heartbeat** (2.3) and **continuation stealing** (2.5).
- **Give pages of stacks back at each change:** 0.73 times the speed in Nowa.
- **`noalias` for the mixer:** no difference.
- **Copy `writable` from rustc without its exceptions.**
- **More rewrites of scripts before 6.1:** `sequences`, `loops`, `evaluate` and `inline` bring next to nothing here.

## Not found out

- The mail about Rust's pieces of stack, the text of Java's JEP 491, the original post of Netflix and the paper on Fibril could not be opened.
- Why Vite is smaller with gzip.

## Read at these commits

| | | | |
| --- | --- | --- | --- |
| llvm 09b2491 | rust d35aa81 | go 9affd0f | jdk 1cd7520c |
| tokio 5b726c6 | rayon 599425d | chili 6c49338 | spice 1643d44 |
| bun f4d77ace | oxc f5992d4 | esbuild f6058f8 | carbon 410bd59 |
| libco dc6aafc | libaco d00631a | photon 8a6a878 | libfork 2f359cd |

Links go to the main branch, so names of functions are more reliable than lines.
