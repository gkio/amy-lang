use std::fmt::Write;
fn main() {
    let mut words: Vec<String> = Vec::new();
    for i in 0..3000000i64 {
        let mut word = String::new();
        write!(word, "user-{}:{}", i % 1000, i).unwrap();
        words.push(word);
    }
    let (mut bytes, mut matches) = (0, 0);
    for word in &words {
        bytes += word.len();
        if &word[0..7] == "user-42" { matches += 1; }
    }
    println!("{bytes} {matches}");
}
