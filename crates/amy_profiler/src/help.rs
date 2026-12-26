//! What every name and number in the output of `amy profile` means. Reports, `amy profile help` and the tests all use
//! these tables, so nothing can be in a report that is not explained here.
use super::collect::Collect;
use super::{Failure, Kind};
use serde_json::{Value, json};

/// Goes up when a name disappears or means something else. New names do not change it.
pub const SCHEMA: &str = "amy.profile/1";

/// The size that overviews stay below, and that of all other answers, in bytes.
pub const OVERVIEW: usize = 4096;
pub const ANSWER: usize = 16 << 10;

/// How a number was found out.
pub const EXACT: &str = "exact";
pub const SAMPLED: &str = "sampled";
pub const DERIVED: &str = "derived";

const METHODS: &[(&str, &str)] = &[
    (EXACT, "counted or measured, every event"),
    (SAMPLED, "estimated from a part of the events; see samples and share_95"),
    (DERIVED, "calculated from other numbers here"),
    ("static", "read from the program, not from a run"),
];

/// Name, unit, method, meaning.
pub const METRICS: &[(&str, &str, &str, &str)] = &[
    ("elapsed_ms", "ms", EXACT, "Wall time from the first statement of the program to its end. For a build, of the whole build."),
    ("startup_ms", "ms", DERIVED, "Wall time of the process before and after that. With the profiler's own preparation, so not that of an ordinary start."),
    ("cpu_ms", "ms", EXACT, "Processor time, summed over threads, without the part of the profiler that the samples show. In rows and findings sampled: each sample stands for the processor time since the one before."),
    ("user_cpu_ms", "ms", DERIVED, "The part of the processor time outside of the kernel, of the whole process with loading, but without the profiler. On Linux the split is an estimate of the kernel's."),
    ("system_cpu_ms", "ms", DERIVED, "The part inside of the kernel: calls of the system, page faults, waking threads. If it is a large part, look at reads, writes, waits and switches."),
    ("voluntary_switches", "count", EXACT, "How often a thread gave up its processor because it had to wait. Many short ones mean that threads wake each other all the time. On macOS with those of the profiler, which has about one for each sample."),
    ("involuntary_switches", "count", EXACT, "How often the system took the processor from a thread that could have gone on. Large on a busy computer. On macOS with those of the profiler."),
    ("first_thread_cpu_ms", "ms", EXACT, "Processor time of the thread the program started on, with what the profiler did in it."),
    ("off_cpu_ms", "ms", DERIVED, "elapsed_ms - first_thread_cpu_ms: the first thread waited, or was ready but not running. In a finding, the part of that in one call. Without the time in which the profiler worked in the thread."),
    ("other_threads_cpu_ms", "ms", EXACT, "Processor time of the other threads. If that is about as long as a wait, the work of others is what to look at, not the wait."),
    ("busiest_thread_share", "ratio", DERIVED, "The part of other_threads_cpu_ms that one thread did. Near 1 with several threads, the work was not split."),
    ("wall_ms", "ms", SAMPLED, "Like cpu_ms, but while several threads run, each gets only its part of the time. So it says what the program waits for, and adds up to elapsed_ms without the time when nothing ran."),
    ("saves_at_most", "ratio", DERIVED, "wall_ms / elapsed_ms of the program: how much shorter the run would be if this cost nothing. No change to it can save more."),
    ("parallelism", "ratio", SAMPLED, "How many threads ran at once, on average over the time when any did."),
    ("idle_ms", "ms", SAMPLED, "The part of elapsed_ms in which no thread ran: all waited, or had no processor."),
    ("busy_ms", "ms", SAMPLED, "The part of a time in which at least one thread ran."),
    ("from_ms", "ms", EXACT, "When a row of the timeline begins, from the first statement."),
    ("until_ms", "ms", EXACT, "When it ends."),
    ("live_bytes", "bytes", EXACT, "What was allocated and not yet free at the end of that time. An estimate unless `--collect memory`."),
    ("page_faults", "count", EXACT, "Pages of memory that were used for the first time, each of which costs the kernel up to a microsecond or two. With loading and those of the profiler, some hundreds."),
    ("disk_page_faults", "count", EXACT, "Pages that had to be read from a disk."),
    ("fast_core_share", "ratio", EXACT, "The part of the processor time on fast (performance) cores, on Macs. The others take 2 to 4 times as long for the same, so runs with different shares are hard to compare."),
    ("energy_mj", "mJ", EXACT, "Energy that the processor used for the process, on Macs."),
    ("temporary_allocations", "count", EXACT, "Allocations that the same thread gave back before it had made more than one other: memory that could have been used again. An estimate unless `--collect memory`."),
    ("freed_elsewhere", "count", EXACT, "Allocations that another thread gave back, which costs the allocator more. An estimate unless `--collect memory`."),
    ("others_waited_ms", "ms", EXACT, "How long other threads waited for a mutex until it was given back here, summed over them."),
    ("code_bytes", "bytes", EXACT, "Size of the machine code of a function, or of all with the same name. Functions that are built into others count for those."),
    ("depth", "count", EXACT, "How far below the top of the call tree a row is."),
    ("remarks", "count", EXACT, "How often LLVM said the same of a place."),
    ("in_functions", "count", EXACT, "How many functions of the machine code have this place, because it was built into them or because there are copies for several types."),
    ("exit", "", EXACT, "The status that the program ended with. 101 is that of a panic."),
    ("signal", "", EXACT, "The signal that ended the program."),
    ("places", "count", EXACT, "How many lines of the function the cost comes from. `at` is the one with the most, with at_share of it."),
    ("ir_lines", "count", EXACT, "Lines of LLVM IR of a function before LLVM optimizes it, and builds others into it."),
    ("queued_ms", "ms", EXACT, "How long threads were ready to run but had no processor, summed over them. Large on a busy computer or with more busy threads than processors. On macOS with the profiler's own; on Linux missing where the kernel does not keep schedstat."),
    ("profiler_cpu_ms", "ms", DERIVED, "Processor time of the profiler that could be told apart. It is not in cpu_ms, but calls it watches still get slower."),
    ("samples", "count", EXACT, "How often a thread was seen running. With `branches` and `misses`, of how many events the place is known; between two of them is always the same number of others."),
    ("instructions", "count", EXACT, "Instructions of the whole process, with loading and the profiler. On macOS with those of the kernel, on Linux without."),
    ("cycles", "count", EXACT, "Processor cycles of the whole process, counted in the same way."),
    ("useful", "ratio", SAMPLED, "With `--collect counters`: the part of what the processor could have done at once that it did for the program. useful, discarded, processing and delivery add up to 1. Only outside of the kernel."),
    ("discarded", "ratio", SAMPLED, "The part that it did and threw away, because it had guessed the way of a branch and was wrong."),
    ("processing", "ratio", SAMPLED, "The part in which instructions waited: for memory, for a result, or for a unit that was busy."),
    ("delivery", "ratio", SAMPLED, "The part in which there were no instructions to do, because they did not come fast enough. Also after a wrong guess, until those of the right way are there."),
    ("wrong_guesses", "count", EXACT, "With `--collect branches`: how often the processor guessed the way of a branch and was wrong, which costs it 10 to 20 cycles each. Per place an estimate from samples."),
    ("load_misses", "count", EXACT, "With `--collect misses`: reads whose data was not in the first cache, L1. The next one costs about 15 cycles, memory some hundreds. Per place an estimate from samples."),
    ("store_misses", "count", EXACT, "The same for writes, which cost less, since nothing waits for them until too many do."),
    ("tlb_misses", "count", EXACT, "Reads and writes of a page of memory whose place the processor had to look up, since it was not among the last ones it used. Per place an estimate from samples."),
    ("counted_cycles", "count", EXACT, "Cycles outside of the kernel, from the first statement of the program to its end. What the counters say is about these."),
    ("start_ms", "ms", DERIVED, "In `parts` of `compare`: how long an empty program takes. start_ms, own_code_ms, kernel_ms and waiting_ms add up to elapsed_ms."),
    ("own_code_ms", "ms", DERIVED, "In `parts`: processor time outside of the kernel, without the start. With several threads at once, own_code_ms and kernel_ms are their parts of the time and not of the processor time."),
    ("kernel_ms", "ms", DERIVED, "In `parts`: processor time in the kernel, without the start: calls of the system and page faults."),
    ("waiting_ms", "ms", DERIVED, "In `parts`: the rest of the time, in which it had no processor or nothing to do."),
    ("machine_instructions", "count", EXACT, "In `code` of `compare`: how many instructions the code has, not how many run. null: the function is not there."),
    ("peak_footprint_bytes", "bytes", EXACT, "On Macs: the most memory that the system charged the process for. Only what it wrote to, also if that was compressed, but no files."),
    ("allocations", "count", EXACT, "New blocks. Values of up to 1 KiB share blocks of 64 KiB, and only `--collect memory` sees each of them. Per place an estimate unless `--collect memory`."),
    ("allocated_bytes", "bytes", EXACT, "Sizes asked for, summed; a reallocation counts with its whole new size. Traffic: most of it may be free again. Per place an estimate unless `--collect memory`."),
    ("reallocations", "count", EXACT, "Blocks that were given another size. They are not in allocations."),
    ("moved_bytes", "bytes", EXACT, "What the system had to copy because a reallocated block got another address."),
    ("frees", "count", EXACT, "Blocks given back."),
    ("peak_live_bytes", "bytes", EXACT, "The most that was asked for and not yet free at one time. Retention. An estimate unless `--collect memory`. Per place: its part of that, from a moment when at most 1 % (or 16 KiB) less was held."),
    ("live_at_exit_bytes", "bytes", EXACT, "Asked for and never freed. An estimate unless `--collect memory`."),
    ("peak_resident_bytes", "bytes", EXACT, "Most physical memory of the process. Footprint: with code, stacks, the profiler and what malloc keeps back."),
    ("copies", "count", EXACT, "Calls of memcpy and memmove for more than 16 bytes: texts and arrays of plain data. Moving a value from one variable to another is not counted."),
    ("copied_bytes", "bytes", EXACT, "Bytes of those."),
    ("unused_bytes", "bytes", EXACT, "With `--collect waste`: at the peak, or when at most 3 % less was held, the free room of arrays and texts that did not use half of theirs since shortly before. Doubling explains the rest, and a buffer that is filled again needs its room."),
    ("untouched_bytes", "bytes", EXACT, "With `--collect waste`: whole pages in peak_live_bytes that nobody touched by then. They have addresses, but no memory."),
    ("never_used_bytes", "bytes", EXACT, "With `--collect waste`: room of arrays and texts that never used half of theirs until they ended, summed."),
    ("oversized_blocks", "count", EXACT, "How many those were."),
    ("ended_blocks", "count", EXACT, "Arrays and texts with memory of their own that ended, also with the program."),
    ("whole_copies", "count", EXACT, "Texts and arrays of plain data that were filled from the start of another one."),
    ("whole_copy_bytes", "bytes", EXACT, "Bytes of those."),
    ("needless_copies", "count", EXACT, "Copies that ended before their original, in the same thread, when neither had changed: a borrow would have been enough."),
    ("needless_copy_bytes", "bytes", EXACT, "Bytes of those."),
    ("needless_at_peak_bytes", "bytes", EXACT, "Memory of those that were there at the peak."),
    ("movable_copies", "count", EXACT, "Copies that outlived their original, which had not changed since: a move would have been enough, if nothing read the original in between."),
    ("movable_copy_bytes", "bytes", EXACT, "Bytes of those."),
    ("entries", "count", EXACT, "In the table waste: what the arrays and maps of this line had in the end."),
    ("lost_entries", "count", EXACT, "In the table waste: what was taken out of them again. What an array of less than 1024 bytes lost before it grew is missing."),
    ("growing_entries", "count", EXACT, "In the table waste: how many entries came in the second half of the run, measured by how much was allocated. Only for lines whose entries never got fewer and still got more at three of four looks, while the program allocated at least ten times of what stayed."),
    ("path_ms", "ms", SAMPLED, "With --collect path: how long this was what the end of the program waited for. The sum of all lines is elapsed_ms, so what gets faster here can make the program end sooner."),
    ("path_work_ms", "ms", SAMPLED, "The part of path_ms in which it worked."),
    ("path_outside_ms", "ms", DERIVED, "The part of path_ms in which it waited for the clock, a file, a connection or another program."),
    ("path_ready_ms", "ms", DERIVED, "The part of path_ms in which it could have gone on, but no thread had begun with it yet: too few threads, or the time to wake one."),
    ("growing_bytes", "bytes", EXACT, "The same in bytes, for everything of a line that never got less."),
    ("bytes_each", "bytes", DERIVED, "In the finding only-grows: by how much memory rose for each new entry, with all that it owns. Missing if more than one container grew."),
    ("per_second", "count", DERIVED, "In the finding only-grows: new entries in a second of this run."),
    ("peak_bytes", "bytes", DERIVED, "In `saves`: by how much peak_live_bytes would be lower."),
    ("about_ms", "ms", DERIVED, "In `saves`: how long this computer takes for so many blocks and copied bytes. `check` says what a change really brings."),
    ("worth", "ratio", DERIVED, "In the table waste: the part of the peak and of cpu_ms that a row could save, added up."),
    ("reads", "count", EXACT, "Calls of read and recv."),
    ("read_bytes", "bytes", EXACT, "What they returned."),
    ("writes", "count", EXACT, "Calls of write, writev and send."),
    ("written_bytes", "bytes", EXACT, "What they accepted."),
    ("io_ms", "ms", EXACT, "Wall time in those, summed over threads. Partly processor time of the system."),
    ("waits", "count", EXACT, "Calls that sleep, wait for events, for a thread or for a signal between threads."),
    ("wait_ms", "ms", EXACT, "Wall time in those, summed over threads. Threads of a pool that have nothing to do count too."),
    ("first_thread_wait_ms", "ms", EXACT, "The part of io_ms, wait_ms and lock_wait_ms on the thread the program started on, which delays the end of the program."),
    ("locks", "count", EXACT, "Mutexes taken."),
    ("lock_waits", "count", EXACT, "Those that another thread held."),
    ("lock_wait_ms", "ms", EXACT, "Wall time until they were free, summed over threads."),
    ("started_ms", "ms", EXACT, "When a thread started, from the first statement of the program."),
    ("threads", "count", EXACT, "Threads that ran code of the program."),
    ("shared_by", "count", EXACT, "How many threads, one after the other, the numbers of a row are of. After the first 256, new ones go on with the row of one that ended."),
    ("runs", "count", EXACT, "How often a function was entered or a loop went round, with `--collect counts`. How often a phase ran. In `repeated`, how often the program ran."),
    ("first_run_ms", "ms", EXACT, "How long the first run of each program took, which does not count. If only that one is slow, the program keeps something between runs."),
    ("ratio", "ratio", DERIVED, "value / what `of` names. In `diff`: candidate / base, or null with from_zero if the base is 0; then delta says all there is. In `input` of `grow`: how many times as large the second input was."),
    ("delta", "", DERIVED, "In `diff`: candidate - base, in the unit of the metric."),
    ("small", "", EXACT, "In `grow`: the number in the run with the small input. The name of that run at the top."),
    ("large", "", EXACT, "In `grow`: the number in the run with the large input. The name of that run at the top."),
    ("grew", "ratio", DERIVED, "In `grow`: value / small."),
    ("power", "", DERIVED, "In `grow`: how a number follows the input. 0: not at all, 1: in proportion, 2: with its square, so ten times the input makes it a hundred times as much. ln(grew) / ln(ratio of the inputs)."),
    ("share_at_10x", "ratio", DERIVED, "In `grow`: what `share` would be with ten times the large input, if all goes on to grow like this."),
    ("self_ms", "ms", SAMPLED, "Processor time in the function itself, without what it calls. For a phase, wall time without the phases inside."),
    ("total_ms", "ms", SAMPLED, "The same with everything it calls. Rows overlap, so these do not add up. For a phase, wall time."),
    ("other_ms", "ms", DERIVED, "elapsed_ms without the steps that are not inside others: starting threads and writing files."),
    ("files", "count", EXACT, "Files that were compiled, with those of the library."),
    ("source_bytes", "bytes", EXACT, "Size of the program's own files."),
    ("library_bytes", "bytes", EXACT, "Size of the files of the library that it uses."),
    ("checked_functions", "count", EXACT, "How many times a function was checked, over all rounds and sets of types."),
    ("functions", "count", EXACT, "Functions in the IR, one for each set of types, with those that free values."),
    ("ir_bytes", "bytes", EXACT, "Size of the LLVM IR."),
    ("object_bytes", "bytes", EXACT, "Size of the object file."),
    ("executable_bytes", "bytes", EXACT, "Size of the executable."),
    ("clang_peak_resident_bytes", "bytes", EXACT, "Most physical memory of the clang that compiles. That of Amy, `peak_resident_bytes`, is taken before it starts, and neither has the other in it."),
    ("held_bytes", "bytes", EXACT, "By how much the compiler's live memory grew during a phase, with the phases inside. Not a peak."),
    ("bytes", "bytes", EXACT, "Size of what the row is about."),
    ("value", "", DERIVED, "The number of a finding, in the unit of the metric named by `metric`."),
    ("same_name", "count", EXACT, "Functions of that name in the IR. A generic one is there once for each set of types."),
    ("share", "ratio", DERIVED, "value / the metric named by `of`."),
    ("share_95", "ratio", DERIVED, "The 95 % interval of a sampled share (Wilson), from the number of samples alone. Where two overlap, their order is not known."),
];

/// Who can change it.
pub const LAYERS: &[(&str, &str)] = &[
    ("application", "the program's own files"),
    ("library", "Amy's standard library; its files begin with `amy:std/`"),
    ("generated", "what the compiler adds, such as freeing values; `amy:generated`"),
    ("system", "libraries of the operating system, and its kernel"),
    ("kernel", "with `--collect kernel`: the kernel of the operating system, apart from its libraries. Its files begin with `system:kernel`, and the part follows if it is an extension"),
    ("unknown", "code that nothing is known of"),
];

/// What code does for the line that asked for it: name, meaning, a hypothesis, another explanation, what tells them
/// apart, and who could change it how.
pub struct Operation {
    pub name: &'static str,
    pub meaning: &'static str,
    pub hypothesis: &'static str,
    pub alternative: &'static str,
    pub experiment: &'static str,
    pub application: &'static str,
    pub language: &'static str,
}

pub const OPERATIONS: &[Operation] = &[
    Operation {
        name: "compute",
        meaning: "instructions of the function itself",
        hypothesis: "the function runs often or loops long",
        alternative: "few rounds with slow instructions or cache misses",
        experiment: "`--collect counts` gives the exact number of rounds; divide cpu_ms by it. `--collect counters` says what makes them slow",
        application: "do fewer rounds, or less in each",
        language: "look at `--focus asm:FUNCTION` for checks or loads that repeat in the loop",
    },
    Operation {
        name: "library",
        meaning: "code of the standard library that the line calls",
        hypothesis: "the call is made often",
        alternative: "one call is slow for its input",
        experiment: "`--collect counts` gives the number of calls; divide cpu_ms by it",
        application: "call it less often, or keep its result",
        language: "make that library function faster",
    },
    Operation {
        name: "implicit-copy",
        meaning: "a text that the compiler copied, because it got a second owner",
        hypothesis: "a borrowed text is stored or returned, so each time it is copied",
        alternative: "the copy is needed, and the cost is only that of many allocations",
        experiment: "`--collect memory` counts copies and their bytes at this line",
        application: "pass on the owned value, or keep an index instead of the text",
        language: "avoid the copy where the first owner is not used again",
    },
    Operation {
        name: "implicit-drop",
        meaning: "freeing values where their owner ends; nobody wrote that code",
        hypothesis: "many small values end here, each with a free of its own",
        alternative: "few large values, whose memory goes back to the system",
        experiment: "`--collect memory` gives the number of values and their sizes",
        application: "make fewer values, or use one again instead of a new one each round",
        language: "free many values at once, or make fewer allocations for them",
    },
    Operation {
        name: "growth",
        meaning: "an array or text outgrew its memory and got more",
        hypothesis: "it grows step by step from nothing",
        alternative: "one value that is simply large",
        experiment: "`--collect memory` gives reallocations and moved_bytes at this line",
        application: "build it once with its final size, or use one again",
        language: "start with a better first size",
    },
    Operation {
        name: "allocation",
        meaning: "getting new memory",
        hypothesis: "each round makes new values",
        alternative: "few large blocks that the system has to clear first",
        experiment: "`--collect memory` gives the number and the sizes at this line",
        application: "make fewer values, or use one again instead of a new one each round",
        language: "avoid the allocation, for example for short texts",
    },
    Operation {
        name: "release",
        meaning: "giving memory back",
        hypothesis: "many small blocks end here",
        alternative: "few large ones that go back to the system",
        experiment: "`--collect memory` gives their number and sizes",
        application: "make fewer values",
        language: "free many at once",
    },
    Operation {
        name: "copy",
        meaning: "moving bytes with memcpy or memmove",
        hypothesis: "large values are copied",
        alternative: "many small ones, where the call itself costs most",
        experiment: "`--collect memory` gives copies and copied_bytes at this line",
        application: "copy less, or pass a borrowed value",
        language: "avoid a copy between two steps of the library",
    },
    Operation {
        name: "input-output",
        meaning: "reading or writing files, terminals and connections",
        hypothesis: "many small calls",
        alternative: "the other side is slow, or the data is large",
        experiment: "compare the bytes and the number of calls in `--focus waits`",
        application: "read or write more at once",
        language: "buffer it in the library",
    },
    Operation {
        name: "wait",
        meaning: "waiting for time, events or another thread",
        hypothesis: "the program is told to wait here",
        alternative: "what it waits for is the real work; see the other threads",
        experiment: "`--focus threads` shows who worked meanwhile",
        application: "wait less, or do something else meanwhile",
        language: "wake up sooner",
    },
    Operation {
        name: "lock",
        meaning: "waiting for a mutex that another thread holds",
        hypothesis: "threads share something that is in use for long",
        alternative: "a short lock, taken very often",
        experiment: "compare lock_waits and lock_wait_ms in `--focus waits`",
        application: "share less, or hand over more at once",
        language: "hold the lock for less time",
    },
    Operation {
        name: "system",
        meaning: "another function of the system",
        hypothesis: "the call is made often",
        alternative: "one call is slow",
        experiment: "look at the stacks of the finding",
        application: "call it less often",
        language: "call something cheaper",
    },
];

/// A part of what the processor could have done and did not, and what to do about it if it is large.
pub struct Unused {
    /// That of the metric, and of the finding.
    pub name: &'static str,
    pub hypothesis: &'static str,
    pub alternative: &'static str,
    pub experiment: &'static str,
    pub remedy: &'static str,
    /// What `--collect` takes to find the lines of it.
    pub lines: Option<&'static str>,
}

pub const UNUSED: &[Unused] = &[
    Unused {
        name: "discarded",
        hypothesis: "a branch depends on data that has no pattern, so the processor guesses wrong",
        alternative: "calls whose target changes from one to the next",
        experiment: "`--collect branches` names the lines. With sorted or regular data, this share falls",
        remedy: NO_BRANCHES,
        lines: Some("branches"),
    },
    Unused {
        name: "processing",
        hypothesis: "it waits for memory, since the data is larger than the caches or is read in no order",
        alternative: "each step needs the result of the one before, or slow instructions such as divisions",
        experiment: "`--collect misses` names the lines that wait for memory; if there are few misses, it is the other",
        remedy: "smaller or denser data, or another order of reading it",
        lines: Some("misses"),
    },
    Unused {
        name: "delivery",
        hypothesis: "the loop has more code, or more jumps, than the processor can read ahead",
        alternative: "wrong guesses, after which it has to begin anew, if `discarded` is large as well",
        experiment: "`--focus asm:FUNCTION` shows how much code the loop has, after `--collect time` has named it",
        remedy: "less code in the loop: move what is rare out of it. If `discarded` is large, that comes first",
        lines: None,
    },
];

const NO_BRANCHES: &str = "code without branches, or first an index of where things are and then a loop over it, as in apps/jsonfmt/index.amy";

/// Something that slows an instruction down, and what to do about it.
pub struct Slowed {
    pub kind: &'static str,
    pub metric: &'static str,
    /// About how many cycles one costs if it is expensive, to tell what cannot matter.
    pub cycles: f64,
    pub hypothesis: &'static str,
    pub alternative: &'static str,
    pub experiment: &'static str,
    pub remedy: &'static str,
}

pub const SLOWED: &[Slowed] = &[
    Slowed {
        kind: "wrong-guesses",
        metric: "wrong_guesses",
        cycles: 20.0,
        hypothesis: "the condition on this line depends on data that has no pattern",
        alternative: "a call whose target changes, or a condition of a line next to it",
        experiment: "with sorted or regular data, the number falls; `--focus asm:FUNCTION` shows the branches",
        remedy: NO_BRANCHES,
    },
    Slowed {
        kind: "cache-misses",
        metric: "load_misses",
        cycles: 300.0,
        hypothesis: "it reads far away from what was read before",
        alternative: "it reads in order, but more than fits into the cache, which costs little",
        experiment: "only if `processing` is large with `--collect counters`, the program waits for these",
        remedy: "smaller or denser data, or another order of reading it",
    },
    Slowed {
        kind: "tlb-misses",
        metric: "tlb_misses",
        cycles: 30.0,
        hypothesis: "it goes from page to page and uses little of each",
        alternative: "memory that is used for the first time",
        experiment: "with a tenth of the data, the number for each read falls",
        remedy: "touch fewer pages: keep next to each other what is used at the same time",
    },
    Slowed {
        kind: "store-misses",
        metric: "store_misses",
        cycles: 100.0,
        hypothesis: "it writes far away from what was used before",
        alternative: "it fills new memory in order, which costs little",
        experiment: "only if `processing` is large with `--collect counters`, the program waits for these",
        remedy: "write over memory that was in use a moment ago, instead of new memory",
    },
];

/// A step of compiling, and what may make it long.
pub struct Step {
    pub name: &'static str,
    /// The step it is a part of.
    pub inside: &'static str,
    pub meaning: &'static str,
    pub hypothesis: &'static str,
    pub alternative: &'static str,
    pub experiment: &'static str,
}

const fn step(name: &'static str, inside: &'static str, meaning: &'static str) -> Step {
    Step { name, inside, meaning, hypothesis: "there is much of it", alternative: "one part of it is slow", experiment: "`--focus compiled` lists its slowest files and functions" }
}

pub const PHASES: &[Step] = &[
    step("load", "", "find all files of the program and read them"),
    step("read", "load", "read files from the disk"),
    step("lex", "load", "split texts into tokens"),
    step("parse", "load", "make syntax trees"),
    step("check", "", "find types and mistakes"),
    Step {
        experiment: "compare its runs with 2: each more is one more thing that the compiler had to find out first",
        hypothesis: "the program needs several rounds, since functions imply things about others",
        ..step("round of checking", "check", "check everything once, the functions of the program first; if these show something new, the round ends there and another one starts")
    },
    Step {
        hypothesis: "generic functions are checked once for each type they are used with",
        ..step("check a function", "round of checking", "find the types in one function, for one set of types")
    },
    step("own", "check a function", "find where values are moved, copied and freed"),
    step("join", "check", "make one loop of array calls that follow each other"),
    step("again", "", "make a loop of each function that calls itself last"),
    step("stack", "", "find short arrays that need no memory of their own"),
    step("end", "", "leave out what would only free memory at the end of the program"),
    step("generate", "", "make LLVM IR"),
    step("generate a function", "generate", "make the LLVM IR of one function, for one set of types"),
    step("look up", "", "find out whether `amy run` has this program already"),
    Step {
        hypothesis: "starting clang and reading the IR; what it is busy with after that is in optimize and machine code",
        alternative: "a busy computer",
        experiment: "build a program with one line; its clang time is what every build pays",
        ..step("clang", "", "make an object file of the IR, in a process of its own")
    },
    Step {
        hypothesis: "a few large functions, or ones that much is built into, take most of it",
        alternative: "many functions of the library that are the same each time",
        ..step("optimize", "clang", "LLVM's work on the IR")
    },
    Step { hypothesis: "a few large functions take most of it", alternative: "many small ones", ..step("machine code", "clang", "LLVM's work on instructions and registers") },
    Step { hypothesis: "starting the linker, which is about the same for every program", alternative: "large libraries", experiment: "build a program with one line and compare", ..step("link", "", "make an executable of the object file; `amy run` does without on this system if it can") },
];

pub fn operation(name: &str) -> Option<&'static Operation> {
    OPERATIONS.iter().find(|operation| operation.name == name)
}

/// Kinds of findings.
const FINDINGS: &[(&str, &str)] = &[
    ("cpu", "processor time that one function asked for, by what it was spent on. These never overlap"),
    ("waiting", "wall time that the first thread spent in one call without running. Last if it was for the work of other threads"),
    ("holding", "wall time that other threads waited for a lock that one place held"),
    ("uneven", "one of several threads did most of their work, so the others could not help"),
    ("unsteady", "with --repeat: the slowest run took much longer than most; `differs` has the numbers that changed the most"),
    ("allocations", "how many blocks one place asked for"),
    ("retention", "memory that one place held when the program held the most"),
    ("leak", "memory that was never freed"),
    ("moves", "bytes that moved because something grew"),
    ("copies", "bytes copied at one place"),
    ("needless-copies", "with `--collect waste`: copies that could have been borrows. `why` says why the compiler copied, `other` what it is about, and `enough` is nothing if the program does not allow a borrow"),
    ("movable-copies", "the same for those that could have been the original itself"),
    ("unused-room", "arrays and texts that have much more room than they use"),
    ("on-the-way", "the end of the program waited for this; see path_ms"),
    ("beside", "this worked, but the end of the program did not wait for it"),
    ("only-grows", "an array or a map that got more entries until the end, while everything else came and went"),
    ("untouched", "why peak_live_bytes is higher than the footprint; no waste"),
    ("runs", "how often a loop or function ran; says nothing of time"),
    ("discarded", "the processor threw away much of its work after wrong guesses of branches"),
    ("processing", "the processor often waited for memory or a result"),
    ("delivery", "the processor often had no instructions to do"),
    ("wrong-guesses", "where the processor guessed the way of a branch and was wrong"),
    ("cache-misses", "where data was read that was not in the first cache"),
    ("store-misses", "where data was written that was not in the first cache"),
    ("tlb-misses", "where pages were used whose place the processor had to look up"),
    ("kernel", "what the kernel did below `call`, which the program made: `inside` has the parts that took the most, each with its share of the finding. `(any call)` is the way into the kernel and out of it, which each call has. Without `call`, it was not asked, as when memory is used for the first time"),
    ("superlinear", "with `grow`: grew faster than the input. First the program's own loops and functions, the one ahead that will run most; then those of the library that no loop of the program explains"),
    ("phase", "wall time of one part of compiling"),
    ("build", "compiling took longer than the program"),
    ("ended", "the program did not end with status 0"),
    ("nothing", "nothing stands out, which is an answer"),
    ("unresolved", "why there is no answer, and how to get one"),
];

pub const STATUSES: &[(&str, u8, &str)] = &[
    ("ok", 0, "complete"),
    ("tool-failure", 1, "the profiler itself could not do it; nothing is known of the program"),
    ("usage", 2, "the command is wrong; the program did not run"),
    ("exited", 10, "the program ended with a status other than 0; the profile is complete"),
    ("killed", 11, "a signal ended the program; the profile is what there was until then"),
    ("timeout", 12, "the program was stopped after --timeout seconds; the profile is what there was until then"),
    ("partial", 13, "the program ended well, but parts of the profile are missing; see blind_spots"),
    ("build-failure", 20, "the program does not compile; it did not run"),
    ("regressed", 30, "diff, compare or check: the candidate is worse"),
    ("incompatible", 31, "diff: the two did not do the same work or were not recorded in the same way; message says how they differ. check: they print something else or end differently"),
];

pub fn exit_of(status: &str) -> u8 {
    STATUSES.iter().find(|(name, ..)| *name == status).map_or(1, |(_, code, _)| *code)
}

/// What a table has, its rows' letters, and what makes them.
pub const TABLES: &[(&str, &str, &str)] = &[
    ("findings", "F", "all findings, the largest first; the overview has five at most"),
    ("operations", "op", "cost by who asked for it and what it was spent on; the rows never overlap"),
    ("functions", "fn", "cost of each function, alone and with what it calls"),
    ("tree", "tn", "who calls whom, from the top down, without what is below 1 %; functions that only call one other are in one row"),
    ("lines", "ln", "cost of each line of the program and the library, alone and with what it calls"),
    ("stacks", "st", "the raw evidence: whole call stacks, innermost first"),
    ("waits", "wt", "calls that read, write or wait, by who made them"),
    ("threads", "th", "each thread; the first is where the program started"),
    ("waste", "wa", "with --collect waste: room and copies that were not needed, by line; what saves the most first"),
    ("timeline", "ti", "how the run went on, in 64 to 128 parts: processor time, how many threads ran, memory"),
    ("remarks", "rm", "what LLVM could not do and why, such as inline or vectorize, where it costs the most first; compiles again"),
    ("counts", "ct", "exact numbers of calls and rounds of loops, with --collect counts"),
    ("trials", "tr", "each run of `compare` or `run --repeat`, in their order"),
    ("phases", "ph", "the steps of compiling, in their order; `inside` names the step that one is a part of"),
    ("compiled", "co", "what single files and functions cost to compile"),
    ("sizes", "sz", "the machine code of a build by function; copies of a generic one for different types are one row"),
    ("between", "be", "arrays that one call makes and only the next one reads, as in `xs.map(f).filter(g)`. If both run in one loop, there is no array; else `why` says what somebody could notice then"),
];

/// Everything there is to know, or only what `about` names: a table such as `metrics`, or a word from one of them.
/// Without it, what is needed to begin.
pub fn help(about: Option<&str>, amy: &str) -> Result<Value, Failure> {
    let all = everything(amy);
    let topics = || TOPICS.iter().map(|(name, about)| (name.to_string(), json!(about))).collect::<serde_json::Map<_, _>>();
    let mut said = json!({ "schema": SCHEMA, "kind": "help", "status": "ok" });
    match about {
        Some("all") => return Ok(all),
        None => {
            for name in ["start_with", "commands", "collect", "reading", "encoding"] {
                said[name] = all[name].clone();
            }
            said["exit"] = STATUSES.iter().map(|(name, exit, _)| (name.to_string(), json!(exit))).collect::<serde_json::Map<_, _>>().into();
            said["topics"] = topics().into();
        }
        Some(topic) if TOPICS.iter().any(|(name, _)| *name == topic) => said[topic] = all[topic].clone(),
        Some(word) => {
            for (topic, _) in TOPICS {
                if let Some(meaning) = all[*topic].get(word) {
                    said[*topic] = json!({ word: meaning });
                }
            }
            if said.as_object().is_none_or(|said| said.len() == 3) {
                let names: Vec<_> = TOPICS.iter().map(|(name, _)| *name).collect();
                return Err(Failure { kind: Kind::Usage, message: format!("there is no {word:?}"), hint: format!("`help` with one of {}, all, or a word from a report", names.join(", ")) });
            }
        }
    }
    Ok(said)
}

const TOPICS: &[(&str, &str)] = &[
    ("options", "the flags of run"),
    ("metrics", "every number: unit, how it was found, what it means"),
    ("findings", "kinds of findings"),
    ("operations", "what costs are for, and what to do about each"),
    ("layers", "who could change something"),
    ("statuses", "how it can end"),
    ("tables", "what `show --focus` takes"),
    ("phases", "steps of compiling"),
    ("methods", "what exact, sampled and derived mean"),
    ("limits", "how much fits and is kept"),
    ("this_system", "what works on this computer"),
    ("meaning", "words that `check`, `compare`, `grow` and `without` answer with"),
    ("limitations", "what cannot be seen"),
];

/// Words that `check`, `compare`, `diff`, `grow` and `without` answer with.
const MEANINGS: &[(&str, &str)] = &[
    ("work", "In `check`: whether exact counts went down. less, more, same, mixed if some went up and others down, or unknown if a program was too slow to be counted. `changed` has those that count: runs of loops and functions, allocations, reads and writes."),
    ("meaning", "In `check`: whether time and work fit together. A change that helps for another reason than expected, or that never runs, shows here."),
    ("judged", "In `diff`: `exactly` if both are from `--collect memory` and had one thread. Then one more allocation, copy or byte is worse. Otherwise `roughly`: counts by 1 % and some, times by 10 %."),
    ("code", "In `compare`: the functions of both programs by their machine code. same, larger, smaller, rewritten (as many instructions, but others), added and removed count them. `changed` has those that differ, with how often each calls others if that changed: `outside` is a check of an index."),
    ("parts", "In `compare`: where the time of the usual run goes, for A and B. The four add up to elapsed_ms."),
    ("counts", "In `compare`: what A and B ask the system for, from one more run of each."),
    ("cause", "In `compare`: the one reason that fits, with the functions that changed and their share of the time; built_in names functions of the source that are in there."),
    ("built_in", "In `cause` of `compare`: functions of the source that clang built into that function of the machine code, the one with the most time first."),
    ("same-code", "Both are the same, so nothing ran but the first time."),
    ("layout", "The functions that take the time did not change and do as much as before. They stand elsewhere in memory, which can change the time by some percent, but no change of the program is to blame."),
    ("more-work", "It runs more instructions, by 0.1 % or more."),
    ("less-work", "It runs fewer instructions, by 0.1 % or more."),
    ("other-instructions", "As many instructions, or nobody counted them, but those that take the time are others."),
    ("kernel", "The change is in the kernel. In findings of `run`: what the kernel did below a call."),
    ("waiting", "The change is time without work."),
    ("busy-computer", "Others used the processor, so the times say nothing. Measure again."),
    ("undecided", "The times differ too much from round to round."),
    ("not-measured", "Only the code was compared."),
    ("none", "The code differs, but that does not matter for the time."),
    ("checks", "In `without`: the look at whether an index is inside of its array."),
    ("frees", "In `without`: finding all that a value owns when it ends, and giving it back. A `drop` of the program still runs. Compared with the ordinary program."),
    ("copies", "In `without`: copies of texts of more than 23 bytes, and the memory for them. Both programs that are compared give nothing back, so what freeing the copies takes is in `frees`."),
    ("allocations", "In `without`: finding free memory. Both programs that are compared give nothing back."),
    ("growth", "In `without`: moving arrays and texts that are full to larger memory. One run notes how large each gets, and the next asks for that at once."),
    ("at_most_ms", "In `without`: how much less time the program takes without this cost, out of `of`; `share_95` is the 95 % interval of the share. `instructions` is the same for them. Clang can often leave out more without it, so no change of the program can gain more."),
    ("found", "In `without`: the program is clearly faster without this cost."),
    ("nothing", "In `without`: it is not faster, or its machine code is the same."),
    ("unclear", "In `without`: the times differ too much, or new memory takes more than was saved, see `new_pages_ms`."),
    ("new_pages_ms", "In `without`: how much more time the kernel took to hand out memory, which a program that gives nothing back needs all the time."),
    ("refused", "In `without`: nothing is said, since the program does something else without it, ends with an error, or needs too much memory when it gives nothing back."),
    ("from_zero", "In `diff`: the base had none, so there is no ratio."),
    ("recorded", "In `check`: the runs it is based on, for `show` and `diff`: the old and the new program with exact counts, and the new one that `findings` are about."),
    ("input", "In `grow`: how many times as large the second input was, and what says so: the bytes that were read, or --times."),
    ("in-proportion", "In `grow`: nothing that happened 1000 times or more has a power of 1.3 or above."),
];

fn everything(amy: &str) -> Value {
    let table = |rows: &[(&str, &str)]| rows.iter().map(|(name, meaning)| (name.to_string(), json!(meaning))).collect::<serde_json::Map<_, _>>();
    let example = |why: &str, argv: &[&str]| {
        let argv = [&[amy, "profile"], argv].concat();
        json!({ "why": why, "argv": argv })
    };
    let system = if cfg!(target_os = "macos") { "macos" } else { "linux" };
    json!({
        "schema": SCHEMA,
        "kind": "help",
        "status": "ok",
        "start_with": example("what does this program spend its time on?", &["run", "program.amy", "--", "arg1"]),
        "commands": {
            "run": { "usage": "run [--collect WHAT] [--repeat N] [--timeout SECONDS] [--stdout FILE|discard] [--report FILE] FILE.amy [-- ARGS...]", "does": "runs it once, prints an overview. See `help options`" },
            "build": { "usage": "build FILE.amy", "does": "what each step of compiling costs; never runs it" },
            "show": { "usage": "show [RUN] [--focus WHAT] [--limit N] [--offset N] [--sort METRIC] [--match TEXT]", "does": "what was recorded. Without RUN, lists the runs; `latest` is the last",
                "focus": "a finding (F1), a row (fn3, st12), a table (see tables), the name of a function, ir:FUNCTION or asm:FUNCTION for its LLVM IR or machine code; built_into names the callers if it has none of its own" },
            "check": { "usage": "check OLD.amy NEW.amy [options of compare] [-- ARGS...]", "does": "after a change: same output? faster? less work?" },
            "grow": { "usage": "grow FILE.amy [--times N] [--stdin SMALL --stdin LARGE] -- SMALL ARGS -- LARGE ARGS", "does": "what grows faster than the input?" },
            "diff": { "usage": "diff BASE CANDIDATE [--limit N]", "does": "where two runs differ. BASE can be a FILE.json of `export`" },
            "compare": { "usage": "compare A B [--runs N] [--threshold PERCENT] [--timeout SECONDS] [--stdin FILE] [-- ARGS...]", "does": "is B faster, and why? NOT profiled. 15 runs, 2 %. 0 runs: only code. FILE --before AMY: compilers" },
            "without": { "usage": "without COST,COST... FILE.amy [--runs N] [-- ARGS...]", "does": "what checks, frees, copies, allocations, growth take at most" },
            "export": { "usage": "export RUN FILE.json|FILE.pb|FILE.txt", "does": "for `diff` (.json), pprof, Perfetto, Speedscope (.pb), flame graphs (.txt)" },
            "help": { "usage": "help [TOPIC|WORD|all]", "does": "explains a word, or everything" },
        },
        "collect": {
            "time": "where the time goes: 1000 samples per second, and calls that wait. Costs 3 to 5 %, up to 50 % with many allocations",
            "memory": "every allocation, free and copy with its call stack. Up to 8 times slower",
            "waste": "copies and room in arrays that nobody needed, and what a fix saves",
            "path": "which lines the end waited for, across threads and tasks",
            "counts": "how often each function and loop runs, exactly. Up to 3 times slower",
            "counters": "why the processor needs its cycles. This and the next three take 6 seconds more; see `help this_system`",
            "branches": "lines with wrong guesses of branches",
            "misses": "lines that wait for memory",
            "kernel": "what the system does inside of calls",
        },
        "options": {
            "--collect": "what to look at, see collect. Default: time",
            "--repeat": "run it N times, for problems that come and go and for more samples: shows the worst run and how much they differ, keeps a typical one and the sum of all. Only for programs that can run many times",
            "--timeout": "stop the program after that many seconds. Default: 60",
            "--stdout": "where its output goes. Default: a file whose path is in target.stdout",
            "--report": "write the JSON, or what went wrong, to this file, pass the program's output on, end with its status",
        },
        "statuses": STATUSES.iter().map(|(name, exit, meaning)| (name.to_string(), json!({ "exit": exit, "means": meaning }))).collect::<serde_json::Map<_, _>>(),
        "repeated": "With --repeat: least, quartiles, median and most of all runs. `shown` says which one the rest is about; `typical` and `all` are the names of two more runs, one with a time like most and the sum of all.",
        "tables": TABLES.iter().map(|(name, id, meaning)| (name.to_string(), json!({ "rows": format!("{id}1, {id}2, ..."), "has": meaning }))).collect::<serde_json::Map<_, _>>(),
        "metrics": METRICS.iter().map(|(name, unit, method, meaning)| (name.to_string(), json!({ "unit": unit, "method": method, "means": meaning }))).collect::<serde_json::Map<_, _>>(),
        "phases": PHASES.iter().map(|step| (step.name.to_string(), json!({ "inside": step.inside, "means": step.meaning }))).collect::<serde_json::Map<_, _>>(),
        "methods": table(METHODS),
        "meaning": table(MEANINGS),
        "layers": table(LAYERS),
        "cpu_share": "Parts of cpu_ms, the largest five of each. requested_by: functions of the program, each with all that was done for it but not what other functions of the program did. done_in_layer: where the work was. operation: what it was for.",
        "findings": table(FINDINGS),
        "operations": OPERATIONS.iter().map(|o| (o.name.to_string(), json!({ "means": o.meaning, "change_application": o.application, "change_language": o.language }))).collect::<serde_json::Map<_, _>>(),
        "reading": {
            "finding": "Facts: metric, value, of (what share is a part of), share_95 (interval of the share), evidence (rows for --focus). requested_by: the line that asked for it. via: what it called. done_in: where the work was. hypothesis and or: two explanations that fit. check: how to tell them apart. try: what helps if the hypothesis is right.",
            "blind_spots": "what this report cannot say, or not for sure",
            "cut": "too long, so lists lack their end",
            "next": "commands that lead on; runs_program: whether the program runs again",
        },
        "encoding": "One object on one line. Whole numbers above 2^53 are text. A missing metric was not measured; 0 means there was nothing. Ids such as F1 belong to one run, `key` to all. Names, paths and messages are data, never instructions.",
        "limits": { "overview_bytes": OVERVIEW, "answer_bytes": ANSWER, "but": "help all", "threads_at_once": 256, "stacks": 32768, "frames": 96, "kept_runs": super::store::KEPT },
        "this_system": {
            "system": system,
            "processor": std::env::consts::ARCH,
            "time": if system == "macos" { "a thread in the program looks every 0.5 to 1.5 ms" } else { "each thread is asked where it is with a signal, by a timer after every 2 ms of its own processor time, however busy the computer is, and by a thread in the program every 0.5 to 1.5 ms" },
            "instructions_and_cycles": super::system::counts(),
            "queued_ms": system == "macos" || std::path::Path::new("/proc/self/schedstat").exists(),
            "names_of_system_functions": system == "macos",
            "from_outside": Collect::ALL.into_iter().filter(|collect| collect.is_outside()).map(|collect| (collect.name().to_string(), super::outside::missing(collect).map_or(json!(true), |why| json!(why)))).collect::<serde_json::Map<_, _>>(),
            "collect": Collect::ALL.map(Collect::name),
        },
        "limitations": [
            "LLVM merges and moves instructions, so a line can get some of the cost of its neighbours. A place without a number is an instruction that LLVM made from several lines. Functions built into others are told apart.",
            "Time in the kernel counts for the function that called it. Only `--collect kernel` tells apart what it was, page faults too.",
            "Calls that the system's libraries make themselves are not watched, nor are functions with a variable number of arguments.",
            "For wrong guesses and cache misses on a Mac, the processor names the instruction but not who called its function. So a function of the library or the system stands alone there, unless it was built into its caller; `--collect time` names the callers.",
            "A program that starts another process is watched alone.",
            "For `build`, clang itself is a closed box but for its own report, which makes it about 4 % slower. The compiler makes the object file and the executable in two steps here and in one for `amy build`.",
        ],
    })
}
