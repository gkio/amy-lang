//! The replay of examples/dungeon.amy, function by function. It has to print the same.
use std::f64::consts::PI;
use std::fmt::Write;
use std::time::Instant;

#[derive(Clone, Copy, PartialEq)]
enum Effect { Stab, Shot, Blast, Hurt, Death }

struct Weapon { name: &'static str, damage: i64, cooldown: i64, spread: f64, range: f64, effect: Effect }
const WEAPON: Weapon = Weapon { name: "", damage: 0, cooldown: 12, spread: 0.12, range: 20.0, effect: Effect::Shot };
static WEAPONS: [Weapon; 3] = [
    Weapon { name: "knife", damage: 9, cooldown: 7, spread: 0.5, range: 1.4, effect: Effect::Stab },
    Weapon { name: "pistol", damage: 8, ..WEAPON },
    Weapon { name: "shotgun", damage: 24, cooldown: 27, spread: 0.3, effect: Effect::Blast, ..WEAPON },
];

struct Kind { sign: u8, health: i64, speed: f64, damage: i64, pause: i64, color: u8, art: [&'static str; 8] }
const KIND: Kind = Kind { sign: 0, health: 20, speed: 0.045, damage: 4, pause: 24, color: 160, art: [""; 8] };
static KINDS: [Kind; 3] = [
    Kind { sign: b'b', health: 8, speed: 0.09, damage: 2, pause: 15, color: 141, art: ["#      #", "##    ##", "### ####", "########", " ##oo## ", "  ####  ", "   ##   ", "        "] },
    Kind { sign: b'i', art: [" #    # ", " ###### ", " #o##o# ", " ###### ", "# #### #", "########", "  ####  ", " ##  ## "], ..KIND },
    Kind { sign: b'o', health: 60, speed: 0.03, damage: 11, pause: 36, color: 71, art: ["  ####  ", " #o##o# ", " ###### ", "##=##=##", "########", "########", " ###### ", " ##  ## "] },
];

static LEVEL: [&str; 16] = [
    "########################",
    "#@....i#.......#...i...#",
    "#......#..b....#.......#",
    "#...%..#.......%.......#",
    "#...%......%...........#",
    "#...%.b#...%...%..o....#",
    "#......#.......#.......#",
    "####.###..i....####.####",
    "#..............b.......#",
    "#..b...%%%%............#",
    "#......%..%.....%%.....#",
    "#......%.......%%....i.#",
    "#..i...%..%........b...#",
    "#......%%%%...o........#",
    "#......................#",
    "########################",
];

struct Monster { kind: usize, x: f64, y: f64, health: i64, wait: i64, hurt: i64 }

#[derive(Clone, Copy)]
struct Wish { ahead: i64, turn: i64, fire: bool, weapon: i64 }
const WISH: Wish = Wish { ahead: 0, turn: 0, fire: false, weapon: -1 };

const TURNS: i64 = 512;
const GRID: f64 = 65536.0;

struct World {
    x: f64, y: f64, facing: i64,
    health: i64, score: i64, weapon: usize, cooldown: i64,
    fired: i64, struck: i64,
    monsters: Vec<Monster>,
    effects: Vec<Effect>,
    sines: Vec<f64>, random: u32,
}

impl World {
    fn new(seed: u32) -> World {
        let sines = (0..TURNS).map(|i| ((i as f64 / TURNS as f64 * 2.0 * PI).sin() * 1e9).round() / 1e9).collect();
        let mut world = World { x: 0.0, y: 0.0, facing: 0, health: 100, score: 0, weapon: 1, cooldown: 0, fired: 99, struck: 99, monsters: vec![], effects: vec![], sines, random: seed * 2 + 1 };
        for (row, line) in LEVEL.iter().enumerate() {
            for (column, sign) in line.bytes().enumerate() {
                let (x, y) = (column as f64 + 0.5, row as f64 + 0.5);
                if sign == b'@' {
                    (world.x, world.y) = (x, y);
                }
                if let Some(kind) = KINDS.iter().position(|k| k.sign == sign) {
                    world.monsters.push(Monster { kind, x, y, health: KINDS[kind].health, wait: 0, hurt: 0 });
                }
            }
        }
        world
    }

    fn ahead(&self) -> f64 { self.sines[((self.facing + TURNS / 4) % TURNS) as usize] }
    fn aside(&self) -> f64 { self.sines[self.facing as usize] }
    fn over(&self) -> bool { self.health <= 0 || self.monsters.is_empty() }

    fn step(&mut self, wish: Wish) {
        self.effects.clear();
        if self.cooldown > 0 {
            self.cooldown -= 1;
        }
        self.fired += 1;
        self.struck += 1;
        self.facing = (self.facing + wish.turn * 5 + TURNS) % TURNS;
        let pace = wish.ahead as f64 * 0.11;
        self.walk(pace * self.ahead(), pace * self.aside());
        if wish.weapon >= 0 && wish.weapon < WEAPONS.len() as i64 {
            self.weapon = wish.weapon as usize;
        }
        if wish.fire && self.cooldown == 0 {
            self.fire();
        }
        for i in 0..self.monsters.len() {
            self.move_monster(i);
        }
    }

    fn walk(&mut self, dx: f64, dy: f64) {
        if !is_wall(self.x + dx * 2.5, self.y) {
            self.x = on_grid(self.x + dx);
        }
        if !is_wall(self.x, self.y + dy * 2.5) {
            self.y = on_grid(self.y + dy);
        }
    }

    fn fire(&mut self) {
        let weapon = &WEAPONS[self.weapon];
        self.cooldown = weapon.cooldown;
        self.fired = 0;
        self.effects.push(weapon.effect);
        let mut nearest = weapon.range;
        let mut target = None;
        for (i, monster) in self.monsters.iter().enumerate() {
            let (dx, dy) = (monster.x - self.x, monster.y - self.y);
            let depth = dx * self.ahead() + dy * self.aside();
            let side = (dy * self.ahead() - dx * self.aside()).abs();
            if depth > 0.0 && depth < nearest && side < 0.3 + depth * weapon.spread * 0.5 && self.sees(dx, dy) {
                nearest = depth;
                target = Some(i);
            }
        }
        let Some(target) = target else { return };
        let damage = weapon.damage + self.chance(5);
        let monster = &mut self.monsters[target];
        monster.hurt = 4;
        monster.health -= damage;
        if monster.health > 0 {
            return;
        }
        self.score += KINDS[monster.kind].health;
        self.effects.push(Effect::Death);
        self.monsters.swap_remove(target);
    }

    fn move_monster(&mut self, i: usize) {
        let monster = &mut self.monsters[i];
        let kind = &KINDS[monster.kind];
        if monster.wait > 0 {
            monster.wait -= 1;
        }
        if monster.hurt > 0 {
            monster.hurt -= 1;
        }
        let (mx, my, wait) = (monster.x, monster.y, monster.wait);
        let (dx, dy) = (self.x - mx, self.y - my);
        let distance = dx.hypot(dy);
        if distance > 9.0 || !self.sees(-dx, -dy) {
            return;
        }
        if distance > 0.9 {
            let monster = &mut self.monsters[i];
            let x = on_grid(mx + dx / distance * kind.speed);
            let y = on_grid(my + dy / distance * kind.speed);
            if !is_wall(x, monster.y) {
                monster.x = x;
            }
            if !is_wall(monster.x, y) {
                monster.y = y;
            }
        } else if wait == 0 {
            self.monsters[i].wait = kind.pause;
            self.health -= kind.damage + self.chance(3);
            self.struck = 0;
            self.effects.push(Effect::Hurt);
        }
    }

    fn sees(&self, dx: f64, dy: f64) -> bool {
        let steps = (dx.hypot(dy) * 4.0).floor();
        let mut i = 1.0;
        while i < steps {
            if is_wall(self.x + dx * i / steps, self.y + dy * i / steps) {
                return false;
            }
            i += 1.0;
        }
        true
    }

    fn chance(&mut self, limit: i64) -> i64 {
        self.random = scramble(self.random);
        (self.random >> 1) as i64 % limit
    }
}

fn scramble(x: u32) -> u32 {
    let a = x ^ (x << 13);
    let b = a ^ (a >> 17);
    b ^ (b << 5)
}

fn on_grid(x: f64) -> f64 { (x * GRID).round() / GRID }

fn tile(column: i64, row: i64) -> u8 {
    if row < 0 || row >= LEVEL.len() as i64 || column < 0 || column >= LEVEL[0].len() as i64 {
        return b'#';
    }
    LEVEL[row as usize].as_bytes()[column as usize]
}

fn is_wall(x: f64, y: f64) -> bool {
    let sign = tile(x.floor() as i64, y.floor() as i64);
    sign == b'#' || sign == b'%'
}

const WIDE: f64 = 0.66;
const HIGH: f64 = 0.38;
const GUN: [&str; 4] = ["  __  ", " |  | ", " |  | ", "/|  |\\"];
const BROWNS: [i64; 6] = [137, 131, 95, 94, 58, 52];

struct Seen { monster: usize, depth: f64, side: f64 }

struct Screen { columns: usize, rows: usize, signs: Vec<u8>, inks: Vec<u8>, papers: Vec<u8>, depth: Vec<f64> }

impl Screen {
    fn new(columns: usize, rows: usize) -> Screen {
        let blank = vec![32; columns * rows];
        Screen { columns, rows, signs: blank.clone(), inks: blank.clone(), papers: blank, depth: vec![0.0; columns] }
    }

    fn draw(&mut self, world: &World) {
        self.signs.fill(b' ');
        self.inks.fill(15);
        self.papers.fill(235);
        let sky = self.columns * (self.rows / 2);
        self.papers[..sky].fill(17);
        self.depth.fill(1000.0);
        for column in 0..self.columns {
            self.wall(world, column);
        }
        self.monsters(world);
        self.status(world);
    }

    fn wall(&mut self, world: &World, column: usize) {
        let across = (2.0 * column as f64 / self.columns as f64 - 1.0) * WIDE;
        let dx = world.ahead() - world.aside() * across;
        let dy = world.aside() + world.ahead() * across;
        let step_x = if dx == 0.0 { 1e30 } else { (1.0 / dx).abs() };
        let step_y = if dy == 0.0 { 1e30 } else { (1.0 / dy).abs() };
        let mut x = world.x.floor() as i64;
        let mut y = world.y.floor() as i64;
        let mut next_x = (if dx < 0.0 { world.x - x as f64 } else { x as f64 + 1.0 - world.x }) * step_x;
        let mut next_y = (if dy < 0.0 { world.y - y as f64 } else { y as f64 + 1.0 - world.y }) * step_y;
        let mut distance = 0.0;
        let mut side = 0;
        let mut sign = tile(x, y);
        while sign != b'#' && sign != b'%' {
            if next_x < next_y {
                distance = next_x;
                next_x += step_x;
                x += if dx < 0.0 { -1 } else { 1 };
                side = 0;
            } else {
                distance = next_y;
                next_y += step_y;
                y += if dy < 0.0 { -1 } else { 1 };
                side = 2;
            }
            sign = tile(x, y);
        }
        let distance = f64::max(distance, 0.05);
        self.depth[column] = distance;
        let half = f64::min(self.columns as f64 * HIGH / distance, self.rows as f64) / 2.0;
        let middle = self.rows as f64 / 2.0;
        let top = f64::max((middle - half).floor(), 0.0) as usize;
        let bottom = f64::min((middle + half).floor(), self.rows as f64) as usize;
        let dark = f64::min(distance * 1.6, 14.0) as i64 + side;
        let paper = (if sign == b'#' { 252 - dark } else { BROWNS[(f64::min(distance / 2.5, 4.0) as i64 + side / 2) as usize] }) as u8;
        for row in top..bottom {
            self.papers[row * self.columns + column] = paper;
        }
    }

    fn monsters(&mut self, world: &World) {
        let mut order = Vec::new();
        for (i, monster) in world.monsters.iter().enumerate() {
            let (dx, dy) = (monster.x - world.x, monster.y - world.y);
            let depth = dx * world.ahead() + dy * world.aside();
            if depth > 0.3 {
                order.push(Seen { monster: i, depth, side: (dy * world.ahead() - dx * world.aside()) / depth });
            }
        }
        order.sort_by(|a, b| b.depth.partial_cmp(&a.depth).unwrap());
        for seen in order {
            let monster = &world.monsters[seen.monster];
            let kind = &KINDS[monster.kind];
            let high = self.columns as f64 * HIGH / seen.depth * 0.8;
            let wide = high * 2.0;
            let left = (seen.side / WIDE + 1.0) * self.columns as f64 / 2.0 - wide / 2.0;
            let top = self.rows as f64 / 2.0 + self.columns as f64 * HIGH / seen.depth / 2.0 - high;
            let mut column = f64::max(left.floor(), 0.0) as usize;
            while column < self.columns && (column as f64) < left + wide {
                if self.depth[column] > seen.depth && (column as f64) >= left {
                    let at = ((column as f64 - left) / wide * 8.0) as usize;
                    let mut row = f64::max(top.floor(), 0.0) as usize;
                    while row < self.rows && (row as f64) < top + high {
                        if row as f64 >= top {
                            let sign = kind.art[((row as f64 - top) / high * 8.0) as usize].as_bytes()[at];
                            if sign != b' ' {
                                self.papers[row * self.columns + column] = if monster.hurt > 0 { 231 } else if sign == b'#' { kind.color } else { 226 };
                            }
                        }
                        row += 1;
                    }
                }
                column += 1;
            }
        }
    }

    fn status(&mut self, world: &World) {
        let weapon = &WEAPONS[world.weapon];
        let middle = self.columns as i64 / 2;
        let rows = self.rows as i64;
        let kick = if world.fired < 3 { 1 } else { 0 };
        for (i, line) in GUN.iter().enumerate() {
            self.text(middle - 3, rows - 1 - GUN.len() as i64 + i as i64 + kick, line, 250);
        }
        if world.fired < 2 && world.weapon > 0 {
            self.text(middle - 2, rows - 2 - GUN.len() as i64, "\\**/", 226);
        }
        self.text(middle, rows / 2, "+", 15);
        let last = (self.rows - 1) * self.columns;
        for i in last..last + self.columns {
            self.signs[i] = b' ';
            self.papers[i] = if world.struck < 4 { 124 } else { 236 };
        }
        let line = format!("health {}   {}   score {}   {} left", world.health.max(0), weapon.name, world.score, world.monsters.len());
        self.text(1, rows - 1, &line, 15);
    }

    fn text(&mut self, column: i64, row: i64, text: &str, ink: u8) {
        if row < 0 || row >= self.rows as i64 {
            return;
        }
        for (i, sign) in text.bytes().enumerate() {
            let at = column + i as i64;
            if at < 0 || at >= self.columns as i64 || sign == b' ' {
                continue;
            }
            let cell = row as usize * self.columns + at as usize;
            self.signs[cell] = sign;
            self.inks[cell] = ink;
        }
    }

    fn show(&self, out: &mut String) {
        let (mut ink, mut paper) = (256, 256);
        for row in 0..self.rows {
            write!(out, "\x1b[{};1H", row + 1).unwrap();
            for i in row * self.columns..(row + 1) * self.columns {
                if self.papers[i] as i64 != paper {
                    paper = self.papers[i] as i64;
                    write!(out, "\x1b[48;5;{paper}m").unwrap();
                }
                if self.signs[i] != b' ' && self.inks[i] as i64 != ink {
                    ink = self.inks[i] as i64;
                    write!(out, "\x1b[38;5;{ink}m").unwrap();
                }
                out.push(self.signs[i] as char);
            }
        }
    }

    fn checksum(&self, before: u32) -> u32 {
        [&self.signs, &self.inks, &self.papers].iter().flat_map(|plane| plane.iter()).fold(before, |sum, x| (sum ^ *x as u32).wrapping_mul(16777619))
    }
}

const RATE: usize = 48000;

struct Recipe { seconds: f64, from: f64, to: f64, noise: f64, volume: f64 }
const RECIPES: [Recipe; 5] = [
    Recipe { seconds: 0.09, from: 900.0, to: 300.0, noise: 0.6, volume: 0.25 },
    Recipe { seconds: 0.22, from: 420.0, to: 60.0, noise: 0.7, volume: 0.5 },
    Recipe { seconds: 0.5, from: 180.0, to: 30.0, noise: 0.85, volume: 0.8 },
    Recipe { seconds: 0.25, from: 200.0, to: 90.0, noise: 0.15, volume: 0.5 },
    Recipe { seconds: 0.6, from: 500.0, to: 40.0, noise: 0.3, volume: 0.6 },
];
const NOTES: [f64; 8] = [55.0, 55.0, 65.406, 55.0, 73.416, 65.406, 49.0, 51.913];

fn make(recipe: &Recipe) -> Vec<f32> {
    let count = (recipe.seconds * RATE as f64) as usize;
    let (mut turn, mut random) = (0.0, 2463534242u32);
    (0..count)
        .map(|i| {
            let at = i as f64 / count as f64;
            turn += (recipe.from + (recipe.to - recipe.from) * at) / RATE as f64;
            random = scramble(random);
            let hiss = (random >> 8) as f64 / 8388608.0 - 1.0;
            let tone = (turn * 2.0 * PI).sin();
            ((tone * (1.0 - recipe.noise) + hiss * recipe.noise) * (at * -5.0).exp() * recipe.volume) as f32
        })
        .collect()
}

fn music() -> Vec<f32> {
    let length = RATE / 3;
    let mut samples = Vec::with_capacity(length * NOTES.len());
    for note in NOTES {
        for i in 0..length {
            let time = i as f64 / RATE as f64;
            let wave = (time * note * 2.0 * PI).sin() + 0.4 * (time * note * 4.0 * PI).sin();
            samples.push((wave * (time * -6.0).exp() * 0.5) as f32);
        }
    }
    samples
}

#[derive(Clone, Copy)]
struct Voice { number: u64, sound: usize, position: usize, left: f32, right: f32, again: bool }

struct Audio { sounds: Vec<Vec<f32>>, voices: [Voice; 32], played: u64, mixed: usize }

impl Audio {
    fn play(&mut self, sound: usize, volume: f64, pan: f64, again: bool) {
        self.played += 1;
        let free = self.voices.iter().position(|v| v.number == 0);
        let oldest = || (0..32).filter(|i| !self.voices[*i].again).min_by_key(|i| self.voices[*i].number);
        let Some(at) = free.or_else(oldest) else { return };
        let left = volume * if pan <= 0.0 { 1.0 } else { 1.0 - pan };
        let right = volume * if pan >= 0.0 { 1.0 } else { 1.0 + pan };
        self.voices[at] = Voice { number: self.played, sound, position: 0, left: left as f32, right: right as f32, again };
    }

    fn mix(&mut self, block: &mut [f32]) {
        block.fill(0.0);
        let frames = block.len() / 2;
        for voice in self.voices.iter_mut().filter(|v| v.number != 0) {
            let samples = &self.sounds[voice.sound];
            let mut done = 0;
            while done < frames {
                let count = (samples.len() - voice.position).min(frames - done);
                for (to, x) in block[done * 2..].chunks_exact_mut(2).zip(&samples[voice.position..voice.position + count]) {
                    to[0] += x * voice.left;
                    to[1] += x * voice.right;
                }
                done += count;
                voice.position += count;
                if voice.position < samples.len() {
                    break;
                }
                if !voice.again {
                    voice.number = 0;
                    break;
                }
                voice.position = 0;
            }
        }
        for x in block {
            *x = if *x > 1.0 { 1.0 } else if *x < -1.0 { -1.0 } else { *x };
        }
        self.mixed += frames;
    }
}

const SCRIPT: [(usize, Wish); 20] = [
    (0, Wish { weapon: 2, ..WISH }),
    (1, Wish { fire: true, ..WISH }),
    (75, Wish { ahead: 1, ..WISH }),
    (133, Wish { turn: 1, fire: true, ..WISH }),
    (148, Wish { ahead: 1, ..WISH }),
    (186, Wish { ahead: 1, fire: true, ..WISH }),
    (243, Wish { ahead: -1, fire: true, weapon: 0, ..WISH }),
    (285, Wish { fire: true, ..WISH }),
    (322, Wish { fire: true, weapon: 1, ..WISH }),
    (370, Wish { fire: true, ..WISH }),
    (419, Wish { ahead: 1, turn: 1, fire: true, ..WISH }),
    (439, Wish { ahead: 1, fire: true, ..WISH }),
    (464, Wish { ahead: -1, turn: -1, fire: true, ..WISH }),
    (470, Wish { turn: 1, ..WISH }),
    (483, Wish { ahead: -1, fire: true, ..WISH }),
    (491, Wish { ahead: 1, turn: -1, ..WISH }),
    (501, Wish { ahead: 1, turn: 1, ..WISH }),
    (513, Wish { ahead: 1, turn: -1, fire: true, weapon: 2, ..WISH }),
    (531, Wish { ahead: -1, fire: true, ..WISH }),
    (554, Wish { fire: true, ..WISH }),
];
const LOOP: usize = 600;

fn main() {
    let steps: usize = std::env::args().nth(1).unwrap().parse().unwrap();
    let mut sounds = vec![music()];
    sounds.extend(RECIPES.iter().map(make));
    let silent = Voice { number: 0, sound: 0, position: 0, left: 0.0, right: 0.0, again: false };
    let mut audio = Audio { sounds, voices: [silent; 32], played: 0, mixed: 0 };
    audio.play(0, 0.35, 0.0, true);
    let mut world = World::new(1);
    let mut screen = Screen::new(80, 24);
    let mut frame = String::new();
    let mut block = vec![0f32; RATE / 30 * 2];
    let mut seen = 2166136261u32;
    let mut heard = seen;
    let (mut bytes, mut games, mut score, mut at) = (0, 1, 0, 0);
    let mut times = Vec::with_capacity(steps);
    for step in 0..steps {
        let start = Instant::now();
        if step % LOOP == 0 {
            at = 0;
        }
        if world.over() || step > 0 && step % LOOP == 0 {
            games += 1;
            score += world.score;
            world = World::new(games);
        }
        if at + 1 < SCRIPT.len() && SCRIPT[at + 1].0 <= step % LOOP {
            at += 1;
        }
        world.step(SCRIPT[at].1);
        for effect in &world.effects {
            audio.play(*effect as usize + 1, 0.7, if *effect == Effect::Hurt { -0.4 } else { 0.0 }, false);
        }
        audio.mix(&mut block);
        screen.draw(&world);
        frame.clear();
        screen.show(&mut frame);
        bytes += frame.len();
        seen = screen.checksum(seen);
        for sample in &block {
            heard = (heard ^ (sample * 32767.0) as i16 as u32).wrapping_mul(16777619);
        }
        times.push(start.elapsed().as_nanos() as i64);
    }
    score += world.score;
    println!("{steps} steps, {games} games, {} frames of sound, {bytes} bytes drawn", audio.mixed);
    println!("score {score}, health {}, {} monsters left", world.health, world.monsters.len());
    println!("seen {seen}, heard {heard}");
    times.sort();
    eprintln!("half of the steps took under {} µs, 99% under {} µs, all under {} µs", times[steps / 2] / 1000, times[steps * 99 / 100] / 1000, times[steps - 1] / 1000 + 1);
}
