"""The same tests for five test runners, how to run them, and proof that they test something.

Every test calculates a number from a seed that is only known when it runs, and a text from that. What they should be is
calculated here, so no language checks itself."""
import os
import re
import shutil
import subprocess
import time
from dataclasses import dataclass
from pathlib import Path

root = Path(__file__).resolve().parents[2]
out = root / "target/bench/test"
amy = root / "target/release/amy"
TOOLS = ["Amy", "Rust", "Go", "Bun", "Node"]


@dataclass
class Suite:
    name: str
    tests: int
    files: int
    # Whether the test in the middle expects a wrong number.
    fails: bool = False


SUITES = [
    Suite("1 test", 1, 1),
    Suite("1,000 tests, 1 file", 1000, 1),
    Suite("1,000 tests, 100 files", 1000, 100),
    Suite("10,000 tests, 100 files", 10000, 100),
    Suite("1,000 tests, 1 fails", 1000, 1, True),
]
# Measured a few times only, and not by tools that need longer than LIMIT seconds.
LARGE = [Suite("100,000 tests, 1,000 files", 100000, 1000), Suite("100,000 tests, 100,000 files", 100000, 100000)]
LIMIT = 60


def number(seed, n):
    return (seed * 31 + n * n) % 1000003


SHARED = {
    "Amy": ("shared.amy", """import { readFile } from "fs"

export function readSeed(): i64 {
  const text = try readFile("seed.txt") catch ""
  return parseInt(text.trim()) ?? 0
}

export function number(seed: i64, n: i64): i64 {
  return (seed * 31 + n * n + EDIT - EDIT) % 1000003
}

export function label(n: i64): string {
  return `case ${n}`
}
"""),
    "Rust": ("src/shared.rs", """use std::sync::LazyLock;

pub static SEED: LazyLock<i64> = LazyLock::new(|| std::fs::read_to_string("seed.txt").unwrap().trim().parse().unwrap());

pub fn number(seed: i64, n: i64) -> i64 {
    (seed * 31 + n * n + EDIT - EDIT) % 1000003
}

pub fn label(n: i64) -> String {
    format!("case {n}")
}
"""),
    "Go": ("shared.go", """package suite

import (
	"fmt"
	"os"
	"strconv"
	"strings"
)

func readSeed() int64 {
	text, _ := os.ReadFile("seed.txt")
	seed, _ := strconv.ParseInt(strings.TrimSpace(string(text)), 10, 64)
	return seed
}

var seed = readSeed()

func number(seed int64, n int64) int64 {
	return (seed*31 + n*n + EDIT - EDIT) % 1000003
}

func label(n int64) string {
	return fmt.Sprintf("case %d", n)
}
"""),
    "Bun": ("shared.ts", """import { readFileSync } from "node:fs"

export function readSeed(): number {
  return parseInt(readFileSync("seed.txt", "utf8").trim())
}

export function number(seed: number, n: number): number {
  return (seed * 31 + n * n + EDIT - EDIT) % 1000003
}

export function label(n: number): string {
  return `case ${n}`
}
"""),
}

SHARED["Node"] = SHARED["Bun"]

HEAD = {
    "Amy": 'import { test } from "test"\nimport { readSeed, number, label } from "./shared"\n\nconst seed = readSeed()\n',
    "Rust": "use crate::shared::{SEED, label, number};\n",
    "Go": 'package suite\n\nimport "testing"\n',
    "Bun": 'import { test, expect } from "bun:test"\nimport { readSeed, number, label } from "./shared"\n\nconst seed = readSeed()\n',
    "Node": 'import { test } from "node:test"\nimport assert from "node:assert/strict"\nimport { readSeed, number, label } from "./shared.ts"\n\nconst seed = readSeed()\n',
}

TEST = {
    "Amy": """
test("case_ID", t => {
  t.is(number(seed, N), NUMBER)
  t.is(label(number(seed, N)), "case NUMBER")
})
""",
    "Rust": """
#[test]
fn case_ID() {
    assert_eq!(number(*SEED, N), NUMBER);
    assert_eq!(label(number(*SEED, N)), "case NUMBER");
}
""",
    "Go": """
func TestCase_ID(t *testing.T) {
	if got := number(seed, N); got != NUMBER {
		t.Errorf("got %d, want %d", got, NUMBER)
	}
	if got := label(number(seed, N)); got != "case NUMBER" {
		t.Errorf("got %q, want %q", got, "case NUMBER")
	}
}
""",
    "Bun": """
test("case_ID", () => {
  expect(number(seed, N)).toBe(NUMBER)
  expect(label(number(seed, N))).toBe("case NUMBER")
})
""",
    "Node": """
test("case_ID", () => {
  assert.equal(number(seed, N), NUMBER)
  assert.equal(label(number(seed, N)), "case NUMBER")
})
""",
}

FILE = {"Amy": "t{:03}.test.amy", "Rust": "src/t{:03}.rs", "Go": "t{:03}_test.go", "Bun": "t{:03}.test.ts", "Node": "t{:03}.test.ts"}

COMMAND = {
    "Amy": [str(amy), "test"],
    "Rust": ["cargo", "test", "--lib"],
    "Go": ["go", "test", "-count=1", "."],
    "Bun": ["bun", "test"],
    "Node": ["node", "--test"],
}


class Project:
    """One suite for one tool, in a folder of its own."""

    def __init__(self, tool, suite, folder, seed):
        self.tool, self.suite, self.folder, self.seed = tool, suite, folder, seed
        shutil.rmtree(folder, ignore_errors=True)
        (folder / "tmp").mkdir(parents=True)
        self.source = folder / "suite"
        self.source.mkdir()
        self.edits = 0
        # The input of each test. An edit changes one.
        self.inputs = list(range(suite.tests))
        self.write("seed.txt", f"{seed}\n")
        if tool == "Rust":
            modules = "".join(f"#[cfg(test)]\nmod t{file:03};\n" for file in range(suite.files))
            self.write("Cargo.toml", '[package]\nname = "suite"\nversion = "0.0.0"\nedition = "2024"\n\n[workspace]\n')
            self.write("src/lib.rs", "pub mod shared;\n" + modules)
        if tool == "Go":
            self.write("go.mod", "module suite\n\ngo 1.24\n")
        self.write_shared()
        for file in range(suite.files):
            self.write_tests(file)
        # Without this, sources and results can have the same time, and Cargo compares nothing else.
        time.sleep(0.01)

    @property
    def environment(self):
        """Nothing that tells a tool who started it: some print less for coding agents."""
        kept = {name: os.environ[name] for name in ["PATH", "HOME", "CARGO_HOME", "RUSTUP_HOME", "GOROOT", "SDKROOT", "DEVELOPER_DIR"] if name in os.environ}
        return kept | {
            "LANG": "en_US.UTF-8",
            "TMPDIR": str(self.folder / "tmp"),
            "XDG_CACHE_HOME": str(self.folder / "cache"),
            "BUN_RUNTIME_TRANSPILER_CACHE_PATH": str(self.folder / "cache/bun"),
            # Has the standard library in it, as Rust's toolchain has. What is compiled here is new in every project.
            "GOCACHE": str(out / "go-cache"),
            "GOFLAGS": "-mod=mod",
            "GOPROXY": "off",
            "CARGO_NET_OFFLINE": "true",
        }

    def write(self, name, text):
        path = self.source / name
        path.parent.mkdir(exist_ok=True)
        path.write_text(text)

    def write_shared(self):
        name, text = SHARED[self.tool]
        self.write(name, text.replace("EDIT", str(self.edits + 1)))

    def write_tests(self, file):
        each = self.suite.tests // self.suite.files
        text = HEAD[self.tool]
        for test in range(file * each, (file + 1) * each):
            n = self.inputs[test]
            expected = number(self.seed, n) + (self.suite.fails and test == self.suite.tests // 2)
            text += TEST[self.tool].replace("ID", f"{test:05}").replace("NUMBER", str(expected)).replace("N)", f"{n})")
        self.write(FILE[self.tool].format(file), text)

    def edit_test(self):
        """Changes what one test calculates, and what it expects."""
        self.edits += 1
        test = self.suite.tests // 2
        self.inputs[test] = self.suite.tests + self.edits
        self.write_tests(test * self.suite.files // self.suite.tests)

    def edit_shared(self):
        """Changes a function that every file uses."""
        self.edits += 1
        self.write_shared()

    def run(self, extra=(), command=None, limit=None):
        command = command or COMMAND[self.tool]
        return subprocess.run([*command, *extra], cwd=self.source, env=self.environment, stdin=subprocess.DEVNULL, capture_output=True, timeout=limit)

    def check(self, result):
        """Whether a run says that exactly the right tests passed."""
        text = (result.stdout + result.stderr).decode()
        failed = int(self.suite.fails)
        passed = self.suite.tests - failed
        status = {"Rust": 101}.get(self.tool, 1) if failed else 0
        counts = {
            "Amy": rf"^  {passed} passed   {f'{failed} failed   ' if failed else ''}{self.suite.tests} total   ",
            "Rust": rf"^test result: \w+\. {passed} passed; {failed} failed; 0 ignored",
            # Does not count, unless asked to name all tests.
            "Go": r"^FAIL\tsuite\t" if failed else r"^ok  \tsuite\t",
            "Bun": rf"^ {passed} pass\n {failed} fail$",
            "Node": rf"^(?:ℹ|#) pass {passed}\n(?:ℹ|#) fail {failed}$",
        }[self.tool]
        if result.returncode != status or not re.search(counts, text, re.M):
            raise SystemExit(f"{self.tool}, {self.suite.name}: wrong result, status {result.returncode}\n{text[-3000:]}")
        if failed:
            self.check_failure(text)

    def check_failure(self, text):
        test = self.suite.tests // 2
        name = {"Go": "TestCase_", "Rust": "::case_"}.get(self.tool, "case_") + f"{test:05}"
        right = number(self.seed, self.inputs[test])
        lines = [line for line in text.splitlines() if name in line and re.search("fail|✖|not ok", line, re.I)]
        if not lines or str(right) not in text or str(right + 1) not in text:
            raise SystemExit(f"{self.tool}, {self.suite.name}: does not say what failed\n{text[-3000:]}")


def prove(tool, suite):
    """Makes sure that every test runs, that it really checks something and that a result is never an old one."""
    project = Project(tool, suite, out / "prove" / tool, 4242)
    every = ["-v"] if tool == "Go" else []
    failed = int(suite.fails)

    def count(expected_passed, expected_failed, why):
        result = project.run(every)
        text = (result.stdout + result.stderr).decode()
        passed, failing = {
            "Amy": lambda: [int(re.search(rf"  (\d+) {what}   ", text)[1]) if f" {what}   " in text else 0 for what in ["passed", "failed"]],
            "Rust": lambda: [int(re.search(rf" (\d+) {what};", text)[1]) for what in ["passed", "failed"]],
            "Go": lambda: [len(re.findall(rf"^--- {what}: ", text, re.M)) for what in ["PASS", "FAIL"]],
            "Bun": lambda: [int(re.search(rf"^ (\d+) {what}$", text, re.M)[1]) for what in ["pass", "fail"]],
            "Node": lambda: [int(re.search(rf"^(?:ℹ|#) {what} (\d+)$", text, re.M)[1]) for what in ["pass", "fail"]],
        }[tool]()
        if (passed, failing) != (expected_passed, expected_failed) or (result.returncode == 0) != (expected_failed == 0):
            raise SystemExit(f"{tool}, {suite.name}, {why}: {passed} passed and {failing} failed\n{text[-3000:]}")

    count(suite.tests - failed, failed, "first run")
    project.check(project.run())
    # With another seed, every number is another one. No source changes, so a tool that repeats an old result passes.
    project.write("seed.txt", "4243\n")
    count(0, suite.tests, "another seed")
    project.write("seed.txt", "4242\n")
    count(suite.tests - failed, failed, "the first seed again")
    shutil.rmtree(project.folder)


def prepare():
    """Builds Amy, and what the Go tests need of the standard library."""
    subprocess.run(["cargo", "build", "--release", "--quiet", "--locked"], cwd=root, check=True)
    project = Project("Go", SUITES[0], out / "prepare", 1)
    project.check(project.run())
    shutil.rmtree(project.folder)
