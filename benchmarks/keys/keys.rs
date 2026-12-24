use std::collections::HashMap;
#[derive(PartialEq, Eq, Hash)]
struct Place { x: i64, y: i64 }
fn main() {
    let mut visits: HashMap<Place, i64> = HashMap::new();
    let mut state: i64 = 1;
    for _ in 0..4000000 {
        state = (state.wrapping_mul(1103515245).wrapping_add(12345)) & 0x7FFFFFFF;
        *visits.entry(Place { x: (state >> 8) % 200, y: (state >> 16) % 200 }).or_insert(0) += 1;
    }
    let mut sum = 0;
    for x in 0..200 { for y in 0..200 { sum += visits.get(&Place { x, y }).copied().unwrap_or(0) * (x * 3 + y); } }
    println!("{} {}", visits.len(), sum);
}
