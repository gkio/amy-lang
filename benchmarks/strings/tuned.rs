// Writes the digits by hand instead of with `write!`, and allocates each text once.
fn push(word: &mut Vec<u8>, mut n: i64) {
    let mut digits = [0; 20];
    let mut at = digits.len();
    loop {
        at -= 1;
        digits[at] = b'0' + (n % 10) as u8;
        n /= 10;
        if n == 0 { break; }
    }
    word.extend_from_slice(&digits[at..]);
}
fn main() {
    let mut words: Vec<String> = Vec::with_capacity(3000000);
    for i in 0..3000000i64 {
        let mut word = Vec::with_capacity(16);
        word.extend_from_slice(b"user-");
        push(&mut word, i % 1000);
        word.push(b':');
        push(&mut word, i);
        words.push(String::from_utf8(word).unwrap());
    }
    let (mut bytes, mut matches) = (0, 0);
    for word in &words {
        bytes += word.len();
        if word.starts_with("user-42") { matches += 1; }
    }
    println!("{bytes} {matches}");
}
