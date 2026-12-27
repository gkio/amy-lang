//! Typed IR to textual LLVM IR. Locals live in stack slots; LLVM turns them into registers.
pub mod abi;
pub mod debug;
mod escapes;
mod flat;
mod mode;
pub mod places;
mod powers;
mod steps;
mod tasks;
pub use tasks::{PARKED, PARKS};
pub mod units;
mod web;

pub use mode::Mode;
use amy_ast::{BinOp, Library, UnOp};
use amy_ast::intern::{Map, Set};
use amy_checker::{Extern, Program, Why};
use amy_common::phases::timed;
use amy_common::source::{Sources, Span};
use amy_hir::{Callee, Function, Intrinsic, E, K, L, SPECIAL_NAMES};
use amy_hir::types::{Ty, Types, ARRAY, BOOL, F64, I64, MAP, NEVER, STR, T, U8, VOID};
use crate::abi::{Leaf, Left, Rules, Way};
use crate::debug::Debug;
use crate::flat::Flat;
use crate::steps::{Room, Steps, BELOW};
use amy_checker::layout::{layouts, scalar, sharing, Layout};
use crate::places::Places;
use crate::powers::powers_of_ten;
use crate::tasks::Tasks;
use std::fmt::Write;
/// What the library calls before the program ends because of a panic. This does what is still to be done, once there
/// was anything. `cleanup/registry.amy` keeps the function for it, in the first field of its `Registry`.
const CLEAN_UP: &str = "define internal void @amy_cleanUp(ptr %text, i64 %length) nounwind {
  %function = load atomic ptr, ptr @amy.cleanups acquire, align 8
  %none = icmp eq ptr %function, null
  br i1 %none, label %done, label %some
some:
  call void %function(ptr %text, i64 %length)
  br label %done
done:
  ret void
}
";
const NO_CLEAN_UP: &str = "define internal void @amy_cleanUp(ptr %text, i64 %length) alwaysinline nounwind { ret void }\n";

/// For `sleep` of `"clock"`: `amy_light` has a function of `threads/light` once there are light tasks. It lets others go on until a
/// time, or notes that the task stays on its thread. Without light tasks, neither of the two does anything.
const SLEEP_LIGHTLY: &str = "define internal void @amy_sleepLightly(i64 %until) noinline ATTRIBUTES {
  %function = load atomic ptr, ptr @amy.light acquire, align 8
  %none = icmp eq ptr %function, null
  br i1 %none, label %done, label %some
some:
  call void %function(i64 %until, i64 0)
  br label %done
done:
  ret void
}
";
const STAY: &str = "define internal void @amy_stay(i64 %more) noinline ATTRIBUTES {
  %function = load atomic ptr, ptr @amy.light acquire, align 8
  %none = icmp eq ptr %function, null
  br i1 %none, label %done, label %some
some:
  call void %function(i64 0, i64 %more)
  br label %done
done:
  ret void
}
";


/// The LLVM type of a borrowed array or string.
const VIEW: &str = "{ ptr, i64 }";

/// What the standard library declares as `extern` but gets from here: an argument of the program as
/// C text, or null after the last, the upper half of a 128-bit product, the places where new boxes come from, the
/// `Output` of the program, and the random numbers for hashes.
const HELPERS: &str = "
@amy.output = internal global [10 x i64] zeroinitializer
define internal ptr @amy_output() alwaysinline nounwind { ret ptr @amy.output }
@amy.secrets = internal global [2 x i64] zeroinitializer
define internal ptr @amy_secrets() alwaysinline nounwind { ret ptr @amy.secrets }
define internal ptr @amy_depot() alwaysinline nounwind { ret ptr @amy.depot }
@amy.shelves = internal global [144 x [2 x ptr]] zeroinitializer, align 128
@amy.hasGrown = internal global i64 0
define internal ptr @amy_hasGrown() alwaysinline nounwind { ret ptr @amy.hasGrown }
@amy.arguments = internal global ptr null
define internal ptr @amy_argument(i64 %i) nounwind {
  %arguments = load ptr, ptr @amy.arguments
  %place = getelementptr ptr, ptr %arguments, i64 %i
  %argument = load ptr, ptr %place
  ret ptr %argument
}
";

/// The web has its own, since LLVM calls a function of C for this one there.
const HIGH_HALF: &str = "define internal i64 @amy_highHalf(i64 %a, i64 %b) alwaysinline nounwind {
  %x = zext i64 %a to i128
  %y = zext i64 %b to i128
  %product = mul nuw i128 %x, %y
  %shifted = lshr i128 %product, 64
  %half = trunc nuw i128 %shifted to i64
  ret i64 %half
}
";

/// One bit for each of 64 answers, for which LLVM needs 27 instructions on arm64 and this 8, and questions with four answers.
const MASK_ON_ARM: &str = "
define internal i64 @amy.mask(<64 x i1> %answers) alwaysinline nounwind {
  %bytes = sext <64 x i1> %answers to <64 x i8>
  %bits = and <64 x i8> %bytes, bitcast (<8 x i64> <i64 -9205322385119247871, i64 -9205322385119247871, i64 -9205322385119247871, i64 -9205322385119247871, i64 -9205322385119247871, i64 -9205322385119247871, i64 -9205322385119247871, i64 -9205322385119247871> to <64 x i8>)
  %a = shufflevector <64 x i8> %bits, <64 x i8> poison, <16 x i32> <i32 0, i32 1, i32 2, i32 3, i32 4, i32 5, i32 6, i32 7, i32 8, i32 9, i32 10, i32 11, i32 12, i32 13, i32 14, i32 15>
  %b = shufflevector <64 x i8> %bits, <64 x i8> poison, <16 x i32> <i32 16, i32 17, i32 18, i32 19, i32 20, i32 21, i32 22, i32 23, i32 24, i32 25, i32 26, i32 27, i32 28, i32 29, i32 30, i32 31>
  %c = shufflevector <64 x i8> %bits, <64 x i8> poison, <16 x i32> <i32 32, i32 33, i32 34, i32 35, i32 36, i32 37, i32 38, i32 39, i32 40, i32 41, i32 42, i32 43, i32 44, i32 45, i32 46, i32 47>
  %d = shufflevector <64 x i8> %bits, <64 x i8> poison, <16 x i32> <i32 48, i32 49, i32 50, i32 51, i32 52, i32 53, i32 54, i32 55, i32 56, i32 57, i32 58, i32 59, i32 60, i32 61, i32 62, i32 63>
  %ab = call <16 x i8> @llvm.aarch64.neon.addp.v16i8(<16 x i8> %a, <16 x i8> %b)
  %cd = call <16 x i8> @llvm.aarch64.neon.addp.v16i8(<16 x i8> %c, <16 x i8> %d)
  %abcd = call <16 x i8> @llvm.aarch64.neon.addp.v16i8(<16 x i8> %ab, <16 x i8> %cd)
  %all = call <16 x i8> @llvm.aarch64.neon.addp.v16i8(<16 x i8> %abcd, <16 x i8> %abcd)
  %halves = bitcast <16 x i8> %all to <2 x i64>
  %mask = extractelement <2 x i64> %halves, i64 0
  ret i64 %mask
}
declare <16 x i8> @llvm.aarch64.neon.addp.v16i8(<16 x i8>, <16 x i8>)
; Which of 64 bytes are one of four, after `bits` are set. The four have different last halves, and so one lookup finds the only
; one that a byte can be. An empty place has what no byte with that half is. The table is a constant after inlining.
define internal i64 @amy_marks(ptr %text, i8 %bits, i8 %a, i8 %b, i8 %c, i8 %d) alwaysinline nounwind {
  %bytes = load <64 x i8>, ptr %text, align 1
  %a.at = and i8 %a, 15
  %a.table = insertelement <16 x i8> <i8 1, i8 0, i8 0, i8 0, i8 0, i8 0, i8 0, i8 0, i8 0, i8 0, i8 0, i8 0, i8 0, i8 0, i8 0, i8 0>, i8 %a, i8 %a.at
  %b.at = and i8 %b, 15
  %b.table = insertelement <16 x i8> %a.table, i8 %b, i8 %b.at
  %c.at = and i8 %c, 15
  %c.table = insertelement <16 x i8> %b.table, i8 %c, i8 %c.at
  %d.at = and i8 %d, 15
  %d.table = insertelement <16 x i8> %c.table, i8 %d, i8 %d.at
  %halves = and <64 x i8> %bytes, <i8 15, i8 15, i8 15, i8 15, i8 15, i8 15, i8 15, i8 15, i8 15, i8 15, i8 15, i8 15, i8 15, i8 15, i8 15, i8 15, i8 15, i8 15, i8 15, i8 15, i8 15, i8 15, i8 15, i8 15, i8 15, i8 15, i8 15, i8 15, i8 15, i8 15, i8 15, i8 15, i8 15, i8 15, i8 15, i8 15, i8 15, i8 15, i8 15, i8 15, i8 15, i8 15, i8 15, i8 15, i8 15, i8 15, i8 15, i8 15, i8 15, i8 15, i8 15, i8 15, i8 15, i8 15, i8 15, i8 15, i8 15, i8 15, i8 15, i8 15, i8 15, i8 15, i8 15, i8 15>
  %q0 = shufflevector <64 x i8> %halves, <64 x i8> poison, <16 x i32> <i32 0, i32 1, i32 2, i32 3, i32 4, i32 5, i32 6, i32 7, i32 8, i32 9, i32 10, i32 11, i32 12, i32 13, i32 14, i32 15>
  %f0 = call <16 x i8> @llvm.aarch64.neon.tbl1.v16i8(<16 x i8> %d.table, <16 x i8> %q0)
  %q1 = shufflevector <64 x i8> %halves, <64 x i8> poison, <16 x i32> <i32 16, i32 17, i32 18, i32 19, i32 20, i32 21, i32 22, i32 23, i32 24, i32 25, i32 26, i32 27, i32 28, i32 29, i32 30, i32 31>
  %f1 = call <16 x i8> @llvm.aarch64.neon.tbl1.v16i8(<16 x i8> %d.table, <16 x i8> %q1)
  %q2 = shufflevector <64 x i8> %halves, <64 x i8> poison, <16 x i32> <i32 32, i32 33, i32 34, i32 35, i32 36, i32 37, i32 38, i32 39, i32 40, i32 41, i32 42, i32 43, i32 44, i32 45, i32 46, i32 47>
  %f2 = call <16 x i8> @llvm.aarch64.neon.tbl1.v16i8(<16 x i8> %d.table, <16 x i8> %q2)
  %q3 = shufflevector <64 x i8> %halves, <64 x i8> poison, <16 x i32> <i32 48, i32 49, i32 50, i32 51, i32 52, i32 53, i32 54, i32 55, i32 56, i32 57, i32 58, i32 59, i32 60, i32 61, i32 62, i32 63>
  %f3 = call <16 x i8> @llvm.aarch64.neon.tbl1.v16i8(<16 x i8> %d.table, <16 x i8> %q3)
  %f01 = shufflevector <16 x i8> %f0, <16 x i8> %f1, <32 x i32> <i32 0, i32 1, i32 2, i32 3, i32 4, i32 5, i32 6, i32 7, i32 8, i32 9, i32 10, i32 11, i32 12, i32 13, i32 14, i32 15, i32 16, i32 17, i32 18, i32 19, i32 20, i32 21, i32 22, i32 23, i32 24, i32 25, i32 26, i32 27, i32 28, i32 29, i32 30, i32 31>
  %f23 = shufflevector <16 x i8> %f2, <16 x i8> %f3, <32 x i32> <i32 0, i32 1, i32 2, i32 3, i32 4, i32 5, i32 6, i32 7, i32 8, i32 9, i32 10, i32 11, i32 12, i32 13, i32 14, i32 15, i32 16, i32 17, i32 18, i32 19, i32 20, i32 21, i32 22, i32 23, i32 24, i32 25, i32 26, i32 27, i32 28, i32 29, i32 30, i32 31>
  %found = shufflevector <32 x i8> %f01, <32 x i8> %f23, <64 x i32> <i32 0, i32 1, i32 2, i32 3, i32 4, i32 5, i32 6, i32 7, i32 8, i32 9, i32 10, i32 11, i32 12, i32 13, i32 14, i32 15, i32 16, i32 17, i32 18, i32 19, i32 20, i32 21, i32 22, i32 23, i32 24, i32 25, i32 26, i32 27, i32 28, i32 29, i32 30, i32 31, i32 32, i32 33, i32 34, i32 35, i32 36, i32 37, i32 38, i32 39, i32 40, i32 41, i32 42, i32 43, i32 44, i32 45, i32 46, i32 47, i32 48, i32 49, i32 50, i32 51, i32 52, i32 53, i32 54, i32 55, i32 56, i32 57, i32 58, i32 59, i32 60, i32 61, i32 62, i32 63>
  %bits.0 = insertelement <64 x i8> poison, i8 %bits, i64 0
  %bits.all = shufflevector <64 x i8> %bits.0, <64 x i8> poison, <64 x i32> zeroinitializer
  %wanted = or <64 x i8> %bytes, %bits.all
  %same = icmp eq <64 x i8> %found, %wanted
  %mask = call i64 @amy.mask(<64 x i1> %same)
  ret i64 %mask
}
declare <16 x i8> @llvm.aarch64.neon.tbl1.v16i8(<16 x i8>, <16 x i8>)
; Which of 64 bytes can be in a word: letters of ASCII, digits, `_` and `$`. Two lookups say to which kinds the halves of a byte
; can belong: 0 to 9, `A` to `O`, `P` to `Z`, `_` and `$`. It is one of those if both have a kind in common.
define internal i64 @amy_words(ptr %text) alwaysinline nounwind {
  %t0 = getelementptr inbounds i8, ptr %text, i64 0
  %b0 = load <16 x i8>, ptr %t0, align 1
  %l0 = and <16 x i8> %b0, <i8 15, i8 15, i8 15, i8 15, i8 15, i8 15, i8 15, i8 15, i8 15, i8 15, i8 15, i8 15, i8 15, i8 15, i8 15, i8 15>
  %h0 = lshr <16 x i8> %b0, <i8 4, i8 4, i8 4, i8 4, i8 4, i8 4, i8 4, i8 4, i8 4, i8 4, i8 4, i8 4, i8 4, i8 4, i8 4, i8 4>
  %x0 = call <16 x i8> @llvm.aarch64.neon.tbl1.v16i8(<16 x i8> <i8 5, i8 7, i8 7, i8 7, i8 23, i8 7, i8 7, i8 7, i8 7, i8 7, i8 6, i8 2, i8 2, i8 2, i8 2, i8 10>, <16 x i8> %l0)
  %y0 = call <16 x i8> @llvm.aarch64.neon.tbl1.v16i8(<16 x i8> <i8 0, i8 0, i8 16, i8 1, i8 2, i8 12, i8 2, i8 4, i8 0, i8 0, i8 0, i8 0, i8 0, i8 0, i8 0, i8 0>, <16 x i8> %h0)
  %k0 = and <16 x i8> %x0, %y0
  %t1 = getelementptr inbounds i8, ptr %text, i64 16
  %b1 = load <16 x i8>, ptr %t1, align 1
  %l1 = and <16 x i8> %b1, <i8 15, i8 15, i8 15, i8 15, i8 15, i8 15, i8 15, i8 15, i8 15, i8 15, i8 15, i8 15, i8 15, i8 15, i8 15, i8 15>
  %h1 = lshr <16 x i8> %b1, <i8 4, i8 4, i8 4, i8 4, i8 4, i8 4, i8 4, i8 4, i8 4, i8 4, i8 4, i8 4, i8 4, i8 4, i8 4, i8 4>
  %x1 = call <16 x i8> @llvm.aarch64.neon.tbl1.v16i8(<16 x i8> <i8 5, i8 7, i8 7, i8 7, i8 23, i8 7, i8 7, i8 7, i8 7, i8 7, i8 6, i8 2, i8 2, i8 2, i8 2, i8 10>, <16 x i8> %l1)
  %y1 = call <16 x i8> @llvm.aarch64.neon.tbl1.v16i8(<16 x i8> <i8 0, i8 0, i8 16, i8 1, i8 2, i8 12, i8 2, i8 4, i8 0, i8 0, i8 0, i8 0, i8 0, i8 0, i8 0, i8 0>, <16 x i8> %h1)
  %k1 = and <16 x i8> %x1, %y1
  %t2 = getelementptr inbounds i8, ptr %text, i64 32
  %b2 = load <16 x i8>, ptr %t2, align 1
  %l2 = and <16 x i8> %b2, <i8 15, i8 15, i8 15, i8 15, i8 15, i8 15, i8 15, i8 15, i8 15, i8 15, i8 15, i8 15, i8 15, i8 15, i8 15, i8 15>
  %h2 = lshr <16 x i8> %b2, <i8 4, i8 4, i8 4, i8 4, i8 4, i8 4, i8 4, i8 4, i8 4, i8 4, i8 4, i8 4, i8 4, i8 4, i8 4, i8 4>
  %x2 = call <16 x i8> @llvm.aarch64.neon.tbl1.v16i8(<16 x i8> <i8 5, i8 7, i8 7, i8 7, i8 23, i8 7, i8 7, i8 7, i8 7, i8 7, i8 6, i8 2, i8 2, i8 2, i8 2, i8 10>, <16 x i8> %l2)
  %y2 = call <16 x i8> @llvm.aarch64.neon.tbl1.v16i8(<16 x i8> <i8 0, i8 0, i8 16, i8 1, i8 2, i8 12, i8 2, i8 4, i8 0, i8 0, i8 0, i8 0, i8 0, i8 0, i8 0, i8 0>, <16 x i8> %h2)
  %k2 = and <16 x i8> %x2, %y2
  %t3 = getelementptr inbounds i8, ptr %text, i64 48
  %b3 = load <16 x i8>, ptr %t3, align 1
  %l3 = and <16 x i8> %b3, <i8 15, i8 15, i8 15, i8 15, i8 15, i8 15, i8 15, i8 15, i8 15, i8 15, i8 15, i8 15, i8 15, i8 15, i8 15, i8 15>
  %h3 = lshr <16 x i8> %b3, <i8 4, i8 4, i8 4, i8 4, i8 4, i8 4, i8 4, i8 4, i8 4, i8 4, i8 4, i8 4, i8 4, i8 4, i8 4, i8 4>
  %x3 = call <16 x i8> @llvm.aarch64.neon.tbl1.v16i8(<16 x i8> <i8 5, i8 7, i8 7, i8 7, i8 23, i8 7, i8 7, i8 7, i8 7, i8 7, i8 6, i8 2, i8 2, i8 2, i8 2, i8 10>, <16 x i8> %l3)
  %y3 = call <16 x i8> @llvm.aarch64.neon.tbl1.v16i8(<16 x i8> <i8 0, i8 0, i8 16, i8 1, i8 2, i8 12, i8 2, i8 4, i8 0, i8 0, i8 0, i8 0, i8 0, i8 0, i8 0, i8 0>, <16 x i8> %h3)
  %k3 = and <16 x i8> %x3, %y3
  %k01 = shufflevector <16 x i8> %k0, <16 x i8> %k1, <32 x i32> <i32 0, i32 1, i32 2, i32 3, i32 4, i32 5, i32 6, i32 7, i32 8, i32 9, i32 10, i32 11, i32 12, i32 13, i32 14, i32 15, i32 16, i32 17, i32 18, i32 19, i32 20, i32 21, i32 22, i32 23, i32 24, i32 25, i32 26, i32 27, i32 28, i32 29, i32 30, i32 31>
  %k23 = shufflevector <16 x i8> %k2, <16 x i8> %k3, <32 x i32> <i32 0, i32 1, i32 2, i32 3, i32 4, i32 5, i32 6, i32 7, i32 8, i32 9, i32 10, i32 11, i32 12, i32 13, i32 14, i32 15, i32 16, i32 17, i32 18, i32 19, i32 20, i32 21, i32 22, i32 23, i32 24, i32 25, i32 26, i32 27, i32 28, i32 29, i32 30, i32 31>
  %kinds = shufflevector <32 x i8> %k01, <32 x i8> %k23, <64 x i32> <i32 0, i32 1, i32 2, i32 3, i32 4, i32 5, i32 6, i32 7, i32 8, i32 9, i32 10, i32 11, i32 12, i32 13, i32 14, i32 15, i32 16, i32 17, i32 18, i32 19, i32 20, i32 21, i32 22, i32 23, i32 24, i32 25, i32 26, i32 27, i32 28, i32 29, i32 30, i32 31, i32 32, i32 33, i32 34, i32 35, i32 36, i32 37, i32 38, i32 39, i32 40, i32 41, i32 42, i32 43, i32 44, i32 45, i32 46, i32 47, i32 48, i32 49, i32 50, i32 51, i32 52, i32 53, i32 54, i32 55, i32 56, i32 57, i32 58, i32 59, i32 60, i32 61, i32 62, i32 63>
  %found = icmp ne <64 x i8> %kinds, zeroinitializer
  %mask = call i64 @amy.mask(<64 x i1> %found)
  ret i64 %mask
}
";
const MASK_ON_X86: &str = "
define internal i64 @amy.mask(<64 x i1> %answers) alwaysinline nounwind {
  %mask = bitcast <64 x i1> %answers to i64
  ret i64 %mask
}
define internal i64 @amy_marks(ptr %text, i8 %bits, i8 %a, i8 %b, i8 %c, i8 %d) alwaysinline nounwind {
  %read = load <64 x i8>, ptr %text, align 1
  %bits.0 = insertelement <64 x i8> poison, i8 %bits, i64 0
  %bits.all = shufflevector <64 x i8> %bits.0, <64 x i8> poison, <64 x i32> zeroinitializer
  %bytes = or <64 x i8> %read, %bits.all
  %a.0 = insertelement <64 x i8> poison, i8 %a, i64 0
  %a.all = shufflevector <64 x i8> %a.0, <64 x i8> poison, <64 x i32> zeroinitializer
  %is.a = icmp eq <64 x i8> %bytes, %a.all
  %b.0 = insertelement <64 x i8> poison, i8 %b, i64 0
  %b.all = shufflevector <64 x i8> %b.0, <64 x i8> poison, <64 x i32> zeroinitializer
  %is.b = icmp eq <64 x i8> %bytes, %b.all
  %c.0 = insertelement <64 x i8> poison, i8 %c, i64 0
  %c.all = shufflevector <64 x i8> %c.0, <64 x i8> poison, <64 x i32> zeroinitializer
  %is.c = icmp eq <64 x i8> %bytes, %c.all
  %d.0 = insertelement <64 x i8> poison, i8 %d, i64 0
  %d.all = shufflevector <64 x i8> %d.0, <64 x i8> poison, <64 x i32> zeroinitializer
  %is.d = icmp eq <64 x i8> %bytes, %d.all
  %a.or.b = or <64 x i1> %is.a, %is.b
  %c.or.d = or <64 x i1> %is.c, %is.d
  %any = or <64 x i1> %a.or.b, %c.or.d
  %mask = call i64 @amy.mask(<64 x i1> %any)
  ret i64 %mask
}
; Which of 64 bytes can be in a word: letters of ASCII, digits, `_` and `$`.
define internal i64 @amy_words(ptr %text) alwaysinline nounwind {
  %bytes = load <64 x i8>, ptr %text, align 1
  %small = or <64 x i8> %bytes, <i8 32, i8 32, i8 32, i8 32, i8 32, i8 32, i8 32, i8 32, i8 32, i8 32, i8 32, i8 32, i8 32, i8 32, i8 32, i8 32, i8 32, i8 32, i8 32, i8 32, i8 32, i8 32, i8 32, i8 32, i8 32, i8 32, i8 32, i8 32, i8 32, i8 32, i8 32, i8 32, i8 32, i8 32, i8 32, i8 32, i8 32, i8 32, i8 32, i8 32, i8 32, i8 32, i8 32, i8 32, i8 32, i8 32, i8 32, i8 32, i8 32, i8 32, i8 32, i8 32, i8 32, i8 32, i8 32, i8 32, i8 32, i8 32, i8 32, i8 32, i8 32, i8 32, i8 32, i8 32>
  %letter.away = sub <64 x i8> %small, <i8 97, i8 97, i8 97, i8 97, i8 97, i8 97, i8 97, i8 97, i8 97, i8 97, i8 97, i8 97, i8 97, i8 97, i8 97, i8 97, i8 97, i8 97, i8 97, i8 97, i8 97, i8 97, i8 97, i8 97, i8 97, i8 97, i8 97, i8 97, i8 97, i8 97, i8 97, i8 97, i8 97, i8 97, i8 97, i8 97, i8 97, i8 97, i8 97, i8 97, i8 97, i8 97, i8 97, i8 97, i8 97, i8 97, i8 97, i8 97, i8 97, i8 97, i8 97, i8 97, i8 97, i8 97, i8 97, i8 97, i8 97, i8 97, i8 97, i8 97, i8 97, i8 97, i8 97, i8 97>
  %letter = icmp ult <64 x i8> %letter.away, <i8 26, i8 26, i8 26, i8 26, i8 26, i8 26, i8 26, i8 26, i8 26, i8 26, i8 26, i8 26, i8 26, i8 26, i8 26, i8 26, i8 26, i8 26, i8 26, i8 26, i8 26, i8 26, i8 26, i8 26, i8 26, i8 26, i8 26, i8 26, i8 26, i8 26, i8 26, i8 26, i8 26, i8 26, i8 26, i8 26, i8 26, i8 26, i8 26, i8 26, i8 26, i8 26, i8 26, i8 26, i8 26, i8 26, i8 26, i8 26, i8 26, i8 26, i8 26, i8 26, i8 26, i8 26, i8 26, i8 26, i8 26, i8 26, i8 26, i8 26, i8 26, i8 26, i8 26, i8 26>
  %digit.away = sub <64 x i8> %bytes, <i8 48, i8 48, i8 48, i8 48, i8 48, i8 48, i8 48, i8 48, i8 48, i8 48, i8 48, i8 48, i8 48, i8 48, i8 48, i8 48, i8 48, i8 48, i8 48, i8 48, i8 48, i8 48, i8 48, i8 48, i8 48, i8 48, i8 48, i8 48, i8 48, i8 48, i8 48, i8 48, i8 48, i8 48, i8 48, i8 48, i8 48, i8 48, i8 48, i8 48, i8 48, i8 48, i8 48, i8 48, i8 48, i8 48, i8 48, i8 48, i8 48, i8 48, i8 48, i8 48, i8 48, i8 48, i8 48, i8 48, i8 48, i8 48, i8 48, i8 48, i8 48, i8 48, i8 48, i8 48>
  %digit = icmp ult <64 x i8> %digit.away, <i8 10, i8 10, i8 10, i8 10, i8 10, i8 10, i8 10, i8 10, i8 10, i8 10, i8 10, i8 10, i8 10, i8 10, i8 10, i8 10, i8 10, i8 10, i8 10, i8 10, i8 10, i8 10, i8 10, i8 10, i8 10, i8 10, i8 10, i8 10, i8 10, i8 10, i8 10, i8 10, i8 10, i8 10, i8 10, i8 10, i8 10, i8 10, i8 10, i8 10, i8 10, i8 10, i8 10, i8 10, i8 10, i8 10, i8 10, i8 10, i8 10, i8 10, i8 10, i8 10, i8 10, i8 10, i8 10, i8 10, i8 10, i8 10, i8 10, i8 10, i8 10, i8 10, i8 10, i8 10>
  %line = icmp eq <64 x i8> %bytes, <i8 95, i8 95, i8 95, i8 95, i8 95, i8 95, i8 95, i8 95, i8 95, i8 95, i8 95, i8 95, i8 95, i8 95, i8 95, i8 95, i8 95, i8 95, i8 95, i8 95, i8 95, i8 95, i8 95, i8 95, i8 95, i8 95, i8 95, i8 95, i8 95, i8 95, i8 95, i8 95, i8 95, i8 95, i8 95, i8 95, i8 95, i8 95, i8 95, i8 95, i8 95, i8 95, i8 95, i8 95, i8 95, i8 95, i8 95, i8 95, i8 95, i8 95, i8 95, i8 95, i8 95, i8 95, i8 95, i8 95, i8 95, i8 95, i8 95, i8 95, i8 95, i8 95, i8 95, i8 95>
  %dollar = icmp eq <64 x i8> %bytes, <i8 36, i8 36, i8 36, i8 36, i8 36, i8 36, i8 36, i8 36, i8 36, i8 36, i8 36, i8 36, i8 36, i8 36, i8 36, i8 36, i8 36, i8 36, i8 36, i8 36, i8 36, i8 36, i8 36, i8 36, i8 36, i8 36, i8 36, i8 36, i8 36, i8 36, i8 36, i8 36, i8 36, i8 36, i8 36, i8 36, i8 36, i8 36, i8 36, i8 36, i8 36, i8 36, i8 36, i8 36, i8 36, i8 36, i8 36, i8 36, i8 36, i8 36, i8 36, i8 36, i8 36, i8 36, i8 36, i8 36, i8 36, i8 36, i8 36, i8 36, i8 36, i8 36, i8 36, i8 36>
  %a = or <64 x i1> %letter, %digit
  %b = or <64 x i1> %line, %dollar
  %any = or <64 x i1> %a, %b
  %mask = call i64 @amy.mask(<64 x i1> %any)
  ret i64 %mask
}
";

/// The same for what takes special instructions. A program that runs from memory gets it from `amy_native`.
const SPECIAL: &str = "
define internal i64 @amy_matches(ptr %one, ptr %two, i8 %a, i8 %b) alwaysinline nounwind {
  %x = load <64 x i8>, ptr %one, align 1
  %y = load <64 x i8>, ptr %two, align 1
  %as.0 = insertelement <64 x i8> poison, i8 %a, i64 0
  %as = shufflevector <64 x i8> %as.0, <64 x i8> poison, <64 x i32> zeroinitializer
  %bs.0 = insertelement <64 x i8> poison, i8 %b, i64 0
  %bs = shufflevector <64 x i8> %bs.0, <64 x i8> poison, <64 x i32> zeroinitializer
  %x.different = xor <64 x i8> %x, %as
  %y.different = xor <64 x i8> %y, %bs
  %different = or <64 x i8> %x.different, %y.different
  ; Finding out that there is none is cheaper than the mask. LLVM would make the mask first without the weights, or if
  ; both were written the same way.
  %least = call i8 @llvm.vector.reduce.umin.v64i8(<64 x i8> %different)
  %any = icmp eq i8 %least, 0
  br i1 %any, label %marked, label %end, !prof !5
marked:
  %same = icmp eq <64 x i8> %different, zeroinitializer
  %mask = bitcast <64 x i1> %same to i64
  br label %end
end:
  %result = phi i64 [ 0, %0 ], [ %mask, %marked ]
  ret i64 %result
}
declare i8 @llvm.vector.reduce.umin.v64i8(<64 x i8>)
; Which of 64 bytes are this one.
define internal i64 @amy_same(ptr %text, i8 %byte) alwaysinline nounwind {
  %bytes = load <64 x i8>, ptr %text, align 1
  %wanted.0 = insertelement <64 x i8> poison, i8 %byte, i64 0
  %wanted = shufflevector <64 x i8> %wanted.0, <64 x i8> poison, <64 x i32> zeroinitializer
  %same = icmp eq <64 x i8> %bytes, %wanted
  %mask = call i64 @amy.mask(<64 x i1> %same)
  ret i64 %mask
}
; Which of 64 bytes are from `first` to `last`. After 255 it goes on with 0.
define internal i64 @amy_between(ptr %text, i8 %first, i8 %last) alwaysinline nounwind {
  %bytes = load <64 x i8>, ptr %text, align 1
  %first.0 = insertelement <64 x i8> poison, i8 %first, i64 0
  %first.all = shufflevector <64 x i8> %first.0, <64 x i8> poison, <64 x i32> zeroinitializer
  %width = sub i8 %last, %first
  %width.0 = insertelement <64 x i8> poison, i8 %width, i64 0
  %width.all = shufflevector <64 x i8> %width.0, <64 x i8> poison, <64 x i32> zeroinitializer
  %away = sub <64 x i8> %bytes, %first.all
  %between = icmp ule <64 x i8> %away, %width.all
  %mask = call i64 @amy.mask(<64 x i1> %between)
  ret i64 %mask
}
define internal i16 @amy.special(<16 x i8> %bytes) alwaysinline nounwind {
  %quote = icmp eq <16 x i8> %bytes, <i8 34, i8 34, i8 34, i8 34, i8 34, i8 34, i8 34, i8 34, i8 34, i8 34, i8 34, i8 34, i8 34, i8 34, i8 34, i8 34>
  %backslash = icmp eq <16 x i8> %bytes, <i8 92, i8 92, i8 92, i8 92, i8 92, i8 92, i8 92, i8 92, i8 92, i8 92, i8 92, i8 92, i8 92, i8 92, i8 92, i8 92>
  %control = icmp ult <16 x i8> %bytes, <i8 32, i8 32, i8 32, i8 32, i8 32, i8 32, i8 32, i8 32, i8 32, i8 32, i8 32, i8 32, i8 32, i8 32, i8 32, i8 32>
  %either = or <16 x i1> %quote, %backslash
  %special = or <16 x i1> %either, %control
  %mask = bitcast <16 x i1> %special to i16
  ret i16 %mask
}
; Which of 16 bytes cannot be in a text of JSON as they are.
define internal i64 @amy_escapes(ptr %text) alwaysinline nounwind {
  %bytes = load <16 x i8>, ptr %text, align 1
  %mask = call i16 @amy.special(<16 x i8> %bytes)
  %wide = zext i16 %mask to i64
  ret i64 %wide
}
define internal i64 @amy_plainText(ptr %text) alwaysinline nounwind {
  %wide = call i64 @amy_escapes(ptr %text)
  %bounded = or i64 %wide, 65536
  %count = call i64 @llvm.cttz.i64(i64 %bounded, i1 true)
  ret i64 %count
}
define internal void @amy_digits(ptr %number) alwaysinline nounwind {
  %n = load <2 x i64>, ptr %number, align 8
  %n.scaled = mul <2 x i64> %n, <i64 109951163, i64 109951163>
  %n.above = lshr <2 x i64> %n.scaled, <i64 40, i64 40>
  %n.moved = mul <2 x i64> %n.above, <i64 4294957296, i64 4294957296>
  %n.split = add <2 x i64> %n, %n.moved
  %fours = bitcast <2 x i64> %n.split to <4 x i32>
  %fours.scaled = mul <4 x i32> %fours, <i32 10486, i32 10486, i32 10486, i32 10486>
  %fours.above = lshr <4 x i32> %fours.scaled, <i32 20, i32 20, i32 20, i32 20>
  %fours.moved = mul <4 x i32> %fours.above, <i32 65436, i32 65436, i32 65436, i32 65436>
  %fours.split = add <4 x i32> %fours, %fours.moved
  %twos = bitcast <4 x i32> %fours.split to <8 x i16>
  %twos.scaled = mul <8 x i16> %twos, <i16 103, i16 103, i16 103, i16 103, i16 103, i16 103, i16 103, i16 103>
  %twos.above = lshr <8 x i16> %twos.scaled, <i16 10, i16 10, i16 10, i16 10, i16 10, i16 10, i16 10, i16 10>
  %twos.moved = mul <8 x i16> %twos.above, <i16 246, i16 246, i16 246, i16 246, i16 246, i16 246, i16 246, i16 246>
  %twos.split = add <8 x i16> %twos, %twos.moved
  %last.first = bitcast <8 x i16> %twos.split to <2 x i64>
  %digits = call <2 x i64> @llvm.bswap.v2i64(<2 x i64> %last.first)
  store <2 x i64> %digits, ptr %number, align 8
  ret void
}
declare <2 x i64> @llvm.bswap.v2i64(<2 x i64>)
define internal i64 @amy_spaces(ptr %text) alwaysinline nounwind {
  %bytes = load <16 x i8>, ptr %text, align 1
  %others = icmp ne <16 x i8> %bytes, <i8 32, i8 32, i8 32, i8 32, i8 32, i8 32, i8 32, i8 32, i8 32, i8 32, i8 32, i8 32, i8 32, i8 32, i8 32, i8 32>
  %mask = bitcast <16 x i1> %others to i16
  %wide = zext i16 %mask to i64
  %bounded = or i64 %wide, 65536
  %count = call i64 @llvm.cttz.i64(i64 %bounded, i1 true)
  ret i64 %count
}
; The same number, up to 16. But what comes next need not wait for it: the processor guesses from what it was before, as it does for
; every branch, and only checks that. Without the empty assembly LLVM would see that all this does nothing.
define internal i64 @amy_foresee(i64 %n) alwaysinline nounwind {
  switch i64 %n, label %end [ i64 0, label %is.0 i64 1, label %is.1 i64 2, label %is.2 i64 3, label %is.3 i64 4, label %is.4 i64 5, label %is.5 i64 6, label %is.6 i64 7, label %is.7 i64 8, label %is.8 i64 9, label %is.9 i64 10, label %is.10 i64 11, label %is.11 i64 12, label %is.12 i64 13, label %is.13 i64 14, label %is.14 i64 15, label %is.15 i64 16, label %is.16 ]
is.0:
  %n.0 = call i64 asm \"\", \"=r,0\"(i64 0)
  br label %end
is.1:
  %n.1 = call i64 asm \"\", \"=r,0\"(i64 1)
  br label %end
is.2:
  %n.2 = call i64 asm \"\", \"=r,0\"(i64 2)
  br label %end
is.3:
  %n.3 = call i64 asm \"\", \"=r,0\"(i64 3)
  br label %end
is.4:
  %n.4 = call i64 asm \"\", \"=r,0\"(i64 4)
  br label %end
is.5:
  %n.5 = call i64 asm \"\", \"=r,0\"(i64 5)
  br label %end
is.6:
  %n.6 = call i64 asm \"\", \"=r,0\"(i64 6)
  br label %end
is.7:
  %n.7 = call i64 asm \"\", \"=r,0\"(i64 7)
  br label %end
is.8:
  %n.8 = call i64 asm \"\", \"=r,0\"(i64 8)
  br label %end
is.9:
  %n.9 = call i64 asm \"\", \"=r,0\"(i64 9)
  br label %end
is.10:
  %n.10 = call i64 asm \"\", \"=r,0\"(i64 10)
  br label %end
is.11:
  %n.11 = call i64 asm \"\", \"=r,0\"(i64 11)
  br label %end
is.12:
  %n.12 = call i64 asm \"\", \"=r,0\"(i64 12)
  br label %end
is.13:
  %n.13 = call i64 asm \"\", \"=r,0\"(i64 13)
  br label %end
is.14:
  %n.14 = call i64 asm \"\", \"=r,0\"(i64 14)
  br label %end
is.15:
  %n.15 = call i64 asm \"\", \"=r,0\"(i64 15)
  br label %end
is.16:
  %n.16 = call i64 asm \"\", \"=r,0\"(i64 16)
  br label %end
end:
  %same = phi i64 [ %n, %0 ], [ %n.0, %is.0 ], [ %n.1, %is.1 ], [ %n.2, %is.2 ], [ %n.3, %is.3 ], [ %n.4, %is.4 ], [ %n.5, %is.5 ], [ %n.6, %is.6 ], [ %n.7, %is.7 ], [ %n.8, %is.8 ], [ %n.9, %is.9 ], [ %n.10, %is.10 ], [ %n.11, %is.11 ], [ %n.12, %is.12 ], [ %n.13, %is.13 ], [ %n.14, %is.14 ], [ %n.15, %is.15 ], [ %n.16, %is.16 ]
  ret i64 %same
}
define internal i1 @amy_arePlain(i64 %a, i64 %b) alwaysinline nounwind {
  %half = insertelement <2 x i64> poison, i64 %a, i64 0
  %both = insertelement <2 x i64> %half, i64 %b, i64 1
  %bytes = bitcast <2 x i64> %both to <16 x i8>
  %mask = call i16 @amy.special(<16 x i8> %bytes)
  %plain = icmp eq i16 %mask, 0
  ret i1 %plain
}
declare i64 @llvm.ctlz.i64(i64, i1)
declare i64 @llvm.cttz.i64(i64, i1)
define internal i64 @amy_leadingZeros(i64 %n) alwaysinline nounwind {
  %count = call i64 @llvm.ctlz.i64(i64 %n, i1 false)
  ret i64 %count
}
define internal i64 @amy_trailingZeros(i64 %n) alwaysinline nounwind {
  %count = call i64 @llvm.cttz.i64(i64 %n, i1 false)
  ret i64 %count
}
";

/// What the standard library declares as `extern` for some of what it does. Each is left out of programs that do not call it.
const OPTIONAL: &[(&str, &str)] = &[
    ("amy_failure", "@amy.failure = internal global [2 x i64] zeroinitializer\ndefine internal ptr @amy_failure() alwaysinline ATTRIBUTES { ret ptr @amy.failure }\n"),
    ("amy_program", "@amy.program = internal global [2 x i64] zeroinitializer\ndefine internal ptr @amy_program() alwaysinline ATTRIBUTES { ret ptr @amy.program }\n"),
    ("amy_settings", "@amy.settings = internal global [2 x i64] zeroinitializer\ndefine internal ptr @amy_settings() alwaysinline ATTRIBUTES { ret ptr @amy.settings }\n"),
    ("amy_frame", "declare ptr @llvm.frameaddress.p0(i32)\ndefine internal ptr @amy_frame() alwaysinline ATTRIBUTES {\n  %frame = call ptr @llvm.frameaddress.p0(i32 0)\n  ret ptr %frame\n}\n"),
    ("amy_calls", CALLS),
    ("amy_units", "define internal i64 @amy_units() alwaysinline ATTRIBUTES { ret i64 1 }\n"),
    ("amy_window", WINDOW),
    // The assembly is empty, but LLVM does not look into it.
    ("amy_hide", "define internal i64 @amy_hide(i64 %n) alwaysinline ATTRIBUTES {\n  %hidden = call i64 asm sideeffect \"\", \"=r,0\"(i64 %n)\n  ret i64 %hidden\n}\n"),
    ("amy_keep", "define internal void @amy_keep(ptr %value) alwaysinline ATTRIBUTES {\n  call void asm sideeffect \"\", \"r,~{memory}\"(ptr %value)\n  ret void\n}\n"),
    ("amy_aside", "@amy.aside = internal global [131072 x i8] zeroinitializer, align 16\ndefine internal ptr @amy_aside() alwaysinline ATTRIBUTES { ret ptr @amy.aside }\n"),
    ("amy_onMac", "define internal i1 @amy_onMac() alwaysinline ATTRIBUTES { ret i1 MAC }\n"),
    ("amy_minimum", "declare double @llvm.minimum.f64(double, double)\ndefine internal double @amy_minimum(double %a, double %b) alwaysinline ATTRIBUTES {\n  %n = call double @llvm.minimum.f64(double %a, double %b)\n  ret double %n\n}\n"),
    ("amy_maximum", "declare double @llvm.maximum.f64(double, double)\ndefine internal double @amy_maximum(double %a, double %b) alwaysinline ATTRIBUTES {\n  %n = call double @llvm.maximum.f64(double %a, double %b)\n  ret double %n\n}\n"),
    ("amy_addOverflows", "declare { i64, i1 } @llvm.sadd.with.overflow.i64(i64, i64)\ndefine internal i1 @amy_addOverflows(i64 %a, i64 %b) alwaysinline ATTRIBUTES {\n  %pair = call { i64, i1 } @llvm.sadd.with.overflow.i64(i64 %a, i64 %b)\n  %over = extractvalue { i64, i1 } %pair, 1\n  ret i1 %over\n}\n"),
    ("amy_subOverflows", "declare { i64, i1 } @llvm.ssub.with.overflow.i64(i64, i64)\ndefine internal i1 @amy_subOverflows(i64 %a, i64 %b) alwaysinline ATTRIBUTES {\n  %pair = call { i64, i1 } @llvm.ssub.with.overflow.i64(i64 %a, i64 %b)\n  %over = extractvalue { i64, i1 } %pair, 1\n  ret i1 %over\n}\n"),
    ("amy_mulOverflows", "declare { i64, i1 } @llvm.smul.with.overflow.i64(i64, i64)\ndefine internal i1 @amy_mulOverflows(i64 %a, i64 %b) alwaysinline ATTRIBUTES {\n  %pair = call { i64, i1 } @llvm.smul.with.overflow.i64(i64 %a, i64 %b)\n  %over = extractvalue { i64, i1 } %pair, 1\n  ret i1 %over\n}\n"),
    ("amy_mulOverflowsUnsigned", "declare { i64, i1 } @llvm.umul.with.overflow.i64(i64, i64)\ndefine internal i1 @amy_mulOverflowsUnsigned(i64 %a, i64 %b) alwaysinline ATTRIBUTES {\n  %pair = call { i64, i1 } @llvm.umul.with.overflow.i64(i64 %a, i64 %b)\n  %over = extractvalue { i64, i1 } %pair, 1\n  ret i1 %over\n}\n"),
    ("amy_environment", "@environ = external global ptr\ndefine internal ptr @amy_environment() alwaysinline ATTRIBUTES {\n  %all = load ptr, ptr @environ\n  ret ptr %all\n}\n"),
    ("amy_cleanups", "@amy.cleanups = internal global [6 x i64] zeroinitializer, align 8\ndefine internal ptr @amy_cleanups() alwaysinline ATTRIBUTES { ret ptr @amy.cleanups }\n"),
    // What `std/http/client.amy` keeps between requests.
    ("amy_connections", "@amy.connections = internal global i64 0, align 8\ndefine internal ptr @amy_connections() alwaysinline ATTRIBUTES { ret ptr @amy.connections }\n"),
    // For a library that keeps memory until the program ends, which looks as if that was forgotten.
    ("amy_leavesMemory", "@amy.leaves = internal global i64 0, align 8\ndefine internal void @amy_leavesMemory() alwaysinline ATTRIBUTES {\n  store atomic i64 1, ptr @amy.leaves monotonic, align 8\n  ret void\n}\n"),
    ("amy_counts", "define internal void @amy_counts() alwaysinline ATTRIBUTES { ret void }\n"),
    ("amy_fieldOrders", "@amy.fieldOrders = internal global [256 x i64] zeroinitializer, align 8\ndefine internal ptr @amy_fieldOrders() alwaysinline ATTRIBUTES { ret ptr @amy.fieldOrders }\n"),
    ("amy_spent", "@amy.spent = internal global [6 x i64] zeroinitializer, align 8\ndefine internal ptr @amy_spent() alwaysinline ATTRIBUTES { ret ptr @amy.spent }\n"),
    ("amy_ui", "@amy.ui = internal global ptr null\ndefine internal ptr @amy_ui() alwaysinline ATTRIBUTES { ret ptr @amy.ui }\n"),
    ("amy_letWait", "define internal void @amy_letWait(ptr %code, ptr %me) alwaysinline ATTRIBUTES {\n  call void %code(ptr %me, ptr null)\n  ret void\n}\n"),
    ("amy_onStack", "define internal void @amy_onStack() alwaysinline ATTRIBUTES {\n  ret void\n}\n"),
    ("amy_tell", "define internal void @amy_tell(ptr %code, ptr %a, ptr %b) alwaysinline ATTRIBUTES {\n  call void %code(ptr %a, ptr %b)\n  ret void\n}\n"),
    ("amy_call", "define internal void @amy_call(ptr %code, ptr %a, ptr %b) alwaysinline ATTRIBUTES {\n  call void %code(ptr %a, ptr %b)\n  ret void\n}\n"),
    ("amy_try", "define internal ptr @amy_try(ptr %code, ptr %a, ptr %b) alwaysinline ATTRIBUTES {\n  %error = call ptr %code(ptr %a, ptr %b)\n  ret ptr %error\n}\n"),
    // For what C may do on another thread. Those that change something order everything around them.
    ("amy_load", "define internal i64 @amy_load(ptr %p) alwaysinline ATTRIBUTES {\n  %n = load atomic i64, ptr %p acquire, align 8\n  ret i64 %n\n}\n"),
    ("amy_look", "define internal i64 @amy_look(ptr %p) alwaysinline ATTRIBUTES {\n  %n = load atomic i64, ptr %p seq_cst, align 8\n  ret i64 %n\n}\n"),
    ("amy_store", "define internal void @amy_store(ptr %p, i64 %n) alwaysinline ATTRIBUTES {\n  store atomic i64 %n, ptr %p release, align 8\n  ret void\n}\n"),
    ("amy_swap", "define internal i64 @amy_swap(ptr %p, i64 %n) alwaysinline ATTRIBUTES {\n  %old = atomicrmw xchg ptr %p, i64 %n seq_cst, align 8\n  ret i64 %old\n}\n"),
    // Enough for a lock that `amy_store` gives back, and half as long on an M1.
    ("amy_hold", "define internal i64 @amy_hold(ptr %p, i64 %n) alwaysinline ATTRIBUTES {\n  %old = atomicrmw xchg ptr %p, i64 %n acquire, align 8\n  ret i64 %old\n}\n"),
    ("amy_replace", "define internal i64 @amy_replace(ptr %p, i64 %old, i64 %new) alwaysinline ATTRIBUTES {\n  %pair = cmpxchg ptr %p, i64 %old, i64 %new seq_cst seq_cst, align 8\n  %done = extractvalue { i64, i1 } %pair, 1\n  %n = zext i1 %done to i64\n  ret i64 %n\n}\n"),
    // Whether a thread may sleep because it waits for the output.
    ("amy_sleeping", "@amy.sleeping = internal global i64 0\ndefine internal ptr @amy_sleeping() alwaysinline ATTRIBUTES { ret ptr @amy.sleeping }\n"),
    ("amy_canSleep", "define internal i1 @amy_canSleep() alwaysinline ATTRIBUTES {\n  ret i1 true\n}\n"),
    ("amy_howToSleep", "define internal ptr @amy_howToSleep() alwaysinline ATTRIBUTES { ret ptr @amy.howToSleep }\n"),
    ("amy_sleepWhile", SLEEP_WHILE_ON_LINUX),
    ("amy_wake", WAKE_ON_LINUX),
    // The rest is for threads and light tasks.
    ("amy_runtime", "@amy.runtime = internal global ptr null\ndefine internal ptr @amy_runtime() alwaysinline ATTRIBUTES { ret ptr @amy.runtime }\n"),
    ("amy_add", "define internal i64 @amy_add(ptr %p, i64 %n) alwaysinline ATTRIBUTES {\n  %old = atomicrmw add ptr %p, i64 %n seq_cst, align 8\n  ret i64 %old\n}\n"),
    ("amy_peek", "define internal i64 @amy_peek(ptr %p) alwaysinline ATTRIBUTES {\n  %n = load atomic i64, ptr %p monotonic, align 8\n  ret i64 %n\n}\n"),
    ("amy_set", "define internal void @amy_set(ptr %p, i64 %n) alwaysinline ATTRIBUTES {\n  store atomic i64 %n, ptr %p monotonic, align 8\n  ret void\n}\n"),
    ("amy_take", "define internal i64 @amy_take(ptr %p, i64 %n) alwaysinline ATTRIBUTES {\n  %pair = cmpxchg ptr %p, i64 %n, i64 0 monotonic monotonic, align 8\n  %done = extractvalue { i64, i1 } %pair, 1\n  %one = zext i1 %done to i64\n  ret i64 %one\n}\n"),
    ("amy_pointer", "define internal ptr @amy_pointer(i64 %n) alwaysinline ATTRIBUTES {\n  %p = inttoptr i64 %n to ptr\n  ret ptr %p\n}\n"),
    ("amy_publish", PUBLISH),
    ("amy_checks", "define internal i64 @amy_checks() alwaysinline ATTRIBUTES { ret i64 CHECKS }\n"),
    // For `amy profile --collect waste`, which has four numbers behind each block: how many bytes of it the array uses, the most that
    // it did, the size of an item, which is negative in a map, and how many bytes were in use and then not any more. To LLVM
    // they are outside of the block, so without `volatile` it would leave them out.
    ("amy_use", "define internal void @amy_holds(ptr %behind, i64 %used, i64 %item) alwaysinline ATTRIBUTES {
  %had = load volatile i64, ptr %behind, align 1
  store volatile i64 %used, ptr %behind, align 1
  %most.at = getelementptr i8, ptr %behind, i64 8
  %most = load volatile i64, ptr %most.at, align 1
  %is.more = icmp sgt i64 %used, %most
  %more = select i1 %is.more, i64 %used, i64 %most
  store volatile i64 %more, ptr %most.at, align 1
  %item.at = getelementptr i8, ptr %behind, i64 16
  store volatile i64 %item, ptr %item.at, align 1
  %less = sub i64 %had, %used
  %is.less = icmp sgt i64 %less, 0
  %gone = select i1 %is.less, i64 %less, i64 0
  %lost.at = getelementptr i8, ptr %behind, i64 24
  %before = load volatile i64, ptr %lost.at, align 1
  %lost = add i64 %before, %gone
  store volatile i64 %lost, ptr %lost.at, align 1
  ret void
}

define internal void @amy_use(ptr %array, i64 %size) alwaysinline ATTRIBUTES {
  %room.at = getelementptr i8, ptr %array, i64 16
  %room = load i64, ptr %room.at
  %is.there = icmp sgt i64 %room, 0
  br i1 %is.there, label %note, label %done
note:
  %items = load ptr, ptr %array
  %length.at = getelementptr i8, ptr %array, i64 8
  %length = load i64, ptr %length.at
  %used = mul i64 %length, %size
  %bytes = mul i64 %room, %size
  %behind = getelementptr i8, ptr %items, i64 %bytes
  call void @amy_holds(ptr %behind, i64 %used, i64 %size)
  br label %done
done:
  ret void
}

define internal void @amy_useMap(ptr %entries, i64 %mask, i64 %count, i64 %size) alwaysinline ATTRIBUTES {
  %is.there = icmp sgt i64 %mask, 0
  br i1 %is.there, label %note, label %done
note:
  %places = add i64 %mask, 1
  %room = lshr i64 %places, 1
  %used = mul i64 %count, %size
  %bytes = mul i64 %room, %size
  %behind = getelementptr i8, ptr %entries, i64 %bytes
  %kind = sub i64 0, %size
  call void @amy_holds(ptr %behind, i64 %used, i64 %kind)
  br label %done
done:
  ret void
}
"),
    ("amy_rarely", "define internal void @amy_rarely(ptr %code, ptr %a, ptr %b) noinline cold ATTRIBUTES {\n  call void %code(ptr %a, ptr %b)\n  ret void\n}\n"),
    ("amy_begin", "define internal void @amy_begin(ptr %code, ptr %frame, ptr %task, ptr %captured) alwaysinline ATTRIBUTES {\n  call void %code(ptr %frame, ptr %task, ptr %captured)\n  ret void\n}\n"),
    ("amy_goOn", "define internal void @amy_goOn(ptr %at) alwaysinline ATTRIBUTES {\n  %frame = load ptr, ptr %at\n  %code = load ptr, ptr %frame\n  call void %code(ptr %at, ptr null, ptr null)\n  ret void\n}\n"),
    ("amy_settle", "define internal void @amy_settle() alwaysinline ATTRIBUTES {\n  fence seq_cst\n  ret void\n}\n"),
    ("amy_relax", RELAX),
    ("amy_light", "@amy.light = internal global ptr null\ndefine internal ptr @amy_light() alwaysinline ATTRIBUTES { ret ptr @amy.light }\n"),
    ("amy_sleepLightly", "define internal void @amy_sleepLightly(i64 %until) alwaysinline ATTRIBUTES { ret void }\n"),
    ("amy_stay", "define internal void @amy_stay(i64 %more) alwaysinline ATTRIBUTES { ret void }\n"),
    ("amy_mine", MINE),
    ("amy_setMine", SET_MINE),
];

/// Those of them that `amy_native` has itself.
const IN_MEMORY: [&str; 8] = ["amy_frame", "amy_calls", "amy_hide", "amy_keep", "amy_addOverflows", "amy_subOverflows", "amy_mulOverflows", "amy_mulOverflowsUnsigned"];
const PLACES_LATER: &str = "declare ptr @amy_unpack(ptr)\ndefine internal ptr @amy_places() nounwind {\n  %places = call ptr @amy_unpack(ptr @amy.places)\n  ret ptr %places\n}\n";

/// Goes on where another stack was left, and leaves this one the same way, until somebody comes back to it. Both are
/// described by a `Stack` of `threads/light`, whose first field says how far the stack is in use. What the calling
/// convention lets a function keep in registers goes on the stack, in the order that `newFrame` there knows.
///
/// Macros, since `amy_native` wants them where only a literal can be.
#[macro_export]
macro_rules! change_on_arm {
    () => {
        concat!(
            "sub sp, sp, #160\nstp x19, x20, [sp]\nstp x21, x22, [sp, #16]\nstp x23, x24, [sp, #32]\n",
            "stp x25, x26, [sp, #48]\nstp x27, x28, [sp, #64]\nstp x29, x30, [sp, #80]\nstp d8, d9, [sp, #96]\n",
            "stp d10, d11, [sp, #112]\nstp d12, d13, [sp, #128]\nstp d14, d15, [sp, #144]\nmov x9, sp\nstr x9, [x0]\n",
            "ldr x9, [x1]\nmov sp, x9\nldp x19, x20, [sp]\nldp x21, x22, [sp, #16]\nldp x23, x24, [sp, #32]\n",
            "ldp x25, x26, [sp, #48]\nldp x27, x28, [sp, #64]\nldp x29, x30, [sp, #80]\nldp d8, d9, [sp, #96]\n",
            "ldp d10, d11, [sp, #112]\nldp d12, d13, [sp, #128]\nldp d14, d15, [sp, #144]\nadd sp, sp, #160\nret\n",
        )
    };
}
#[macro_export]
macro_rules! change_on_x86 {
    () => {
        concat!(
            "pushq %rbp\npushq %rbx\npushq %r12\npushq %r13\npushq %r14\npushq %r15\nsubq $8, %rsp\nstmxcsr (%rsp)\n",
            "fnstcw 4(%rsp)\nmovq %rsp, (%rdi)\nmovq (%rsi), %rsp\nldmxcsr (%rsp)\nfldcw 4(%rsp)\naddq $8, %rsp\n",
            "popq %r15\npopq %r14\npopq %r13\npopq %r12\npopq %rbx\npopq %rbp\nretq\n",
        )
    };
}

/// The same as a function with this name.
fn change_stacks(name: &str, arm: bool) -> String {
    let code = if arm { change_on_arm!() } else { change_on_x86!() };
    let code = code.trim_end().replace('\n', "\\0A").replace('$', "$$");
    format!("define internal void @{name}(ptr %from, ptr %to) naked noinline nounwind {{\n  call void asm sideeffect \"{code}\", \"\"()\n  unreachable\n}}\n")
}

/// What tells the library of clang that watches the program which stack is in use: `amy_change` around the real one,
/// `amy_arrive` for the first moment on a new stack, and `amy_watch` and `amy_forget` for a stack that comes and goes.
/// Without such a library, only the change itself is left.
const NOT_WATCHED: &str = "define internal void @amy_arrive() alwaysinline nounwind { ret void }
define internal ptr @amy_watch(i64 %new) alwaysinline nounwind { ret ptr null }
define internal void @amy_forget(ptr %known) alwaysinline nounwind { ret void }
";
const WATCHED_MEMORY: &str = "declare void @__sanitizer_start_switch_fiber(ptr, ptr, i64)
declare void @__sanitizer_finish_switch_fiber(ptr, ptr, ptr)
define internal void @amy_change(ptr %from, ptr %to) noinline nounwind {
  %kept = alloca ptr
  %last.at = getelementptr i64, ptr %from, i64 3
  %last = load i64, ptr %last.at
  %stays = icmp eq i64 %last, 0
  %keep = select i1 %stays, ptr %kept, ptr null
  %bottom.at = getelementptr i64, ptr %to, i64 1
  %bottom = load ptr, ptr %bottom.at
  %size.at = getelementptr i64, ptr %to, i64 2
  %size = load i64, ptr %size.at
  call void @__sanitizer_start_switch_fiber(ptr %keep, ptr %bottom, i64 %size)
  call void @amy.change(ptr %from, ptr %to)
  %back = load ptr, ptr %kept
  call void @__sanitizer_finish_switch_fiber(ptr %back, ptr null, ptr null)
  ret void
}
define internal void @amy_arrive() nounwind {
  call void @__sanitizer_finish_switch_fiber(ptr null, ptr null, ptr null)
  ret void
}
define internal ptr @amy_watch(i64 %new) alwaysinline nounwind { ret ptr null }
define internal void @amy_forget(ptr %known) alwaysinline nounwind { ret void }
";
const WATCHED_RACES: &str = "declare ptr @__tsan_get_current_fiber()
declare ptr @__tsan_create_fiber(i32)
declare void @__tsan_destroy_fiber(ptr)
declare void @__tsan_switch_to_fiber(ptr, i32)
define internal void @amy_change(ptr %from, ptr %to) noinline nounwind {
  %known.at = getelementptr i64, ptr %to, i64 4
  %known = load ptr, ptr %known.at
  call void @__tsan_switch_to_fiber(ptr %known, i32 0)
  call void @amy.change(ptr %from, ptr %to)
  ret void
}
define internal void @amy_arrive() alwaysinline nounwind { ret void }
define internal ptr @amy_watch(i64 %new) nounwind {
  %own = icmp eq i64 %new, 0
  br i1 %own, label %this, label %other
this:
  %here = call ptr @__tsan_get_current_fiber()
  ret ptr %here
other:
  %made = call ptr @__tsan_create_fiber(i32 0)
  ret ptr %made
}
define internal void @amy_forget(ptr %known) nounwind {
  call void @__tsan_destroy_fiber(ptr %known)
  ret void
}
";

const RELAX_ON_ARM: &str = "declare void @llvm.aarch64.isb(i32)\ndefine internal void @amy_relax() alwaysinline ATTRIBUTES {\n  call void @llvm.aarch64.isb(i32 15)\n  ret void\n}\n";
const RELAX: &str = "declare void @llvm.x86.sse2.pause()\ndefine internal void @amy_relax() alwaysinline ATTRIBUTES {\n  call void @llvm.x86.sse2.pause()\n  ret void\n}\n";

/// The pointer that each thread has for itself.
const MINE: &str = "declare ptr @pthread_getspecific(i64)\ndefine internal ptr @amy_mine(i64 %key) alwaysinline ATTRIBUTES {\n  %p = call ptr @pthread_getspecific(i64 %key)\n  ret ptr %p\n}\n";
const SET_MINE: &str = "define internal void @amy_setMine(i64 %key, ptr %p) alwaysinline ATTRIBUTES {\n  call i32 @pthread_setspecific(i64 %key, ptr %p)\n  ret void\n}\n";
/// What `pthread_getspecific` does on Apple's processors, without the call. Go relies on that as well, in `runtime/tls_arm64.h`.
/// The assembly has an effect as far as LLVM knows, so it asks again after a light task has changed its thread.
const DIRECT_MINE: &str = r#"define internal ptr @amy_mine(i64 %key) alwaysinline ATTRIBUTES {
  %register = call i64 asm sideeffect "mrs $0, TPIDRRO_EL0", "=r"()
  %address = and i64 %register, -8
  %all = inttoptr i64 %address to ptr
  %mine = getelementptr ptr, ptr %all, i64 %key
  %p = load ptr, ptr %mine
  ret ptr %p
}
"#;
/// Linux finds it with one instruction, without the key. On macOS that takes a call too, and programs that start from
/// memory cannot have such variables.
const OWN: &str = "@amy.mine = internal thread_local(localexec) global ptr null\n";
const OWN_MINE: &str = "define internal ptr @amy_mine(i64 %key) alwaysinline ATTRIBUTES {\n  %p = load ptr, ptr @amy.mine\n  ret ptr %p\n}\n";
const OWN_SET_MINE: &str = "define internal void @amy_setMine(i64 %key, ptr %p) alwaysinline ATTRIBUTES {\n  store ptr %p, ptr @amy.mine\n  ret void\n}\n";

/// Where the shelves of this thread are, for `std/core.amy`.
const ONE_THREAD_HAS_SHELVES: &str = "
@amy.depot = internal global [14 x ptr] zeroinitializer
define internal ptr @amy_shelves() alwaysinline nounwind { ret ptr @amy.shelves }
define internal void @amy_setShelves(ptr %shelves, ptr %leave) alwaysinline nounwind { ret void }
";
/// The first shelves are there for whoever comes first. The key makes the system call `amy.threadEnds`, also for threads
/// that C started. As it has to be there before the first box, the program starts with that.
const THREADS_HAVE_SHELVES: &str = "
@amy.depot = internal global [14 x ptr] [ptr null, ptr null, ptr null, ptr null, ptr null, ptr @amy.shelves, ptr null, ptr null, ptr null, ptr null, ptr null, ptr null, ptr null, ptr null], align 128
@amy.shelvesKey = internal global i64 0
@amy.leaveShelves = internal global ptr null
define internal void @amy.threadEnds(ptr %shelves) nounwind {
  %leave = load atomic ptr, ptr @amy.leaveShelves monotonic, align 8
  call void %leave(ptr %shelves, ptr null)
  ret void
}
";
const KEY_FOR_SHELVES: &str = "  call i32 @pthread_key_create(ptr @amy.shelvesKey, ptr @amy.threadEnds)\n";
/// See `DIRECT_MINE`.
const SHELVES_ON_MAC: &str = r#"
define internal ptr @amy_shelves() alwaysinline nounwind {
  %register = call i64 asm sideeffect "mrs $0, TPIDRRO_EL0", "=r"()
  %address = and i64 %register, -8
  %all = inttoptr i64 %address to ptr
  %key = load i64, ptr @amy.shelvesKey, !invariant.load !{}
  %mine = getelementptr ptr, ptr %all, i64 %key
  %shelves = load ptr, ptr %mine
  ret ptr %shelves
}
define internal void @amy_setShelves(ptr %shelves, ptr %leave) nounwind {
  store atomic ptr %leave, ptr @amy.leaveShelves monotonic, align 8
  %key = load i64, ptr @amy.shelvesKey
  call i32 @pthread_setspecific(i64 %key, ptr %shelves)
  ret void
}
"#;
/// Assembly here too, since LLVM would use the address of such a variable again after a light task changed its thread.
const SHELVES_ON_LINUX: &str = r#"
@amy.ownShelves = internal thread_local(localexec) global ptr null
@llvm.compiler.used = appending global [1 x ptr] [ptr @amy.ownShelves], section "llvm.metadata"
define internal ptr @amy_shelves() alwaysinline nounwind {
  %shelves = call ptr asm sideeffect "OWN", "=r"()
  ret ptr %shelves
}
define internal void @amy_setShelves(ptr %shelves, ptr %leave) noinline nounwind {
  store atomic ptr %leave, ptr @amy.leaveShelves monotonic, align 8
  store ptr %shelves, ptr @amy.ownShelves
  %key = load i64, ptr @amy.shelvesKey
  call i32 @pthread_setspecific(i64 %key, ptr %shelves)
  ret void
}
"#;
const OWN_SHELVES_ON_ARM: &str = r"mrs $0, tpidr_el0\0Aadd $0, $0, :tprel_hi12:amy.ownShelves\0Aldr $0, [$0, :tprel_lo12_nc:amy.ownShelves]";
const OWN_SHELVES_ON_X86: &str = "movq %fs:amy.ownShelves@tpoff, $0";

/// Like `amy_store`. An ARM processor has to finish a releasing store before it can take the number back, which costs
/// three times as much as this fence. The race detector does not know fences.
const PUBLISH: &str = "define internal void @amy_publish(ptr %p, i64 %n) alwaysinline ATTRIBUTES {\n  fence release\n  store atomic i64 %n, ptr %p monotonic, align 8\n  ret void\n}\n";
const PUBLISH_CHECKED: &str = "define internal void @amy_publish(ptr %p, i64 %n) alwaysinline ATTRIBUTES {\n  store atomic i64 %n, ptr %p release, align 8\n  ret void\n}\n";

/// The library calls this where two threads can meet in more than one order. Programs that check themselves then
/// sometimes let another thread go first. When they do so depends on where they got to and on `AMY_SCHEDULE`.
const PAUSE: &str = "
@amy.schedule = internal global i64 0
@amy.schedule.name = private unnamed_addr constant [13 x i8] c\"AMY_SCHEDULE\\00\"
define internal void @amy_pause() nounwind {
  %seen = load atomic i64, ptr @amy.schedule monotonic, align 8
  %first = icmp eq i64 %seen, 0
  br i1 %first, label %start, label %next
start:
  %text = call ptr @getenv(ptr @amy.schedule.name)
  %none = icmp eq ptr %text, null
  br i1 %none, label %next, label %read
read:
  %seed = call i64 @atol(ptr %text)
  %mixed = mul i64 %seed, -4658895280553007687
  %some = or i64 %mixed, 1
  %ignored = cmpxchg ptr @amy.schedule, i64 0, i64 %some monotonic monotonic, align 8
  br label %next
next:
  %step = atomicrmw add ptr @amy.schedule, i64 -7046029254386353131 monotonic, align 8
  %high = lshr i64 %step, 29
  %folded = xor i64 %step, %high
  %spread = mul i64 %folded, -4658895280553007687
  %choice = lshr i64 %spread, 60
  switch i64 %choice, label %done [ i64 0, label %sleep i64 1, label %yield i64 2, label %yield i64 3, label %yield i64 4, label %yield ]
yield:
  %yielded = call i32 @sched_yield()
  ret void
sleep:
  %slept = call i32 @usleep(i32 30)
  ret void
done:
  ret void
}
";
const NO_PAUSE: &str = "define internal void @amy_pause() alwaysinline nounwind { ret void }\n";

/// The table in which LLVM writes, for every call with a "deopt" list, the address after it and the numbers in the list.
/// Where a function becomes part of its caller, the list of that call is put in front of those in the function. So each
/// names all functions that the source has there. The intrinsic makes sure that there is a table. There is one of them
/// for each unit, see `units.rs`, and `amy_units` says how many.
const CALLS: &str = "
@\"\\01__LLVM_StackMaps\" = external hidden global i8
declare void @llvm.experimental.stackmap(i64, i32, ...)
define internal ptr @amy_calls(i64 %unit) noinline ATTRIBUTES {
  call void (i64, i32, ...) @llvm.experimental.stackmap(i64 0, i32 0)
  ret ptr @\"\\01__LLVM_StackMaps\"
}
";

/// Asks for the size of a terminal. Needs a declaration of `ioctl`, which the program can have as well.
const WINDOW: &str = "
define internal i32 @amy_window(i32 %file, ptr %size) ATTRIBUTES {
  %result = call i32 (i32, i64, ...) @ioctl(i32 %file, i64 REQUEST, ptr %size)
  ret i32 %result
}
";

/// Sleeps until another thread calls `amy_wake` for this number, for a tenth of a second at most, and not at all if it is
/// another one already. Both are calls of the system and nothing else, so they are fine in a handler of a signal.
///
/// On macOS, `findSleep` in `threads/system` has put `os_sync_wait_on_address_with_timeout` and `os_sync_wake_by_address_any`
/// into `amy.howToSleep`, if there are any. 32 is OS_CLOCK_MACH_ABSOLUTE_TIME.
const SLEEP_WHILE_ON_MAC: &str = "
define internal void @amy_sleepWhile(ptr %p, i64 %n) ATTRIBUTES {
  %sleep = load ptr, ptr @amy.howToSleep
  %result = call i32 %sleep(ptr %p, i64 %n, i64 8, i32 0, i32 32, i64 100000000)
  ret void
}
";
const CAN_SLEEP_ON_MAC: &str = "
define internal i1 @amy_canSleep() alwaysinline ATTRIBUTES {
  %sleep = load ptr, ptr @amy.howToSleep
  %can = icmp ne ptr %sleep, null
  ret i1 %can
}
";
/// 128 is FUTEX_WAIT_PRIVATE, which looks at 32 bits: the lower ones.
const SLEEP_WHILE_ON_LINUX: &str = "
@amy.nap = private unnamed_addr constant [2 x i64] [i64 0, i64 100000000]
define internal void @amy_sleepWhile(ptr %p, i64 %n) ATTRIBUTES {
  %low = trunc i64 %n to i32
  %result = call i64 (i64, ...) @syscall(i64 FUTEX, ptr %p, i32 128, i32 %low, ptr @amy.nap)
  ret void
}
";

/// Wakes one thread that sleeps because of this number, and says whether there was one. On macOS it is an error if not, but
/// whoever calls this may still want to know what the last error was.
const WAKE_ON_MAC: &str = "
define internal i1 @amy_wake(ptr %p) ATTRIBUTES {
  %error = call ptr @__error()
  %last = load i32, ptr %error
  %place = getelementptr i8, ptr @amy.howToSleep, i64 8
  %wake = load ptr, ptr %place
  %result = call i32 %wake(ptr %p, i64 8, i32 0)
  store i32 %last, ptr %error
  %woken = icmp eq i32 %result, 0
  ret i1 %woken
}
";
/// 129 is FUTEX_WAKE_PRIVATE.
const WAKE_ON_LINUX: &str = "
define internal i1 @amy_wake(ptr %p) ATTRIBUTES {
  %result = call i64 (i64, ...) @syscall(i64 FUTEX, ptr %p, i32 129, i32 1)
  %woken = icmp sgt i64 %result, 0
  ret i1 %woken
}
";

/// The function returning the table that `powers_of_ten` makes. Few programs need it.
const POWERS: &str = "amy_powersOfTen";
/// The same for the table of [`escapes`].
const ESCAPED: &str = "amy_escaped";

/// `dlsym` for programs whose frameworks wait for the first call. What is only looked for by its name, such as a constant, would not
/// be there before that.
const FIND_BY_NAME: &str = "
define internal ptr @amy.dlsym(ptr %library, ptr %name) noinline nounwind {
  %found = call ptr @dlsym(ptr %library, ptr %name)
  %missing = icmp eq ptr %found, null
  br i1 %missing, label %load, label %done
load:
LOAD  %again = call ptr @dlsym(ptr %library, ptr %name)
  br label %done
done:
  %address = phi ptr [ %found, %0 ], [ %again, %load ]
  ret ptr %address
}
";

/// The frameworks that can wait for the first call of something in them. A program is only trusted with that if all it asks for is
/// known to be found then as well. These are C and nothing else, and what is in them is reached by calling it, as Amy has no
/// variables of C and no addresses of its functions, or by `dlsym`, see `FIND_BY_NAME`. Whatever else a program names could look for
/// something in a way that nobody sees here: other libraries, Objective-C, or a function that finds others by their names. Then
/// everything is loaded at the start. So it is in libraries, whose programs are unknown, and on Intel, where nobody tried it.
fn can_wait(program: &Program, mode: Mode, kind: Kind) -> &'static [&'static str] {
    const KNOWN: &[&str] = &["AudioToolbox", "CoreFoundation", "Security"];
    const BY_NAME: [&str; 11] = ["CFBundle", "CFPlugIn", "NS", "class_", "dlopen", "dyld_", "_dyld_get", "_dyld_image", "_dyld_lookup", "_dyld_register", "objc_"];
    let trusted = |library: &Library| if library.framework { KNOWN.contains(&library.name.text()) } else { library.name.text() == "m" };
    let asks = |external: &Extern| BY_NAME.iter().any(|start| external.name.text().starts_with(start));
    let fits = kind == Kind::Program && program.target.mac() && program.target.arm && !mode.checks();
    let known = fits && program.libraries.iter().flatten().all(trusted) && !program.externs.iter().any(asks);
    if known && program.libraries.iter().flatten().any(|library| library.framework) { KNOWN } else { &[] }
}

/// What counts as an allocation or a copy for the budget of a test: the number that `spend` in `std/test.amy` has for it.
/// The last argument of each is a size.
const SPENDING: [(&str, usize); 6] = [("malloc", 0), ("calloc", 0), ("realloc", 0), ("aligned_alloc", 0), ("memcpy", 1), ("memmove", 1)];

fn spending(name: &str) -> Option<usize> {
    SPENDING.iter().find(|(function, _)| *function == name).map(|(_, kind)| *kind)
}

/// The entry point of the file with this number, instead of NUMBER.
const MAIN: &str = "
define i32 @mainNUMBER(i32 %count, ptr %arguments) nounwind {
  store ptr %arguments, ptr @amy.arguments
  %status = call i32 @amy.mainNUMBER()
  call void @amy.finish()
  ret i32 %status
}
";

/// Ends the threads there are. The function that does so is the first field of what `@amy.runtime` points to.
const STOP_THREADS: &str = "  %runtime = load ptr, ptr @amy.runtime
  %started = icmp ne ptr %runtime, null
  br i1 %started, label %stop, label %finish
stop:
  %function = load ptr, ptr %runtime
  call void %function(ptr %runtime, ptr null)
  br label %finish
finish:
";

/// What a library does when a program loads it, and when that ends or lets go of it. As `clang` does it for C on macOS, which
/// does not call what is in `llvm.global_dtors`.
const LIBRARY: &str = "
@llvm.global_ctors = appending global [1 x { i32, ptr, ptr }] [{ i32, ptr, ptr } { i32 65535, ptr @amy.open, ptr null }]
@__dso_handle = external hidden global i8
declare i32 @__cxa_atexit(ptr, ptr, ptr)
define internal void @amy.open(i32 %count, ptr %arguments) nounwind {
  store ptr %arguments, ptr @amy.arguments
  call i32 @__cxa_atexit(ptr @amy.close, ptr null, ptr @__dso_handle)
  ret void
}
define internal void @amy.close(ptr %unused) nounwind {
  call void @amy.finish()
  ret void
}
";

/// The entry point of a sanitized program, which also checks that everything was freed.
const SANITIZED_MAIN: &str = "
declare i64 @__sanitizer_get_current_allocated_bytes()
@amy.leak = private unnamed_addr constant [25 x i8] c\"some memory was not freed\"
define i32 @main(i32 %count, ptr %arguments) nounwind {
  store ptr %arguments, ptr @amy.arguments
  %before = call i64 @__sanitizer_get_current_allocated_bytes()
  %status = call i32 @amy.main()
  call void @amy.finish()
  %after = call i64 @__sanitizer_get_current_allocated_bytes()
  %leaks = icmp ne i64 %before, %after
  br i1 %leaks, label %leak, label %clean
leak:
  call void PANIC(ptr @amy.leak, i64 25)
  unreachable
clean:
  ret i32 %status
}
";

/// LLVM IR, and the libraries that the functions it calls are in.
pub struct Generated {
    pub ir: String,
    /// By name, such as "z" for libz.
    pub libraries: Vec<String>,
    /// Those of them that are frameworks which the first call can load. See `clang::late`.
    pub late: Vec<String>,
    /// For a program in memory, the calls that a failure can come from.
    pub places: Vec<u8>,
}

/// Something whose runs are counted.
pub struct Counter {
    pub kind: &'static str,
    /// The function it is in.
    pub function: String,
    /// Where it is written. Nobody wrote what the compiler adds.
    pub place: Option<Span>,
}

/// A program that `amy profile` can observe, and its counters in the order of their numbers in `@amy.counts`.
pub struct Observed {
    pub generated: Generated,
    pub counters: Vec<Counter>,
    pub functions: usize,
    /// Why the compiler copies the texts at these places.
    pub copied: Vec<(Span, Why)>,
}

pub fn generate(program: &Program, sources: &Sources, mode: Mode) -> Generated {
    observed(program, sources, mode).generated
}

/// The same for a library, which runs nothing by itself.
pub fn generate_library(program: &Program, sources: &Sources, mode: Mode) -> Generated {
    module(program, sources, mode, Kind::Library, &mut |_| true).expect("nobody stops it").generated
}

/// Like `generate`, for the modes that `amy profile` has.
pub fn observed(program: &Program, sources: &Sources, mode: Mode) -> Observed {
    module(program, sources, mode, Kind::Program, &mut |_| true).expect("nobody stops it")
}

/// The same for `amy_native`, which has some functions of its own instead of what only LLVM knows. `read` gets the IR in parts, each
/// with whole functions, so that nobody ever has all of it in memory, and says whether it can go on. If not, there is no result,
/// and neither if a library is needed that `is_known` does not know. Otherwise the result has no IR.
pub fn generate_for_memory(program: &Program, sources: &Sources, mode: Mode, is_known: impl Fn(&str) -> bool, mut read: impl FnMut(&str) -> bool) -> Option<Generated> {
    const PART: usize = 32 << 10;
    let knows = |libraries: &[Library]| libraries.iter().all(|library| is_known(library.name.text()));
    // Until it is clear whether the program needs one of the others, reading it could be for nothing.
    let sure = program.libraries.iter().all(|libraries| knows(libraries));
    let mut asked = 0;
    let mut pass_on = |g: &mut Gen| {
        if !sure {
            let more = std::mem::replace(&mut asked, g.asked.len()) < g.asked.len();
            return !more || knows(&g.needed());
        }
        if g.module.len() < PART {
            return true;
        }
        let goes_on = read(&g.module);
        g.module.clear();
        goes_on
    };
    let mut generated = module(program, sources, mode, Kind::InMemory, &mut pass_on)?.generated;
    read(&std::mem::take(&mut generated.ir)).then_some(generated)
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Program,
    Library,
    /// A program that `amy_native` puts together.
    InMemory,
}

/// `pass_on` may take what there is of the module after each function, and says whether to go on.
fn module(program: &Program, sources: &Sources, mode: Mode, kind: Kind, pass_on: &mut dyn FnMut(&mut Gen) -> bool) -> Option<Observed> {
    let in_memory = kind == Kind::InMemory;
    let layouts = layouts(&program.types, &program.shapes, program.target);
    let sharing = sharing(&program.types, &program.shapes);
    let (stops, calls, ordinary, circles, sleeps) = stops(program, sources, mode);
    let attributes = match mode {
        // LLVM would call `strlen` for the loop in the function that stands for it.
        _ if program.target.web() => "nounwind \"no-builtin-strlen\"",
        Mode::Fast | Mode::Quick => "nounwind",
        Mode::Sanitized => "nounwind sanitize_address",
        Mode::Races => "nounwind sanitize_thread",
        // Who called whom is read from the chain of frames.
        Mode::Profiled | Mode::Traced | Mode::Sized | Mode::Counted => "nounwind \"frame-pointer\"=\"non-leaf\"",
    };
    let own = ["amy_argument", "amy_output", "amy_secrets", "amy_highHalf", "amy_places", "amy_onX86", "amy_neverWait", "amy_shelves", "amy_setShelves", "amy_shares", "amy_depot", "amy_hasGrown", "amy_hasPages", "amy_giveBack", "amy_cleanUp", "amy_pause", "amy_arrive", "amy_watch", "amy_forget", POWERS, ESCAPED];
    let optional = OPTIONAL.iter().filter(|(name, _)| !(in_memory && IN_MEMORY.contains(name)));
    let special = SPECIAL_NAMES.iter().filter(|_| !in_memory);
    let change = ["amy_change"].iter().filter(|_| !in_memory);
    let web = program.target.web();
    // `amy_native` and quick builds would take longer, and a page has other tasks.
    let tasks = if in_memory || web || mode == Mode::Quick { Tasks::default() } else { Tasks::of(program, sources, &calls, &kept(program)) };
    let mut g = Gen {
        p: program,
        mode,
        attributes,
        stops,
        calls,
        ordinary,
        circles,
        sleeps,
        hands_over: hands_over(program),
        tasks,
        steps: Map::default(),
        starts: Vec::new(),
        places: Places::default(),
        layouts,
        sharing,
        sources,
        module: if web { HELPERS.replace("x ptr]", "x i64]") } else { [HELPERS, HIGH_HALF].concat() },
        strings: 0,
        declared: own.iter().chain(optional.clone().map(|(name, _)| name)).chain(special).chain(change).copied().chain(web::names().filter(|_| web)).map(|name| name.to_string()).collect(),
        asked: Set::default(),
        called: Set::default(),
        late: can_wait(program, mode, kind),
        stored: Map::default(),
        known: Set::default(),
        wanted: Vec::new(),
        loops: 0,
        debug: mode.is_observed().then(|| Debug::new(sources)),
        counters: Vec::new(),
        code: Code::default(),
    };
    if !in_memory {
        g.module.reserve(program.functions.len() * 4096);
        let masks = [SPECIAL, if program.target.arm { MASK_ON_ARM } else { MASK_ON_X86 }].concat();
        g.module.push_str(&if web { web::masks(&masks) } else { masks });
    }
    g.declare("write", "i64 @write(i32, ptr, i64)");
    g.declare("_exit", "void @_exit(i32) noreturn");
    if web {
        let instead: Vec<_> = program.instead.iter().map(|(name, id)| (*name, g.symbol(*id))).collect();
        g.module.push_str(&web::library(&instead, has_threads(program)));
        program.instead.iter().for_each(|(_, id)| g.want(Wanted::Function(*id)));
    }
    g.system();
    let shares = g.pages(kind);
    for external in &program.externs {
        g.external(external);
    }
    if mode == Mode::Sanitized {
        g.want(Wanted::Function(program.panic));
    }
    // What tells the files apart, if there are several.
    let names = if let [_] = program.mains[..] { vec![String::new()] } else { (0..program.mains.len()).map(|n| format!(".{n}")).collect() };
    for (main, name) in program.mains.iter().zip(&names) {
        g.function(None, main, &format!("@amy.main{name}"));
        if !pass_on(&mut g) {
            return None;
        }
    }
    // Nothing in memory can find them by their names.
    for (name, id) in program.for_c.iter().filter(|_| !in_memory) {
        g.declared.insert(name.to_string());
        g.function_for_c(*id, name.text(), "");
    }
    let finish = g.symbol(program.finish);
    g.want(Wanted::Function(program.finish));
    // `debug.rs` goes through it line by line.
    let [start, end] = if mode.is_observed() { ["\n  ", "\n"] } else { [" "; 2] };
    g.module.push_str(&format!("define internal void @amy.finish() alwaysinline nounwind {{{start}call void {finish}(){start}ret void{end}}}\n"));
    // Only what the program can reach. Generating one function can ask for more.
    let (mut prepare, mut watches) = (None, false);
    loop {
        while let Some(id) = g.wanted.pop() {
            let name = |_: &()| match id {
                Wanted::Function(id) => format!("{}.{id}", program.names[id]),
                Wanted::Drop(ty) => format!("drop.{}", ty.0),
                Wanted::DropBox(ty) => format!("dropBox.{}", ty.0),
                Wanted::ForC(id) => format!("forC.{id}"),
                Wanted::Kept(id) => format!("kept.{id}"),
                Wanted::Any(ty) => format!("any.{}", ty.0),
                Wanted::Table(id) => format!("table.{id}"),
                Wanted::Flat(id) | Wanted::Task(id) => format!("{} without a stack.{id}", program.names[id]),
            };
            timed("generate a function", name, || match id {
                Wanted::Function(id) => g.function(Some(id), &program.functions[id], &g.symbol(id)),
                Wanted::Drop(ty) => g.drop_function(ty, false),
                Wanted::DropBox(ty) => g.drop_function(ty, true),
                Wanted::ForC(id) => g.function_for_c(id, &format!("forC.{id}"), " internal"),
                Wanted::Kept(id) => g.kept_function(id),
                Wanted::Any(_) => unreachable!("only `stops` asks for it"),
                Wanted::Table(id) => g.table(id),
                Wanted::Flat(id) => g.function(Some(id), &program.functions[id], &g.flat_symbol(id)),
                Wanted::Task(id) => g.task(id),
            });
            if !pass_on(&mut g) {
                return None;
            }
        }
        // Without functions that call themselves, a stack only gets full if it is small. Sanitizers say it themselves, and
        // what signals do is up to the program that uses a library.
        if !watches && !web && !mode.checks() && kind != Kind::Library && (!g.circles.is_empty() || g.called.contains("amy_change")) {
            g.want(Wanted::Function(program.watch));
            watches = true;
            continue;
        }
        // A thread that C started could be the first to use the library for threads, which is not made for that.
        let Some(id) = program.prepare.filter(|_| prepare.is_none() && g.called.contains("amy_runtime")) else { break };
        g.want(Wanted::Function(id));
        prepare = Some(id);
    }
    g.finish_tasks();
    if g.called.contains(POWERS) && !web {
        g.powers();
    }
    if g.called.contains(ESCAPED) {
        g.module.push_str(&escapes::table());
    }
    if !in_memory && g.called.contains("amy_widen") {
        g.module.push_str(&escapes::widen(program.target.arm));
    }
    let mut places = Vec::new();
    if g.called.contains("amy_places") {
        if in_memory {
            places = g.places.pack(sources);
            g.module.push_str(PLACES_LATER);
        } else {
            g.texts();
        }
    }
    g.for_threads(in_memory);
    if g.called.contains("amy_cleanUp") {
        g.module.push_str(if g.called.contains("amy_cleanups") { CLEAN_UP } else { NO_CLEAN_UP });
    }
    // What a terminal is asked for its size with.
    let request = if program.target.linux() { "21523" } else { "1074295912" };
    let futex = if program.target.arm { "98" } else { "202" };
    if program.target.mac() && (g.called.contains("amy_canSleep") || g.called.contains("amy_howToSleep")) {
        g.module.push_str("@amy.howToSleep = internal global [2 x ptr] zeroinitializer\n");
    }
    for (name, definition) in optional.filter(|(name, _)| !(web && web::names().any(|own| own == *name))) {
        if g.called.contains(name) {
            match *name {
                "amy_window" => g.declare("ioctl", "i32 @ioctl(i32, i64, ...)"),
                "amy_setMine" => g.declare("pthread_setspecific", "i32 @pthread_setspecific(i64, ptr)"),
                "amy_sleepWhile" | "amy_wake" if program.target.linux() => g.declare("syscall", "i64 @syscall(i64, ...)"),
                "amy_wake" => g.declare("__error", "ptr @__error()"),
                _ => {}
            }
            let definition = if mode.checks() && *definition == PUBLISH { PUBLISH_CHECKED } else { definition };
            // A library that is loaded later has no such place.
            let own = (program.target.linux() || web) && kind == Kind::Program;
            // `amy test` translates programs without `clang`, and knows no assembly.
            let direct = program.target.mac() && program.target.arm && mode != Mode::Quick && !mode.checks();
            let light = g.called.contains("amy_light") && g.called.contains("amy_sleepLightly");
            let definition = match *name {
                "amy_relax" if program.target.arm => RELAX_ON_ARM,
                "amy_canSleep" if program.target.mac() => CAN_SLEEP_ON_MAC,
                "amy_sleepWhile" if program.target.mac() => SLEEP_WHILE_ON_MAC,
                "amy_wake" if program.target.mac() => WAKE_ON_MAC,
                "amy_mine" if own => OWN_MINE,
                "amy_mine" if direct => DIRECT_MINE,
                "amy_setMine" if own => OWN_SET_MINE,
                "amy_sleepLightly" if light => SLEEP_LIGHTLY,
                "amy_stay" if light => STAY,
                _ => definition,
            };
            // LLVM may use the address of such a variable again after a call. A light task can be on another thread by then.
            let moves = !direct && g.called.contains("amy_change") && ["amy_mine", "amy_setMine"].contains(name);
            let definition = if moves { definition.replace("alwaysinline", "noinline") } else { definition.to_string() };
            let checks = if mode.checks() { "1" } else { "0" };
            let mac = program.target.mac().to_string();
            let definition = definition.replace("ATTRIBUTES", attributes).replace("REQUEST", request).replace("CHECKS", checks).replace("MAC", &mac);
            g.module.push_str(&definition.replace("FUTEX", futex));
        }
    }
    let main = match kind {
        Kind::Library => LIBRARY,
        _ if mode == Mode::Sanitized => SANITIZED_MAIN,
        _ => MAIN,
    };
    let main = main.replace("PANIC", &g.symbol(program.panic));
    // Of the same kind as the function that becomes a part of it, or the sanitizer would not check that.
    let main = main.replace(") nounwind {", &format!(") {}{} {{", g.attributes, if web { "" } else { FRAME }));
    let stop = if g.called.contains("amy_runtime") { STOP_THREADS } else { "" };
    let mut main = main.replacen("  call void @amy.finish()\n", &format!("{stop}  call void @amy.finish()\n"), 1);
    let watch = if watches { format!("  call void {}()\n", g.symbol(program.watch)) } else { String::new() };
    let prepare = prepare.map(|id| format!("  call ptr {}()\n", g.symbol(id))).unwrap_or_default();
    if program.target.mac() && mode == Mode::Sanitized && g.called.contains("qsort") {
        // The one of AddressSanitizer keeps 16 bytes from its first call on, which would look like a leak.
        g.declare("qsort", "void @qsort(ptr, i64, i64, ptr)");
        main = main.replacen("  %before =", "  call void @qsort(ptr null, i64 0, i64 1, ptr null)\n  %before =", 1);
    }
    if g.called.contains("amy_leavesMemory") {
        let differs = "  %leaks = icmp ne i64 %before, %after\n";
        let unknown = "  %leaves = load i64, ptr @amy.leaves\n  %differs = icmp ne i64 %before, %after\n  %knows = icmp eq i64 %leaves, 0\n  %leaks = and i1 %differs, %knows\n";
        main = main.replacen(differs, unknown, 1);
    }
    let before = if kind == Kind::Library { "  ret void" } else { "  %status = " };
    let key = if shares && !web { KEY_FOR_SHELVES } else { "" };
    let mut main = main.replacen(before, &format!("{key}{watch}{prepare}{before}"), 1);
    if mode.is_observed() {
        // `profile/runtime.c` has these. Every page of the counters is replaced by one of the file that keeps them.
        const PAGE: usize = 16 << 10;
        let counts = (g.counters.len() * 8).next_multiple_of(PAGE);
        writeln!(g.module, "@amy.counts = internal global [{counts} x i8] zeroinitializer, align {PAGE}\ndeclare void @amy_profile_begin(ptr, ptr, i64)\ndeclare void @amy_profile_end()").unwrap();
        let begin = format!("  call void @amy_profile_begin(ptr @main, ptr @amy.counts, i64 {counts})\n  store ptr %arguments");
        main = main.replacen("  store ptr %arguments", &begin, 1).replacen("  ret i32 %status", "  call void @amy_profile_end()\n  ret i32 %status", 1);
    }
    if kind == Kind::Library {
        g.module.push_str(&main);
    }
    for name in names {
        g.module.push_str(&main.replace("NUMBER", &name));
    }
    g.module.push_str(TAGS);
    for id in FIRST_LOOP..FIRST_LOOP + g.loops {
        writeln!(g.module, "!{id} = distinct !{{!{id}, !6}}").unwrap();
    }
    let (libraries, late) = g.libraries();
    let ir = g.debug.take().map(|debug| debug.finish(&g.module)).unwrap_or(g.module);
    Some(Observed { generated: Generated { ir, libraries, late, places }, counters: g.counters, functions: g.known.len(), copied: program.copied.clone() })
}

struct Gen<'a> {
    p: &'a Program,
    mode: Mode,
    /// Attributes of every generated function.
    attributes: &'static str,
    /// Functions that can give another thread something they were passed. Empty if the program has no other threads.
    hands_over: Set<usize>,
    /// Functions in or below which the program can fail or fill the stack, and what each function calls.
    stops: Set<Wanted>,
    calls: Calls,
    /// Those that do more than report a failure.
    ordinary: Set<Wanted>,
    /// See `circles`.
    circles: Circles,
    /// Those that lead to `sleep` of `"clock"`.
    sleeps: Set<Wanted>,
    /// See `tasks.rs`.
    tasks: Tasks,
    /// The functions that can wait, and what the light tasks without a stack begin with.
    steps: Map<usize, Steps>,
    starts: Vec<usize>,
    places: Places,
    layouts: Map<Ty, Layout>,
    /// Types whose values can be where one of another type was.
    sharing: Set<Ty>,
    sources: &'a Sources,
    module: String,
    strings: u32,
    /// The names of the types that values in tables have.
    stored: Map<String, String>,
    declared: Set<String>,
    /// The files whose `extern` functions are called, and the names of these functions.
    asked: Set<usize>,
    called: Set<&'static str>,
    /// See `can_wait`.
    late: &'static [&'static str],
    /// Functions called so far, and those among them still to be generated.
    known: Set<Wanted>,
    wanted: Vec<Wanted>,
    /// How many loops have a hint for LLVM.
    loops: usize,
    /// Says where code comes from, for `amy profile`.
    debug: Option<Debug<'a>>,
    counters: Vec<Counter>,
    code: Code,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Wanted {
    /// Index into `Program::functions`.
    Function(usize),
    /// The function dropping values of a type.
    Drop(Ty),
    /// The same for a value in a box, which it frees as well.
    DropBox(Ty),
    /// What C calls to call a function.
    ForC(usize),
    /// What a kept function needs besides its code: see `kept_function`.
    Kept(usize),
    /// Whichever kept function of this type a call reaches.
    Any(Ty),
    /// Index into `Program::tables`.
    Table(usize),
    /// A function once more, for tasks without a stack: see `tasks.rs`.
    Flat(usize),
    /// What runs such a task, whose own function this is.
    Task(usize),
}

/// What a function returns.
#[derive(Clone, Copy, Default, PartialEq)]
enum Exit {
    #[default]
    Value,
    /// Its value, if it has one that fits in registers, and then the address of an error, or null.
    Error,
    /// The status of the program. An error is reported right here.
    Status,
}

/// The function being generated.
#[derive(Default)]
struct Code {
    /// `None` for the top level.
    id: Option<usize>,
    params: Vec<L>,
    /// The calls after which it has nothing left to do.
    last: Set<*const E>,
    /// Whether `unsafe` code can give away where one of its variables is.
    takes_address: bool,
    /// Whether it uses an array of a fixed length as any other array.
    views: bool,
    exit: Exit,
    /// Its LLVM return type.
    returned: String,
    /// Kept apart from the body because LLVM only promotes slots allocated on entry.
    slots: String,
    /// How many bytes those take that hold more than one number.
    frame: u64,
    body: String,
    names: u32,
    /// The label instructions are currently being added under.
    block: String,
    /// Targets of `break` and `continue` for each enclosing loop.
    loops: Vec<(String, String)>,
    /// How many calls were outside of loops so far, if this is the top level.
    single: usize,
    /// Where an error goes, for each enclosing `catch`.
    handlers: Vec<String>,
    /// While the bounds of a whole loop are checked: where to go instead of ending the program.
    slow: Option<String>,
    /// While a loop runs in blocks: where the end of this block is stored, and its counters of one byte.
    stop: Option<String>,
    small: Vec<(Path, String)>,
    /// Arrays in a loop where the index is known to be in bounds.
    inside: Vec<*const E>,
    /// The variable that the statement right before made, if that is 0.
    zero: Option<L>,
    /// The arguments of calls to `push` that need not look for room.
    roomy: Vec<*const E>,
    /// Texts of which the function reads single bytes.
    scanned: Vec<Path>,
    /// Whether LLVM gets to know that lengths are not negative, see `LENGTH`.
    tells_lengths: bool,
    /// The addresses of each `bool` that is an item of an array, which is read and written as a byte.
    bytes: Set<String>,
    /// The addresses of local variables that are not in a slot of their own.
    homes: Map<usize, String>,
    /// Addresses of boxes that were just taken, and of places in them.
    boxes: Set<String>,
    /// Whether this is for tasks without a stack.
    flat: bool,
    /// What every instruction ends with, which says where it comes from. Empty unless someone asked for that.
    at: String,
    /// What to show of the function, if someone observes it.
    name: String,
}

/// An argument of a call. A view is passed as an address and a length.
enum Passed {
    Whole(String),
    Halves(String, String),
}

/// The size of a part of a table, its LLVM type and its value.
type Part = (u64, (String, String));

/// Nothing but zeros.
fn gap(size: u64) -> Part {
    (size, (format!("[{size} x i8]"), "zeroinitializer".into()))
}

/// Changing a number, in an array or in a struct, changes neither the address nor the length of any array.
/// LLVM cannot see that by itself and would read both again after every change. Memory accesses without one
/// of these tags may still touch anything.
const HEADER: &str = ", !tbaa !3";
const NUMBER: &str = ", !tbaa !4";
/// Has a function link its frame to that of its caller, if it calls anything.
const FRAME: &str = " \"frame-pointer\"=\"non-leaf\"";
/// Has a function touch every page of its frame in turn, so that one without room for it ends there, and not somewhere
/// beyond the page that guards the stack. Only arrays of a fixed length make a frame that large.
const PROBES: &str = " \"probe-stack\"=\"inline-asm\"";
const PAGE: u64 = 4096;
/// The first way of a branch is hardly ever taken.
const UNLIKELY: &str = ", !prof !5";
/// It nearly always is.
const LIKELY: &str = ", !prof !7";
/// The byte is 0 or 1.
const BOOLEAN: &str = ", !range !8";
/// A length is never negative: nothing makes an array larger than its memory, and `__view` and `__text` ask for the same.
/// Once LLVM knows that, it can tell in which round a loop finds `i * 4 + 1` out of bounds, and do many items at once until
/// then. Without it, the index might wrap around first.
///
/// Not for the array inside of a text: a short text has letters there. And only in functions with an index like `i * 4`, since
/// others gain nothing, and finding primes took 5 % longer. But not where one `looks_back`.
const LENGTH: &str = ", !range !9";
/// The same for a parameter.
const GIVEN_LENGTH: &str = " range(i64 0, -9223372036854775808)";
const TAGS: &str = r#"
!0 = !{!"memory"}
!1 = !{!"address or length of an array", !0}
!2 = !{!"number", !0}
!3 = !{!1, !1, i64 0}
!4 = !{!2, !2, i64 0}
!5 = !{!"branch_weights", i32 1, i32 2000}
!6 = !{!"llvm.loop.interleave.count", i32 1}
!7 = !{!"branch_weights", i32 2000, i32 1}
!8 = !{i8 0, i8 2}
!9 = !{i64 0, i64 -9223372036854775808}
"#;
/// The number after the last one in `TAGS`.
const FIRST_LOOP: usize = 10;

/// How many calls of the top level LLVM may build into it. See `stays_apart`.
const BUILT_IN: usize = 64;

/// Before what a kept function took with it, there are the addresses of what to call and of what drops it.
const TAKEN: u64 = 16;

type Kept = Map<Ty, Vec<(usize, Ty)>>;

/// The kept functions of each type, with the type of what each took with it.
fn kept(program: &Program) -> Kept {
    fn visit(e: &E, found: &mut Map<Ty, Vec<(usize, Ty)>>) {
        if let K::Keep(id, closure) = &e.k {
            found.entry(e.ty).or_default().push((*id, closure.ty));
        }
        e.each(&mut |child| visit(child, found));
    }
    let mut found = Map::default();
    program.functions.iter().chain(&program.mains).for_each(|f| visit(&f.code, &mut found));
    found
}

/// The type that a borrow is of.
fn borrowed(program: &Program, t: Ty) -> Ty {
    let T::Ref(inner) = *program.types.kind(t) else { unreachable!("a kept function is borrowed for a call") };
    inner
}

/// Functions, each with those that it calls or that call it.
type Calls = Map<Wanted, Vec<Wanted>>;
/// See `circles`.
type Circles = Map<Wanted, usize>;

/// Where the program can fail: the functions that look at who called them, those that check an index or a divisor, and
/// everything that calls one of them. Only calls of these tell where they are, so the others stay as they were. Running
/// out of memory is not a reason: nearly everything can. Also returns what each function calls, and which functions do
/// more than report a failure. A report does not say where in itself it was. Then come the `circles`: their calls say
/// where they are as well, in case the stack gets full, but those that lead to them do not. The last are those that lead to
/// `sleep` of `"clock"`.
fn stops(program: &Program, sources: &Sources, mode: Mode) -> (Set<Wanted>, Calls, Set<Wanted>, Circles, Set<Wanted>) {
    fn visit(e: &E, look: &mut impl FnMut(&E)) {
        look(e);
        e.each(&mut |child| visit(child, look));
    }
    let (mut stops, mut calls, mut sleeps) = (Set::default(), Map::default(), Set::default());
    for (id, f) in program.functions.iter().enumerate() {
        let id = Wanted::Function(id);
        let mut called = Vec::new();
        visit(&f.code, &mut |e| {
            let fails = match &e.k {
                K::Call(Callee::Extern(id), _) => program.externs[*id].name.text() == "amy_frame",
                K::Index(array, _) => program.types.is_slice(array.ty),
                K::Bin(BinOp::Div | BinOp::Rem, a, b) | K::OpAssign(BinOp::Div | BinOp::Rem, a, b) => {
                    let never_zero = matches!(b.k, K::Int(n) if n != 0) || matches!(b.k, K::Intrinsic(Intrinsic::Size, ..));
                    !program.types.is_float(a.ty) && !never_zero
                }
                K::Member(..) => mode == Mode::Sanitized,
                _ => false,
            };
            if fails {
                stops.insert(id);
            }
            match &e.k {
                // Whoever gets the address of a function calls it at some time.
                K::Call(Callee::Fn(id), _) | K::Code(id, _) | K::ForC(id, _) => called.push(Wanted::Function(*id)),
                K::Call(Callee::Kept, args) => called.push(Wanted::Any(borrowed(program, args[0].ty))),
                K::Drop(place) | K::Replace(place, _) => called.push(Wanted::Drop(place.ty)),
                K::Call(Callee::Extern(function), _) if program.externs[*function].name.text() == "amy_sleepLightly" => _ = sleeps.insert(id),
                _ => {}
            }
            // With a budget, an allocation has to say where it is, as a failure does.
            match (&e.k, program.spend) {
                (K::Call(Callee::Extern(id), _), Some(spend)) if spending(program.externs[*id].name.text()).is_some() => called.push(Wanted::Function(spend)),
                (K::Keep(..) | K::Choice(..), Some(_)) => called.push(Wanted::Function(program.take_box)),
                _ => {}
            }
        });
        calls.insert(id, called);
    }
    let kept = kept(program);
    let functions = (0..program.types.len()).map(|t| Ty(t as u32)).filter(|t| matches!(program.types.kind(*t), T::Function(..)));
    for ty in functions {
        let these = kept.get(&ty).map_or(&[][..], |these| these);
        calls.insert(Wanted::Any(ty), these.iter().map(|(id, _)| Wanted::Function(*id)).collect());
        calls.insert(Wanted::Drop(ty), these.iter().filter(|(_, taken)| program.shapes.needs_drop(*taken)).map(|(_, taken)| Wanted::Drop(*taken)).collect());
    }
    for (ty, fields) in &program.shapes.fields {
        let parts = fields.iter().filter(|(_, field)| program.shapes.needs_drop(*field)).map(|(_, field)| Wanted::Drop(*field));
        calls.insert(Wanted::Drop(*ty), parts.chain(program.shapes.drops.get(ty).map(|id| Wanted::Function(*id))).collect());
    }
    let mut callers = Calls::default();
    for (caller, called) in &calls {
        for one in called {
            callers.entry(*one).or_default().push(*caller);
        }
    }
    for found in [&mut stops, &mut sleeps] {
        let mut next: Vec<Wanted> = found.iter().copied().collect();
        while let Some(id) = next.pop() {
            next.extend(callers.get(&id).into_iter().flatten().filter(|caller| found.insert(**caller)));
        }
    }
    // C starts with some, and what drops a value is not in the code yet.
    let mut next: Vec<Wanted> = program.shapes.drops.values().chain(called_by_c(program)).map(|id| Wanted::Function(*id)).collect();
    for main in &program.mains {
        visit(&main.code, &mut |e| {
            match &e.k {
                K::Call(Callee::Fn(id), _) | K::Code(id, _) | K::ForC(id, _) => next.push(Wanted::Function(*id)),
                K::Call(Callee::Kept, args) => next.push(Wanted::Any(borrowed(program, args[0].ty))),
                K::Drop(place) | K::Replace(place, _) => next.push(Wanted::Drop(place.ty)),
                _ => {}
            }
        });
    }
    let mut ordinary: Set<Wanted> = next.iter().copied().collect();
    while let Some(id) = next.pop() {
        if ![program.panic, program.outside, program.report].map(Wanted::Function).contains(&id) {
            next.extend(calls[&id].iter().filter(|called| ordinary.insert(**called)));
        }
    }
    let circles = circles(program, sources, &ordinary, &calls, &callers);
    // Who frees a long list did not write that call, so it says where it is, whatever the list is in.
    let frees = |id: &Wanted| match id {
        Wanted::Function(id) => program.shapes.drops.values().any(|drop| drop == id),
        id => matches!(id, Wanted::Drop(_)),
    };
    let mut next: Vec<Wanted> = circles.keys().copied().collect();
    while let Some(id) = next.pop() {
        if stops.insert(id) && frees(&id) {
            next.extend(callers.get(&id).into_iter().flatten().filter(|caller| frees(caller)));
        }
    }
    (stops, calls, ordinary, circles, sleeps)
}

/// The functions that can call themselves, also by way of others, each with a number for all that call each other. Those
/// of the standard library that only call each other so often as a number has digits or a list has threads are left out.
/// This goes through the calls twice, the second time backwards, as Kosaraju's algorithm does.
fn circles(program: &Program, sources: &Sources, ordinary: &Set<Wanted>, calls: &Calls, callers: &Calls) -> Circles {
    let ends = [program.panic, program.outside, program.report].map(Wanted::Function);
    let mut left: Set<Wanted> = ordinary.iter().copied().filter(|id| !ends.contains(id)).collect();
    let (mut seen, mut done) = (Set::default(), Vec::new());
    for start in &left {
        let mut path = if seen.insert(*start) { vec![(*start, calls[start].iter())] } else { Vec::new() };
        while let Some((id, next)) = path.last_mut() {
            if let Some(called) = next.next() {
                if left.contains(called) && seen.insert(*called) {
                    path.push((*called, calls[called].iter()));
                }
            } else {
                done.push(*id);
                path.pop();
            }
        }
    }
    let bounded = |id: &Wanted| {
        let Wanted::Function(id) = id else { return !matches!(id, Wanted::Drop(_)) };
        let span = program.functions[*id].code.span;
        sources.is_standard(span) && ["std/core.amy", "std/threads/"].iter().any(|path| sources.position(span).path.starts_with(path))
    };
    let mut circles = Map::default();
    for (number, start) in done.iter().rev().enumerate() {
        if !left.remove(start) {
            continue;
        }
        let (mut circle, mut at) = (vec![*start], 0);
        while at < circle.len() {
            circle.extend(callers.get(&circle[at]).into_iter().flatten().filter(|caller| left.remove(caller)));
            at += 1;
        }
        if (circle.len() > 1 || calls[start].contains(start)) && !circle.iter().all(bounded) {
            circles.extend(circle.into_iter().map(|id| (id, number)));
        }
    }
    circles
}

/// The functions that C can call by their names, at any time.
fn called_by_c(program: &Program) -> impl Iterator<Item = &usize> {
    program.for_c.iter().map(|(_, id)| id)
}

/// Whether code of the program can run on several threads. Elsewhere, C could call a function that it was given on one of its own. A page
/// calls all of them on the same, so there it is only the library that starts any.
fn has_threads(program: &Program) -> bool {
    if program.target.web() { program.externs.iter().any(|function| function.name.text() == "pthread_create") } else { program.starts_threads }
}

/// The functions that lead to one whose address is taken, which is how the standard library starts work on other
/// threads. LLVM counts an address that another thread gets to see as kept, even if that thread is done before the
/// function returns. Empty if nothing the program can reach does so.
fn hands_over(program: &Program) -> Set<usize> {
    if !program.starts_threads {
        return Set::default();
    }
    fn visit(e: &E, takes: &mut bool, calls: &mut Vec<usize>, kept: &dyn Fn(Ty) -> Vec<usize>) {
        match &e.k {
            K::Code(_, true) | K::ForC(..) => *takes = true,
            // `amy test` hands the body of a test to `run` in this way, which calls it.
            K::Call(Callee::Fn(id), _) | K::Code(id, false) => calls.push(*id),
            K::Call(Callee::Kept, args) => calls.extend(kept(args[0].ty)),
            // This only runs if there are threads, so it is no reason to have them.
            K::If(cond, _, other) if matches!(cond.k, K::Intrinsic(Intrinsic::Threaded, ..)) => return visit(other, takes, calls, kept),
            _ => {}
        }
        e.each(&mut |child| visit(child, takes, calls, kept));
    }
    let kept = kept(program);
    let any = |t| kept.get(&borrowed(program, t)).into_iter().flatten().map(|(id, _)| *id).collect();
    let look = |f: &Function| {
        let (mut takes, mut calls) = (false, Vec::new());
        visit(&f.code, &mut takes, &mut calls, &any);
        (takes, calls)
    };
    let mains = program.mains.iter().flat_map(|main| look(main).1);
    let functions: Vec<_> = program.functions.iter().map(look).collect();
    // What drops a value is not in the code yet, so all of it counts.
    let mut reached: Vec<usize> = mains.chain(program.shapes.drops.values().chain(called_by_c(program)).copied()).collect();
    let mut known: Set<usize> = reached.iter().copied().collect();
    while let Some(id) = reached.pop() {
        reached.extend(functions[id].1.iter().filter(|called| known.insert(**called)));
    }
    let mut found: Set<usize> = known.iter().copied().filter(|id| functions[*id].0).collect();
    loop {
        let more: Vec<_> = known.iter().copied().filter(|id| !found.contains(id) && functions[*id].1.iter().any(|f| found.contains(f))).collect();
        if more.is_empty() {
            return found;
        }
        found.extend(more);
    }
}

/// Whether `is` holds for a part of the code.
fn has(e: &E, is: &dyn Fn(&E) -> bool) -> bool {
    let mut found = is(e);
    e.each(&mut |child| found = found || has(child, is));
    found
}

/// Finds the calls after which a function has nothing left to do. With `last`, that is so after `e`.
fn last_calls(e: &E, last: bool, found: &mut Set<*const E>) {
    match &e.k {
        K::Call(..) if last => {
            found.insert(e);
        }
        K::Return(Some(value)) => last_calls(value, true, found),
        K::Let(_, Some(value)) => last_calls(value, last, found),
        K::Check(call, ..) => last_calls(call, last, found),
        K::If(_, then, other) => {
            last_calls(then, last, found);
            last_calls(other, last, found);
        }
        K::Seq(code, value) => {
            code.iter().for_each(|e| last_calls(e, false, found));
            last_calls(value, last, found);
        }
        K::Block(code) => {
            for (i, e) in code.iter().enumerate() {
                let last = match code.get(i + 1) {
                    Some(E { k: K::Return(None), .. }) => true,
                    Some(E { k: K::Return(Some(value)), .. }) => matches!((&e.k, &value.k), (K::Let(l, _), K::Local(returned)) if l == returned),
                    Some(_) => false,
                    None => last,
                };
                last_calls(e, last, found);
            }
        }
        _ => e.each(&mut |child| last_calls(child, false, found)),
    }
}

/// The variable that every `return` of a function returns, if there is one.
fn returned_local(code: &E) -> Option<L> {
    fn visit(e: &E, returned: &mut Set<Option<L>>) {
        if let K::Return(Some(value)) = &e.k {
            returned.insert(if let K::Local(l) = value.k { Some(l) } else { None });
        }
        e.each(&mut |child| visit(child, returned));
    }
    let mut returned = Set::default();
    visit(code, &mut returned);
    if returned.len() == 1 { returned.into_iter().next()? } else { None }
}

/// Whether the body of a loop uses arrays inside of arrays. Not if it contains a loop itself: that one matters
/// more, and generating both twice would double the code at every level.
fn looks_up_rows(body: &E) -> bool {
    fn in_array(place: &E) -> bool {
        match &place.k {
            K::Index(..) => true,
            K::Field(base, _) | K::Member(base, _) | K::Deref(base) | K::Borrow(base, _) => in_array(base),
            _ => false,
        }
    }
    fn visit(e: &E, found: &mut bool) -> bool {
        *found |= matches!(&e.k, K::Index(array, _) if in_array(array));
        let mut innermost = !matches!(e.k, K::Loop { .. });
        e.each(&mut |child| innermost &= visit(child, found));
        innermost
    }
    let mut found = false;
    visit(body, &mut found) && found
}

/// A variable, or a field in one: the variable, then the fields from the outside in.
type Path = (L, Vec<usize>);

/// The variable or field of a text, or of the bytes of one. What a borrow stands for counts as the borrow.
fn text_path(e: &E) -> Option<Path> {
    match &e.k {
        K::Deref(borrow) => text_path(borrow),
        K::Field(text, 0) if text.ty == STR => text_path(text),
        K::Field(base, field) => {
            let (l, mut fields) = text_path(base)?;
            fields.push(*field);
            Some((l, fields))
        }
        _ => path(e),
    }
}

fn path(place: &E) -> Option<Path> {
    match &place.k {
        K::Local(l) => Some((*l, Vec::new())),
        K::Field(base, field) => {
            let (l, mut fields) = path(base)?;
            fields.push(*field);
            Some((l, fields))
        }
        _ => None,
    }
}

/// How many rounds a loop runs before counters of one byte are added up. They would hold more, but LLVM likes
/// to handle 64 bytes at a time, and what is left over takes longer.
const BLOCK: i64 = 192;

/// For how many new items of an array a loop gets the memory at once.
const MOST_ROOM: i64 = 1 << 26;

/// An innermost loop that counts up to a limit in steps of one, where the limit is the same in each round.
struct Counted<'a> {
    types: &'a Types,
    counter: L,
    limit: &'a E,
    body: &'a E,
    /// Variables that may change in a round, not counting what they borrow and the items of arrays.
    changed: Set<L>,
    /// Variables through which anything may change in a round.
    touched: Set<L>,
}

impl<'a> Counted<'a> {
    fn new(types: &'a Types, [cond, body, step]: [&'a E; 3]) -> Option<Self> {
        let K::Bin(BinOp::Lt, counter, limit) = &cond.k else { return None };
        let K::OpAssign(BinOp::Add, stepped, one) = &step.k else { return None };
        let (K::Local(counter), K::Local(stepped), K::Int(1)) = (&counter.k, &stepped.k, &one.k) else { return None };
        let (mut changed, mut touched) = (Set::default(), Set::default());
        if counter != stepped || limit.ty != I64 || !changes(body, &mut changed, &mut touched) || touched.contains(counter) {
            return None;
        }
        let counted = Counted { types, counter: *counter, limit, body, changed, touched };
        counted.is_steady(limit).then_some(counted)
    }

    /// Whether `e` can be read before the loop, and most likely is the same in each round.
    fn is_steady(&self, e: &E) -> bool {
        match &e.k {
            K::Int(_) => true,
            K::Local(l) => *l != self.counter && !self.changed.contains(l),
            K::Field(base, _) => self.is_steady(base),
            K::Deref(base) => self.types.is_borrow(base.ty) && self.is_steady(base),
            K::Index(array, index) => self.types.is_slice(array.ty) && self.is_steady(array) && self.is_steady(index),
            _ => false,
        }
    }

    /// Whether `place` can be found without looking into an array or at whether something is null.
    fn is_direct(&self, place: &E) -> bool {
        match &place.k {
            K::Local(_) => true,
            K::Field(base, _) => self.is_direct(base),
            K::Deref(base) => self.types.is_borrow(base.ty) && self.is_direct(base),
            _ => false,
        }
    }

    /// The array and the index of items in arrays that can be found before the loop. The index is the counter, or
    /// is the same in each round.
    fn lookups(&self) -> Vec<(&'a E, &'a E)> {
        fn visit<'a>(counted: &Counted<'a>, e: &'a E, found: &mut Vec<(&'a E, &'a E)>) {
            if let K::Index(array, index) = &e.k {
                let counts = matches!(index.k, K::Local(l) if l == counted.counter);
                if counted.types.is_slice(array.ty) && counted.is_steady(array) && (counts || counted.is_steady(index)) {
                    return found.push((array, index));
                }
            }
            e.each(&mut |child| visit(counted, child, found));
        }
        let mut found = Vec::new();
        visit(self, self.body, &mut found);
        found
    }

    /// The calls that add an item to an array in every round, if nothing but the limit can end the loop. This has to
    /// be right, since the room for the items is only checked once.
    fn pushes(&self, names: &[String]) -> Vec<&'a [E]> {
        fn leaves(e: &E) -> bool {
            let mut found = matches!(e.k, K::Break(_) | K::Continue(_) | K::Return(_) | K::Throw(_) | K::Check(..) | K::Catch(..));
            e.each(&mut |child| found |= leaves(child));
            found
        }
        fn visit<'a>(e: &'a E, names: &[String], found: &mut Vec<&'a [E]>) {
            match &e.k {
                K::Block(code) => code.iter().for_each(|e| visit(e, names, found)),
                K::Call(Callee::Fn(id), args) if names[*id] == "Array.push" => found.push(&args[..]),
                _ => {}
            }
        }
        let mut found = Vec::new();
        if root(self.limit).is_some_and(|l| !self.touched.contains(&l)) || matches!(self.limit.k, K::Int(_)) {
            visit(self.body, names, &mut found);
        }
        // The array is there before the loop, and nothing else in a round can change it or how much room it has.
        found.retain(|args| {
            let K::Borrow(array, true) = &args[0].k else { return false };
            matches!(self.types.kind(array.ty), T::Struct(ARRAY, _)) && self.is_direct(array) && root(array).is_some_and(|l| uses(self.body, l) == 1 && !declares(self.body, l))
        });
        if found.is_empty() || leaves(self.body) { Vec::new() } else { found }
    }

    /// What the loop only counts up, if it can do so in bytes: it goes through bytes, and nothing can leave it, change
    /// an array other than its items, or see or change a counter or the limit in another way. This has to be right as
    /// well.
    fn counters(&self) -> Vec<&'a E> {
        let mut places = Vec::new();
        let mut bytes = false;
        if !self.is_simple(self.limit, &mut places, &mut bytes) || bytes || !self.is_simple(self.body, &mut places, &mut bytes) || !bytes {
            return Vec::new();
        }
        let overlap = |a: &Path, b: &Path| a.0 == b.0 && a.1.iter().zip(&b.1).all(|(x, y)| x == y);
        let mut counters: Vec<&E> = Vec::new();
        for (place, _) in places.iter().filter(|(_, counts)| *counts) {
            let here = path(place).expect("only variables are collected");
            // Once in the body, so that a round adds at most one.
            if places.iter().filter(|(other, _)| overlap(&here, &path(other).expect("as above"))).count() == 1 {
                counters.push(place);
            }
        }
        counters
    }

    /// Collects the variables and fields `e` uses, with whether it only adds one, and notes whether it reads bytes.
    fn is_simple(&self, e: &'a E, places: &mut Vec<(&'a E, bool)>, bytes: &mut bool) -> bool {
        let stored = |place: &E| path(place).is_some() || matches!(&place.k, K::Index(array, _) if self.types.is_slice(array.ty));
        match &e.k {
            K::OpAssign(BinOp::Add, place, one) if matches!(one.k, K::Int(1)) && path(place).is_some() => {
                // Bytes are small already.
                let large = matches!(self.types.kind(place.ty), T::Int { bits, .. } if *bits > 8);
                places.push((place, large));
                return true;
            }
            K::Local(_) | K::Field(..) if path(e).is_some() => {
                places.push((e, false));
                return true;
            }
            K::Index(array, _) => {
                if !self.types.is_slice(array.ty) || !matches!(self.types.kind(e.ty), T::Int { bits: 8, .. } | T::Bool) {
                    return false;
                }
                *bytes = true;
            }
            K::Assign(place, _) | K::OpAssign(_, place, _) if !stored(place) => return false,
            K::Int(_) | K::Bool(_) | K::Void | K::Field(..) | K::Deref(_) | K::Un(..) | K::Bin(..) | K::Cast(_) | K::Assign(..)
            | K::OpAssign(..) | K::Let(..) | K::If(..) | K::Block(_) | K::Seq(..) | K::Continue(0) => {}
            _ => return false,
        }
        let mut simple = true;
        e.each(&mut |child| simple = simple && self.is_simple(child, places, bytes));
        simple
    }
}

/// Whether a function uses `xs[at + 3]` and then an item before it, such as `xs[at]`, or some `xs[at + k]`. LLVM leaves out the
/// second check, since the first one covers it. If it knew more about the length, it would turn the first one into
/// `i != length / 4` and no longer see that. Blending two pictures then took up to 1.9 times as long.
///
/// `seen` has the indexes until here: the array, where it starts and what is added, if that is a constant.
fn looks_back<'a>(types: &Types, e: &'a E, seen: &mut Vec<(&'a E, &'a E, Option<i128>)>) -> bool {
    if let K::Index(array, index) = &e.k
        && types.is_slice(array.ty)
    {
        let (start, added) = match &index.k {
            K::Bin(BinOp::Add, start, added) => (&**start, if let K::Int(added) = added.k { Some(added) } else { None }),
            _ => (&**index, Some(0)),
        };
        let covers = |before: Option<i128>| match (before, added) {
            (Some(before), Some(added)) => before > added,
            (Some(known), None) | (None, Some(known)) => known > 0,
            (None, None) => false,
        };
        if seen.iter().any(|(other, from, before)| covers(*before) && same(from, start) && same(other, array)) {
            return true;
        }
        seen.push((array, start, added));
    }
    let mut found = false;
    e.each(&mut |child| found = found || looks_back(types, child, seen));
    found
}

/// Whether both are written the same way, from variables and numbers.
fn same(a: &E, b: &E) -> bool {
    match (&a.k, &b.k) {
        (K::Local(a), K::Local(b)) => a == b,
        (K::Int(a), K::Int(b)) => a == b,
        (K::Field(a, i), K::Field(b, j)) => i == j && same(a, b),
        (K::Deref(a), K::Deref(b)) => same(a, b),
        (K::Bin(one, a, b), K::Bin(other, c, d)) => one == other && same(a, c) && same(b, d),
        _ => false,
    }
}

/// The variable a place is in, or is reached from.
fn root(place: &E) -> Option<L> {
    match &place.k {
        K::Local(l) => Some(*l),
        K::Field(base, _) | K::Deref(base) | K::Member(base, _) | K::Index(base, _) => root(base),
        _ => None,
    }
}

/// How often `e` mentions a variable.
fn uses(e: &E, l: L) -> usize {
    let mut count = matches!(e.k, K::Local(x) if x == l) as usize;
    e.each(&mut |child| count += uses(child, l));
    count
}

fn declares(e: &E, l: L) -> bool {
    let mut found = matches!(e.k, K::Let(x, _) if x == l);
    e.each(&mut |child| found |= declares(child, l));
    found
}

/// Collects the variables that `e` may change, and those through which it may change something. False if it contains
/// a loop, or if what it changes cannot be told.
fn changes(e: &E, changed: &mut Set<L>, touched: &mut Set<L>) -> bool {
    match &e.k {
        K::Loop { .. } => return false,
        K::Let(l, _) => {
            changed.insert(*l);
            touched.insert(*l);
        }
        K::Assign(place, _) | K::Replace(place, _) | K::OpAssign(_, place, _) | K::Borrow(place, true) | K::Drop(place) | K::Free(place) => {
            let Some(l) = root(place) else { return false };
            touched.insert(l);
            if path(place).is_some() {
                changed.insert(l);
            }
        }
        // Unsafe code can do anything with a place.
        K::Intrinsic(_, _, args) => {
            for place in args.iter().filter(|e| e.is_place()) {
                let Some(l) = root(place) else { return false };
                touched.insert(l);
            }
        }
        _ => {}
    }
    let mut known = true;
    e.each(&mut |child| known = known && changes(child, changed, touched));
    known
}

/// Whether a loop goes on until a variable is large enough that grows by something else than a constant. How many
/// rounds there will be then takes a division, and LLVM would do that before each start to run several at a time.
/// Short loops cost more to start than to run that way.
fn has_uneven_steps([cond, body, step]: [&E; 3]) -> bool {
    fn visit(e: &E, cond: &E) -> bool {
        let mut found = match &e.k {
            K::Loop { .. } => return false,
            K::OpAssign(_, place, by) => matches!(place.k, K::Local(l) if !matches!(by.k, K::Int(_)) && uses(cond, l) > 0),
            _ => false,
        };
        e.each(&mut |child| found |= visit(child, cond));
        found
    }
    visit(step, cond) || visit(body, cond)
}

/// The names of what there is most of, since formatting takes longer than all else.
fn numbered(prefix: &str, number: impl TryInto<u64>) -> String {
    let mut name = String::with_capacity(prefix.len() + 7);
    name.push_str(prefix);
    push_number(&mut name, number);
    name
}

fn push_number(text: &mut String, number: impl TryInto<u64>) {
    let mut left = number.try_into().ok().expect("what is counted is not negative");
    let (mut digits, mut count) = ([0; 20], 0);
    while left > 0 || count == 0 {
        digits[count] = b'0' + (left % 10) as u8;
        left /= 10;
        count += 1;
    }
    text.extend(digits[..count].iter().rev().map(|digit| *digit as char));
}

macro_rules! emit {
    ($g:expr, $($text:tt)*) => {{
        $g.code.body.push_str("  ");
        write!($g.code.body, $($text)*).unwrap();
        $g.code.end();
    }};
}

impl Code {
    /// Ends the line of an instruction.
    fn end(&mut self) {
        self.body.push_str(&self.at);
        self.body.push('\n');
    }
}

impl Gen<'_> {
    // ---- module level ----

    /// What differs between systems. `fcntl` takes any number of arguments, which functions
    /// declared in Amy cannot.
    fn system(&mut self) {
        let (linux, arm) = (self.p.target.linux(), self.p.target.arm);
        let x86 = !arm && !self.p.target.web();
        // Sets the flags of a file to `O_NONBLOCK`.
        let flag = if linux { 0x800 } else { 4 };
        if !self.p.target.web() {
            self.declare("fcntl", "i32 @fcntl(i32, i32, ...)");
        }
        writeln!(self.module, "define internal i1 @amy_onX86() alwaysinline nounwind {{\n  ret i1 {x86}\n}}").unwrap();
        // Tells the system that the whole pages in a block are not needed any more: `MADV_FREE_REUSABLE` on macOS, and
        // `MADV_DONTNEED` on Linux. There, `free` gives large blocks back itself, which leaves those from `PAGE`.
        let (page, advice, most) = if linux { (4096, 4, 65536) } else { (16384, 7, i64::MAX) };
        let give_back = if self.mode.checks() || self.p.target.web() {
            String::new()
        } else {
            self.declare("madvise", "i32 @madvise(ptr, i64, i32)");
            format!("  %known = icmp sgt i64 %size, {most}
  br i1 %known, label %done, label %give
give:
  %address = ptrtoint ptr %memory to i64
  %over = add i64 %address, {}
  %start = and i64 %over, -{page}
  %after = add i64 %address, %size
  %end = and i64 %after, -{page}
  %length = sub i64 %end, %start
  %skipped = sub i64 %start, %address
  %first = getelementptr i8, ptr %memory, i64 %skipped
  %result = call i32 @madvise(ptr %first, i64 %length, i32 {advice})
  br label %done
done:
", page - 1)
        };
        writeln!(self.module, "define internal void @amy_giveBack(ptr %memory, i64 %size) nounwind {{
{give_back}  ret void
}}").unwrap();
        if self.p.target.web() {
            return;
        }
        writeln!(self.module, "define internal i32 @amy_neverWait(i32 %file) nounwind {{\n  %result = call i32 (i32, i32, ...) @fcntl(i32 %file, i32 4, i32 {flag})\n  ret i32 %result\n}}").unwrap();
    }

    /// Where boxes come from. Returns whether threads have pages of their own.
    fn pages(&mut self, kind: Kind) -> bool {
        // `amy test` translates programs without `clang`, and knows neither assembly nor variables of a thread. A library
        // that is loaded later has no such variables either.
        let (linux, arm) = (self.p.target.linux(), self.p.target.arm);
        let can_share = kind == Kind::Program && self.mode != Mode::Quick && (linux || arm || self.p.target.web());
        let pages = !self.mode.checks() && !self.mode.shows_memory() && self.p.spend.is_none() && (!self.has_threads() || can_share);
        let shares = pages && self.has_threads();
        for (name, value) in [("amy_hasPages", pages), ("amy_shares", shares)] {
            writeln!(self.module, "define internal i1 @{name}() alwaysinline nounwind {{\n  ret i1 {value}\n}}").unwrap();
        }
        let on_linux = SHELVES_ON_LINUX.replace("OWN", if arm { OWN_SHELVES_ON_ARM } else { OWN_SHELVES_ON_X86 });
        // An address has 8 bytes in Amy also on the web, where LLVM has 4 for it.
        let one = if self.p.target.web() { ONE_THREAD_HAS_SHELVES.replace("x ptr]", "x i64]") } else { ONE_THREAD_HAS_SHELVES.into() };
        self.module.push_str(if !shares { &one } else if self.p.target.web() { web::SHELVES } else if linux { &on_linux } else { SHELVES_ON_MAC });
        if shares {
            // Workers stay until the program is over, so nothing of theirs has to be handed on.
            if self.p.target.web() {
                return true;
            }
            self.module.push_str(THREADS_HAVE_SHELVES);
            self.declare("pthread_setspecific", "i32 @pthread_setspecific(i64, ptr)");
            self.declare("pthread_key_create", "i32 @pthread_key_create(ptr, ptr)");
        }
        shares
    }

    /// Whether the program can have more than one thread.
    fn threaded(&self) -> bool {
        self.p.prepare.is_some() || !self.hands_over.is_empty()
    }

    /// What the library for threads needs that depends on the mode, if the program uses it.
    fn for_threads(&mut self, in_memory: bool) {
        let checks = self.mode.checks();
        if checks && self.called.contains("amy_pause") {
            // A program can declare these as well.
            for (name, prototype) in [("getenv", "ptr @getenv(ptr)"), ("atol", "i64 @atol(ptr)"), ("sched_yield", "i32 @sched_yield()"), ("usleep", "i32 @usleep(i32)")] {
                self.declare(name, prototype);
            }
        }
        if !self.p.target.mac() && !in_memory && (self.called.contains("amy_mine") || self.called.contains("amy_setMine")) {
            self.module.push_str(OWN);
        }
        if self.called.contains("amy_pause") {
            self.module.push_str(if checks { PAUSE } else { NO_PAUSE });
        }
        if self.called.contains("amy_change") {
            if !in_memory {
                self.module.push_str(&change_stacks(if checks { "amy.change" } else { "amy_change" }, self.p.target.arm));
            }
            self.module.push_str(match self.mode {
                Mode::Sanitized => WATCHED_MEMORY,
                Mode::Races => WATCHED_RACES,
                _ => NOT_WATCHED,
            });
        }
    }

    /// Each power is stored as its upper and then its lower half.
    fn powers(&mut self) {
        let halves: Vec<String> = powers_of_ten().iter().flat_map(|p| [(p >> 64) as u64, *p as u64]).map(|half| format!("i64 {half}")).collect();
        writeln!(self.module, "@amy.powers = private unnamed_addr constant [{} x i64] [{}]", halves.len(), halves.join(", ")).unwrap();
        writeln!(self.module, "define internal ptr @{POWERS}() alwaysinline nounwind {{\n  ret ptr @amy.powers\n}}").unwrap();
    }

    /// The name of a function in the IR. No name of the compiler's own, such as `@text.12`, has a colon, so a function
    /// can be called `text` as well.
    fn symbol(&self, id: usize) -> String {
        let mut symbol = ["@\"", &self.p.names[id], ":"].concat();
        push_number(&mut symbol, id);
        symbol.push('"');
        symbol
    }

    fn flat_symbol(&self, id: usize) -> String {
        self.symbol(id).replacen('"', "\"flat ", 1)
    }

    /// Generates what runs a light task without a stack, and returns its name.
    fn task_symbol(&self, id: usize) -> String {
        // Several can begin with the same work, so the number is that of `begin`.
        let work = self.symbol(self.tasks.work(id));
        let name = work.trim_matches(['@', '"']);
        format!("@\"task {}:{id}\"", name.rsplit_once(':').map_or(name, |(name, _)| name))
    }

    fn task(&mut self, id: usize) {
        self.want(Wanted::Flat(id));
        self.starts.push(id);
        [self.p.take_box, self.p.free_box].into_iter().for_each(|id| self.want(Wanted::Function(id)));
    }

    /// Finishes the functions that can wait: how large the frame of one is depends on those that it calls. Then what runs the tasks.
    fn finish_tasks(&mut self) {
        let mut rooms = Map::default();
        let mut wide = false;
        for id in std::mem::take(&mut self.starts) {
            let room = self.finish_steps(id, &mut rooms);
            wide |= room.align > 8;
            let body = self.flat_symbol(id);
            let boxes = [self.p.take_box, self.p.free_box].map(|id| self.symbol(id));
            let attributes = [self.attributes, self.frame(Some(Wanted::Function(id)))].concat();
            self.module.push_str(&tasks::definition(&self.task_symbol(id), &body, room, boxes.each_ref().map(|name| &**name), &attributes));
        }
        if wide {
            self.module.push_str(tasks::MASK);
        }
    }

    fn finish_steps(&mut self, id: usize, rooms: &mut Map<usize, Room>) -> Room {
        if let Some(room) = rooms.get(&id) {
            return *room;
        }
        let below: Vec<usize> = self.tasks.below(id).collect();
        // What nobody generated, nobody calls.
        let below = below.into_iter().filter(|id| self.steps.contains_key(id)).collect::<Vec<_>>();
        let below = below.into_iter().fold(Room::default(), |room, id| room.or(self.finish_steps(id, rooms)));
        let (code, room) = self.steps[&id].made(below);
        self.module.push_str(&code);
        rooms.insert(id, room);
        room
    }

    /// What a function says about building it into its callers: `NoInline`, `Rare`, `Apart`, `Inline`, or nothing.
    fn wish(&self, id: usize) -> Option<Intrinsic> {
        let mut e = &self.p.functions[id].code;
        while let K::Block(all) | K::Seq(all, _) = &e.k {
            e = all.first()?;
        }
        match e.k {
            K::Intrinsic(wish @ (Intrinsic::NoInline | Intrinsic::Rare | Intrinsic::Apart | Intrinsic::Inline), ..) => Some(wish),
            _ => None,
        }
    }

    /// Whether the first thing this does is to call a function that says `__apart()`, maybe through a small one like
    /// `_grow`. Only a condition in front of that is seldom true. The function cannot be `cold` itself: the first `push`
    /// always calls it, and LLVM would take everything around that for cold as well.
    fn is_seldom(&self, e: &E) -> bool {
        let (mut e, mut calls) = (e, 0);
        loop {
            e = match &e.k {
                K::Block(all) | K::Seq(all, _) if !all.is_empty() => &all[0],
                K::Let(_, Some(value)) | K::Return(Some(value)) => value,
                K::Call(Callee::Fn(id), _) if self.wish(*id) == Some(Intrinsic::Apart) => return true,
                K::Call(Callee::Fn(id), _) if calls < 2 => {
                    calls += 1;
                    &self.p.functions[*id].code
                }
                _ => return false,
            };
        }
    }

    /// How a function is called, if that is special. Every call has to say the same as the function.
    fn convention(&self, id: usize) -> &'static str {
        if self.wish(id) == Some(Intrinsic::Apart) { " preserve_mostcc" } else { "" }
    }

    fn want(&mut self, function: Wanted) {
        if self.known.insert(function) {
            self.wanted.push(function);
        }
    }

    fn declare(&mut self, name: &str, prototype: &str) {
        if self.declared.insert(name.to_string()) {
            writeln!(self.module, "declare {prototype}").unwrap();
        }
    }

    fn external(&mut self, e: &Extern) {
        let (ways, result) = self.ways(&e.params, e.ret);
        let mut params = Vec::new();
        if let Some(Way::Address) = result {
            params.push(self.returned_to(e.ret));
        }
        for (t, way) in e.params.iter().zip(ways) {
            match way {
                Some(way) => params.extend(self.passed_as(*t, &way)),
                None => params.push(format!("{}{}", self.ll(*t), self.extension(*t))),
            }
        }
        if e.variadic {
            params.push("...".into());
        }
        let (ext, ret) = (self.extension(e.ret), result.map_or_else(|| self.ll(e.ret).into(), |way| way.returned()));
        // So LLVM can use an instruction instead, and leaves out what it knows already.
        let about = if e.pure { " nounwind willreturn memory(none)" } else { "" };
        // LLVM writes out copies of a known size, and then nobody can count them.
        let about = if self.mode.shows_memory() && ["memcpy", "memmove"].contains(&e.name.text()) { " nobuiltin" } else { about };
        self.declare(e.name.text(), &format!("{ext} {ret} @{}({}){about}", e.name, params.join(", ")));
    }

    /// The libraries of the files that use theirs so far, those of a file before those of the files it imports.
    fn needed(&self) -> Vec<Library> {
        let asked = self.p.libraries.iter().enumerate().rev().filter(|(module, _)| self.asked.contains(module));
        asked.flat_map(|(_, libraries)| libraries).copied().collect()
    }

    /// The names of the libraries of the files that use theirs, each once, and what has the linker of macOS look for them
    /// without being told by whoever starts it. One that needs another has to come before it. Then those of them that can wait.
    fn libraries(&mut self) -> (Vec<String>, Vec<String>) {
        let all = self.needed();
        let once: Vec<Library> = all.iter().enumerate().filter(|(i, library)| !all[i + 1..].contains(library)).map(|(_, library)| *library).collect();
        if self.p.target.mac() && !once.is_empty() {
            let first = FIRST_LOOP + self.loops;
            let numbers: Vec<_> = (0..once.len()).map(|i| format!("!{}", first + i)).collect();
            writeln!(self.module, "!llvm.linker.options = !{{{}}}", numbers.join(", ")).unwrap();
            for (i, library) in once.iter().enumerate() {
                let option = if library.framework { "-framework\", !\"" } else { "-l" };
                writeln!(self.module, "!{} = !{{!\"{option}{}\"}}", first + i, library.name).unwrap();
            }
        }
        let names: Vec<_> = once.iter().map(|library| library.name.to_string()).collect();
        let late: Vec<_> = names.iter().filter(|name| self.late.contains(&name.as_str())).cloned().collect();
        if !self.late.is_empty() && self.called.contains("dlsym") {
            let mut load = String::new();
            for name in &late {
                let place = format!("/System/Library/Frameworks/{name}.framework/{name}");
                writeln!(self.module, "@amy.framework.{name} = private unnamed_addr constant [{} x i8] c\"{place}\\00\"", place.len() + 1).unwrap();
                // 2 is RTLD_NOW.
                writeln!(load, "  call ptr @dlopen(ptr @amy.framework.{name}, i32 2)").unwrap();
            }
            self.declare("dlopen", "ptr @dlopen(ptr, i32)");
            self.module.push_str(&FIND_BY_NAME.replace("LOAD", &load));
        }
        (names, late)
    }

    /// C leaves the upper bits of small numbers undefined on some systems and wants them filled on others, so this
    /// expects nothing of what it gets and says what it returns. An arrow function also wants the variables around it,
    /// of which there are none. What C holds can belong to the thread, so a light task that sleeps in here stays on it.
    fn function_for_c(&mut self, id: usize, name: &str, linkage: &str) {
        self.want(Wanted::Function(id));
        let function = self.symbol(id);
        let f = &self.p.functions[id];
        // A struct may only be borrowed. If the function changes it, then only what C passed.
        let types: Vec<_> = f.params.iter().map(|l| f.locals[*l].ty).map(|t| if let T::Ref(inner) | T::Mut(inner) = *self.p.types.kind(t) { inner } else { t }).collect();
        let given: Vec<_> = types.iter().filter(|t| !self.is_around(**t)).copied().collect();
        let (ways, result) = self.ways(&given, f.ret);
        let mut ways = ways.into_iter();
        let (mut params, mut args, mut body) = (Vec::new(), Vec::new(), String::from("  %none = alloca i64\n"));
        match &result {
            Some(Way::Address) => params.push(format!("{} %ret", self.returned_to(f.ret))),
            Some(_) => body.push_str(&format!("  %ret = {}\n", self.room(f.ret))),
            None => {}
        }
        if result.is_some() {
            args.push("ptr %ret".into());
        }
        for (i, ty) in types.into_iter().enumerate() {
            if self.is_around(ty) {
                args.push("ptr %none".into());
                continue;
            }
            match ways.next().expect("one for each that is given") {
                None => {
                    params.push(format!("{} %{i}", self.ll(ty)));
                    args.push(format!("{} %{i}", self.ll(ty)));
                }
                Some(way) => {
                    let parts = self.passed_as(ty, &way);
                    if let Way::Registers(at) = &way {
                        body.push_str(&format!("  %s{i} = {}\n", self.room(ty)));
                        for (n, (part, at)) in parts.iter().zip(at).enumerate() {
                            let part = part.trim_end_matches(abi::ALIGNED);
                            body.push_str(&format!("  %a{i}.{n} = getelementptr inbounds i8, ptr %s{i}, i64 {}\n  store {part} %p{i}.{n}, ptr %a{i}.{n}\n", at.at));
                        }
                        params.extend(parts.iter().enumerate().map(|(n, part)| format!("{part} %p{i}.{n}")));
                    } else {
                        params.push(format!("{} %s{i}", parts[0]));
                    }
                    args.push(format!("ptr %s{i}"));
                }
            }
        }
        let (params, args) = (params.join(", "), args.join(", "));
        let convention = self.convention(id);
        let (ext, mut ret) = (self.extension(f.ret), self.ll(f.ret).to_string());
        let end = match result {
            Some(way) => {
                ret = way.returned();
                let load = if ret == "void" { String::new() } else { format!("  %result = load {ret}, ptr %ret\n") };
                format!("  call{convention} void {function}({args})\n{load}")
            }
            None => format!("  {}call{convention} {ret} {function}({args})\n", if ret == "void" { "" } else { "%result = " }),
        };
        let returned = if ret == "void" { "" } else { " %result" };
        let mut call = end;
        if self.sleeps.contains(&Wanted::Function(id)) {
            self.called.insert("amy_stay");
            call = format!("  call void @amy_stay(i64 1)\n{call}  call void @amy_stay(i64 -1)\n");
        }
        writeln!(self.module, "define{linkage}{ext} {ret} @{name}({params}) {}{FRAME} {{\n{body}{call}  ret {ret}{returned}\n}}", self.attributes).unwrap();
    }

    /// Whether this is what a function has of the variables around it, and nothing that C passes.
    fn is_around(&self, t: Ty) -> bool {
        matches!(self.p.types.kind(t), T::Closure(..))
    }

    /// How C passes these to a function that returns a `ret`: only structs have a way of their own.
    fn ways(&self, params: &[Ty], ret: Ty) -> (Vec<Option<Way>>, Option<Way>) {
        let is_struct = |t: &Ty| self.p.shapes.for_c.contains(t);
        let result = is_struct(&ret).then(|| abi::result(Rules::of(self.p.target), &self.leaves(ret), self.size(ret)));
        let mut left = Left::new(matches!(result, Some(Way::Address)));
        let ways = params.iter().map(|t| {
            if is_struct(t) {
                return Some(abi::argument(Rules::of(self.p.target), &self.leaves(*t), self.size(*t), &mut left));
            }
            left.take(self.p.types.is_float(*t));
            None
        });
        (ways.collect(), result)
    }

    /// The numbers in a struct for C, if it is small enough that they matter.
    fn leaves(&self, t: Ty) -> Vec<Leaf> {
        let mut leaves = Vec::new();
        if self.size(t) <= abi::MOST {
            self.add_leaves(t, 0, &mut leaves);
        }
        leaves
    }

    fn add_leaves(&self, t: Ty, at: u64, leaves: &mut Vec<Leaf>) {
        let Some(layout) = self.layout(t) else {
            return leaves.push(Leaf { at, size: self.size(t), float: self.p.types.is_float(t) });
        };
        if let T::Fixed(item, length) = *self.p.types.kind(t) {
            return (0..length).for_each(|i| self.add_leaves(item, at + i * self.size(item), leaves));
        }
        for ((_, field), offset) in self.p.shapes.fields[&t].iter().zip(&layout.offsets) {
            self.add_leaves(*field, at + offset, leaves);
        }
    }

    /// The types of the parameters for a struct that goes this way.
    fn passed_as(&self, t: Ty, way: &Way) -> Vec<String> {
        let Layout { size, align, .. } = self.layout(t).expect("only structs have a way");
        way.parameters(Rules::of(self.p.target), *size, *align)
    }

    /// The types of the parameters in front of `...`, which a call has to repeat. Without what only says how they go.
    fn fixed(&self, ways: &[(Ty, Option<Way>)], result: &Option<Way>) -> Vec<String> {
        let mut types = Vec::from_iter(matches!(result, Some(Way::Address)).then(|| "ptr".to_string()));
        for (t, way) in ways {
            let Some(way) = way else {
                types.push(self.ll(*t).to_string());
                continue;
            };
            let passed = self.passed_as(*t, way);
            types.extend(passed.iter().map(|part| if part.starts_with("ptr") { "ptr" } else { part.trim_end_matches(abi::ALIGNED) }.to_string()));
        }
        types
    }

    /// The parameter for the address of a result.
    fn returned_to(&self, t: Ty) -> String {
        let Layout { size, align, .. } = self.layout(t).expect("only structs have a way");
        format!("ptr sret([{size} x i8]) align {align}")
    }

    /// Memory for a struct on its way in or out of registers, of which a part can be larger than what is left of it.
    fn room(&self, t: Ty) -> String {
        format!("alloca [{} x i8], align 8", self.size(t).next_multiple_of(8))
    }

    /// Passes the struct at `address` to C this way.
    fn pass_struct(&mut self, t: Ty, way: &Way, address: &str) -> String {
        // C can change what it gets, also where that is only an address. LLVM makes the copy for the stack.
        let copied = !matches!(way, Way::Stack);
        let from = if copied { self.copy_for_c(t, address) } else { address.to_string() };
        let mut list = Vec::new();
        for (n, part) in self.passed_as(t, way).into_iter().enumerate() {
            let Way::Registers(parts) = way else {
                list.push(format!("{part} {from}"));
                continue;
            };
            let at = self.offset(&from, parts[n].at);
            let value = self.op(format_args!("load {}, ptr {at}", part.trim_end_matches(abi::ALIGNED)));
            list.push(format!("{part} {value}"));
        }
        list.join(", ")
    }

    fn copy_for_c(&mut self, t: Ty, address: &str) -> String {
        let copy = self.room_for_c(t);
        self.store(t, address, &copy, "");
        copy
    }

    fn room_for_c(&mut self, t: Ty) -> String {
        let (name, room) = (self.name("%t"), self.room(t));
        self.code.slots.extend(["  ", &name, " = ", &room, "\n"]);
        name
    }

    /// Generates what a kept function needs besides its code: `@kept.N`, which its callers call with the block that it is,
    /// and which hands over what is in there; `@dropKept.N`, which drops that and frees the block; and if there is
    /// nothing in it, the block itself, a constant that needs no drop.
    fn kept_function(&mut self, id: usize) {
        self.want(Wanted::Function(id));
        let (program, function, convention) = (self.p, self.symbol(id), self.convention(id));
        let f = &program.functions[id];
        let (taken, params) = f.params.split_last().expect("what it took comes last");
        let taken = borrowed(program, f.locals[*taken].ty);
        let is_constant = program.shapes.fields[&taken].is_empty();

        self.code = Code::default();
        let described = self.describe(|g| format!("{} (kept)", g.shown(id)), &format!("@kept.{id}"), Some(f.code.span));
        let (mut given, mut args) = (Vec::new(), Vec::new());
        if let Some(Layout { size, align, .. }) = self.layout(f.ret) {
            given.push(format!("ptr noalias nocapture align {align} dereferenceable({size}) %ret"));
            args.push("ptr %ret".to_string());
        }
        for l in params {
            let ty = f.locals[*l].ty;
            if self.ll(ty) == VIEW {
                given.push(format!("ptr{} %p{l}, i64 %p{l}.length", self.promises(ty)));
                args.push(format!("ptr %p{l}, i64 %p{l}.length"));
            } else {
                given.push(format!("{}{} %p{l}", self.ll(ty), self.promises(ty)));
                args.push(format!("{} %p{l}", self.ll(ty)));
            }
        }
        let inside = self.offset("%block", TAKEN);
        args.push(format!("ptr {inside}"));
        let (returned, args) = (self.returned(f.ret, false), args.join(", "));
        if returned == "void" {
            emit!(self, "call{convention} void {function}({args})");
            emit!(self, "ret void");
        } else {
            let result = self.op(format_args!("call{convention} {returned} {function}({args})"));
            emit!(self, "ret {returned} {result}");
        }
        given.push("ptr %block".into());
        let (body, frame) = (std::mem::take(&mut self.code.body), self.frame(Some(Wanted::Function(id))));
        write!(self.module, "\ndefine internal {returned} @kept.{id}({}) {}{frame}{described} {{\n{body}}}\n", given.join(", "), self.attributes).unwrap();
        if is_constant {
            let [(ty, code), (_, none)] = [format!("@kept.{id}"), "null".into()].map(|address| self.stored_address(address));
            writeln!(self.module, "@keptBlock.{id} = internal unnamed_addr constant <{{ {ty}, {ty} }}> <{{ {ty} {code}, {ty} {none} }}>, align 8").unwrap();
            return;
        }

        self.code = Code::default();
        let described = self.describe(|g| format!("drop {} (kept)", g.shown(id)), &format!("@dropKept.{id}"), None);
        if program.shapes.needs_drop(taken) {
            let inside = self.offset("%block", TAKEN);
            self.drop_at(taken, &inside, Span::default());
        }
        self.want(Wanted::Function(program.free_box));
        emit!(self, "call void {}(ptr %block, i64 {})", self.symbol(program.free_box), TAKEN + self.size(taken));
        emit!(self, "ret void");
        let (body, frame) = (&self.code.body, self.frame(Some(Wanted::Drop(taken))));
        write!(self.module, "\ndefine internal void @dropKept.{id}(ptr %block) {}{frame}{described} {{\n{body}}}\n", self.attributes).unwrap();
    }

    /// Makes a function that is kept, and returns the address of its block.
    fn keep(&mut self, id: usize, closure: &E) -> String {
        self.want(Wanted::Kept(id));
        if self.p.shapes.fields[&closure.ty].is_empty() {
            return format!("@keptBlock.{id}");
        }
        let block = self.take_box(TAKEN + self.size(closure.ty), closure.span);
        emit!(self, "store ptr @kept.{id}, ptr {block}");
        let drop = self.offset(&block, 8);
        emit!(self, "store ptr @dropKept.{id}, ptr {drop}");
        let inside = self.offset(&block, TAKEN);
        self.write(closure, &inside);
        block
    }

    /// The texts from which a failure learns where it is, in the form of a struct with four strings.
    fn texts(&mut self) {
        let texts = self.places.texts(self.sources);
        let fields = texts.map(|text| format!("{{ ptr, i64, i64 }} {{ ptr {}, i64 {}, i64 0 }}", self.string(&text), text.len()));
        writeln!(self.module, "@amy.places = internal constant [4 x {{ ptr, i64, i64 }}] [{}]", fields.join(", ")).unwrap();
        writeln!(self.module, "define internal ptr @amy_places() alwaysinline nounwind {{\n  ret ptr @amy.places\n}}").unwrap();
    }

    /// Generates a function of the program, or its top level if it has no number.
    fn function(&mut self, id: Option<usize>, f: &Function, symbol: &str) {
        let exit = match id {
            None => Exit::Status,
            Some(_) if f.fails => Exit::Error,
            Some(_) => Exit::Value,
        };
        let returned = if exit == Exit::Status { "i32".into() } else { self.returned(f.ret, f.fails) };
        // The memory of the last function is as good as new.
        let [mut slots, mut body] = [&mut self.code.slots, &mut self.code.body].map(std::mem::take);
        slots.clear();
        body.clear();
        let flat = id.is_some_and(|id| symbol == self.flat_symbol(id));
        self.code = Code { id, params: f.params.clone(), exit, returned, block: "entry".into(), slots, body, flat, ..Code::default() };
        if self.mode.is_fast() {
            last_calls(&f.code, true, &mut self.code.last);
            // `own.rs` made a borrow of each `__address`.
            self.code.takes_address = has(&f.code, &|e| matches!(e.k, K::Borrow(..)) && matches!(self.p.types.kind(e.ty), T::Ptr(_)));
            self.code.views = has(&f.code, &|e| matches!(&e.k, K::View(array, _) if matches!(array.k, K::Borrow(..))));
            self.scanned(&f.code);
            self.code.tells_lengths = has(&f.code, &|e| matches!(&e.k, K::Index(array, index) if self.p.types.is_slice(array.ty) && has(index, &|e| matches!(e.k, K::Bin(BinOp::Mul, ..)))))
                && !looks_back(&self.p.types, &f.code, &mut Vec::new());
        }
        // The statements of the program itself are not written as a function.
        let place = if id.is_none() { f.code.first_span() } else { Some(f.code.span) };
        let described = self.describe(|g| id.map_or_else(|| "(top level)".into(), |id| g.shown(id)), symbol, place);
        for (l, local) in f.locals.iter().enumerate() {
            self.slot(&numbered("%s", l), local.ty);
        }
        let mut params = Vec::new();
        if let Some(Layout { size, align, .. }) = self.layout(f.ret) {
            params.push(format!("ptr noalias nocapture align {align} dereferenceable({size}) %ret"));
            // Made right where the caller wants it, so that `return` has nothing to copy.
            if let Some(l) = returned_local(&f.code) {
                self.code.homes.insert(l, "%ret".into());
            }
        }
        // A returned borrow is the one way a borrowed address can outlive the call, or in std a plain address.
        let returns_borrow = self.p.types.borrows(f.ret) || matches!(self.p.types.kind(f.ret), T::Ptr(_));
        // Another thread may get to see what these were passed.
        let shares = id.is_some_and(|id| self.hands_over.contains(&id));
        let captures = if returns_borrow || shares { "" } else { self.hint(" nocapture") };
        for l in &f.params {
            let (ty, slot) = (f.locals[*l].ty, numbered("%s", *l));
            if self.ll(ty) == VIEW {
                // Two parameters, since only a plain pointer can be promised not to alias.
                params.push(format!("ptr{}{captures} %p{l}, i64{} %p{l}.length", self.promises(ty), self.length(GIVEN_LENGTH)));
                emit!(self, "store ptr %p{l}, ptr {slot}");
                let length = self.offset(&slot, 8);
                emit!(self, "store i64 %p{l}.length, ptr {length}");
            } else if let Some(Layout { size, align, .. }) = self.layout(ty) {
                // The caller made a copy for this function, which can stay where it is.
                params.push(format!("ptr noalias align {align} dereferenceable({size}) %p{l}"));
                self.code.homes.insert(*l, format!("%p{l}"));
            } else {
                let captures = if self.promises(ty).is_empty() { "" } else { captures };
                params.push(format!("{}{}{captures} %p{l}", self.ll(ty), self.promises(ty)));
                self.store(ty, &format!("%p{l}"), &slot, "");
            }
        }
        if f.repeats {
            emit!(self, "br label %again");
            self.label("again".into());
            if id.is_some_and(|id| self.stops.contains(&Wanted::Function(id))) {
                self.places.repeats(id.map_or("", |id| &self.p.names[id]));
            }
        }
        let counter = self.counter("calls", place);
        self.count(counter);
        self.value(&f.code);
        if f.code.ty == NEVER {
            emit!(self, "unreachable");
        } else {
            self.leave(VOID, "");
        }
        self.code.at = self.debug.as_mut().map(|debug| debug.at(None)).unwrap_or_default();
        if exit == Exit::Error {
            self.exit(f.ret);
        }
        let Code { returned, slots, body, frame: memory, .. } = &self.code;
        // `cold` spreads: LLVM also gives it to every function that always calls a cold one, and
        // optimises those for size. So only what ends the program may have it, and what is never on a busy way.
        let inlining = match f.ret {
            // Of its own, it would be one more call in a trace.
            _ if id.is_none() => "alwaysinline ",
            NEVER => "cold noinline ",
            _ if self.only_reports() => "noinline minsize optsize ",
            _ => match id.and_then(|id| self.wish(id)) {
                Some(Intrinsic::Inline) => "alwaysinline ",
                Some(Intrinsic::Rare) => "cold noinline ",
                Some(_) => "noinline ",
                // People wait until a page has it, and a window has to be done only once for each picture.
                None if self.p.target.web() && self.sources.file_of(f.code.span).0.starts_with("std/ui") => "minsize optsize ",
                None => "",
            },
        };
        let frame = self.frame(id.map(Wanted::Function));
        let convention = id.filter(|_| !flat).map_or("", |id| self.convention(id));
        let probes = if *memory > PAGE && !self.p.target.web() { PROBES } else { "" };
        debug_assert!(steps::understands(body), "{body}");
        if let Some(id) = id.filter(|_| flat) {
            // What it was passed goes to its frame, so none of the promises about that hold. Only the type and the name stay.
            let params = params.join(", ");
            let mut depth = 0;
            let apart = params.split(|c| { depth += i32::from(c == '(') - i32::from(c == ')'); c == ',' && depth == 0 });
            let bare = |param: &str| (param.split(' ').next().unwrap_or(param).to_string(), param.rsplit(' ').next().unwrap_or(param).to_string());
            let steps = Steps {
                head: ["\ndefine internal ", returned, " ", symbol].concat(),
                tail: [" ", inlining, self.attributes, frame, &described].concat(),
                params: apart.map(str::trim).filter(|param| !param.is_empty()).map(bare).collect(),
                slots: slots.to_string(),
                body: body.to_string(),
            };
            self.steps.insert(id, steps);
            return;
        }
        let params = params.join(", ");
        self.module.extend(["\ndefine internal", convention, " ", returned, " ", symbol, "(", &params, ") ", inlining, self.attributes, frame, probes, &described, " {\nentry:\n", slots, body, "}\n"]);
    }

    /// Starts to say of all code that it belongs to this function, and returns what the definition has to say.
    fn describe(&mut self, name: impl FnOnce(&Self) -> String, symbol: &str, place: Option<Span>) -> String {
        if self.debug.is_none() {
            return String::new();
        }
        self.code.name = name(self);
        let debug = self.debug.as_mut().expect("seen above");
        let described = debug.function(&self.code.name, symbol, place);
        self.code.at = debug.at(None);
        described
    }

    /// What to show of a function: a method with the type that it belongs to.
    fn shown(&self, id: usize) -> String {
        let (name, f) = (&self.p.names[id], &self.p.functions[id]);
        match f.params.first().map(|l| &f.locals[*l]) {
            Some(this) if this.name.text() == "this" => {
                let of = match self.p.types.kind(this.ty) {
                    T::Ref(inner) | T::Mut(inner) => *inner,
                    _ => this.ty,
                };
                let method = name.split('<').next().unwrap_or(name);
                format!("{}.{}", self.show(of), method.rsplit('.').next().unwrap_or(method))
            }
            _ => name.clone(),
        }
    }

    fn show(&self, ty: Ty) -> String {
        let name = |t: &T| match t {
            T::Struct(id, _) => self.p.structs[*id].to_string(),
            T::Union(id, _) => self.p.unions[*id].to_string(),
            T::Enum(id) => self.p.enums[*id].to_string(),
            _ => unreachable!("only these have names of their own"),
        };
        self.p.types.show(ty, &name)
    }

    /// Generates code that comes from `span`, unless nobody wrote it.
    fn from<R>(&mut self, span: Span, generate: impl FnOnce(&mut Self) -> R) -> R {
        let Some(debug) = self.debug.as_mut().filter(|_| span != Span::default()) else { return generate(self) };
        let around = std::mem::replace(&mut self.code.at, debug.at(Some(span)));
        let result = generate(self);
        self.code.at = around;
        result
    }

    /// A new counter, if the program is to have any.
    fn counter(&mut self, kind: &'static str, place: Option<Span>) -> Option<usize> {
        (self.mode == Mode::Counted).then(|| {
            self.counters.push(Counter { kind, function: self.code.name.clone(), place });
            self.counters.len() - 1
        })
    }

    /// Has the program count that it got here.
    fn count(&mut self, counter: Option<usize>) {
        let Some(counter) = counter else { return };
        let place = format!("getelementptr (i64, ptr @amy.counts, i64 {counter})");
        if self.has_threads() {
            emit!(self, "atomicrmw add ptr {place}, i64 1 monotonic, align 8");
        } else {
            let before = self.op(format_args!("load i64, ptr {place}"));
            let after = self.op(format_args!("add i64 {before}, 1"));
            emit!(self, "store i64 {after}, ptr {place}");
        }
    }

    /// Whether code of the program can run on several threads.
    fn has_threads(&self) -> bool {
        has_threads(self.p)
    }

    /// The attribute of functions that can be on the way to a failure.
    fn frame(&self, function: Option<Wanted>) -> &'static str {
        // Nobody can look at the frames of WebAssembly.
        if !self.p.target.web() && function.is_none_or(|function| self.stops.contains(&function)) { FRAME } else { "" }
    }

    /// Whether the current function does nothing but report failures.
    fn only_reports(&self) -> bool {
        self.code.id.is_some_and(|id| !self.ordinary.contains(&Wanted::Function(id)))
    }

    /// What a call carries that can lead to a failure: the number of its place. With `points`, a report can point at it.
    fn place(&mut self, span: Span, points: bool) -> String {
        // No system but these writes a table of calls.
        if self.only_reports() || self.p.target.web() {
            return String::new();
        }
        let name = self.code.id.map_or("main", |id| &self.p.names[id]);
        let mut place = numbered(" [ \"deopt\"(i32 ", self.places.call(self.sources, name, span, points));
        place.push_str(") ]");
        place
    }

    /// What comes before and after a call of one of the program's functions, so that a failure can tell where it was.
    /// LLVM gives up two things for a call with a place, unless it is marked `tail`: that a function calling itself
    /// last becomes a loop, and that functions calling each other last take no more room each time. The mark promises
    /// that the call does not use variables of its caller.
    fn traced(&mut self, call: &E, id: usize, args: &[E], into: Option<&str>) -> (&'static str, String) {
        let function = Wanted::Function(id);
        if !self.stops.contains(&function) {
            return ("", String::new());
        }
        let again = self.code.id == Some(id) || self.circles.get(&function).is_some_and(|circle| self.code.id.and_then(|id| self.circles.get(&Wanted::Function(id))) == Some(circle));
        let mut tail = "";
        if self.mode.is_fast() {
            let last = self.code.last.contains(&(call as *const E));
            // Such a call can still become a loop, unless it is a jump to another function, which cannot have a number.
            let marked = again && !(last && self.code.id != Some(id)) && !self.code.takes_address && into.is_none_or(|into| into == "%ret" || self.code.boxes.contains(into)) && args.iter().all(|arg| self.outlives_call(arg));
            if marked || last && self.leads_back(function) {
                self.places.repeats(&self.p.names[id]);
                if !marked {
                    return ("", String::new());
                }
                tail = "tail ";
            }
        }
        // Where a report begins: a failure is in the library, and a full stack where a function leads back to itself.
        let points = again || self.sources.is_standard(self.p.functions[id].code.span);
        (tail, self.place(call.span, points))
    }

    /// Whether what `called` calls includes the function being generated.
    fn leads_back(&self, called: Wanted) -> bool {
        let this = self.code.id.map(Wanted::Function);
        let (mut seen, mut next) = (Set::from_iter([called]), vec![called]);
        while let Some(function) = next.pop() {
            if Some(function) == this {
                return true;
            }
            next.extend(self.calls[&function].iter().filter(|called| self.stops.contains(called) && seen.insert(**called)));
        }
        false
    }

    /// Whether the items of an array may be in a variable of this function, which then has a fixed length.
    fn views_variable(&self, e: &E) -> bool {
        match &e.k {
            K::View(array, _) if matches!(array.k, K::Borrow(..)) => !self.outlives_call(array),
            K::Local(l) if self.code.views && self.p.types.is_borrow(e.ty) => !self.code.params.contains(l),
            _ => {
                let mut found = false;
                e.each(&mut |part| found |= self.views_variable(part));
                found
            }
        }
    }

    /// Whether an argument surely does not lead to a variable of this function.
    fn outlives_call(&self, arg: &E) -> bool {
        // An array is passed as the address of its items, which are only in a variable if they are the bytes of a short text
        // or if the array has a fixed length.
        let bytes = matches!(self.p.types.kind(arg.ty), T::Ref(of) if *of == STR || matches!(self.p.types.kind(*of), T::Struct(ARRAY, item) if item[0] == U8));
        if self.layout(arg.ty).is_some() || self.ll(arg.ty) != "ptr" && !bytes {
            return self.layout(arg.ty).is_none() && !self.views_variable(arg);
        }
        let mut place = arg;
        if let K::Borrow(borrowed, _) = &arg.k {
            place = borrowed;
            while let K::Field(base, _) | K::Member(base, _) | K::Index(base, _) = &place.k
                && (!matches!(place.k, K::Index(..)) || matches!(self.p.types.kind(base.ty), T::Fixed(..)))
            {
                place = base;
            }
            // A constant, or an item of an array.
            if matches!(&place.k, K::Str(_)) || matches!(&place.k, K::Index(array, _) if !self.is_own_text(array) && !self.views_variable(array)) {
                return true;
            }
            let K::Deref(borrow) = &place.k else { return false };
            place = borrow;
        }
        match &place.k {
            K::Local(l) => self.code.params.contains(l) && self.p.types.is_borrow(place.ty),
            // What a function returns can only be borrowed from what it was given.
            K::Call(_, args) => self.p.types.is_borrow(place.ty) && args.iter().all(|arg| self.outlives_call(arg)),
            _ => false,
        }
    }

    fn constant_name(&mut self) -> String {
        self.strings += 1;
        numbered("@text.", self.strings - 1)
    }

    /// A private constant holding `text`.
    fn string(&mut self, text: &str) -> String {
        self.bytes(text.as_bytes())
    }

    fn bytes(&mut self, bytes: &[u8]) -> String {
        let plain = |bytes| str::from_utf8(bytes).expect("all others have an escape");
        let name = self.constant_name();
        self.module.extend([&name, " = private unnamed_addr constant ["]);
        push_number(&mut self.module, bytes.len());
        self.module.push_str(" x i8] c\"");
        let mut start = 0;
        for (at, b) in bytes.iter().enumerate().filter(|(_, b)| matches!(b, b'"' | b'\\' | 0..=31 | 127..)) {
            if start < at {
                self.module.push_str(plain(&bytes[start..at]));
            }
            write!(self.module, "\\{b:02X}").unwrap();
            start = at + 1;
        }
        self.module.extend([plain(&bytes[start..]), "\"\n"]);
        name
    }

    /// The global that holds a table, whose types and values say everything about it.
    fn table(&mut self, id: usize) {
        let table = &self.p.tables[id];
        let (ty, value) = self.constant(table);
        writeln!(self.module, "@table.{id} = internal unnamed_addr constant {ty} {value}, align {}", self.align(table.ty)).unwrap();
    }

    /// The LLVM type and the value of a part of a table, as it is in memory. Two values of one type can have different
    /// ones here, since a choice looks like the member that it is.
    fn constant(&mut self, e: &E) -> (String, String) {
        // Without room, an array is never freed.
        let web = self.p.target.web();
        let array = |items: &str, length: usize| if web {
            ("<{ ptr, i32, i64, i64 }>".into(), format!("<{{ ptr {items}, i32 0, i64 {length}, i64 0 }}>"))
        } else {
            ("<{ ptr, i64, i64 }>".into(), format!("<{{ ptr {items}, i64 {length}, i64 0 }}>"))
        };
        match &e.k {
            K::Str(text) => array(&self.string(text.text()), text.text().len()),
            K::Bytes(bytes) => array(&self.bytes(bytes), bytes.len()),
            K::Items(items) if items.is_empty() && matches!(self.p.types.kind(e.ty), T::Fixed(..)) => gap(self.size(e.ty)).1,
            K::Items(items) if items.is_empty() => array("null", 0),
            K::Items(items) => {
                let part = |item: &E| if let K::Bool(b) = item.k { ("i8".into(), (b as u8).to_string()) } else { self.constant(item) };
                let parts: Vec<_> = items.iter().map(part).collect();
                let (ty, value) = if parts.iter().all(|(ty, _)| *ty == parts[0].0) {
                    let values: Vec<_> = parts.iter().map(|(ty, value)| format!("{ty} {value}")).collect();
                    (format!("[{} x {}]", parts.len(), parts[0].0), format!("[{}]", values.join(", ")))
                } else {
                    self.packed(parts)
                };
                if matches!(self.p.types.kind(e.ty), T::Fixed(..)) {
                    return (ty, value);
                }
                array(&self.constant_at(&ty, &value, self.align(items[0].ty)), items.len())
            }
            K::Struct(values) => {
                let offsets = &self.layouts[&e.ty].offsets;
                let mut order: Vec<_> = values.iter().map(|(i, value)| (offsets[*i], value)).collect();
                order.sort_by_key(|(offset, _)| *offset);
                let (mut parts, mut end) = (Vec::new(), 0);
                for (offset, value) in order {
                    // Only a struct for C has gaps.
                    parts.extend([gap(offset - end), (self.size(value.ty), self.constant(value))]);
                    end = offset + self.size(value.ty);
                }
                self.filled(parts, self.size(e.ty))
            }
            K::Null if let Some(Layout { size, tag, null, .. }) = self.layout(e.ty) => {
                let (size, parts) = (*size, tag.map_or(Vec::new(), |tag| vec![gap(tag), (1, ("i8".into(), null.to_string()))]));
                self.filled(parts, size)
            }
            K::Choice(i, value) => {
                let inside = if self.is_boxed(e.ty, *i) {
                    let (ty, inside) = self.constant(value);
                    let address = self.constant_at(&ty, &inside, self.align(value.ty));
                    (8, self.stored_address(address))
                } else {
                    (self.size(value.ty), self.constant(value))
                };
                let Some(tag) = self.own_tag(e.ty) else { return inside.1 };
                let parts = [inside.clone(), gap(tag - inside.0), (1, ("i8".into(), (i + 1).to_string()))];
                self.filled(parts.into(), self.size(e.ty))
            }
            _ => match self.ll(e.ty) {
                "ptr" => { let address = self.value(e); self.stored_address(address) }
                ty => (ty.into(), self.value(e)),
            },
        }
    }

    /// An address in a table. It takes 8 bytes there, also on the web, where LLVM has 4 for it.
    fn stored_address(&self, value: String) -> (String, String) {
        if self.p.target.web() { ("<{ ptr, i32 }>".into(), format!("<{{ ptr {value}, i32 0 }}>")) } else { ("ptr".into(), value) }
    }

    /// Parts one after another, each with its size, and zeros up to the size of the whole.
    fn filled(&mut self, mut parts: Vec<Part>, size: u64) -> (String, String) {
        parts.push(gap(size - parts.iter().map(|(size, _)| size).sum::<u64>()));
        self.packed(parts.into_iter().filter(|(size, _)| *size > 0).map(|(_, part)| part).collect())
    }

    /// A struct of these parts without gaps. Its type gets a name, so that a long table does not repeat it.
    fn packed(&mut self, parts: Vec<(String, String)>) -> (String, String) {
        let types: Vec<_> = parts.iter().map(|(ty, _)| ty.as_str()).collect();
        let values: Vec<_> = parts.iter().map(|(ty, value)| format!("{ty} {value}")).collect();
        let (ty, value) = (format!("<{{ {} }}>", types.join(", ")), format!("<{{ {} }}>", values.join(", ")));
        let count = self.stored.len();
        let name = self.stored.entry(ty).or_insert_with_key(|ty| {
            let name = format!("%stored.{count}");
            writeln!(self.module, "{name} = type {ty}").unwrap();
            name
        });
        (name.clone(), value)
    }

    /// The address of a private constant.
    fn constant_at(&mut self, ty: &str, value: &str, align: u64) -> String {
        let name = self.constant_name();
        writeln!(self.module, "{name} = private unnamed_addr constant {ty} {value}, align {align}").unwrap();
        name
    }

    fn align(&self, ty: Ty) -> u64 {
        self.layout(ty).map_or_else(|| scalar(&self.p.types, ty).unwrap().1, |l| l.align)
    }

    // ---- types ----

    /// The layout of a struct type. Struct values are handled by address; everything else fits
    /// in a register.
    fn layout(&self, t: Ty) -> Option<&Layout> {
        self.layouts.get(&t)
    }

    fn size(&self, t: Ty) -> u64 {
        self.layout(t).map_or_else(|| scalar(&self.p.types, t).unwrap().0, |l| l.size)
    }

    /// The LLVM return type. Structs are written through a pointer the caller passes first.
    fn returned(&self, t: Ty, fails: bool) -> String {
        match if self.layout(t).is_some() { "void" } else { self.ll(t) } {
            "void" if fails => "ptr".into(),
            ty if fails => format!("{{ {ty}, ptr }}"),
            ty => ty.into(),
        }
    }

    fn ll(&self, t: Ty) -> &'static str {
        match self.p.types.kind(t) {
            T::Void | T::Never => "void",
            T::Bool => "i1",
            T::Int { bits: 8, .. } | T::Enum(_) => "i8",
            T::Int { bits: 16, .. } => "i16",
            T::Int { bits: 32, .. } => "i32",
            T::Int { .. } => "i64",
            T::Float(32) => "float",
            T::Float(_) => "double",
            T::Ref(inner) if self.p.types.is_slice(*inner) => VIEW,
            T::Ptr(_) | T::Ref(_) | T::Mut(_) | T::Struct(..) | T::Fixed(..) | T::Option(_) | T::Union(..) | T::Closure(..) | T::ForC(..) | T::Function(..) => "ptr",
            t => unreachable!("no value has type {t:?}"),
        }
    }

    /// Something that only makes a program faster if LLVM optimizes it.
    fn hint(&self, hint: &'static str) -> &'static str {
        if self.mode == Mode::Quick { "" } else { hint }
    }

    /// What LLVM may rely on about a length, where that helps.
    fn length(&self, range: &'static str) -> &'static str {
        if self.code.tells_lengths { range } else { "" }
    }

    /// What the ownership rules guarantee about a borrowed parameter, for LLVM to rely on.
    /// Nothing else changes the memory during the call, and only a `mut` borrow changes it.
    fn promises(&self, t: Ty) -> String {
        if self.mode == Mode::Quick {
            return String::new();
        }
        let (inner, access) = match *self.p.types.kind(t) {
            T::Ref(inner) => (inner, " readonly"),
            T::Mut(inner) => (inner, ""),
            _ => return String::new(),
        };
        if self.ll(t) == VIEW {
            // An empty array may have no items to point at.
            return format!(" noalias{access}");
        }
        let (size, align) = self.layout(inner).map_or_else(|| scalar(&self.p.types, inner).unwrap(), |l| (l.size, l.align));
        format!(" noalias{access} align {align} dereferenceable({size})")
    }

    /// C callers extend small integers to a full register, and callees rely on it.
    fn extension(&self, t: Ty) -> &'static str {
        match self.p.types.kind(t) {
            T::Int { bits: 8 | 16, signed: true } => " signext",
            T::Int { bits: 8 | 16, .. } | T::Bool | T::Enum(_) => " zeroext",
            _ => "",
        }
    }

    // ---- instructions ----

    fn name(&mut self, prefix: &str) -> String {
        self.code.names += 1;
        numbered(prefix, self.code.names)
    }

    fn slot(&mut self, name: &str, ty: Ty) {
        let slots = &mut self.code.slots;
        slots.extend(["  ", name, " = alloca "]);
        match self.layouts.get(&ty) {
            Some(l) => {
                self.code.frame += l.size;
                writeln!(slots, "[{} x i8], align {}", l.size, l.align).unwrap()
            }
            None => self.code.slots.extend([self.ll(ty), "\n"]),
        }
    }

    fn temporary(&mut self, ty: Ty) -> String {
        let name = self.name("%t");
        self.slot(&name, ty);
        name
    }

    /// Emits an instruction that produces a value.
    fn op(&mut self, instruction: std::fmt::Arguments) -> String {
        let name = self.result();
        write!(self.code.body, "{instruction}").unwrap();
        self.code.end();
        name
    }

    /// The same, but faster, for what there is most of.
    fn made(&mut self, parts: &[&str]) -> String {
        let name = self.result();
        self.code.body.extend(parts.iter().copied());
        self.code.end();
        name
    }

    /// The same as `emit!`, but faster.
    fn line(&mut self, parts: &[&str]) {
        self.code.body.push_str("  ");
        self.code.body.extend(parts.iter().copied());
        self.code.end();
    }

    /// Starts the line of an instruction that produces a value.
    fn result(&mut self) -> String {
        let name = self.name("%v");
        self.code.body.extend(["  ", &name, " = "]);
        name
    }

    fn label(&mut self, label: String) {
        self.code.body.extend([&label, ":\n"]);
        self.code.block = label;
    }

    /// Ends the block. Whatever follows is unreachable but still needs a block to live in.
    fn terminate(&mut self, instruction: std::fmt::Arguments) {
        emit!(self, "{instruction}");
        self.unreachable();
    }

    /// Starts a block for what follows the end of one.
    fn unreachable(&mut self) -> String {
        let dead = self.name("dead");
        self.label(dead);
        String::new()
    }

    /// Returns from a function that did not fail.
    fn leave(&mut self, ty: Ty, value: &str) {
        let ty = self.ll(ty);
        match self.code.exit {
            Exit::Status => emit!(self, "ret i32 0"),
            Exit::Value => emit!(self, "ret {ty} {value}"),
            Exit::Error => {
                if ty != "void" {
                    emit!(self, "store {ty} {value}, ptr %value");
                }
                emit!(self, "store ptr null, ptr %error");
                emit!(self, "br label %exit");
            }
        }
    }

    /// Returns from a function that failed.
    fn throw(&mut self, error: &str) {
        match self.code.exit {
            Exit::Value => unreachable!("the checker marks functions that can fail"),
            Exit::Error => {
                emit!(self, "store ptr {error}, ptr %error");
                emit!(self, "br label %exit");
            }
            Exit::Status => {
                let report = self.symbol(self.p.report);
                self.want(Wanted::Function(self.p.report));
                emit!(self, "call void {report}(ptr {error})");
                emit!(self, "ret i32 1");
            }
        }
    }

    /// The one place where a function that can fail returns. This way LLVM sees that there is no value after an
    /// error, and passes on what a call returned without looking at it again.
    fn exit(&mut self, ty: Ty) {
        let returned = self.code.returned.clone();
        self.code.slots.push_str("  %error = alloca ptr\n");
        self.label("exit".into());
        let error = self.op(format_args!("load ptr, ptr %error"));
        if returned == "ptr" {
            return emit!(self, "ret ptr {error}");
        }
        self.slot("%value", ty);
        let ty = self.ll(ty);
        let value = self.op(format_args!("load {ty}, ptr %value"));
        let half = self.op(format_args!("insertvalue {returned} poison, {ty} {value}, 0"));
        let both = self.op(format_args!("insertvalue {returned} {half}, ptr {error}, 1"));
        emit!(self, "ret {returned} {both}");
    }

    /// A call that can fail, and what happens then.
    fn check(&mut self, call: &E, error: usize, failed: &E, into: Option<&str>) -> String {
        let result = self.call(call, into);
        let returned = self.returned(call.ty, true);
        let alone = returned == "ptr";
        let raised = if alone { result.clone() } else { self.op(format_args!("extractvalue {returned} {result}, 1")) };
        let bad = self.op(format_args!("icmp ne ptr {raised}, null"));
        let [no, yes] = ["failed", "worked"].map(|l| self.name(l));
        emit!(self, "br i1 {bad}, label %{no}, label %{yes}{}", self.hint(UNLIKELY));
        self.label(no);
        emit!(self, "store ptr {raised}, ptr %s{error}");
        self.value(failed);
        emit!(self, "unreachable");
        self.label(yes);
        if alone { String::new() } else { self.op(format_args!("extractvalue {returned} {result}, 0")) }
    }

    /// Where a counter is kept while a loop runs in blocks.
    fn small(&self, place: &E) -> Option<&str> {
        if self.code.small.is_empty() {
            return None;
        }
        let place = path(place)?;
        self.code.small.iter().find(|(counter, _)| *counter == place).map(|(_, small)| &**small)
    }

    /// Goes to the slower version of a loop if `condition` holds.
    fn slow_if(&mut self, condition: &str) {
        let ok = self.name("ok");
        let slow = self.code.slow.as_ref().expect("only used while checking ahead");
        emit!(self, "br i1 {condition}, label %{slow}, label %{ok}");
        self.label(ok);
    }

    /// Ends the program if `condition` holds. `function` says why.
    fn stop_if(&mut self, condition: &str, function: usize, args: &str, span: Span) {
        if self.code.slow.is_some() {
            return self.slow_if(condition);
        }
        let (bad, ok) = (self.name("panic"), self.name("ok"));
        emit!(self, "br i1 {condition}, label %{bad}, label %{ok}");
        self.label(bad);
        self.want(Wanted::Function(function));
        let (symbol, place) = (self.symbol(function), self.place(span, true));
        emit!(self, "call void {symbol}({args}){place}");
        emit!(self, "unreachable");
        self.label(ok);
    }

    fn panic_if(&mut self, condition: &str, message: &str, span: Span) {
        let text = self.string(message);
        self.stop_if(condition, self.p.panic, &format!("ptr {text}, i64 {}", message.len()), span);
    }

    /// Generates `e` and returns its operand: the address of a fresh copy for a struct, empty for
    /// code without a value.
    fn value(&mut self, e: &E) -> String {
        self.from(e.span, |g| g.value_here(e))
    }

    fn value_here(&mut self, e: &E) -> String {
        if self.layout(e.ty).is_some() {
            let copy = self.temporary(e.ty);
            self.write(e, &copy);
            return copy;
        }
        match &e.k {
            // The result of a task that has none.
            K::Index(..) if e.ty == VOID => String::new(),
            K::Int(n) if u64::try_from(*n).is_ok() => numbered("", *n),
            K::Int(n) => n.to_string(),
            K::Float(n) if self.ll(e.ty) == "float" => format!("0x{:016X}", (*n as f32 as f64).to_bits()),
            K::Float(n) => format!("0x{:016X}", n.to_bits()),
            K::Bool(b) => b.to_string(),
            K::Void => String::new(),
            K::Null => "null".into(),
            K::Field(bytes, field @ 0..=1) if self.is_own_text(bytes) => {
                let (items, length) = self.own_text(bytes);
                if *field == 0 { items } else { length }
            }
            K::Local(_) | K::Field(..) | K::Index(..) | K::Member(..) | K::Deref(_) => {
                let (ty, tag, address) = (self.ll(e.ty), self.tag(e), self.address(e));
                if self.code.bytes.contains(&address) {
                    let byte = self.made(&["load i8, ptr ", &address, tag, BOOLEAN]);
                    return self.made(&["trunc i8 ", &byte, " to i1"]);
                }
                self.made(&["load ", ty, ", ptr ", &address, tag])
            }
            K::Table(id) => {
                self.want(Wanted::Table(*id));
                if self.ll(e.ty) == VIEW { self.op(format_args!("load {VIEW}, ptr @table.{id}{}", self.hint(HEADER))) } else { format!("@table.{id}") }
            }
            K::Borrow(a, _) if self.ll(e.ty) == VIEW => match &a.k {
                K::Str(text) => {
                    let constant = self.string(text.text());
                    format!("{{ ptr {constant}, i64 {} }}", text.text().len())
                }
                K::Deref(view) if view.ty == e.ty => self.value(view),
                _ if self.is_own_text(a) => {
                    let (items, length) = self.own_text(a);
                    self.view(&items, &length)
                }
                // The address and length an array starts with are all a borrow of it needs.
                _ => {
                    let (address, header) = (self.address(a), self.hint(HEADER));
                    self.made(&["load ", VIEW, ", ptr ", &address, header])
                }
            },
            K::Borrow(a, _) => self.address(a),
            K::View(items, length) => {
                let (items, length) = (self.value(items), self.value(length));
                self.view(&items, &length)
            }
            K::Intrinsic(Intrinsic::Size, ty, _) => self.size(*ty).to_string(),
            K::Intrinsic(Intrinsic::Zero, ..) => "zeroinitializer".into(),
            K::Intrinsic(Intrinsic::Uninit, ..) => "undef".into(),
            K::Intrinsic(Intrinsic::Threaded, ..) => self.threaded().to_string(),
            K::Intrinsic(Intrinsic::Stack, ..) => (!self.code.flat).to_string(),
            // Whoever takes the address of a function that has a name for C wants C to call it.
            K::Code(id, _) if !self.p.for_c.iter().any(|(_, known)| known == id) => {
                self.want(Wanted::Function(*id));
                self.symbol(*id)
            }
            K::Code(id, _) | K::ForC(id, _) => {
                self.want(Wanted::ForC(*id));
                format!("@forC.{id}")
            }
            K::Keep(id, closure) => self.keep(*id, closure),
            K::Intrinsic(Intrinsic::Flat, _, code) => {
                let K::Code(id, _) = code[0].k else { unreachable!("`own.rs` made it") };
                if !self.tasks.is_plain(id) {
                    return "null".into();
                }
                self.want(Wanted::Task(id));
                self.task_symbol(id)
            }
            K::Intrinsic(Intrinsic::NoInline | Intrinsic::Rare | Intrinsic::Apart | Intrinsic::Inline, ..) => String::new(),
            K::IsNull(a) => {
                let a = self.value(a);
                self.op(format_args!("icmp eq ptr {a}, null"))
            }
            K::IsMember(choice, i) => {
                let address = self.address(choice);
                self.is_member(&address, choice.ty, *i)
            }
            K::Free(place) => {
                let address = self.address(place);
                self.free_box(&address, place.ty)
            }
            K::Seq(code, value) => {
                self.run(code);
                self.value(value)
            }
            K::Drop(place) => {
                let address = self.address(place);
                self.drop_at(place.ty, &address, e.span)
            }
            K::Un(op, a) => {
                let value = self.value(a);
                self.unary(*op, a.ty, &value)
            }
            K::Bin(op, a, b) => {
                let (x, y) = (self.value(a), self.value(b));
                self.binary(*op, &x, &y, b, e.span)
            }
            K::Cast(a) => {
                let value = self.value(a);
                self.cast(&value, a.ty, e.ty)
            }
            K::Call(_, args) if self.code.roomy.contains(&args.as_ptr()) => {
                self.push(args);
                String::new()
            }
            K::Call(..) => self.call(e, None),
            K::Let(l, Some(init)) => {
                let place = self.local(*l);
                self.write(init, &place)
            }
            K::Assign(place, value) | K::Replace(place, value) => {
                // The value is finished before the store, since it may read the place it replaces.
                let single = self.compares_singly(value);
                let (address, ty, value) = (self.address(place), value.ty, self.value(value));
                if single {
                    self.code.bytes.remove(&address);
                }
                if let K::Replace(..) = e.k {
                    self.drop_at(ty, &address, e.span);
                }
                self.store(ty, &value, &address, self.tag(place));
                self.note_use(place, &address);
                String::new()
            }
            K::OpAssign(_, place, _) if self.small(place).is_some() => {
                let small = self.small(place).expect("just looked").to_string();
                let count = self.op(format_args!("load i8, ptr {small}"));
                let count = self.op(format_args!("add i8 {count}, 1"));
                emit!(self, "store i8 {count}, ptr {small}");
                String::new()
            }
            K::OpAssign(op, place, value) => {
                let (ty, tag, address) = (self.ll(place.ty), self.tag(place), self.address(place));
                let x = self.op(format_args!("load {ty}, ptr {address}{tag}"));
                let y = self.value(value);
                let result = self.binary(*op, &x, &y, value, e.span);
                self.store(place.ty, &result, &address, tag);
                self.note_use(place, &address);
                String::new()
            }
            K::If(cond, then, other) => self.branch(cond, then, other, e.ty, None),
            K::Loop { cond, step, body } => {
                let (end, from_zero) = (self.name("end"), self.code.zero.take());
                let parts = [&**cond, &**body, &**step];
                let counter = self.counter("iterations", Some(e.span));
                if self.mode == Mode::Quick {
                    // All else here is several versions of the loop, from which LLVM makes a faster one.
                    self.round(parts, counter, &end, true);
                    self.label(end);
                    return String::new();
                }
                let counted = Counted::new(&self.p.types, parts);
                let counters = counted.as_ref().map(Counted::counters).unwrap_or_default();
                let pushes = counted.as_ref().map(|c| c.pushes(&self.p.names)).unwrap_or_default();
                let rows = looks_up_rows(body);
                let lookups = counted.as_ref().filter(|_| rows || !pushes.is_empty()).map(Counted::lookups).unwrap_or_default();
                // From another number than 0, LLVM would not see that the items are there. Nobody measured it in a browser yet.
                let flat = counted.as_ref().filter(|c| from_zero == Some(c.counter) && !self.p.target.web()).and_then(|c| c.flat(self.p.target.basic));
                match counted {
                    Some(counted) if !counters.is_empty() => {
                        let slow = self.check_ahead(&counted, &counted.lookups(), &[]);
                        self.count_in_blocks(parts, counter, &counted, &counters, flat.as_ref().map(|flat| (flat, &*slow)), &end);
                        self.label(slow);
                        self.round(parts, counter, &end, true);
                    }
                    Some(counted) if let Some(flat) = &flat => {
                        let (slow, limit) = (self.name("slow"), self.value(counted.limit));
                        let first = self.op(format_args!("load i64, ptr {}", self.local(counted.counter)));
                        self.check_items(flat, &slow, &first, &limit);
                        self.round_of(parts, counter, &end, true, Some((flat, &slow)));
                        self.label(slow);
                        self.round(parts, counter, &end, true);
                    }
                    Some(counted) if !lookups.is_empty() || !pushes.is_empty() => {
                        let slow = self.check_ahead(&counted, &lookups, &pushes);
                        self.code.roomy = pushes.iter().map(|args| args.as_ptr()).collect();
                        self.round(parts, counter, &end, true);
                        self.code.roomy.clear();
                        self.label(slow);
                        self.round(parts, counter, &end, true);
                    }
                    _ => {
                        // LLVM cannot look up `rows[i]` before the loop, because something in front of it may end the
                        // program first. After a separate first round, it knows the address and length of the row.
                        if rows {
                            self.round(parts, counter, &end, false);
                        }
                        self.round(parts, counter, &end, true);
                    }
                }
                self.label(end);
                String::new()
            }
            K::Block(code) => self.run(code),
            K::Return(value) => {
                let (ty, value) = match value {
                    Some(value) if matches!(value.k, K::Local(l) if self.local(l) == "%ret") => (VOID, String::new()),
                    Some(value) if self.layout(value.ty).is_some() => (VOID, self.write(value, "%ret")),
                    Some(value) => (value.ty, self.value(value)),
                    None => (VOID, String::new()),
                };
                self.leave(ty, &value);
                self.unreachable()
            }
            K::Check(call, error, failed) => self.check(call, *error, failed, None),
            K::Throw(error) => {
                match self.code.handlers.last().cloned() {
                    Some(handler) => emit!(self, "br label %{handler}"),
                    None => {
                        let error = self.op(format_args!("load ptr, ptr %s{error}"));
                        self.throw(&error);
                    }
                }
                self.unreachable()
            }
            K::Catch(body, handler) => self.catch(body, handler, e.ty, None),
            K::Again => {
                self.terminate(format_args!("br label %again"));
                String::new()
            }
            K::Break(further) | K::Continue(further) => {
                let loops = &self.code.loops;
                let (end, next) = loops[loops.len() - 1 - further].clone();
                let target = if matches!(e.k, K::Break(_)) { end } else { next };
                self.terminate(format_args!("br label %{target}"));
                String::new()
            }
            _ => unreachable!("the checker does not produce this yet"),
        }
    }

    fn run(&mut self, code: &[E]) -> String {
        for (i, e) in code.iter().enumerate() {
            self.code.zero = match i.checked_sub(1).map(|before| &code[before].k) {
                Some(K::Let(l, Some(value))) if matches!(value.k, K::Int(0)) => Some(*l),
                _ => None,
            };
            self.value(e);
        }
        String::new()
    }

    /// Drops the value stored at `address`.
    fn drop_at(&mut self, ty: Ty, address: &str, span: Span) -> String {
        let drop = Wanted::Drop(ty);
        self.want(drop);
        let place = if self.stops.contains(&drop) { self.place(span, false) } else { String::new() };
        emit!(self, "call void @drop.{}(ptr {address}){place}", ty.0);
        String::new()
    }

    /// Generates the function that drops the value of type `ty` at `%p`: its own `drop` method first, then whatever its
    /// fields need. If it is in a box, that is freed as well.
    fn drop_function(&mut self, ty: Ty, boxed: bool) {
        self.code = Code::default();
        let what = if boxed { "dropBox" } else { "drop" };
        let described = self.describe(|g| format!("drop {}", g.show(ty)), &format!("@{what}.{}", ty.0), None);
        let counter = self.counter("calls", None);
        self.count(counter);
        let (program, in_box) = (self.p, boxed.then_some(ty));
        if program.types.is_choice(ty) {
            self.drop_choice("%p", ty, in_box);
        } else if let T::Fixed(item, length) = *program.types.kind(ty) {
            let [test, body, done] = ["test", "body", "done"].map(|l| self.name(l));
            emit!(self, "%at = alloca i64");
            emit!(self, "store i64 0, ptr %at");
            emit!(self, "br label %{test}");
            self.label(test.clone());
            emit!(self, "%i = load i64, ptr %at");
            emit!(self, "%more = icmp ult i64 %i, {length}");
            emit!(self, "br i1 %more, label %{body}, label %{done}");
            self.label(body);
            emit!(self, "%next = add i64 %i, 1");
            emit!(self, "store i64 %next, ptr %at");
            emit!(self, "%item = getelementptr inbounds [{} x i8], ptr %p, i64 %i", self.size(item));
            self.drop_at(item, "%item", Span::default());
            emit!(self, "br label %{test}");
            self.label(done);
            self.end_drop(in_box);
        } else if let T::Function(..) = program.types.kind(ty) {
            let block = self.op(format_args!("load ptr, ptr %p"));
            let drop = self.offset(&block, 8);
            let drop = self.op(format_args!("load ptr, ptr {drop}"));
            let [taken, none] = ["taken", "none"].map(|label| self.name(label));
            let nothing = self.op(format_args!("icmp eq ptr {drop}, null"));
            emit!(self, "br i1 {nothing}, label %{none}, label %{taken}");
            self.label(taken);
            let place = if self.stops.contains(&Wanted::Drop(ty)) { self.place(Span::default(), false) } else { String::new() };
            emit!(self, "call void {drop}(ptr {block}){place}");
            emit!(self, "br label %{none}");
            self.label(none);
            self.end_drop(in_box);
        } else {
            if let Some(id) = program.shapes.drops.get(&ty) {
                let drop = Wanted::Function(*id);
                self.want(drop);
                let place = if self.stops.contains(&drop) { self.place(Span::default(), false) } else { String::new() };
                emit!(self, "call void {}(ptr %p){place}", self.symbol(*id));
            }
            let fields = &program.shapes.fields[&ty];
            let last = fields.iter().rposition(|(_, field)| self.holds_box(*field));
            for (i, (_, field)) in fields.iter().enumerate() {
                if Some(i) != last && program.shapes.needs_drop(*field) {
                    let address = self.field("%p", ty, i);
                    self.drop_at(*field, &address, Span::default());
                }
            }
            match last {
                Some(i) => {
                    let address = self.field("%p", ty, i);
                    self.drop_choice(&address, fields[i].1, in_box);
                }
                None => self.end_drop(in_box),
            }
        }
        let promises = if boxed { "" } else { " noalias nocapture" };
        let (body, frame) = (&self.code.body, self.frame(Some(Wanted::Drop(ty))));
        write!(self.module, "\ndefine internal void @{what}.{}(ptr{promises} %p) {}{frame}{described} {{\n{body}}}\n", ty.0, self.attributes).unwrap();
    }

    /// Ends a function that drops, after freeing the box at `%p` if there is one, of a value of type `boxed`.
    fn end_drop(&mut self, boxed: Option<Ty>) {
        if let Some(ty) = boxed {
            self.free_box("%p", ty);
        }
        emit!(self, "ret void");
    }

    /// Drops the choice at `address` and ends the function. In a box, what is in the next box is dropped by a jump to another
    /// function and not by a call, so that a list can be of any length without running out of stack.
    fn drop_choice(&mut self, address: &str, ty: Ty, boxed: Option<Ty>) {
        // A union that is null has the tag 0, which none of its members has.
        let ty = self.nullable_union(ty).unwrap_or(ty);
        let members = self.p.shapes.fields[&ty].iter().enumerate().map(|(i, (_, member))| (i, *member));
        let ways: Vec<_> = members.filter(|(i, member)| self.is_boxed(ty, *i) || self.p.shapes.needs_drop(*member)).collect();
        let ways: Vec<_> = ways.into_iter().map(|(i, member)| (i, member, self.name("member"))).collect();
        let none = self.name("none");
        match self.layouts[&ty].tag {
            Some(tag) if self.p.types.nullable(ty).is_none() => {
                let tag = self.offset(address, tag);
                let tag = self.op(format_args!("load i8, ptr {tag}"));
                let ways: String = ways.iter().map(|(i, _, label)| format!(" i8 {}, label %{label}", i + 1)).collect();
                emit!(self, "switch i8 {tag}, label %{none} [{ways} ]");
            }
            _ => {
                let present = self.is_member(address, ty, 0);
                emit!(self, "br i1 {present}, label %{}, label %{none}", ways[0].2);
            }
        }
        for (i, member, label) in ways {
            self.label(label);
            if self.is_boxed(ty, i) {
                self.want(Wanted::DropBox(member));
                let value = self.member(address, ty, i);
                if let Some(ty) = boxed {
                    self.free_box("%p", ty);
                    emit!(self, "musttail call void @dropBox.{}(ptr {value})", member.0);
                } else {
                    // Only the first box of a list comes here. A jump could not say where it is.
                    let place = if self.stops.contains(&Wanted::Drop(member)) { self.place(Span::default(), false) } else { String::new() };
                    emit!(self, "call void @dropBox.{}(ptr {value}){place}", member.0);
                }
                emit!(self, "ret void");
            } else {
                self.drop_at(member, address, Span::default());
                self.end_drop(boxed);
            }
        }
        self.label(none);
        self.end_drop(boxed);
    }

    /// Frees the box at `address`, of a value of type `ty`.
    fn free_box(&mut self, address: &str, ty: Ty) -> String {
        self.want(Wanted::Function(self.p.free_box));
        emit!(self, "call void {}(ptr {address}, i64 {})", self.symbol(self.p.free_box), self.size(ty));
        String::new()
    }

    /// What LLVM may know about reading and writing the place `e`.
    fn tag(&self, e: &E) -> &'static str {
        if self.mode == Mode::Quick {
            return "";
        }
        let number = self.is_plain(e.ty);
        match &e.k {
            K::Field(array, _) if matches!(self.p.types.kind(array.ty), T::Struct(ARRAY, _)) => HEADER,
            // The length of an array can have been where the number is now.
            K::Field(base, _) if number && !self.sharing.contains(&base.ty) => NUMBER,
            // Not through a `Ptr`, which unsafe code can point anywhere.
            // Nor for the bytes of a text, which can be where its length is.
            K::Index(array, _) if number && self.p.types.is_slice(array.ty) && !self.is_own_text(array) => NUMBER,
            _ => "",
        }
    }

    /// One round of a loop, after which it goes on with what is generated next, or `again` from the start.
    fn round(&mut self, parts: [&E; 3], counter: Option<usize>, end: &str, again: bool) {
        self.round_of(parts, counter, end, again, None);
    }

    /// The same, without a jump in the body if there is `flat`, which comes with the label of the ordinary version.
    fn round_of(&mut self, [cond, body, step]: [&E; 3], counter: Option<usize>, end: &str, again: bool, flat: Option<(&Flat, &str)>) {
        let [test, run, next] = ["test", "run", "next"].map(|l| self.name(l));
        self.code.loops.push((end.to_string(), next.clone()));
        emit!(self, "br label %{test}");
        self.label(test.clone());
        let more = match (&self.code.stop, &cond.k) {
            (Some(stop), K::Bin(_, counter, _)) => {
                let stop = self.op(format_args!("load i64, ptr {}", stop.clone()));
                let counter = self.value(counter);
                self.op(format_args!("icmp slt i64 {counter}, {stop}"))
            }
            _ => self.value(cond),
        };
        emit!(self, "br i1 {more}, label %{run}, label %{end}");
        self.label(run);
        self.count(counter);
        match flat {
            Some((flat, slow)) => self.flat_body(body, flat, slow),
            None => drop(self.value(body)),
        }
        emit!(self, "br label %{next}");
        self.label(next);
        self.value(step);
        self.code.loops.pop();
        if again {
            let hint = if has_uneven_steps([cond, body, step]) { self.one_at_a_time() } else { String::new() };
            emit!(self, "br label %{test}{hint}");
        }
    }

    /// Makes LLVM run one round at a time of a loop it cannot vectorise.
    fn one_at_a_time(&mut self) -> String {
        let id = self.loops + FIRST_LOOP;
        self.loops += 1;
        format!(", !llvm.loop !{id}")
    }

    /// Goes to a slower version of the loop unless all rounds stay inside of the arrays. LLVM then finds that the
    /// checks in the version that follows always succeed. Leaving one out here only costs time. Returns the label
    /// for the slower version.
    fn check_ahead(&mut self, counted: &Counted, lookups: &[(&E, &E)], pushes: &[&[E]]) -> String {
        let slow = self.name("slow");
        self.code.slow = Some(slow.clone());
        let limit = self.value(counted.limit);
        let first = self.op(format_args!("load i64, ptr {}", self.local(counted.counter)));
        let negative = self.op(format_args!("icmp slt i64 {first}, 0"));
        self.slow_if(&negative);
        for (array, index) in lookups {
            if !matches!(index.k, K::Local(l) if l == counted.counter) {
                self.checked_index(array, index, index.span);
                continue;
            }
            // This reads the address as well, which lets LLVM keep it in a register.
            let address = self.address(array);
            let (_, length) = self.items_at(array, &address);
            let outside = self.op(format_args!("icmp sgt i64 {limit}, {length}"));
            self.slow_if(&outside);
        }
        if !pushes.is_empty() {
            let rounds = self.op(format_args!("sub i64 {limit}, {first}"));
            // Nothing to add, or so much that the program may well end before that.
            let unusual = self.op(format_args!("icmp ugt i64 {rounds}, {MOST_ROOM}"));
            self.slow_if(&unusual);
            for args in pushes {
                self.reserve(&args[0], &rounds);
            }
        }
        self.code.slow = None;
        slow
    }

    /// Makes sure that `more` items fit into the borrowed `array`.
    fn reserve(&mut self, array: &E, more: &str) {
        let grow = |id: &usize| self.p.names[*id] == "Array._grow" && self.p.functions[*id].locals[self.p.functions[*id].params[0]].ty == array.ty;
        let grow = (0..self.p.functions.len()).find(grow).expect("`push` calls it");
        let address = self.value(array);
        let length = self.offset(&address, 8);
        let length = self.op(format_args!("load i64, ptr {length}{}", self.hint(HEADER)));
        let room = self.offset(&address, 16);
        let room = self.op(format_args!("load i64, ptr {room}{}", self.hint(HEADER)));
        let least = self.op(format_args!("add i64 {length}, {more}"));
        let full = self.op(format_args!("icmp slt i64 {room}, {least}"));
        let [small, fits] = ["small", "fits"].map(|l| self.name(l));
        emit!(self, "br i1 {full}, label %{small}, label %{fits}");
        self.label(small);
        self.want(Wanted::Function(grow));
        let place = if self.stops.contains(&Wanted::Function(grow)) { self.place(array.span, true) } else { String::new() };
        let (grow, convention) = (self.symbol(grow), self.convention(grow));
        emit!(self, "call{convention} void {grow}(ptr {address}, i64 {least}){place}");
        emit!(self, "br label %{fits}");
        self.label(fits);
    }

    /// Adds an item to an array that is known to have room for it.
    fn push(&mut self, args: &[E]) {
        let (array, item) = (self.value(&args[0]), &args[1]);
        let items = self.op(format_args!("load ptr, ptr {array}{}", self.hint(HEADER)));
        let length_at = self.offset(&array, 8);
        let length = self.op(format_args!("load i64, ptr {length_at}{}", self.hint(HEADER)));
        let to = self.item(item.ty, &items, &length);
        if self.is_plain(item.ty) {
            let value = self.value(item);
            self.store(item.ty, &value, &to, NUMBER);
        } else {
            self.write(item, &to);
        }
        let length = self.op(format_args!("add i64 {length}, 1"));
        emit!(self, "store i64 {length}, ptr {length_at}{}", self.hint(HEADER));
        self.note_array(&array, self.size(item.ty));
    }

    /// Has an array say how much it uses, once its length or room at `address` changed.
    fn note_use(&mut self, place: &E, address: &str) {
        if self.mode == Mode::Sized
            && let K::Field(array, i @ 1..) = &place.k
            && let T::Struct(ARRAY, item) = self.p.types.kind(array.ty)
        {
            let (size, array) = (self.size(item[0]), self.op(format_args!("getelementptr i8, ptr {address}, i64 -{}", i * 8)));
            self.note_array(&array, size);
        }
        // How many entries a map has. They change after its memory did.
        if self.mode == Mode::Sized
            && let K::Field(map, 0) = &place.k
            && let T::Struct(MAP, _) = self.p.types.kind(map.ty)
        {
            let fields = self.p.shapes.fields[&map.ty].iter().map(|(name, ty)| (name.text(), *ty)).collect::<Vec<_>>();
            let at = |wanted: &str| fields.iter().position(|(name, _)| *name == wanted).expect("std/core.amy has it");
            let (entries, mask, offsets) = (at("_entries"), at("_mask"), self.layout(map.ty).expect("it is a struct").offsets.clone());
            let T::Ptr(entry) = *self.p.types.kind(fields[entries].1) else { unreachable!("they are behind an address") };
            let field = |g: &mut Self, i: usize, ty: &str| {
                let at = g.op(format_args!("getelementptr i8, ptr {address}, i64 {}", offsets[i] as i64 - offsets[0] as i64));
                g.op(format_args!("load {ty}, ptr {at}"))
            };
            let (items, mask, count) = (field(self, entries, "ptr"), field(self, mask, "i64"), field(self, 0, "i64"));
            self.called.insert("amy_use");
            emit!(self, "call void @amy_useMap(ptr {items}, i64 {mask}, i64 {count}, i64 {})", self.size(entry));
        }
    }

    fn note_array(&mut self, array: &str, size: u64) {
        if self.mode == Mode::Sized {
            self.called.insert("amy_use");
            emit!(self, "call void @amy_use(ptr {array}, i64 {size})");
        }
    }

    /// Whether the values are numbers for LLVM, so that no address or length can be stored as one.
    fn is_plain(&self, ty: Ty) -> bool {
        matches!(self.p.types.kind(ty), T::Int { .. } | T::Float { .. } | T::Bool | T::Enum(_))
    }

    /// Runs a loop in blocks that are short enough to count in bytes, and adds these to the real counters after each.
    /// LLVM handles as many items at a time as fit in a register, and with counters of 64 bits those are two.
    fn count_in_blocks(&mut self, parts @ [cond, ..]: [&E; 3], counter: Option<usize>, counted: &Counted, counters: &[&E], flat: Option<(&Flat, &str)>, end: &str) {
        let [test, start, done] = ["blocks", "block", "counted"].map(|l| self.name(l));
        let stop = self.temporary(I64);
        let counters: Vec<_> = counters.iter().map(|place| (*place, self.temporary(U8))).collect();
        emit!(self, "br label %{test}");
        self.label(test.clone());
        let more = self.value(cond);
        emit!(self, "br i1 {more}, label %{start}, label %{end}");
        self.label(start);
        for (_, small) in &counters {
            emit!(self, "store i8 0, ptr {small}");
        }
        let limit = self.value(counted.limit);
        let first = self.op(format_args!("load i64, ptr {}", self.local(counted.counter)));
        let left = self.op(format_args!("sub i64 {limit}, {first}"));
        // Unsigned, since there is at least one round left, but there may be more than a signed number can say.
        let long = self.op(format_args!("icmp ugt i64 {left}, {BLOCK}"));
        let last = self.op(format_args!("add i64 {first}, {BLOCK}"));
        let last = self.op(format_args!("select i1 {long}, i64 {last}, i64 {limit}"));
        if let Some((flat, slow)) = flat {
            self.check_items(flat, slow, &first, &last);
        }
        emit!(self, "store i64 {last}, ptr {stop}");
        self.code.small = counters.iter().map(|(place, small)| (path(place).expect("counters are variables"), small.clone())).collect();
        self.code.stop = Some(stop);
        // Checked ahead, and `counters` made sure that nothing in the loop changes an array or the counter. LLVM does
        // not see that the end of a block is not after the limit. With these checks it would not vectorise the loop.
        let counts = |index: &E| matches!(index.k, K::Local(l) if l == counted.counter);
        self.code.inside = counted.lookups().iter().filter(|(_, index)| counts(index)).map(|(array, _)| *array as *const E).collect();
        self.round_of(parts, counter, &done, true, flat);
        self.code.inside.clear();
        self.code.stop = None;
        self.code.small.clear();
        self.label(done);
        for (place, small) in &counters {
            let (ty, tag, address) = (self.ll(place.ty), self.tag(place), self.address(place));
            let total = self.op(format_args!("load {ty}, ptr {address}{tag}"));
            let small = self.op(format_args!("load i8, ptr {small}"));
            let more = self.op(format_args!("zext i8 {small} to {ty}"));
            let total = self.op(format_args!("add {ty} {total}, {more}"));
            emit!(self, "store {ty} {total}, ptr {address}{tag}");
        }
        emit!(self, "br label %{test}");
    }

    /// The address of an item of an array. LLVM reads and writes many bytes at once, but single bits one by one, so there a `bool`
    /// is a byte. Elsewhere it is `i1`, which writes the same: LLVM knows most about variables of one bit, and if it could see
    /// that a field is a byte, it would read the other fields only if that one is true, with a jump for each item. The code for
    /// tests says `i1` everywhere, since nothing optimizes it.
    fn item(&mut self, ty: Ty, items: &str, i: &str) -> String {
        let size = self.size(ty);
        let address = self.op(format_args!("getelementptr inbounds [{size} x i8], ptr {items}, i64 {i}"));
        if ty == BOOL && self.mode != Mode::Quick {
            self.code.bytes.insert(address.clone());
        }
        address
    }

    /// Whether an array is an item of another one, as in `field[y][x]`, and the processor is no ARM. Who goes through many rows at once
    /// needs single items of each. As bytes, LLVM would first gather those in a register, which takes longer there.
    fn is_row(&self, mut array: &E) -> bool {
        while let K::Seq(_, inner) | K::Deref(inner) = &array.k {
            array = inner;
        }
        !self.p.target.arm && matches!(array.k, K::Index(..))
    }

    /// Whether a `bool` that goes into an array says something about a number of 64 bits, as in `xs.map(x => x > 500)`, and one after the
    /// other is faster. x86-64 has no instruction to compare two such integers before SSE4.2, and LLVM thinks that it is cheap.
    /// In a browser, it does not pay for two numbers at once.
    fn compares_singly(&self, value: &E) -> bool {
        let web = self.p.target.web();
        let wide = |e: &E| matches!(self.p.types.kind(e.ty), T::Int { bits: 64, .. }) || web && e.ty == F64;
        match &value.k {
            K::Call(_, args) if value.ty == BOOL && (web || self.p.target.basic) => args.iter().any(|arg| wide(arg) && matches!(arg.k, K::Index(..))),
            K::Bin(_, x, _) if value.ty == BOOL && web => wide(x),
            _ => false,
        }
    }

    /// Copies an operand, which for a struct is an address, into memory.
    fn store(&mut self, ty: Ty, value: &str, address: &str, tag: &str) -> String {
        if ty == VOID {
            return String::new();
        }
        if let Some(Layout { size, align, .. }) = self.layout(ty) {
            let (size, align) = (*size, *align);
            self.declare("llvm.memcpy.p0.p0.i64", "void @llvm.memcpy.p0.p0.i64(ptr, ptr, i64, i1)");
            emit!(self, "call void @llvm.memcpy.p0.p0.i64(ptr align {align} {address}, ptr align {align} {value}, i64 {size}, i1 false)");
        } else if self.code.bytes.contains(address) {
            let byte = self.made(&["zext i1 ", value, " to i8"]);
            self.line(&["store i8 ", &byte, ", ptr ", address, tag]);
        } else {
            self.line(&["store ", self.ll(ty), " ", value, ", ptr ", address, tag]);
        }
        String::new()
    }

    /// Generates `e` straight into fresh memory at `to`, which nothing in `e` can observe.
    fn write(&mut self, e: &E, to: &str) -> String {
        self.from(e.span, |g| g.write_here(e, to))
    }

    fn write_here(&mut self, e: &E, to: &str) -> String {
        if self.layout(e.ty).is_some() {
            match &e.k {
                K::Struct(fields) => {
                    for (i, value) in fields {
                        let field = self.field(to, e.ty, *i);
                        self.write(value, &field);
                    }
                    if let T::Struct(ARRAY, item) = self.p.types.kind(e.ty) {
                        self.note_array(to, self.size(item[0]));
                    }
                    return String::new();
                }
                K::Items(items) => {
                    if items.is_empty() {
                        self.declare("llvm.memset.p0.i64", "void @llvm.memset.p0.i64(ptr, i8, i64, i1)");
                        let (size, align) = (self.size(e.ty), self.align(e.ty));
                        emit!(self, "call void @llvm.memset.p0.i64(ptr align {align} {to}, i8 0, i64 {size}, i1 false)");
                    }
                    for (i, item) in (0..).zip(items) {
                        let at = self.offset(to, i * self.size(item.ty));
                        self.write(item, &at);
                    }
                    return String::new();
                }
                K::Null => return self.mark(e.ty, 0, to),
                K::Choice(i, value) => {
                    if self.is_boxed(e.ty, *i) {
                        self.box_value(value, to);
                    } else {
                        self.write(value, to);
                    }
                    if self.own_tag(e.ty).is_some() {
                        self.mark(e.ty, i + 1, to);
                    }
                    return String::new();
                }
                K::Closure(captures) => {
                    for (i, capture) in captures.iter().enumerate() {
                        let field = self.field(to, e.ty, i);
                        // A number it only reads. To the ownership check it is borrowed, so it cannot change meanwhile.
                        let value = match &capture.k {
                            K::Borrow(place, false) if self.p.shapes.fields[&e.ty][i].1 == place.ty => place,
                            _ => capture,
                        };
                        self.write(value, &field);
                    }
                    return String::new();
                }
                K::Str(text) if text.text().len() < 24 => {
                    let mut bytes = [0; 24];
                    bytes[..text.text().len()].copy_from_slice(text.text().as_bytes());
                    bytes[23] = 128 + text.text().len() as u8;
                    for (at, word) in (0..).step_by(8).zip(bytes.as_chunks::<8>().0) {
                        let to = self.offset(to, at);
                        emit!(self, "store i64 {}, ptr {to}", i64::from_ne_bytes(*word));
                    }
                    return String::new();
                }
                K::Str(text) => {
                    let constant = self.string(text.text());
                    emit!(self, "store ptr {constant}, ptr {to}");
                    let length = self.offset(to, 8);
                    emit!(self, "store i64 {}, ptr {length}", text.text().len());
                    let room = self.offset(to, 16);
                    emit!(self, "store i64 0, ptr {room}");
                    return String::new();
                }
                K::Intrinsic(kind @ (Intrinsic::Zero | Intrinsic::Uninit), ty, _) => {
                    // With a sanitizer, whoever reads what nobody filled finds the bytes 0xaa, as in Zig.
                    let byte = match (kind, self.mode) {
                        (Intrinsic::Zero, _) => 0,
                        (_, Mode::Sanitized | Mode::Races) => 0xaa,
                        _ => return String::new(),
                    };
                    self.declare("llvm.memset.p0.i64", "void @llvm.memset.p0.i64(ptr, i8, i64, i1)");
                    emit!(self, "call void @llvm.memset.p0.i64(ptr {to}, i8 {byte}, i64 {}, i1 false)", self.size(*ty));
                    if *kind == Intrinsic::Zero {
                        for (at, null) in self.nulls(*ty) {
                            let at = self.offset(to, at);
                            emit!(self, "store i8 {null}, ptr {at}");
                        }
                    }
                    return String::new();
                }
                K::Call(..) => return self.call(e, Some(to)),
                K::Check(call, error, failed) => return self.check(call, *error, failed, Some(to)),
                K::Catch(body, handler) => return self.catch(body, handler, e.ty, Some(to)),
                K::If(cond, then, other) => return self.branch(cond, then, other, e.ty, Some(to)),
                // What is made in steps, such as a template, is made right where it goes. Nothing reads that before.
                K::Seq(code, value) if matches!(value.k, K::Local(l) if code.iter().any(|e| matches!(e.k, K::Let(made, _) if made == l))) => {
                    let K::Local(l) = value.k else { unreachable!() };
                    self.code.homes.insert(l, to.to_string());
                    self.run(code);
                    return String::new();
                }
                K::Seq(code, value) => {
                    self.run(code);
                    return self.write(value, to);
                }
                _ => {
                    let from = self.address(e);
                    return self.store(e.ty, &from, to, "");
                }
            }
        }
        let value = self.value(e);
        if e.ty == NEVER { String::new() } else { self.store(e.ty, &value, to, "") }
    }

    fn field(&mut self, base: &str, of: Ty, index: usize) -> String {
        self.offset(base, self.layout(of).unwrap().offsets[index])
    }

    fn is_boxed(&self, choice: Ty, i: usize) -> bool {
        self.p.shapes.is_boxed(choice, i)
    }

    /// Whether a value of type `ty` is a choice, and can have its value in a box.
    fn holds_box(&self, ty: Ty) -> bool {
        let ty = self.nullable_union(ty).unwrap_or(ty);
        self.p.types.is_choice(ty) && (0..self.p.shapes.fields[&ty].len()).any(|i| self.is_boxed(ty, i))
    }

    /// The union in a `Union | null`, which is stored in the same way.
    fn nullable_union(&self, ty: Ty) -> Option<Ty> {
        self.p.types.nullable(ty).filter(|inner| self.p.types.is_union(*inner))
    }

    /// Where the tag of a choice is, if the value in it does not write that. The address of a box tells that there is one, a
    /// union has a tag itself, and other values may have a byte that null can use.
    fn own_tag(&self, ty: Ty) -> Option<u64> {
        let Layout { tag, null, .. } = self.layouts[&ty];
        tag.filter(|_| null == 0 && self.nullable_union(ty).is_none())
    }

    /// Whether the choice at `address` is its member `i`.
    fn is_member(&mut self, address: &str, ty: Ty, i: usize) -> String {
        let Layout { tag, null, .. } = self.layouts[&ty];
        let Some(tag) = tag else {
            let value = self.op(format_args!("load ptr, ptr {address}"));
            return self.op(format_args!("icmp ne ptr {value}, null"));
        };
        let tag = self.offset(address, tag);
        let tag = self.op(format_args!("load i8, ptr {tag}"));
        // For a `T | null`, that it is not null. If the value is a union, the tag also says which member that is.
        let nullable = self.p.types.nullable(ty).is_some();
        if nullable { self.op(format_args!("icmp ne i8 {tag}, {null}")) } else { self.op(format_args!("icmp eq i8 {tag}, {}", i + 1)) }
    }

    /// Where the value of the choice at `address` is, which is its member `i`.
    fn member(&mut self, address: &str, ty: Ty, i: usize) -> String {
        if self.is_boxed(ty, i) { self.op(format_args!("load ptr, ptr {address}")) } else { address.to_string() }
    }

    /// Notes at `to` which member a choice is, counting from 1, or that it is null if that is 0.
    fn mark(&mut self, ty: Ty, member: usize, to: &str) -> String {
        let Layout { tag, null, .. } = self.layouts[&ty];
        match tag {
            Some(tag) => {
                let (tag, member) = (self.offset(to, tag), if member == 0 { null as usize } else { member });
                emit!(self, "store i8 {member}, ptr {tag}");
            }
            None => emit!(self, "store ptr null, ptr {to}"),
        }
        String::new()
    }

    /// The bytes that are not 0 in a value of which all is null or empty, and what they are.
    fn nulls(&self, ty: Ty) -> Vec<(u64, u8)> {
        match (self.layout(ty), self.p.types.kind(ty)) {
            (Some(Layout { tag: Some(tag), null: null @ 1.., .. }), _) => vec![(*tag, *null)],
            (Some(layout), T::Struct(..)) => {
                let fields = self.p.shapes.fields[&ty].iter().zip(&layout.offsets);
                fields.flat_map(|((_, field), offset)| self.nulls(*field).into_iter().map(move |(at, null)| (offset + at, null))).collect()
            }
            _ => Vec::new(),
        }
    }

    /// Memory for a box, for what is written at `span`.
    fn take_box(&mut self, size: u64, span: Span) -> String {
        self.want(Wanted::Function(self.p.take_box));
        let place = if self.p.spend.is_some() { self.place(span, true) } else { String::new() };
        self.op(format_args!("call ptr {}(i64 {size}){place}", self.symbol(self.p.take_box)))
    }

    /// Puts a value in a new box, and the address of that at `to`.
    fn box_value(&mut self, value: &E, to: &str) -> String {
        // An error on the way to the value leaves before there is a box to free.
        let ready = value.can_fail().then(|| self.value(value));
        let new = self.take_box(self.size(value.ty), value.span);
        match ready {
            Some(ready) => self.store(value.ty, &ready, &new, ""),
            None => {
                // The address goes first. If the value ends with a call of this function, that is then the last thing it does,
                // and LLVM makes a loop of it: a list of any length can be made like this.
                emit!(self, "store ptr {new}, ptr {to}");
                self.code.boxes.insert(new.clone());
                return self.write(value, &new);
            }
        };
        emit!(self, "store ptr {new}, ptr {to}");
        String::new()
    }

    fn offset(&mut self, base: &str, bytes: u64) -> String {
        if bytes == 0 {
            return base.to_string();
        }
        let name = self.result();
        self.code.body.extend(["getelementptr inbounds i8, ptr ", base, ", i64 "]);
        push_number(&mut self.code.body, bytes);
        self.code.end();
        if self.code.boxes.contains(base) {
            self.code.boxes.insert(name.clone());
        }
        name
    }

    /// Where `e` is stored; a value that is not stored anywhere is given a temporary.
    fn local(&self, l: usize) -> String {
        self.code.homes.get(&l).cloned().unwrap_or_else(|| numbered("%s", l))
    }

    fn address(&mut self, e: &E) -> String {
        self.from(e.span, |g| g.address_here(e))
    }

    fn address_here(&mut self, e: &E) -> String {
        match &e.k {
            K::Local(l) => self.local(*l),
            K::Field(base, i) => {
                let address = self.address(base);
                self.field(&address, base.ty, *i)
            }
            K::Member(base, i) => {
                let address = self.address(base);
                if self.mode == Mode::Sanitized {
                    // The checker made sure of this; see that it did.
                    let present = self.is_member(&address, base.ty, *i);
                    let absent = self.op(format_args!("xor i1 {present}, true"));
                    self.panic_if(&absent, "a value is not what it is known to be", e.span);
                }
                self.member(&address, base.ty, *i)
            }
            K::Deref(borrow) if let K::Table(id) = borrow.k => {
                self.want(Wanted::Table(id));
                format!("@table.{id}")
            }
            K::Deref(view) if self.ll(view.ty) == VIEW => {
                // A stored view starts like the array it borrows from, so it can stand in for one.
                if view.is_place() {
                    return self.address(view);
                }
                let (value, slot) = (self.value(view), self.temporary(view.ty));
                self.store(view.ty, &value, &slot, "");
                slot
            }
            K::Deref(pointer) => self.value(pointer),
            K::Index(base, i) => {
                let row = self.is_row(base);
                let (base, i) = if self.p.types.is_slice(base.ty) {
                    self.checked_index(base, i, e.span)
                } else if let T::Fixed(_, length) = *self.p.types.kind(base.ty) {
                    let (address, at) = (self.address(base), self.value(i));
                    // The checker looked at an index that is known.
                    if !matches!(i.k, K::Int(_)) {
                        let outside = self.op(format_args!("icmp uge i64 {at}, {length}"));
                        self.stop_if(&outside, self.p.outside, &format!("i64 {at}, i64 {length}, i1 false"), e.span);
                    }
                    (address, at)
                } else {
                    (self.value(base), self.value(i))
                };
                let address = self.item(e.ty, &base, &i);
                if row {
                    self.code.bytes.remove(&address);
                }
                address
            }
            K::Seq(code, place) => {
                self.run(code);
                self.address(place)
            }
            _ => self.value(e),
        }
    }

    /// Whether this is a text, or the bytes of one, that is not borrowed. Then it may be short and stored in place.
    fn is_own_text(&self, e: &E) -> bool {
        let mut text = match &e.k {
            K::Field(text, 0) if text.ty == STR => text,
            _ if e.ty == STR => e,
            _ => return false,
        };
        while let K::Seq(_, last) = &text.k {
            text = last;
        }
        !matches!(&text.k, K::Deref(view) if self.ll(view.ty) == VIEW)
    }

    /// Notes the texts that are not borrowed and of which `e` reads single bytes.
    fn scanned(&mut self, e: &E) {
        if let K::Index(bytes, _) = &e.k
            && self.is_own_text(bytes)
            && let Some(text) = text_path(bytes)
            && !self.code.scanned.contains(&text)
        {
            self.code.scanned.push(text);
        }
        e.each(&mut |child| self.scanned(child));
    }

    /// Where the bytes of a text are that is not borrowed, and how many.
    fn own_text(&mut self, text: &E) -> (String, String) {
        let address = self.address(text);
        self.text_at(&address, text)
    }

    /// The same for `text`, which is at this address. See `String` in std/core.amy for how a short one is stored.
    fn text_at(&mut self, address: &str, text: &E) -> (String, String) {
        let room = self.offset(address, 16);
        let room = self.made(&["load i64, ptr ", &room, self.hint(HEADER)]);
        let is_long = self.made(&["icmp sge i64 ", &room, ", 0"]);
        let top = self.made(&["lshr i64 ", &room, ", 56"]);
        let count = self.made(&["and i64 ", &top, ", 127"]);
        let [long, end] = ["long", "text"].map(|l| self.name(l));
        // LLVM has to believe that it knows the answer, or it reads the length before it knows whether there is one. In a
        // short text that was just written, the processor would have to wait for those bytes. Where it takes time to go
        // through a text byte by byte, it is long.
        let is_scanned = text_path(text).is_some_and(|text| self.code.scanned.contains(&text));
        let before = self.code.block.clone();
        self.line(&["br i1 ", &is_long, ", label %", &long, ", label %", &end, self.hint(if is_scanned { LIKELY } else { UNLIKELY })]);
        self.label(long.clone());
        let (items, length) = self.array_at(address, "");
        self.line(&["br label %", &end]);
        self.label(end);
        let items = self.made(&["phi ptr [ ", address, ", %", &before, " ], [ ", &items, ", %", &long, " ]"]);
        (items, self.made(&["phi i64 [ ", &count, ", %", &before, " ], [ ", &length, ", %", &long, " ]"]))
    }

    /// Where the items of an array or a text are that is at this address, and how many.
    fn items_at(&mut self, array: &E, address: &str) -> (String, String) {
        if self.is_own_text(array) {
            return self.text_at(address, array);
        }
        self.array_at(address, self.length(LENGTH))
    }

    /// `known` is what LLVM may rely on about the length.
    fn array_at(&mut self, address: &str, known: &str) -> (String, String) {
        let header = self.hint(HEADER);
        let items = self.made(&["load ptr, ptr ", address, header]);
        let length = self.offset(address, 8);
        (items, self.made(&["load i64, ptr ", &length, header, known]))
    }

    fn view(&mut self, items: &str, length: &str) -> String {
        let half = self.made(&["insertvalue ", VIEW, " poison, ptr ", items, ", 0"]);
        self.made(&["insertvalue ", VIEW, " ", &half, ", i64 ", length, ", 1"])
    }

    /// The address of an array's items and the index, once it is known to be in bounds.
    fn checked_index(&mut self, array: &E, index: &E, span: Span) -> (String, String) {
        let (kind, inside) = (array.ty, self.code.inside.contains(&(array as *const E)));
        let address = self.address(array);
        let i = self.value(index);
        let (items, length) = self.items_at(array, &address);
        if inside {
            return (items, i);
        }
        // Unsigned, so that a negative index is out of bounds as well.
        let outside = self.op(format_args!("icmp uge i64 {i}, {length}"));
        self.stop_if(&outside, self.p.outside, &format!("i64 {i}, i64 {length}, i1 {}", kind == STR), span);
        (items, i)
    }

    /// Generates an argument. Without LLVM to optimize it, a view should not be put together only to be taken apart.
    fn passed(&mut self, e: &E) -> Passed {
        if self.mode != Mode::Quick || self.ll(e.ty) != VIEW {
            return Passed::Whole(self.value(e));
        }
        let (items, length) = match &e.k {
            K::Local(_) | K::Field(..) | K::Index(..) | K::Member(..) | K::Deref(_) => {
                let address = self.address(e);
                self.array_at(&address, "")
            }
            K::Borrow(whole, _) => match &whole.k {
                K::Str(text) => (self.string(text.text()), text.text().len().to_string()),
                K::Deref(view) if view.ty == e.ty => return self.passed(view),
                _ => {
                    let address = self.address(whole);
                    self.items_at(whole, &address)
                }
            },
            K::View(items, length) => (self.value(items), self.value(length)),
            _ => {
                let view = self.value(e);
                self.halves(&view)
            }
        };
        Passed::Halves(items, length)
    }

    fn halves(&mut self, view: &str) -> (String, String) {
        let items = self.made(&["extractvalue ", VIEW, " ", view, ", 0"]);
        (items, self.made(&["extractvalue ", VIEW, " ", view, ", 1"]))
    }

    fn call(&mut self, call: &E, into: Option<&str>) -> String {
        let K::Call(callee, args) = &call.k else { unreachable!("only for calls") };
        let ret = call.ty;
        let mut values: Vec<_> = args.iter().map(|a| (self.ll(a.ty), self.extension(a.ty), self.passed(a))).collect();
        let (mut tail, mut place, mut convention, mut apart) = ("", String::new(), "", "");
        let (mut ways, mut result, mut flat) = (Vec::new(), None, false);
        let (symbol, external, fails) = match callee {
            Callee::Fn(id) if self.code.flat && self.tasks.is_park(*id) => {
                let Passed::Whole(me) = &values[0].2 else { unreachable!("a pointer") };
                self.park(me);
                return String::new();
            }
            Callee::Fn(id) if self.code.flat && self.tasks.is_plain(*id) => {
                self.want(Wanted::Flat(*id));
                (_, place) = self.traced(call, *id, args, into);
                flat = true;
                (self.flat_symbol(*id), false, self.p.functions[*id].fails)
            }
            Callee::Fn(id) => {
                convention = self.convention(*id);
                self.want(Wanted::Function(*id));
                (tail, place) = self.traced(call, *id, args, into);
                apart = if self.stays_apart(*id, args) { " noinline" } else { "" };
                (self.symbol(*id), false, self.p.functions[*id].fails)
            }
            Callee::Extern(id) if self.code.flat && self.p.externs[*id].name.text() == "amy_letWait" => {
                let Passed::Whole(me) = &values[1].2 else { unreachable!("a pointer") };
                self.park(me);
                return String::new();
            }
            Callee::Extern(id) if self.code.flat && self.p.externs[*id].name.text() == "amy_rarely" && matches!(args[0].k, K::Code(id, _) if self.tasks.is_plain(id)) => {
                let K::Code(id, _) = args[0].k else { unreachable!("seen above") };
                self.want(Wanted::Flat(id));
                let symbol = self.flat_symbol(id);
                return self.step(&symbol, None, values.split_off(1), "void".into(), "");
            }
            Callee::Extern(id) => {
                let external = &self.p.externs[*id];
                self.asked.insert(external.module);
                self.called.insert(external.name.text());
                if external.noticeable {
                    let flush = self.symbol(self.p.flush);
                    self.want(Wanted::Function(self.p.flush));
                    emit!(self, "call void {flush}()");
                }
                if let (Some(spend), Some(kind), Some((_, _, Passed::Whole(size)))) = (self.p.spend, spending(external.name.text()), values.last()) {
                    self.want(Wanted::Function(spend));
                    let place = self.place(call.span, false);
                    emit!(self, "call void {}(i64 {kind}, i64 {size}){place}", self.symbol(spend));
                }
                let (passed, returned) = self.ways(&external.params, ret);
                ways = external.params.iter().copied().zip(passed).collect();
                result = returned;
                let name = if !self.late.is_empty() && external.name.text() == "dlsym" { "amy.dlsym" } else { external.name.text() };
                (if external.variadic { format!("({}, ...) @{name}", self.fixed(&ways, &result).join(", ")) } else { format!("@{name}") }, true, false)
            }
            Callee::Kept => {
                let (_, _, Passed::Whole(function)) = values.remove(0) else { unreachable!("not a view") };
                let block = self.op(format_args!("load ptr, ptr {function}"));
                let code = self.op(format_args!("load ptr, ptr {block}"));
                if self.stops.contains(&Wanted::Any(borrowed(self.p, args[0].ty))) {
                    place = self.place(call.span, false);
                }
                // It finds what it took in its block.
                values.push(("ptr", "", Passed::Whole(block)));
                (code, false, false)
            }
            Callee::Pending(_) => unreachable!("resolved by the checker"),
        };
        let mut list = match (into, &result) {
            (Some(to), None) => ["ptr ", to].concat(),
            (Some(to), Some(Way::Address)) => format!("{} {to}", self.returned_to(ret)),
            _ => String::new(),
        };
        if flat {
            return self.step(&symbol, into, values, self.returned(ret, fails), &place);
        }
        for (i, (ty, extension, value)) in values.into_iter().enumerate() {
            let before = if list.is_empty() { "" } else { ", " };
            if let Some((of, Some(way))) = ways.get(i) {
                let Passed::Whole(address) = value else { unreachable!("only views have two halves") };
                let passed = self.pass_struct(*of, way, &address);
                list.extend([before, &passed]);
            } else if ty == VIEW {
                let (items, length) = match value {
                    Passed::Whole(view) => self.halves(&view),
                    Passed::Halves(items, length) => (items, length),
                };
                list.extend([before, "ptr ", &items, ", i64 ", &length]);
            } else {
                let Passed::Whole(value) = value else { unreachable!("only views have two halves") };
                list.extend([before, ty, if external { extension } else { "" }, " ", &value]);
            }
        }
        let extension = if external { self.extension(ret) } else { "" };
        if let (Some(way @ Way::Registers(_)), Some(to)) = (&result, into) {
            let (returned, room) = (way.returned(), self.room_for_c(ret));
            let value = self.op(format_args!("call {returned} {symbol}({list})"));
            emit!(self, "store {returned} {value}, ptr {room}");
            return self.store(ret, &room, to, "");
        }
        let returned = self.returned(ret, fails);
        if returned == "void" {
            self.line(&[tail, "call", convention, " void ", &symbol, "(", &list, ")", apart, &place]);
            if ret == NEVER {
                self.terminate(format_args!("unreachable"));
            }
            return String::new();
        }
        self.made(&[tail, "call", convention, extension, " ", &returned, " ", &symbol, "(", &list, ")", apart, &place])
    }

    /// Calls a function that can wait. If it did, this one returns, and calls it again to go on: see `steps.rs`. That one knows by then
    /// what it was passed.
    fn step(&mut self, symbol: &str, into: Option<&str>, values: Vec<(&str, &str, Passed)>, returned: String, place: &str) -> String {
        let mut all: Vec<(&str, String)> = into.map(|to| ("ptr", to.to_string())).into_iter().collect();
        for (ty, _, value) in values {
            match value {
                Passed::Halves(items, length) => all.extend([("ptr", items), ("i64", length)]),
                Passed::Whole(view) if ty == VIEW => {
                    let (items, length) = self.halves(&view);
                    all.extend([("ptr", items), ("i64", length)]);
                }
                Passed::Whole(value) => all.push((ty, value)),
            }
        }
        self.code.names += 1;
        let n = self.code.names;
        let before = std::mem::take(&mut self.code.block);
        emit!(self, "br label %call.{n}");
        self.label(format!("call.{n}"));
        let mut list = format!("ptr {BELOW}");
        for (ty, value) in all {
            let given = self.op(format_args!("phi {ty} [ {value}, %{before} ], [ poison, %resume.{n} ]"));
            list.extend([", ", ty, " ", &given]);
        }
        let value = if returned == "void" {
            self.line(&["call void ", symbol, "(", &list, ")", place]);
            String::new()
        } else {
            self.made(&["call ", &returned, " ", symbol, "(", &list, ")", place])
        };
        let state = self.op(format_args!("load i32, ptr {BELOW}"));
        let waits = self.op(format_args!("icmp ne i32 {state}, 0"));
        emit!(self, "br i1 {waits}, label %away.{n}, label %on.{n}");
        self.away(n);
        value
    }

    /// Waits until somebody goes on with the task `me`.
    fn park(&mut self, me: &str) {
        self.code.names += 1;
        let n = self.code.names;
        let since = self.debug.is_some().then(|| self.op(format_args!("add i64 0, 0{PARKS}")));
        emit!(self, "br label %away.{n}");
        self.away(n);
        if let Some(since) = since {
            let since = self.op(format_args!("add i64 {since}, 0{PARKED}"));
            self.op(format_args!("getelementptr i8, ptr {me}, i64 0{PARKED} {since}"));
        }
    }

    fn away(&mut self, n: u32) {
        self.label(format!("away.{n}"));
        let nothing = if self.code.returned == "void" { "ret void".into() } else { format!("ret {} poison", self.code.returned) };
        emit!(self, "{nothing}");
        self.label(format!("on.{n}"));
    }

    /// Whether a call stays one although LLVM would build the function in, as it does with whatever is called once. The top
    /// level runs once, so outside of its loops that saves nothing, and LLVM takes over ten times as long for a function that is
    /// four times as long (#64). An arrow function has to be built in, or the variables that it uses stay in memory.
    fn stays_apart(&mut self, id: usize, args: &[E]) -> bool {
        let once = self.mode.is_fast() && self.code.id.is_none() && self.code.loops.is_empty();
        let is_arrow = |arg: &E| match self.p.types.kind(arg.ty) {
            T::Ref(of) | T::Mut(of) => self.is_around(*of),
            _ => self.is_around(arg.ty),
        };
        if !once || self.wish(id) == Some(Intrinsic::Inline) || args.iter().any(is_arrow) {
            return false;
        }
        self.code.single += 1;
        self.code.single > BUILT_IN
    }

    fn value_or_write(&mut self, e: &E, into: Option<&str>) -> String {
        match into {
            Some(to) => self.write(e, to),
            None => self.value(e),
        }
    }

    /// With `into`, each side writes its struct there instead of producing an operand.
    fn branch(&mut self, cond: &E, then: &E, other: &E, ty: Ty, into: Option<&str>) -> String {
        // Programs without other threads do not even have what is only for them.
        match cond.k {
            K::Intrinsic(Intrinsic::Threaded, ..) => return self.value_or_write(if self.threaded() { then } else { other }, into),
            K::Intrinsic(Intrinsic::Stack, ..) => return self.value_or_write(if self.code.flat { other } else { then }, into),
            _ => {}
        }
        let cond = self.value(cond);
        let [yes, no] = ["then", "else"].map(|l| self.name(l));
        let hint = if self.is_seldom(then) { self.hint(UNLIKELY) } else { "" };
        emit!(self, "br i1 {cond}, label %{yes}, label %{no}{hint}");
        self.label(yes);
        let a = self.value_or_write(then, into);
        self.meet(a, no, other, ty, into)
    }

    fn catch(&mut self, body: &E, handler: &E, ty: Ty, into: Option<&str>) -> String {
        let label = self.name("catch");
        self.code.handlers.push(label.clone());
        let a = self.value_or_write(body, into);
        self.code.handlers.pop();
        self.meet(a, label, handler, ty, into)
    }

    /// Ends one of two ways to a value, whose operand is `a`, and generates the other one at the label `no`.
    fn meet(&mut self, a: String, no: String, other: &E, ty: Ty, into: Option<&str>) -> String {
        let end = self.name("end");
        let after_yes = self.code.block.clone();
        emit!(self, "br label %{end}");
        self.label(no);
        let b = self.value_or_write(other, into);
        let after_no = self.code.block.clone();
        emit!(self, "br label %{end}");
        self.label(end);
        if ty == VOID || ty == NEVER || into.is_some() {
            return String::new();
        }
        // A side that never finishes produces no operand, but the phi still lists it.
        let operand = |v: String| if v.is_empty() { "poison".to_string() } else { v };
        let (ty, a, b) = (self.ll(ty), operand(a), operand(b));
        self.op(format_args!("phi {ty} [ {a}, %{after_yes} ], [ {b}, %{after_no} ]"))
    }

    fn unary(&mut self, op: UnOp, ty: Ty, value: &str) -> String {
        let (float, ty) = (self.p.types.is_float(ty), self.ll(ty));
        match op {
            UnOp::Neg if float => self.op(format_args!("fneg {ty} {value}")),
            UnOp::Neg => self.op(format_args!("sub {ty} 0, {value}")),
            UnOp::Not | UnOp::BitNot => self.op(format_args!("xor {ty} {value}, -1")),
        }
    }

    /// `divisor` is the right operand, inspected to skip checks a constant makes pointless.
    fn binary(&mut self, op: BinOp, x: &str, y: &str, divisor: &E, span: Span) -> String {
        use BinOp::*;
        let ty = divisor.ty;
        let ll = self.ll(ty);
        let float = self.p.types.is_float(ty);
        let signed = self.p.types.is_signed(ty);
        let instruction = match op {
            Add => "add",
            Sub => "sub",
            Mul => "mul",
            Div | Rem if !float => return self.divide(op, x, y, divisor, span),
            Div => "div",
            Rem => "rem",
            And => "and",
            Or => "or",
            Xor => "xor",
            Shl | Shr => {
                // The amount wraps at the type's width, as in JavaScript.
                let mask = self.p.types.int_range(ty).1.count_ones() + signed as u32 - 1;
                let amount = self.op(format_args!("and {ll} {y}, {mask}"));
                let shift = if op == Shl { "shl" } else if signed { "ashr" } else { "lshr" };
                return self.op(format_args!("{shift} {ll} {x}, {amount}"));
            }
            Eq | Ne | Lt | Le | Gt | Ge => {
                let test = match op {
                    Eq => "eq",
                    Ne => "ne",
                    Lt => "lt",
                    Le => "le",
                    Gt => "gt",
                    _ => "ge",
                };
                if float {
                    // `!=` is the one comparison that holds when an operand is NaN.
                    let order = if op == Ne { 'u' } else { 'o' };
                    return self.op(format_args!("fcmp {order}{test} {ll} {x}, {y}"));
                }
                let sign = if matches!(op, Eq | Ne) || ty == BOOL { "" } else if signed { "s" } else { "u" };
                return self.op(format_args!("icmp {sign}{test} {ll} {x}, {y}"));
            }
        };
        let kind = if float { "f" } else { "" };
        self.op(format_args!("{kind}{instruction} {ll} {x}, {y}"))
    }

    /// LLVM leaves dividing by zero, and the minimum by -1, undefined. Here the first panics and
    /// the second wraps like every other overflow.
    fn divide(&mut self, op: BinOp, x: &str, y: &str, divisor: &E, span: Span) -> String {
        let ll = self.ll(divisor.ty);
        let signed = self.p.types.is_signed(divisor.ty);
        let name = match (op, signed) {
            (BinOp::Div, true) => "sdiv",
            (BinOp::Div, false) => "udiv",
            (_, true) => "srem",
            (_, false) => "urem",
        };
        let constant = if let K::Int(n) = divisor.k { Some(n) } else { None };
        if constant.is_none_or(|n| n == 0) {
            let zero = self.op(format_args!("icmp eq {ll} {y}, 0"));
            self.panic_if(&zero, "Division by zero", span);
        }
        if !signed || constant.is_some_and(|n| n != -1) {
            return self.op(format_args!("{name} {ll} {x}, {y}"));
        }
        let minus_one = self.op(format_args!("icmp eq {ll} {y}, -1"));
        let safe = self.op(format_args!("select i1 {minus_one}, {ll} 1, {ll} {y}"));
        let result = self.op(format_args!("{name} {ll} {x}, {safe}"));
        let wrapped = if op == BinOp::Div { self.op(format_args!("sub {ll} 0, {x}")) } else { "0".into() };
        self.op(format_args!("select i1 {minus_one}, {ll} {wrapped}, {ll} {result}"))
    }

    fn cast(&mut self, value: &str, from: Ty, to: Ty) -> String {
        let (a, b) = (self.ll(from), self.ll(to));
        let signed = from != BOOL && self.p.types.is_signed(from);
        let bits = |t: &str| t[1..].parse::<u32>().unwrap_or(0);
        let instruction = match (self.p.types.is_float(from), self.p.types.is_float(to)) {
            _ if a == b => return value.to_string(),
            _ if a == "ptr" => "ptrtoint",
            (true, true) => if a == "float" { "fpext" } else { "fptrunc" },
            (false, true) => if signed { "sitofp" } else { "uitofp" },
            (true, false) => {
                // Saturates, and sends NaN to zero; plain `fptosi` is undefined out of range.
                let sign = if self.p.types.is_signed(to) { "s" } else { "u" };
                let suffix = if a == "float" { "f32" } else { "f64" };
                let intrinsic = format!("llvm.fpto{sign}i.sat.{b}.{suffix}");
                self.declare(&intrinsic, &format!("{b} @{intrinsic}({a})"));
                return self.op(format_args!("call {b} @{intrinsic}({a} {value})"));
            }
            (false, false) if bits(a) > bits(b) => "trunc",
            (false, false) => if signed { "sext" } else { "zext" },
        };
        self.op(format_args!("{instruction} {a} {value} to {b}"))
    }
}
