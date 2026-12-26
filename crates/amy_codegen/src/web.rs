//! What programs for the web have in place of a C library. Memory, and searching in it, is in `std/core/memory.web.amy`. What
//! only the page knows, such as where printed text goes, comes from `std/web/host.js`.
//!
//! LLVM knows `malloc`, `memcpy` and the like only with sizes of 32 bits there, while Amy has 64. So nothing here relies on
//! that: what it should write out in place, such as a copy of 8 bytes, says so itself.

/// The C function that calls each of `INSTEAD_OF_C` in the checker, without its name.
pub const PROTOTYPES: &[(&str, &str, &str)] = &[
    ("malloc", "ptr", "i64"),
    ("realloc", "ptr", "ptr, i64"),
    ("calloc", "ptr", "i64, i64"),
    ("free", "void", "ptr"),
    ("aligned_alloc", "ptr", "i64, i64"),
    ("amy.copyBlock", "ptr", "ptr, ptr, i64"),
    ("memcmp", "i32", "ptr, ptr, i64"),
    ("memchr", "ptr", "ptr, i32, i64"),
    ("strlen", "i64", "ptr"),
    ("amy_powersOfTen", "ptr", ""),
];

/// One bit for each of 64 answers, from four times 16. LLVM 21 and 22 put the parts of a single `bitcast` together in the wrong
/// order: https://github.com/llvm/llvm-project/issues/190358.
pub fn masks(on_x86: &str) -> String {
    let lanes = |part: usize| (0..16).map(|lane| format!("i32 {}", part * 16 + lane)).collect::<Vec<_>>().join(", ");
    let parts: String = (0..4).map(|part| format!(
        "  %part.{part} = shufflevector <64 x i1> %answers, <64 x i1> poison, <16 x i32> <{}>\n  %short.{part} = bitcast <16 x i1> %part.{part} to i16\n  %wide.{part} = zext i16 %short.{part} to i64\n  %at.{part} = shl i64 %wide.{part}, {}\n",
        lanes(part), part * 16,
    )).collect();
    let all = "  %low = or i64 %at.0, %at.1\n  %high = or i64 %at.2, %at.3\n  %mask = or i64 %low, %high\n";
    let whole = on_x86.replace("  %mask = bitcast <64 x i1> %answers to i64\n", &(parts + all));
    whole.replace("bitcast <64 x i1> %same to i64", "call i64 @amy.mask(<64 x i1> %same)")
}

/// Functions that only say the same all the time: there are no signals, no threads and no terminal whose size can be asked for.
const ANSWERS: &[(&str, &str, &str, &str)] = &[
    ("getenv", "ptr", "ptr", "null"),
    ("pthread_self", "i64", "", "1"),
    ("sched_yield", "i32", "", "0"),
    ("sigaction", "i32", "i32, ptr, ptr", "0"),
    ("sigaltstack", "i32", "ptr, ptr", "0"),
    ("signal", "ptr", "i32, ptr", "null"),
    ("raise", "i32", "i32", "0"),
    ("getrlimit", "i32", "i32, ptr", "-1"),
    ("mprotect", "i32", "ptr, i64, i32", "0"),
    ("pipe", "i32", "ptr", "-1"),
    ("usleep", "i32", "i32", "0"),
    ("pthread_mutex_init", "i32", "ptr, ptr", "0"),
    ("pthread_mutex_lock", "i32", "ptr", "0"),
    ("pthread_mutex_unlock", "i32", "ptr", "0"),
    ("pthread_mutex_destroy", "i32", "ptr", "0"),
    ("pthread_cond_init", "i32", "ptr, ptr", "0"),
    ("pthread_cond_signal", "i32", "ptr", "0"),
    ("pthread_cond_broadcast", "i32", "ptr", "0"),
    ("pthread_cond_destroy", "i32", "ptr", "0"),
    ("pthread_key_create", "i32", "ptr, ptr", "0"),
    ("pthread_key_delete", "i32", "i64", "0"),
    ("pthread_attr_init", "i32", "ptr", "0"),
    ("pthread_attr_setstack", "i32", "ptr, ptr, i64", "0"),
    ("pthread_attr_destroy", "i32", "ptr", "0"),
    ("pthread_create", "i32", "ptr, ptr, ptr, ptr", "-1"),
    ("pthread_join", "i32", "i64, ptr", "0"),
    ("mmap", "ptr", "ptr, i64, i32, i32, i32, i64", "inttoptr (i32 -1 to ptr)"),
    ("munmap", "i32", "ptr, i64", "0"),
    // Whoever waits for the output goes on trying, since the thread of a page may not sleep.
    ("amy_canSleep", "i1", "", "false"),
    ("amy_sleepWhile", "void", "ptr, i64", ""),
    ("amy_wake", "i1", "ptr", "false"),
    ("amy_waitAt", "void", "ptr, i64, i64", ""),
    ("amy_wakeAt", "void", "ptr", ""),
    ("amy_countStuck", "i64", "i64", "0"),
    ("amy_waitAtMost", "void", "ptr, ptr, i64", ""),
    ("pthread_cond_wait", "i32", "ptr, ptr", "0"),
    ("alarm", "i32", "i32", "0"),
    ("pause", "i32", "", "0"),
    ("amy_window", "i32", "i32, ptr", "-1"),
    ("amy_neverWait", "i32", "i32", "-1"),
    ("amy_relax", "void", "", ""),
    // Nobody can walk through the stack, so a report only has the message.
    ("amy_frame", "ptr", "", "null"),
    ("amy_calls", "ptr", "i64", "@amy.noCalls"),
];

/// What of these is different in programs with threads, which are workers: each has an instance of the program, and all share its memory.
/// A lock is 0, or 1 if somebody has it, or 2 if others may wait for it as well. A signal counts how often it was given.
///
/// A worker waits in `amy_serve` until `pthread_create` puts a function into the only place for that, so nothing here needs the page to
/// answer. The page itself may not wait: it is put aside if it can be, and otherwise looks again and again.
const THREADS: &str = r#"
@amy.helps = internal thread_local global i32 0
@amy.idle = internal global i64 0
@amy.stuck = internal global i64 0, align 8
@amy.job = internal global i64 0, align 8
@amy.job.what = internal global { ptr, ptr, ptr, ptr } zeroinitializer
declare i32 @llvm.wasm.memory.atomic.wait64(ptr, i64, i64)
declare i32 @llvm.wasm.memory.atomic.notify(ptr, i32)
declare i32 @amy.mayPark() "wasm-import-name"="amy_mayPark"
declare void @amy.parkAt(ptr, i32, double) "wasm-import-name"="amy_parkAt"
declare void @amy.lookAt(ptr, i32, double) "wasm-import-name"="amy_lookAt"
declare void @amy.ready() "wasm-import-name"="amy_ready"

define internal void @amy.wait(ptr %at, i64 %seen, i64 %time, i1 %long) noinline nounwind {
  %helps = load i32, ptr @amy.helps
  %may = icmp ne i32 %helps, 0
  br i1 %may, label %worker, label %page
worker:
  %result = call i32 @llvm.wasm.memory.atomic.wait64(ptr %at, i64 %seen, i64 %time)
  ret void
page:
  %half = trunc i64 %seen to i32
  %wide = sitofp i64 %time to double
  %short = fdiv double %wide, 1.0e6
  br i1 %long, label %ask, label %look
ask:
  %parks = call i32 @amy.mayPark()
  %aside = icmp ne i32 %parks, 0
  br i1 %aside, label %park, label %look
park:
  call void @amy.parkAt(ptr %at, i32 %half, double %short)
  ret void
look:
  call void @amy.lookAt(ptr %at, i32 %half, double %short)
  ret void
}
define internal void @amy_waitAt(ptr %at, i64 %seen, i64 %time) nounwind {
  call void @amy.wait(ptr %at, i64 %seen, i64 %time, i1 true)
  ret void
}
; How many threads wait for others without a time. Returns what it was before.
define internal i64 @amy_countStuck(i64 %more) nounwind {
  %before = atomicrmw add ptr @amy.stuck, i64 %more seq_cst, align 8
  ret i64 %before
}
define internal void @amy_wakeAt(ptr %at) nounwind {
  call i32 @llvm.wasm.memory.atomic.notify(ptr %at, i32 -1)
  ret void
}
define internal i64 @pthread_self() nounwind {
  %own = ptrtoint ptr @amy.helps to i64
  ret i64 %own
}
define internal i32 @pthread_mutex_lock(ptr %lock) nounwind {
  %pair = cmpxchg ptr %lock, i64 0, i64 1 acquire monotonic, align 8
  %free = extractvalue { i64, i1 } %pair, 1
  br i1 %free, label %done, label %again
again:
  %before = atomicrmw xchg ptr %lock, i64 2 acquire, align 8
  %now = icmp eq i64 %before, 0
  br i1 %now, label %done, label %wait
wait:
  call void @amy.wait(ptr %lock, i64 2, i64 -1, i1 false)
  br label %again
done:
  ret i32 0
}
define internal i32 @pthread_mutex_unlock(ptr %lock) nounwind {
  %before = atomicrmw xchg ptr %lock, i64 0 release, align 8
  %others = icmp eq i64 %before, 2
  br i1 %others, label %wake, label %done
wake:
  call i32 @llvm.wasm.memory.atomic.notify(ptr %lock, i32 1)
  ret i32 0
done:
  ret i32 0
}
define internal void @amy_waitAtMost(ptr %signal, ptr %lock, i64 %time) nounwind {
  %seen = load atomic i64, ptr %signal seq_cst, align 8
  call i32 @pthread_mutex_unlock(ptr %lock)
  call void @amy_waitAt(ptr %signal, i64 %seen, i64 %time)
  call i32 @pthread_mutex_lock(ptr %lock)
  ret void
}
define internal i32 @pthread_cond_wait(ptr %signal, ptr %lock) nounwind {
  call i64 @amy_countStuck(i64 1)
  call void @amy_waitAtMost(ptr %signal, ptr %lock, i64 -1)
  call i64 @amy_countStuck(i64 -1)
  ret i32 0
}
define internal i32 @pthread_cond_signal(ptr %signal) nounwind {
  atomicrmw add ptr %signal, i64 1 seq_cst, align 8
  call i32 @llvm.wasm.memory.atomic.notify(ptr %signal, i32 1)
  ret i32 0
}
define internal i32 @pthread_cond_broadcast(ptr %signal) nounwind {
  atomicrmw add ptr %signal, i64 1 seq_cst, align 8
  call i32 @llvm.wasm.memory.atomic.notify(ptr %signal, i32 -1)
  ret i32 0
}
define internal i32 @pthread_attr_setstack(ptr %wishes, ptr %stack, i64 %size) nounwind {
  %end = getelementptr i8, ptr %stack, i64 %size
  store ptr %end, ptr %wishes
  ret i32 0
}
define internal ptr @mmap(ptr %at, i64 %size, i32 %access, i32 %flags, i32 %file, i64 %offset) nounwind {
  %memory = call ptr @malloc(i64 %size)
  %none = icmp eq ptr %memory, null
  %result = select i1 %none, ptr inttoptr (i32 -1 to ptr), ptr %memory
  ret ptr %result
}
define internal i32 @munmap(ptr %memory, i64 %size) nounwind {
  call void @free(ptr %memory)
  ret i32 0
}
define internal void @amy_relax() alwaysinline nounwind {
  fence seq_cst
  ret void
}
define internal i32 @usleep(i32 %time) nounwind {
  %nothing = alloca i64
  store i64 0, ptr %nothing
  %wide = zext i32 %time to i64
  %short = mul i64 %wide, 1000
  call void @amy_waitAt(ptr %nothing, i64 0, i64 %short)
  ret i32 0
}

; The number of a thread is where it says that it is over.
define internal i32 @pthread_create(ptr %thread, ptr %wishes, ptr %run, ptr %argument) nounwind {
  br label %count
count:
  %idle = load atomic i64, ptr @amy.idle seq_cst, align 8
  %none = icmp sle i64 %idle, 0
  br i1 %none, label %fail, label %take
take:
  %less = sub i64 %idle, 1
  %pair = cmpxchg ptr @amy.idle, i64 %idle, i64 %less seq_cst seq_cst, align 8
  %taken = extractvalue { i64, i1 } %pair, 1
  br i1 %taken, label %place, label %count
place:
  %own = cmpxchg ptr @amy.job, i64 0, i64 1 seq_cst seq_cst, align 8
  %free = extractvalue { i64, i1 } %own, 1
  br i1 %free, label %put, label %place
put:
  %over = call ptr @calloc(i64 1, i64 8)
  %address = ptrtoint ptr %over to i64
  store i64 %address, ptr %thread
  %end = load ptr, ptr %wishes
  %first = insertvalue { ptr, ptr, ptr, ptr } poison, ptr %run, 0
  %second = insertvalue { ptr, ptr, ptr, ptr } %first, ptr %argument, 1
  %third = insertvalue { ptr, ptr, ptr, ptr } %second, ptr %end, 2
  %all = insertvalue { ptr, ptr, ptr, ptr } %third, ptr %over, 3
  store { ptr, ptr, ptr, ptr } %all, ptr @amy.job.what
  store atomic i64 2, ptr @amy.job seq_cst, align 8
  call i32 @llvm.wasm.memory.atomic.notify(ptr @amy.job, i32 -1)
  ret i32 0
fail:
  ret i32 -1
}
define internal i32 @pthread_join(i64 %thread, ptr %result) nounwind {
  %over = inttoptr i64 %thread to ptr
  br label %again
again:
  %state = load atomic i64, ptr %over seq_cst, align 8
  %runs = icmp eq i64 %state, 0
  br i1 %runs, label %wait, label %done
wait:
  call void @amy_waitAt(ptr %over, i64 0, i64 -1)
  br label %again
done:
  call void @free(ptr %over)
  ret i32 0
}
; What a worker does from its beginning on.
define void @amy_serve() "wasm-export-name"="amy_serve" nounwind {
  store i32 1, ptr @amy.helps
  atomicrmw add ptr @amy.idle, i64 1 seq_cst, align 8
  ; Not before it counts: the pool never asks again for a thread that it did not get.
  call void @amy.ready()
  br label %look
next:
  atomicrmw add ptr @amy.idle, i64 1 seq_cst, align 8
  br label %look
look:
  %pair = cmpxchg ptr @amy.job, i64 2, i64 1 seq_cst seq_cst, align 8
  %own = extractvalue { i64, i1 } %pair, 1
  br i1 %own, label %take, label %wait
wait:
  %seen = extractvalue { i64, i1 } %pair, 0
  call i32 @llvm.wasm.memory.atomic.wait64(ptr @amy.job, i64 %seen, i64 -1)
  br label %look
take:
  %job = load { ptr, ptr, ptr, ptr }, ptr @amy.job.what
  store atomic i64 0, ptr @amy.job seq_cst, align 8
  call i32 @llvm.wasm.memory.atomic.notify(ptr @amy.job, i32 -1)
  %run = extractvalue { ptr, ptr, ptr, ptr } %job, 0
  %argument = extractvalue { ptr, ptr, ptr, ptr } %job, 1
  %end = extractvalue { ptr, ptr, ptr, ptr } %job, 2
  %over = extractvalue { ptr, ptr, ptr, ptr } %job, 3
  ; LLVM 21 and 22 leave out `llvm.stackrestore` without a word if nothing else here needs the stack.
  call void asm sideeffect ".globaltype __stack_pointer, i32\0Alocal.get $0\0Aglobal.set __stack_pointer", "r"(ptr %end)
  call ptr %run(ptr %argument)
  store atomic i64 1, ptr %over seq_cst, align 8
  call i32 @llvm.wasm.memory.atomic.notify(ptr %over, i32 -1)
  br label %next
}
"#;
/// Where the shelves of a worker are. Plain, since no function is ever continued on another thread. An address has 8 bytes in Amy.
pub const SHELVES: &str = "
@amy.depot = internal global <{ [5 x i64], ptr, i32, [8 x i64] }> <{ [5 x i64] zeroinitializer, ptr @amy.shelves, i32 0, [8 x i64] zeroinitializer }>, align 128
@amy.ownShelves = internal thread_local global ptr null
define internal ptr @amy_shelves() alwaysinline nounwind {
  %shelves = load ptr, ptr @amy.ownShelves
  ret ptr %shelves
}
define internal void @amy_setShelves(ptr %shelves, ptr %leave) nounwind {
  store ptr %shelves, ptr @amy.ownShelves
  ret void
}
";

/// Functions of the page, and what the program calls them with.
const LIBRARY: &str = r#"
@__heap_base = external hidden global i8
@amy.heap = internal global [122 x i64] zeroinitializer
@amy.noCalls = internal constant [4 x i32] zeroinitializer
define internal ptr @amy_heap() alwaysinline nounwind { ret ptr @amy.heap }
define internal i64 @amy_heapStart() alwaysinline nounwind {
  %start = ptrtoint ptr @__heap_base to i64
  ret i64 %start
}
declare i32 @llvm.wasm.memory.grow.i32(i32, i32)
define internal i64 @amy_morePages(i64 %count) nounwind {
  %pages = trunc i64 %count to i32
  %fits = icmp ule i64 %count, 65536
  br i1 %fits, label %ask, label %none
ask:
  %before = call i32 @llvm.wasm.memory.grow.i32(i32 0, i32 %pages)
  %failed = icmp eq i32 %before, -1
  br i1 %failed, label %none, label %done
none:
  ret i64 0
done:
  %all = add i32 %before, %pages
  %wide = zext i32 %all to i64
  %end = shl i64 %wide, 16
  ret i64 %end
}

; Memory for what the page wants to write.
define i32 @amy_room(i32 %size) "wasm-export-name"="amy_room" nounwind {
  %wide = zext i32 %size to i64
  %room = call ptr @malloc(i64 %wide)
  %address = ptrtoint ptr %room to i32
  ret i32 %address
}

declare i1 @llvm.is.constant.i64(i64)
define internal void @amy_copy(ptr %to, ptr %from, i64 %size) alwaysinline nounwind {
  call void @llvm.memcpy.p0.p0.i64(ptr %to, ptr %from, i64 %size, i1 false)
  ret void
}
define internal ptr @memcpy(ptr %to, ptr %from, i64 %size) alwaysinline nounwind {
  %known = call i1 @llvm.is.constant.i64(i64 %size)
  br i1 %known, label %plain, label %other
plain:
  call void @llvm.memcpy.p0.p0.i64(ptr %to, ptr %from, i64 %size, i1 false)
  ret ptr %to
other:
  call ptr @amy.copyBlock(ptr %to, ptr %from, i64 %size)
  ret ptr %to
}
declare void @llvm.memmove.p0.p0.i64(ptr, ptr, i64, i1)
define internal ptr @memmove(ptr %to, ptr %from, i64 %size) alwaysinline nounwind {
  call void @llvm.memmove.p0.p0.i64(ptr %to, ptr %from, i64 %size, i1 false)
  ret ptr %to
}
define internal ptr @memset(ptr %to, i32 %byte, i64 %size) alwaysinline nounwind {
  %small = trunc i32 %byte to i8
  call void @llvm.memset.p0.i64(ptr %to, i8 %small, i64 %size, i1 false)
  ret ptr %to
}

declare i32 @amy.write(i32, ptr, i32) "wasm-import-name"="write"
define internal i64 @write(i32 %file, ptr %bytes, i64 %size) nounwind {
  %short = trunc i64 %size to i32
  %done = call i32 @amy.write(i32 %file, ptr %bytes, i32 %short)
  %wide = sext i32 %done to i64
  ret i64 %wide
}
declare void @amy.exit(i32) noreturn "wasm-import-name"="exit"
define internal void @_exit(i32 %code) noreturn nounwind {
  call void @amy.exit(i32 %code)
  unreachable
}
define internal void @exit(i32 %code) noreturn nounwind {
  call void @amy.exit(i32 %code)
  unreachable
}
declare void @amy.random(ptr, i32) "wasm-import-name"="random"
define internal i32 @getentropy(ptr %to, i64 %size) nounwind {
  %short = trunc i64 %size to i32
  call void @amy.random(ptr %to, i32 %short)
  ret i32 0
}

; Away from 0 in the middle, as in C. What is added is the largest number below a half: with a half, 0.49999999999999994 would become 1.
declare double @llvm.trunc.f64(double)
declare double @llvm.copysign.f64(double, double)
define internal double @round(double %x) nounwind {
  %half = call double @llvm.copysign.f64(double 0x3FDFFFFFFFFFFFFF, double %x)
  %more = fadd double %x, %half
  %whole = call double @llvm.trunc.f64(double %more)
  ret double %whole
}

; There is no instruction for the upper half of a product, and LLVM would call `__multi3` of C for it. LLVM 22 also sees that
; this here is one, and would call `__multi3` again, which calls this. So one part goes where LLVM does not look.
define internal i64 @amy_highHalf(i64 %a, i64 %b) nounwind {
  %a.low = and i64 %a, 4294967295
  %a.high = lshr i64 %a, 32
  %b.low = and i64 %b, 4294967295
  %b.high = lshr i64 %b, 32
  %low = mul i64 %a.low, %b.low
  %one.seen = mul i64 %a.high, %b.low
  %one = call i64 asm "", "=r,0"(i64 %one.seen)
  %two = mul i64 %a.low, %b.high
  %high = mul i64 %a.high, %b.high
  %low.over = lshr i64 %low, 32
  %middle = add i64 %one, %low.over
  %middle.low = and i64 %middle, 4294967295
  %middle.high = lshr i64 %middle, 32
  %other = add i64 %two, %middle.low
  %other.high = lshr i64 %other, 32
  %sum = add i64 %high, %middle.high
  %half = add i64 %sum, %other.high
  ret i64 %half
}
define hidden void @__multi3(ptr %to, i64 %a, i64 %a.high, i64 %b, i64 %b.high) nounwind {
  %low = mul i64 %a, %b
  %over = call i64 @amy_highHalf(i64 %a, i64 %b)
  %one = mul i64 %a.high, %b
  %two = mul i64 %a, %b.high
  %some = add i64 %over, %one
  %high = add i64 %some, %two
  store i64 %low, ptr %to
  %to.high = getelementptr i8, ptr %to, i64 8
  store i64 %high, ptr %to.high
  ret void
}
"#;

/// Everything above, for functions that Amy calls by the names in `instead`.
pub fn library(instead: &[(&str, String)], threads: bool) -> String {
    let mut library = LIBRARY.to_string();
    if threads {
        library.push_str(THREADS);
    }
    for (name, result, parameters, answer) in ANSWERS.iter().filter(|(name, ..)| !threads || !THREADS.contains(&format!(" @{name}("))) {
        library.push_str(&format!("define internal {result} @{name}({parameters}) alwaysinline nounwind {{ ret {result} {answer} }}\n"));
    }
    for (name, symbol) in instead {
        let (_, result, parameters) = PROTOTYPES.iter().find(|(known, ..)| known == name).expect("each has a prototype");
        library.push_str(&format!("@{name} = internal alias {result} ({parameters}), ptr {symbol}\n"));
    }
    library
}

/// The names of all of them, which nothing else may declare.
pub fn names() -> impl Iterator<Item = &'static str> {
    let own = ["amy_heap", "amy_heapStart", "amy_morePages", "amy_copy", "memcpy", "memmove", "memset", "write", "_exit", "exit", "getentropy", "round", "amy_highHalf"];
    own.into_iter().chain(ANSWERS.iter().map(|(name, ..)| *name)).chain(PROTOTYPES.iter().map(|(name, ..)| *name))
}
