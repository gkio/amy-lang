fn digits(n: i64) -> i64 {
    let mut buffer = [0u8; 24];
    let (mut at, mut rest) = (24usize, n);
    loop {
        at -= 1;
        buffer[at] = (rest % 10 + 48) as u8;
        rest /= 10;
        if rest == 0 { break; }
    }
    let mut sum = 0i64;
    for i in at..24 { sum = sum * 3 + buffer[i] as i64 - 48; }
    sum & 0xFFFF
}
fn main() { let mut total = 0; for i in 0..30000000i64 { total += digits(i * 7919); } println!("{total}"); }
