// Emits sum_i32 / matmul_f64 / fib as a Mach-O .o through cranelift-object.
// usage: clifkern <none|speed> <out.o> <iters>   prints median in-process compile µs
use cranelift_codegen::ir::{condcodes::IntCC, types::*, AbiParam, InstBuilder, MemFlagsData, Signature, BlockArg};
use cranelift_codegen::settings::{self, Configurable};
use cranelift_codegen::{ir, Context};
use cranelift_frontend::{FunctionBuilder, FunctionBuilderContext};
use cranelift_module::{default_libcall_names, Linkage, Module};
use cranelift_object::{ObjectBuilder, ObjectModule};
use std::time::Instant;

fn build(opt: &str) -> (Vec<u8>, f64) {
    let mut fb = settings::builder();
    fb.set("opt_level", opt).unwrap();
    fb.set("is_pic", "true").unwrap();
    fb.set("enable_verifier", "false").unwrap();
    let isa = cranelift_native::builder().unwrap().finish(settings::Flags::new(fb)).unwrap();
    let t0 = Instant::now();
    let mut m = ObjectModule::new(ObjectBuilder::new(isa, "k", default_libcall_names()).unwrap());
    let ptr = m.target_config().pointer_type();
    let cc = m.target_config().default_call_conv;
    let fcfg = m.target_config();
    let mut fcx = FunctionBuilderContext::new();
    let fl = MemFlagsData::trusted();

    // i32 sum_i32(ptr, i64 n)
    let mut sig = Signature::new(cc);
    sig.params.extend([AbiParam::new(ptr), AbiParam::new(I64)]);
    sig.returns.push(AbiParam::new(I32));
    let id = m.declare_function("sum_i32", Linkage::Export, &sig).unwrap();
    let mut cx = Context::new();
    cx.func.signature = sig;
    {
        let mut b = FunctionBuilder::new(&mut cx.func, &mut fcx);
        let (e, h, body, x) = (b.create_block(), b.create_block(), b.create_block(), b.create_block());
        b.append_block_params_for_function_params(e);
        b.append_block_param(h, I64); b.append_block_param(h, I32); b.append_block_param(x, I32);
        b.switch_to_block(e);
        let (a, n) = (b.block_params(e)[0], b.block_params(e)[1]);
        let z = b.ins().iconst(I64, 0); let zs = b.ins().iconst(I32, 0);
        b.ins().jump(h, &[BlockArg::Value(z), BlockArg::Value(zs)]);
        b.switch_to_block(h);
        let (i, s) = (b.block_params(h)[0], b.block_params(h)[1]);
        let c = b.ins().icmp(IntCC::SignedLessThan, i, n);
        b.ins().brif(c, body, &[], x, &[BlockArg::Value(s)]);
        b.switch_to_block(body);
        let off = b.ins().ishl_imm(i, 2); let p = b.ins().iadd(a, off);
        let v = b.ins().load(I32, fl, p, 0);
        let s2 = b.ins().iadd(s, v); let i2 = b.ins().iadd_imm_s(i, 1);
        b.ins().jump(h, &[BlockArg::Value(i2), BlockArg::Value(s2)]);
        b.switch_to_block(x); let r = b.block_params(x)[0]; b.ins().return_(&[r]);
        b.seal_all_blocks(); b.finalize(fcfg);
    }
    m.define_function(id, &mut cx).unwrap(); m.clear_context(&mut cx);

    // void matmul_f64(ptr a, ptr b, ptr c, i64 n)  c[i][j] += a[i][k]*b[k][j], naive ijk
    let mut sig = Signature::new(cc);
    sig.params.extend([AbiParam::new(ptr), AbiParam::new(ptr), AbiParam::new(ptr), AbiParam::new(I64)]);
    let id = m.declare_function("matmul_f64", Linkage::Export, &sig).unwrap();
    cx.func.signature = sig;
    {
        let mut b = FunctionBuilder::new(&mut cx.func, &mut fcx);
        let e = b.create_block();
        let bl: Vec<ir::Block> = (0..8).map(|_| b.create_block()).collect();
        // 0 ih,1 ibody,2 jh,3 jbody,4 kh,5 kbody,6 kend,7 exit ; latches folded
        let (ih, ib, jh, jb, kh, kb, ke, ex) = (bl[0], bl[1], bl[2], bl[3], bl[4], bl[5], bl[6], bl[7]);
        let il = b.create_block();
        b.append_block_params_for_function_params(e);
        for x in [ih, jh] { b.append_block_param(x, I64); }
        b.append_block_param(kh, I64); b.append_block_param(kh, F64); b.append_block_param(ke, F64);
        b.switch_to_block(e);
        let ps = b.block_params(e).to_vec(); let (a, bb, c, n) = (ps[0], ps[1], ps[2], ps[3]);
        let z = b.ins().iconst(I64, 0);
        b.ins().jump(ih, &[BlockArg::Value(z)]);
        b.switch_to_block(ih); let i = b.block_params(ih)[0];
        let t = b.ins().icmp(IntCC::SignedLessThan, i, n); b.ins().brif(t, ib, &[], ex, &[]);
        b.switch_to_block(ib); let inn = b.ins().imul(i, n); b.ins().jump(jh, &[BlockArg::Value(z)]);
        b.switch_to_block(jh); let j = b.block_params(jh)[0];
        let t = b.ins().icmp(IntCC::SignedLessThan, j, n); b.ins().brif(t, jb, &[], il, &[]);
        b.switch_to_block(jb); let f0 = b.ins().f64const(0.0);
        b.ins().jump(kh, &[BlockArg::Value(z), BlockArg::Value(f0)]);
        b.switch_to_block(kh); let (k, s) = (b.block_params(kh)[0], b.block_params(kh)[1]);
        let t = b.ins().icmp(IntCC::SignedLessThan, k, n);
        b.ins().brif(t, kb, &[], ke, &[BlockArg::Value(s)]);
        b.switch_to_block(kb);
        let ia = b.ins().iadd(inn, k); let ia = b.ins().ishl_imm(ia, 3); let pa = b.ins().iadd(a, ia);
        let kn = b.ins().imul(k, n); let ib_ = b.ins().iadd(kn, j); let ib_ = b.ins().ishl_imm(ib_, 3); let pb = b.ins().iadd(bb, ib_);
        let va = b.ins().load(F64, fl, pa, 0); let vb = b.ins().load(F64, fl, pb, 0);
        let mu = b.ins().fmul(va, vb); let s2 = b.ins().fadd(s, mu); let k2 = b.ins().iadd_imm_s(k, 1);
        b.ins().jump(kh, &[BlockArg::Value(k2), BlockArg::Value(s2)]);
        b.switch_to_block(ke); let r = b.block_params(ke)[0];
        let ic = b.ins().iadd(inn, j); let ic = b.ins().ishl_imm(ic, 3); let pc = b.ins().iadd(c, ic);
        b.ins().store(fl, r, pc, 0); let j2 = b.ins().iadd_imm_s(j, 1);
        b.ins().jump(jh, &[BlockArg::Value(j2)]);
        b.switch_to_block(il); let i2 = b.ins().iadd_imm_s(i, 1); b.ins().jump(ih, &[BlockArg::Value(i2)]);
        b.switch_to_block(ex); b.ins().return_(&[]);
        b.seal_all_blocks(); b.finalize(fcfg);
    }
    m.define_function(id, &mut cx).unwrap(); m.clear_context(&mut cx);

    // i64 fib(i64)
    let mut sig = Signature::new(cc);
    sig.params.push(AbiParam::new(I64)); sig.returns.push(AbiParam::new(I64));
    let id = m.declare_function("fib", Linkage::Export, &sig).unwrap();
    cx.func.signature = sig;
    {
        let f = m.declare_func_in_func(id, &mut cx.func);
        let mut b = FunctionBuilder::new(&mut cx.func, &mut fcx);
        let (e, base, rec) = (b.create_block(), b.create_block(), b.create_block());
        b.append_block_params_for_function_params(e);
        b.switch_to_block(e); let n = b.block_params(e)[0];
        let c = b.ins().icmp_imm_s(IntCC::SignedLessThan, n, 2);
        b.ins().brif(c, base, &[], rec, &[]);
        b.switch_to_block(base); b.ins().return_(&[n]);
        b.switch_to_block(rec);
        let n1 = b.ins().iadd_imm_s(n, -1); let c1 = b.ins().call(f, &[n1]); let r1 = b.inst_results(c1)[0];
        let n2 = b.ins().iadd_imm_s(n, -2); let c2 = b.ins().call(f, &[n2]); let r2 = b.inst_results(c2)[0];
        let r = b.ins().iadd(r1, r2); b.ins().return_(&[r]);
        b.seal_all_blocks(); b.finalize(fcfg);
    }
    m.define_function(id, &mut cx).unwrap(); m.clear_context(&mut cx);
    let bytes = m.finish().emit().unwrap();
    (bytes, t0.elapsed().as_secs_f64() * 1e6)
}
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let n: usize = a[3].parse().unwrap();
    let mut ts: Vec<f64> = vec![]; let mut out = vec![];
    for _ in 0..n { let (b, t) = build(&a[1]); out = b; ts.push(t); }
    std::fs::write(&a[2], &out).unwrap();
    let first = ts[0]; ts.sort_by(|x, y| x.total_cmp(y));
    println!("opt={} first={:.0}us median={:.0}us min={:.0}us n={}", a[1], first, ts[n / 2], ts[0], n);
}
