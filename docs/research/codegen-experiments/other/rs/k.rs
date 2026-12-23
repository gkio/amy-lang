#![crate_type="lib"]
#[no_mangle] pub fn sum(a:&[i32],n:usize)->i32{let mut s=0i32;for i in 0..n{s=s.wrapping_add(a[i]);}s}
#[no_mangle] pub fn add(a:&mut [i32],b:&[i32],n:usize){for i in 0..n{a[i]=a[i].wrapping_add(b[i]);}}
#[no_mangle] pub fn add_ovf(a:&mut [i32],b:&[i32],n:usize){for i in 0..n{a[i]=a[i]+b[i];}}
#[no_mangle] pub fn opt_box(x:Option<Box<i32>>)->i32{match x{Some(b)=>*b,None=>0}}
#[no_mangle] pub fn opt_ref<'a>(x:Option<&'a i32>)->Option<&'a i32>{x}
#[no_mangle] pub fn opt_bool(x:Option<bool>)->i32{match x{Some(true)=>1,Some(false)=>2,None=>3}}
#[no_mangle] pub fn mkbox(x:i32)->Box<i32>{Box::new(x)}
