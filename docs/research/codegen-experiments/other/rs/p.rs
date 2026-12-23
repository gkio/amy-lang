#![crate_type="lib"]
#[no_mangle] pub fn pos(a:&[i32],m:i32)->Option<usize>{a.iter().position(|&x|x==m)}
#[no_mangle] pub fn sum_f(a:&[f64])->f64{a.iter().sum()}
#[no_mangle] pub fn ind(a:&[i32],ix:&[u32])->i32{let mut s=0i32;for &i in ix{s=s.wrapping_add(a[i as usize]);}s}
