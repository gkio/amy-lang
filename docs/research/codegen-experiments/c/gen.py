#!/usr/bin/env python3
"""Generate one .ll per formulation. Naive frontend style: allocas + header-tested loop.
Kernels: sum: s += a[i];  add: a[i] += b[i]."""
import sys, pathlib
out = pathlib.Path(sys.argv[1]); out.mkdir(exist_ok=True)
HDR = '''target datalayout = "e-m:o-p270:32:32-p271:32:32-p272:64:64-i64:64-i128:128-n32:64-S128-Fn32"
target triple = "arm64-apple-macosx15.0.0"
%S = type { ptr, i64 }
'''
PANIC = {  # decl, call(idx,len)
 'plain':   ('declare void @panic0() cold noreturn nounwind', 'call void @panic0()'),
 'inacc':   ('declare void @panic0() cold noreturn nounwind memory(inaccessiblemem: readwrite)', 'call void @panic0()'),
 'trap':    ('declare void @llvm.trap()', 'call void @llvm.trap()'),
 'args':    ('declare void @panic2(i64, i64) cold noreturn nounwind', 'call void @panic2(i64 {i}, i64 {l})'),
 'args_inacc': ('declare void @panic2(i64, i64) cold noreturn nounwind memory(inaccessiblemem: readwrite)', 'call void @panic2(i64 {i}, i64 {l})'),
 'site':    ('declare void @panic1(i32) cold noreturn nounwind memory(inaccessiblemem: readwrite)', 'call void @panic1(i32 {site})'),
 'cleanup': ('declare void @free(ptr)\ndeclare void @panic0() cold noreturn nounwind memory(inaccessiblemem: readwrite)', 'call void @free(ptr %keep)\n  call void @panic0()'),
}
V = {}
def gen(name, kern='sum', idx='i64', loopcmp='ult', inc='nuw nsw', chk='ult', panic='plain', hdr='val',
        noalias=True, assume=False, n='param', split=False, elt='i32', fm='', ovf=None, meta=None, tail='', hattr='dereferenceable(16)'):
    """hdr: val=(ptr,len) by value; once=load header once at entry; reload=load ptr+len each access"""
    L = []; e = L.append
    na = 'noalias ' if noalias else ''
    arrs = ['a'] if kern=='sum' else ['a','b']
    P = PANIC[panic]
    decls = {P[0]}
    if hdr=='val':
        params = ', '.join(f'ptr {na}noundef %{x}, i64 noundef %{x}len' for x in arrs)
    else:
        params = ', '.join(f'ptr {na}noundef {hattr} %{x}h' for x in arrs)
    if panic=='cleanup': params += ', ptr %keep'
    ret = elt if kern=='sum' else 'void'
    e(f'define {ret} @{name}({params}, i64 noundef %n64) nounwind {{')
    e('entry:')
    e(f'  %i.a = alloca {idx}')
    if kern=='sum': e(f'  %s.a = alloca {elt}'); e(f'  store {elt} {"0.0" if elt=="double" else "0"}, ptr %s.a')
    e(f'  store {idx} 0, ptr %i.a')
    if hdr=='once':
        for x in arrs:
            e(f'  %{x} = load ptr, ptr %{x}h'); e(f'  %{x}lp = getelementptr inbounds %S, ptr %{x}h, i64 0, i32 1'); e(f'  %{x}len = load i64, ptr %{x}lp')
    nv = '%alen' if n=='len' else '%n64'
    if idx=='i32':
        e(f'  %n = trunc i64 {nv} to i32'); nv='%n'
    if assume:
        decls.add('declare void @llvm.assume(i1)')
        for x in arrs: e(f'  %as{x} = icmp ule i64 %n64, %{x}len'); e(f'  call void @llvm.assume(i1 %as{x})')
    if split:
        decls.add('declare i64 @llvm.umin.i64(i64, i64)')
        cur='%n64'
        for x in arrs: e(f'  %m{x} = call i64 @llvm.umin.i64(i64 {cur}, i64 %{x}len)'); cur=f'%m{x}'
        nv=cur
    e('  br label %head'); e('head:')
    e(f'  %i = load {idx}, ptr %i.a'); e(f'  %c = icmp {loopcmp} {idx} %i, {nv}')
    e('  br i1 %c, label %body, label %exit'); e('body:')
    if idx=='i32':
        e(f'  %ix = {"zext" if loopcmp=="ult" else "sext"} i32 %i to i64')
    else: e('  %ix = add i64 %i, 0')
    pb=[]
    k=0
    for x in arrs:
        if hdr=='reload':
            al, nas = (', !alias.scope !1', ', !noalias !1') if meta=='scope' else (('',)*2)
            tb = ', !tbaa !10' if meta=='tbaa' else ''
            inv = ', !invariant.load !20' if meta=='invariant' else ''
            e(f'  %{x} = load ptr, ptr %{x}h{al}{tb}{inv}'); e(f'  %{x}lp = getelementptr inbounds %S, ptr %{x}h, i64 0, i32 1'); e(f'  %{x}len = load i64, ptr %{x}lp{al}{tb}{inv}')
        if chk and not split:
            if chk=='ult': e(f'  %ok{x} = icmp ult i64 %ix, %{x}len')
            else:
                e(f'  %o1{x} = icmp sge i64 %ix, 0'); e(f'  %o2{x} = icmp slt i64 %ix, %{x}len'); e(f'  %ok{x} = and i1 %o1{x}, %o2{x}')
            e(f'  br i1 %ok{x}, label %cont{x}, label %oob{x}')
            pb += [f'oob{x}:', '  '+P[1].format(i='%ix', l=f'%{x}len', site=k), '  unreachable']; k+=1
            e(f'cont{x}:')
        e(f'  %{x}p = getelementptr inbounds nuw {elt}, ptr %{x}, i64 %ix')
        dtb = ', !tbaa !11' if meta=='tbaa' else (', !noalias !1' if meta=='scope' else '')
        e(f'  %{x}v = load {elt}, ptr %{x}p{dtb}')
    if kern=='sum':
        e(f'  %s = load {elt}, ptr %s.a')
        if ovf:
            decls.add('declare {i32, i1} @llvm.sadd.with.overflow.i32(i32, i32)')
            e('  %so = call {i32, i1} @llvm.sadd.with.overflow.i32(i32 %s, i32 %av)'); e('  %s2 = extractvalue {i32, i1} %so, 0'); e('  %of = extractvalue {i32, i1} %so, 1')
            e('  br i1 %of, label %ovf, label %cs'); pb += ['ovf:', '  '+P[1].format(i='0', l='0', site=9), '  unreachable']; e('cs:')
        else: e(f'  %s2 = {"fadd "+fm if elt=="double" else "add"} {elt} %s, %av')
        e(f'  store {elt} %s2, ptr %s.a')
    else:
        e(f'  %r = {"fadd "+fm if elt=="double" else "add"} {elt} %av, %bv')
        e(f'  store {elt} %r, ptr %ap{dtb}')
    if inc=='checked':
        decls.add('declare {i32, i1} @llvm.sadd.with.overflow.i32(i32, i32)')
        e('  %io = call {i32, i1} @llvm.sadd.with.overflow.i32(i32 %i, i32 1)'); e('  %i2 = extractvalue {i32, i1} %io, 0'); e('  %iof = extractvalue {i32, i1} %io, 1')
        e('  br i1 %iof, label %iovf, label %ci'); pb += ['iovf:', '  '+P[1].format(i='0', l='0', site=8), '  unreachable']; e('ci:')
    else: e(f'  %i2 = add {inc} {idx} %i, 1')
    e(f'  store {idx} %i2, ptr %i.a'); e('  br label %head'); e('exit:')
    if split:
        e(f'  %short = icmp ult i64 {nv}, %n64'); e('  br i1 %short, label %oob, label %ret'); e('oob:')
        e('  '+PANIC['args_inacc'][1].format(i=nv, l=nv)); decls.discard(P[0]); decls.add(PANIC['args_inacc'][0]); e('  unreachable'); e('ret:')
    if kern=='sum': e(f'  %r = load {elt}, ptr %s.a'); e(f'  ret {elt} %r')
    else: e('  ret void')
    L += pb; e('}')
    md = {'scope': '!1 = !{!2}\n!2 = distinct !{!2, !3, !"slice headers"}\n!3 = distinct !{!3, !"glang"}\n',
          'tbaa': '!10 = !{!12, !12, i64 0}\n!11 = !{!13, !13, i64 0}\n!12 = !{!"slice header", !14, i64 0}\n!13 = !{!"i32", !14, i64 0}\n!14 = !{!"glang tbaa"}\n',
          'invariant': '!20 = !{}\n'}.get(meta, '')
    (out/f'{name}.ll').write_text(HDR + '\n'.join(sorted(decls)) + '\n' + '\n'.join(L) + '\n' + md)
    V[name] = (kern, hdr, elt, panic=='cleanup')

# ---- sum ----
gen('s_nocheck', chk=None)
gen('s_ult_panic0')
gen('s_ult_panicargs', panic='args')
gen('s_ult_trap', panic='trap')
gen('s_n_is_len', n='len')
gen('s_i64_slt_2cmp', loopcmp='slt', inc='nsw', chk='signed')
gen('s_i64_slt_ult', loopcmp='slt', inc='nsw')
gen('s_i64_slt_ult_wrap', loopcmp='slt', inc='')
gen('s_i32_nsw_sext', idx='i32', loopcmp='slt', inc='nsw')
gen('s_i32_wrap_sext', idx='i32', loopcmp='slt', inc='')
gen('s_i32_checkedinc', idx='i32', loopcmp='slt', inc='checked')
gen('s_i32_checkedinc_args', idx='i32', loopcmp='slt', inc='checked', panic='args')
gen('s_u32_nuw_zext', idx='i32', loopcmp='ult', inc='nuw')
gen('s_u32_wrap_zext', idx='i32', loopcmp='ult', inc='')
gen('s_reload', hdr='reload')
gen('s_reload_args', hdr='reload', panic='args')
gen('s_assume', assume=True)
gen('s_split', split=True)
gen('s_nocheck_ovf', chk=None, ovf=True)
gen('s_ult_ovf', ovf=True)
gen('s_f64_strict', elt='double')
gen('s_f64_reassoc', elt='double', fm='reassoc nsz contract')
AL='align 8 dereferenceable(16)'
gen('s_reload_align', hdr='reload', hattr=AL)
# ---- add ----
gen('a_reload_align', 'add', hdr='reload', panic='inacc', hattr=AL)
gen('a_reload_align_ro', 'add', hdr='reload', panic='inacc', hattr=AL+' readonly captures(none)')
gen('a_reload_align_args', 'add', hdr='reload', panic='args', hattr=AL)
gen('a_reload_align_plain', 'add', hdr='reload', panic='plain', hattr=AL)
gen('a_reload_align_mayalias', 'add', hdr='reload', panic='inacc', hattr=AL, noalias=False)
gen('a_reload_align_mayalias_scope', 'add', hdr='reload', panic='inacc', hattr=AL, noalias=False, meta='scope')
gen('a_reload_align_mayalias_tbaa', 'add', hdr='reload', panic='inacc', hattr=AL, noalias=False, meta='tbaa')
gen('a_reload_noattr_mayalias_scope', 'add', hdr='reload', panic='inacc', hattr='', noalias=False, meta='scope')
gen('a_reload_noattr_mayalias_inv', 'add', hdr='reload', panic='inacc', hattr='', noalias=False, meta='invariant')
gen('a_reload_align_mayalias_inv', 'add', hdr='reload', panic='inacc', hattr=AL, noalias=False, meta='invariant')
gen('a_once_align_scope', 'add', hdr='once', panic='inacc', hattr=AL)
gen('a_once_mayalias', 'add', hdr='once', panic='inacc', hattr='', noalias=False)
gen('a_nocheck', 'add', chk=None)
gen('a_nocheck_mayalias', 'add', chk=None, noalias=False)
gen('a_plain', 'add')
gen('a_inacc', 'add', panic='inacc')
gen('a_site', 'add', panic='site')
gen('a_trap', 'add', panic='trap')
gen('a_args', 'add', panic='args')
gen('a_args_inacc', 'add', panic='args_inacc')
gen('a_cleanup', 'add', panic='cleanup')
gen('a_inacc_mayalias', 'add', panic='inacc', noalias=False)
gen('a_n_is_alen_plain', 'add', n='len')
gen('a_n_is_alen_inacc', 'add', n='len', panic='inacc')
gen('a_once_inacc', 'add', hdr='once', panic='inacc')
gen('a_reload_inacc', 'add', hdr='reload', panic='inacc')
gen('a_reload_scope', 'add', hdr='reload', panic='inacc', meta='scope')
gen('a_reload_tbaa', 'add', hdr='reload', panic='inacc', meta='tbaa')
gen('a_reload_invariant', 'add', hdr='reload', panic='inacc', meta='invariant')
gen('a_2cmp_inacc', 'add', loopcmp='slt', inc='nsw', chk='signed', panic='inacc')
gen('a_i32_nsw_inacc', 'add', idx='i32', loopcmp='slt', inc='nsw', panic='inacc')
gen('a_i32_wrap_inacc', 'add', idx='i32', loopcmp='slt', inc='', panic='inacc')
gen('a_i32_checkedinc_inacc', 'add', idx='i32', loopcmp='slt', inc='checked', panic='inacc')
gen('a_u32_nuw_inacc', 'add', idx='i32', loopcmp='ult', inc='nuw', panic='inacc')
gen('a_u32_wrap_inacc', 'add', idx='i32', loopcmp='ult', inc='', panic='inacc')
gen('a_assume_plain', 'add', assume=True)
gen('a_split', 'add', split=True)

def ct(e): return 'double' if e=='double' else 'int'
c = ['#include <stdint.h>', 'typedef struct{void*p;int64_t n;}S;']
rows = []
for nme,(k,h,e,cl) in V.items():
    r = ct(e) if k=='sum' else 'void'
    ks = ', void*' if cl else ''
    if k=='sum': sig = '(void*,int64_t%s,int64_t)'%ks if h=='val' else '(S*%s,int64_t)'%ks
    else: sig = '(void*,int64_t,void*,int64_t%s,int64_t)'%ks if h=='val' else '(S*,S*%s,int64_t)'%ks
    c.append(f'{r} {nme}{sig};')
    kk = ', KEEP' if cl else ''
    if k=='sum': call = f'{nme}(A, N{kk}, N)' if h=='val' else f'{nme}(&HA{kk}, N)'
    else: call = f'{nme}(A, N, B, N{kk}, N)' if h=='val' else f'{nme}(&HA, &HB{kk}, N)'
    rows.append(f'  ROW("{nme}", {call})')
(out/'table.h').write_text('\n'.join(c)+'\n#define ROWS \\\n'+' \\\n'.join(rows)+'\n')
