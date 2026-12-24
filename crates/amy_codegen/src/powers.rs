//! Powers of ten for printing floating-point numbers, worked out exactly with large integers.

/// The first 128 bits of 10^-292 up to 10^324, rounded up.
pub fn powers_of_ten() -> Vec<u128> {
    // Dividing by ten again and again and rounding down is as exact as dividing once.
    let mut small = power_of_two(1152);
    let mut powers: Vec<u128> = (0..292).map(|_| { divide_by_ten(&mut small); leading_bits(&small) }).collect();
    powers.reverse();
    let mut large = power_of_two(160);
    powers.extend((0..=324).map(|_| { let bits = leading_bits(&large); multiply_by_ten(&mut large); bits }));
    powers
}

/// A large integer: its value in base 2^32, lowest digit first and without zeros at the end.
type Large = Vec<u32>;

fn power_of_two(n: usize) -> Large {
    let mut large = vec![0; n / 32];
    large.push(1 << (n % 32));
    large
}

fn multiply_by_ten(large: &mut Large) {
    let mut carry = 0;
    for digit in large.iter_mut() {
        let product = *digit as u64 * 10 + carry;
        *digit = product as u32;
        carry = product >> 32;
    }
    if carry > 0 {
        large.push(carry as u32);
    }
}

fn divide_by_ten(large: &mut Large) {
    let mut rest = 0;
    for digit in large.iter_mut().rev() {
        let part = rest << 32 | *digit as u64;
        *digit = (part / 10) as u32;
        rest = part % 10;
    }
    if large.last() == Some(&0) {
        large.pop();
    }
}

/// The first 128 bits of an integer that has more, rounded up.
fn leading_bits(large: &Large) -> u128 {
    let (rest, top) = large.split_at(large.len() - 4);
    let (&next, rest) = rest.split_last().expect("more than 128 bits");
    let top = top.iter().rev().fold(0, |bits, digit| bits << 32 | *digit as u128);
    let missing = top.leading_zeros();
    let next = (next as u64) << missing;
    let exact = next as u32 == 0 && rest.iter().all(|digit| *digit == 0);
    (top << missing | (next >> 32) as u128) + !exact as u128
}

#[test]
fn powers_are_exact_or_just_above() {
    let powers = powers_of_ten();
    assert_eq!(powers.len(), 617);
    assert_eq!(powers[292], 1 << 127);
    assert_eq!(powers[292 + 1], 10 << 124);
    assert_eq!(powers[292 + 38], 10u128.pow(38) << 1);
    // 1/10 is 0.000110011..., with a 1 rounded up at the end.
    assert_eq!(powers[292 - 1], 0xCCCC_CCCC_CCCC_CCCC_CCCC_CCCC_CCCC_CCCD);
}
