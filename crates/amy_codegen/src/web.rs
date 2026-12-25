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
    ("alarm", "i32", "i32", "0"),
    ("pause", "i32", "", "0"),
    ("amy_window", "i32", "i32, ptr", "-1"),
    ("amy_neverWait", "i32", "i32", "-1"),
    ("amy_relax", "void", "", ""),
    // Nobody can walk through the stack, so a report only has the message.
    ("amy_frame", "ptr", "", "null"),
    ("amy_calls", "ptr", "i64", "@amy.noCalls"),
];

/// Functions of the page, and what the program calls them with.
const LIBRARY: &str = r#"
@__heap_base = external hidden global i8
@amy.heap = internal global [121 x i64] zeroinitializer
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
pub fn library(instead: &[(&str, String)]) -> String {
    let mut library = LIBRARY.to_string();
    for (name, result, parameters, answer) in ANSWERS {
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
    let own = ["amy_heap", "amy_heapStart", "amy_morePages", "amy_copy", "memcpy", "memmove", "memset", "write", "_exit", "exit", "getentropy", "amy_highHalf"];
    own.into_iter().chain(ANSWERS.iter().map(|(name, ..)| *name)).chain(PROTOTYPES.iter().map(|(name, ..)| *name))
}
