//! Generates random functions that create, move, replace and drop heap values under random
//! control flow. Functions the compiler rejects are left out; the rest must run without an
//! invalid access or a leak, whichever paths they take.
use std::fmt::Write;
use std::path::Path;
use std::process::Command;

const FUNCTIONS: usize = 400;
const PROGRAMS: u64 = 4;

struct Rng(u64);

impl Rng {
    fn below(&mut self, n: usize) -> usize {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (self.0 >> 33) as usize % n
    }
}

struct Gen {
    rng: Rng,
    code: String,
    names: usize,
    /// The boxes in scope, and whether each probably still has its value.
    boxes: Vec<(String, bool)>,
    /// For each enclosing loop, how many boxes were in scope outside it.
    loops: Vec<usize>,
    /// Boxes moved on the way out of a loop, so gone after it.
    left: Vec<String>,
}

impl Gen {
    fn condition(&mut self) -> String {
        format!("(seed + n) % {} == {}", 2 + self.rng.below(3), self.rng.below(2))
    }

    /// A box to use. Mostly one that should be accepted, or few functions would be; at times any
    /// other, to try the compiler.
    fn pick(&mut self, moves: bool) -> Option<usize> {
        if self.rng.below(100) == 0 {
            return Some(self.rng.below(self.boxes.len()));
        }
        let first = if moves { self.loops.last().copied().unwrap_or(0) } else { 0 };
        let good: Vec<_> = (first..self.boxes.len()).filter(|i| self.boxes[*i].1).collect();
        if good.is_empty() { None } else { Some(good[self.rng.below(good.len())]) }
    }

    fn look(&mut self) -> String {
        self.pick(false).map_or("Box.new(n)".into(), |i| self.boxes[i].0.clone())
    }

    fn take(&mut self) -> String {
        self.pick(true).map_or("Box.new(n)".into(), |i| {
            self.boxes[i].1 = false;
            self.boxes[i].0.clone()
        })
    }

    /// An expression that hands over a box.
    fn owned(&mut self, depth: usize) -> String {
        match self.rng.below(if depth > 2 { 2 } else { 6 }) {
            0 => "Box.new(n)".into(),
            1 | 2 => self.take(),
            3 => format!("same({})", self.owned(depth + 1)),
            4 => format!("either({}, {})", self.owned(depth + 1), self.owned(depth + 1)),
            _ => format!("({} ? {} : {})", self.condition(), self.owned(depth + 1), self.owned(depth + 1)),
        }
    }

    fn block(&mut self, depth: usize) {
        let outer = self.boxes.len();
        self.code.push_str("{\n");
        for _ in 0..1 + self.rng.below(4) {
            self.statement(depth + 1);
        }
        self.code.push_str("}\n");
        self.boxes.truncate(outer);
    }

    fn statement(&mut self, depth: usize) {
        let kind = self.rng.below(if depth > 4 { 8 } else { 12 });
        match kind {
            0 | 1 => {
                let value = self.owned(0);
                let name = format!("b{}", self.names);
                self.names += 1;
                writeln!(self.code, "let {name} = {value};").unwrap();
                self.boxes.push((name, true));
            }
            2 => {
                let value = self.owned(0);
                let i = self.rng.below(self.boxes.len());
                self.boxes[i].1 = true;
                writeln!(self.code, "{} = {value};", self.boxes[i].0).unwrap();
            }
            3 => {
                let value = self.owned(0);
                writeln!(self.code, "list.push({value});").unwrap();
            }
            4 => {
                let (a, condition) = (self.look(), self.condition());
                let (b, c) = (self.look(), self.look());
                let choice = if b.contains('(') || c.contains('(') { b } else { format!("{condition} ? {b} : {c}") };
                writeln!(self.code, "n += look({a}) + look({choice});").unwrap();
            }
            5 => {
                let (condition, value) = (self.condition(), self.owned(0));
                let op = ["&&", "||"][self.rng.below(2)];
                writeln!(self.code, "if ({condition} {op} take({value})) n += 1;").unwrap();
            }
            6 => {
                let jump = ["return n;", "break;", "continue;"][self.rng.below(if self.loops.is_empty() { 1 } else { 3 })];
                let condition = self.condition();
                // Leaving a loop is the one chance to move a box from outside it.
                let leaving = self.boxes.iter().position(|b| b.1).filter(|_| jump != "continue;" && self.rng.below(2) == 0);
                let last = leaving.map_or(String::new(), |i| format!("take({});", self.boxes[i].0));
                if let (Some(i), "break;") = (leaving, jump) {
                    self.left.push(self.boxes[i].0.clone());
                }
                writeln!(self.code, "if ({condition}) {{ n += 1; {last} {jump} }}").unwrap();
            }
            7 => {
                // Used a little later, when what it borrows may be gone.
                let (value, keyword) = (self.look(), ["const", "mut"][self.rng.below(2)]);
                let through = ["", "ref_", "pick_"][self.rng.below(3)];
                let (name, other) = (format!("r{}", self.names), self.look());
                self.names += 1;
                // Mostly in a block of its own, since its source is locked until the scope ends.
                let (enclosed, outer) = (self.rng.below(4) > 0, self.boxes.len());
                self.code.push_str(if enclosed { "{\n" } else { "" });
                match (keyword, through) {
                    ("mut", _) => writeln!(self.code, "mut {name} = {value};"),
                    (_, "") => writeln!(self.code, "const {name} = {value};"),
                    (_, "ref_") => writeln!(self.code, "const {name} = ref_({value});"),
                    _ => writeln!(self.code, "const {name} = pick_({value}, {other});"),
                }
                .unwrap();
                if self.rng.below(3) == 0 {
                    self.statement(5);
                }
                writeln!(self.code, "n += look({name});").unwrap();
                if enclosed {
                    self.code.push_str("}\n");
                    self.boxes.truncate(outer);
                }
            }
            8 | 9 => {
                let condition = self.condition();
                write!(self.code, "if ({condition}) ").unwrap();
                self.block(depth);
                if self.rng.below(2) == 0 {
                    self.code.push_str("else ");
                    self.block(depth);
                }
            }
            10 => {
                write!(self.code, "for (let i = 0; i < 3; i++) ").unwrap();
                self.loops.push(self.boxes.len());
                self.block(depth);
                self.loops.pop();
                for b in &mut self.boxes {
                    b.1 &= !self.left.contains(&b.0);
                }
            }
            _ => self.block(depth),
        }
    }
}

const PRELUDE: &str = r#"import { Box, List } from "./memory";
function same(own b: Box<i64>): Box<i64> { return b; }
function either(own a: Box<i64>, own b: Box<i64>): Box<i64> { return a.get() > b.get() ? a : b; }
function take(own b: Box<i64>): bool { return b.get() % 2 == 0; }
function look(b: Box<i64>): i64 { return b.get(); }
function ref_(b: Box<i64>): ref Box<i64> { return b; }
function pick_(a: Box<i64>, b: Box<i64>): ref Box<i64> { return a.get() > b.get() ? a : b; }
"#;

fn function(id: usize, rng: &mut Rng) -> String {
    let mut g = Gen { rng: Rng(rng.below(usize::MAX) as u64), code: String::new(), names: 0, boxes: vec![("p".into(), true)], loops: Vec::new(), left: Vec::new() };
    write!(g.code, "function f{id}(seed: i64, own p: Box<i64>): i64 {{\nlet n = 0;\nlet list = new List<Box<i64>>();\n").unwrap();
    for _ in 0..3 + g.rng.below(5) {
        g.statement(0);
    }
    g.code + "return n;\n}\n"
}

fn amy(args: &[&str], file: &Path) -> (bool, String) {
    let output = Command::new(env!("CARGO_BIN_EXE_amy")).args(args).arg(file).output().unwrap();
    (output.status.success(), String::from_utf8_lossy(&output.stderr).into_owned())
}

fn check(seed: u64) {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("fuzz-{seed}"));
    std::fs::create_dir_all(&dir).unwrap();
    let library = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/cases/lib/memory.amy");
    std::fs::copy(library, dir.join("memory.amy")).unwrap();
    let file = dir.join("main.amy");
    let mut rng = Rng(seed);
    let mut functions: Vec<_> = (0..FUNCTIONS).map(|id| (id, function(id, &mut rng))).collect();
    // The compiler reports every function it rejects, by line.
    let errors = loop {
        let mut source = PRELUDE.to_string();
        let mut ends = Vec::new();
        for (_, code) in &functions {
            source += code;
            ends.push(source.lines().count());
        }
        for (id, _) in &functions {
            writeln!(source, "for (let i = 0; i < 12; i++) f{id}(i, Box.new(i));").unwrap();
        }
        std::fs::write(&file, source).unwrap();
        let (ok, errors) = amy(&["ir"], &file);
        if ok {
            break errors;
        }
        let bad: Vec<usize> = errors
            .split("error: ")
            .filter_map(|e| e.split("main.amy:").nth(1)?.split(':').next()?.parse().ok())
            .map(|line| ends.partition_point(|end| *end < line))
            .collect();
        assert!(!bad.is_empty(), "seed {seed}: the compiler failed without naming a line:\n{errors}");
        let mut i = 0;
        functions.retain(|_| (!bad.contains(&i), i += 1).0);
    };
    assert_eq!(errors, "");
    assert!(functions.len() > FUNCTIONS / 4, "seed {seed}: only {} functions were accepted", functions.len());
    let (ok, errors) = amy(&["run", "--sanitize"], &file);
    assert!(ok, "seed {seed}, program {}:\n{errors}", file.display());
    println!("seed {seed}: ran {} of {FUNCTIONS} functions", functions.len());
}

#[test]
fn accepted_programs_neither_leak_nor_touch_freed_memory() {
    let first = std::env::var("AMY_FUZZ_SEED").map_or(1, |s| s.parse().unwrap());
    std::thread::scope(|s| {
        for seed in first..first + PROGRAMS {
            s.spawn(move || check(seed));
        }
    });
}
