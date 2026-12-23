gen(){ # name align assume range bodycheck n
cat <<L
define i64 @$1(ptr noalias noundef readonly captures(none) $2 %a, i64 noundef $4 %la, i64 noundef $4 %n) nounwind nofree nosync {
entry:
  $3
  br label %head
head:
  %i = phi i64 [ 0, %entry ], [ %i2, %next ]
  %c = icmp ult i64 %i, $6
  br i1 %c, label %body, label %none
body:
$5
  %p = getelementptr inbounds nuw i32, ptr %a, i64 %i
  %v = load i32, ptr %p, align 4
  %e = icmp eq i32 %v, 2147483647
  br i1 %e, label %found, label %next
next:
  %i2 = add nuw nsw i64 %i, 1
  br label %head
found:
  ret i64 %i
none:
  ret i64 -1
oob:
  call void @panic2(i64 0, i64 %la)
  unreachable
}
L
}
CK='  %ok = icmp ult i64 %i, %la
  br i1 %ok, label %go, label %oob
go:'
AS='%sz = shl nuw nsw i64 %la, 2
  call void @llvm.assume(i1 true) ["align"(ptr %a, i64 4), "dereferenceable"(ptr %a, i64 %sz)]'
R='range(i64 0, 2305843009213693952)'
echo 'target datalayout = "e-m:o-p270:32:32-p271:32:32-p272:64:64-i64:64-i128:128-n32:64-S128-Fn32"
target triple = "arm64-apple-macosx15.0.0"
declare void @llvm.assume(i1)
declare void @panic2(i64, i64) cold noreturn nounwind memory(inaccessiblemem: readwrite)'
gen f_len_plain "" "" "" "" %la
gen f_len_align_assume "align 4" "$AS" "" "" %la
gen f_len_range_assume "" "$AS" "$R" "" %la
gen f_len_all "align 4" "$AS" "$R" "" %la
gen f_n_ck_all "align 4" "$AS" "$R" "$CK" %n
gen f_n_ck_noassume "align 4" "" "$R" "$CK" %n
gen f_len_ck_all "align 4" "$AS" "$R" "$CK" %la
