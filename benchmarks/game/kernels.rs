//! See kernels.amy.
use std::hint::black_box;
use std::time::{Duration, Instant};

const SAMPLES: usize = 31;

fn measure(name: &str, items: usize, mut work: impl FnMut() -> f64) {
    let mut check = 0.0;
    let warm = Instant::now() + Duration::from_millis(100);
    while Instant::now() < warm {
        check = work();
    }
    let mut line = String::new();
    for _ in 0..SAMPLES {
        let start = Instant::now();
        check = work();
        let time = start.elapsed().as_nanos();
        line += &format!(" {}", time as f64 / items as f64);
    }
    println!("{name} {check}{line}");
}

struct Random(u64);
impl Random {
    fn next(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as f64 / 9007199254740992.0
    }
}

fn math(random: &mut Random) {
    let (n, rounds) = (4096, 50);
    let (mut angles, mut xs, mut ys) = (vec![], vec![], vec![]);
    for _ in 0..n {
        angles.push(random.next() * 12.0 - 6.0);
        xs.push(random.next() * 100.0 + 0.5);
        ys.push(random.next() * 100.0 - 50.0);
    }
    measure("math.sin-cos", n * rounds, || {
        let mut sum = 0.0;
        for _ in 0..rounds {
            for a in &angles {
                sum += f64::sin(*a) + f64::cos(*a);
            }
        }
        sum
    });
    measure("math.atan2", n * rounds, || {
        let mut sum = 0.0;
        for _ in 0..rounds {
            for i in 0..n {
                sum += f64::atan2(ys[i], xs[i]);
            }
        }
        sum
    });
    measure("math.sqrt", n * rounds, || {
        let mut sum = 0.0;
        for _ in 0..rounds {
            for x in &xs {
                sum += f64::sqrt(*x);
            }
        }
        sum
    });
    measure("math.rotate", n * rounds, || {
        let mut sum = 0.0;
        for _ in 0..rounds {
            for i in 0..n {
                let (s, c) = (angles[i].sin(), angles[i].cos());
                sum += (xs[i] * c - ys[i] * s) * (xs[i] * s + ys[i] * c);
            }
        }
        sum
    });
}

fn fill_all<T: Copy>(name: &str, items: &mut [T], size: usize, make: impl Fn(usize) -> T, read: impl Fn(T) -> f64) {
    let total = items.len() * size;
    let rounds = if total > 1000000 { 1 } else { 20000000 / total };
    measure(&format!("fill.{name}.{total}.zero"), total * rounds, || {
        let mut sum = 0.0;
        for r in 0..rounds {
            // Or else the compiler fills it only once.
            black_box(&mut *items).fill(make(0));
            sum += read(items[r % items.len()]);
        }
        sum
    });
    measure(&format!("fill.{name}.{total}.changing"), total * rounds, || {
        let mut sum = 0.0;
        for r in 0..rounds {
            black_box(&mut *items).fill(make(r % 100 + 1));
            sum += read(items[r % items.len()]);
        }
        sum
    });
}

fn fill() {
    for total in [15360, 1048576, 134217728] {
        fill_all("u8", &mut vec![1u8; total], 1, |n| n as u8, |x| x as f64);
        fill_all("u32", &mut vec![1u32; total / 4], 4, |n| (n as u32).wrapping_mul(0x010203), |x| x as f64);
        fill_all("f64", &mut vec![1f64; total / 8], 8, |n| n as f64 * 1.5, |x| x);
    }
}

#[derive(Clone)]
struct Weapon {
    damage: i64,
    cooldown: i64,
    #[allow(dead_code)]
    spread: f64,
    #[allow(dead_code)]
    range: f64,
}
const DEFAULT: Weapon = Weapon { damage: 0, cooldown: 12, spread: 0.25, range: 20.0 };
static WEAPONS: [Weapon; 8] = [
    Weapon { damage: 9, cooldown: 7, spread: 0.5, range: 1.5 },
    Weapon { damage: 8, ..DEFAULT },
    Weapon { damage: 24, cooldown: 27, spread: 0.75, ..DEFAULT },
    Weapon { damage: 3, cooldown: 2, ..DEFAULT },
    Weapon { damage: 11, ..DEFAULT },
    Weapon { damage: 40, cooldown: 60, range: 9.0, ..DEFAULT },
    Weapon { damage: 5, spread: 1.5, ..DEFAULT },
    Weapon { damage: 100, cooldown: 200, ..DEFAULT },
];
fn damage(i: usize) -> i64 {
    WEAPONS[i].damage + WEAPONS[i].cooldown
}

fn tables(random: &mut Random) {
    let (n, rounds) = (4096usize, 200usize);
    let picks: Vec<usize> = (0..n).map(|_| (random.next() * 8.0) as usize).collect();
    measure("tables.in-order", n * rounds, || {
        let mut sum = 0;
        for r in 0..rounds {
            for i in 0..n {
                sum += damage(i + r & 7);
            }
        }
        sum as f64
    });
    measure("tables.random", n * rounds, || {
        let mut sum = 0;
        for _ in 0..rounds {
            for pick in &picks {
                sum += damage(*pick);
            }
        }
        sum as f64
    });
    let mut made = vec![DEFAULT; n];
    measure("tables.defaults", n * rounds, || {
        for r in 0..rounds {
            for i in 0..n {
                made[i] = Weapon { damage: (i + r) as i64, ..DEFAULT };
            }
        }
        (made[picks[0]].damage + made[n - 1].cooldown) as f64
    });
    measure("tables.explicit", n * rounds, || {
        for r in 0..rounds {
            for i in 0..n {
                made[i] = Weapon { damage: (i + r) as i64, cooldown: 12, spread: 0.25, range: 20.0 };
            }
        }
        (made[picks[0]].damage + made[n - 1].cooldown) as f64
    });
}

fn clock() {
    measure("clock.read", 100000, || {
        let mut last = Instant::now();
        for _ in 0..100000 {
            last = black_box(Instant::now());
        }
        black_box(last);
        1.0
    });
    for wait in [1u64, 5, 16] {
        let mut line = format!("clock.sleep-{wait} {wait}");
        for _ in 0..(1600 / wait).min(300) {
            let start = Instant::now();
            std::thread::sleep(Duration::from_millis(wait));
            line += &format!(" {}", start.elapsed().as_nanos() as i64 - wait as i64 * 1000000);
        }
        println!("{line}");
    }
    let mut line = String::from("clock.pace-5 5");
    let mut next = Instant::now();
    for _ in 0..300 {
        next += Duration::from_millis(5);
        std::thread::sleep(next.saturating_duration_since(Instant::now()));
        line += &format!(" {}", next.elapsed().as_nanos());
    }
    println!("{line}");
}

struct Voice {
    samples: Vec<f32>,
    position: usize,
    left: f32,
    right: f32,
}

fn mix(voices: &mut [Voice], block: &mut [f32]) {
    block.fill(0.0);
    let frames = block.len() / 2;
    for voice in voices {
        let mut done = 0;
        while done < frames {
            let count = (voice.samples.len() - voice.position).min(frames - done);
            let from = &voice.samples[voice.position..voice.position + count];
            for (to, x) in block[done * 2..].chunks_exact_mut(2).zip(from) {
                to[0] += x * voice.left;
                to[1] += x * voice.right;
            }
            done += count;
            voice.position += count;
            if voice.position == voice.samples.len() {
                voice.position = 0;
            }
        }
    }
    for x in block {
        *x = if *x > 1.0 { 1.0 } else if *x < -1.0 { -1.0 } else { *x };
    }
}

fn audio() {
    for count in [1usize, 8, 32] {
        for frames in [128, 512] {
            let mut voices = Vec::new();
            for v in 0..count {
                let samples = (0..48000 + v * 100).map(|i| ((i * (v + 3)) % 200) as f32 - 100.0).map(|x| x / 1600.0).collect();
                let (volume, pan) = (0.5 + v as f64 / 64.0, v as f64 / 32.0 - 0.5);
                let left = if pan <= 0.0 { 1.0 } else { 1.0 - pan };
                let right = if pan >= 0.0 { 1.0 } else { 1.0 + pan };
                voices.push(Voice { samples, position: 0, left: (volume * left) as f32, right: (volume * right) as f32 });
            }
            let mut block = vec![0f32; frames * 2];
            let (mut line, mut sum) = (String::new(), 0i64);
            for i in 0..6000 {
                let start = Instant::now();
                mix(&mut voices, &mut block);
                let time = start.elapsed().as_nanos();
                for x in &block {
                    sum += (x * 32767.0) as i64;
                }
                if i >= 1000 {
                    line += &format!(" {time}");
                }
            }
            println!("audio.{count}.{frames} {sum}{line}");
        }
    }
}

fn errors(path: &str) {
    let mut worst: Vec<(String, f64)> = Vec::new();
    for line in std::fs::read_to_string(path).unwrap().lines() {
        let parts: Vec<&str> = line.split(' ').collect();
        let [x, y, want] = [1, 2, 3].map(|i| parts[i].parse::<f64>().unwrap());
        let got = match parts[0] {
            "sin" => x.sin(),
            "cos" => x.cos(),
            "tan" => x.tan(),
            "asin" => x.asin(),
            "acos" => x.acos(),
            "atan" => x.atan(),
            "atan2" => x.atan2(y),
            "sqrt" => x.sqrt(),
            "pow" => x.powf(y),
            "exp" => x.exp(),
            "log" => x.ln(),
            _ => x.hypot(y),
        };
        let off = if got == want { 0.0 } else { (got - want).abs() / want.abs().max(f64::MIN_POSITIVE) * 4503599627370496.0 };
        if worst.last().is_none_or(|w| w.0 != parts[0]) {
            worst.push((parts[0].into(), 0.0));
        }
        let last = worst.last_mut().unwrap();
        last.1 = last.1.max(off);
    }
    for (name, off) in worst {
        println!("errors.{name} 0 {off}");
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let mut random = Random(args[2].parse().unwrap());
    match args[1].as_str() {
        "math" => math(&mut random),
        "fill" => fill(),
        "tables" => tables(&mut random),
        "clock" => clock(),
        "audio" => audio(),
        _ => errors(&args[3]),
    }
}
