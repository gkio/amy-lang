fn main() {
    let text = std::fs::read_to_string(std::env::args().nth(1).unwrap()).unwrap();

    let mut found = 0;
    let mut at = text.find("the");
    while let Some(here) = at {
        found += 1;
        at = text[here + 1..].find("the").map(|next| here + 1 + next);
    }
    println!("{found}");

    println!("{}", text.replace("an", "the").len());

    let words: Vec<String> = text[..20000000].split(' ').map(String::from).collect();
    let mut longest = 0;
    for word in &words {
        if word.len() > longest {
            longest = word.len();
        }
    }
    println!("{}\n{longest}", words.len());
}
