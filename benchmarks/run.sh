#!/bin/sh
# Compares Amy with other languages. Every program must print the same before anything is timed.
#
#   benchmarks/run.sh [name...]
#
# Needs hyperfine 2 and rustc, and measures the other languages whose compilers it finds. `MOJO` can
# name a Mojo compiler that is not in the path. Raw results go to benchmarks/results, and after each program
# benchmarks/report.html shows them.
set -eu
cd "$(dirname "$0")/.."
out=target/bench
results=benchmarks/results
mojo=${MOJO:-mojo}
mkdir -p $out/java $results
cargo build --release --quiet
[ $# -gt 0 ] || set -- fib collatz sieve sort matrix strings lines text wc

has() { command -v "$1" > /dev/null; }

{
  date -u +%Y-%m-%d
  uname -srm
  sysctl -n machdep.cpu.brand_string 2>/dev/null || grep -m1 'model name' /proc/cpuinfo
  echo "amy $(git rev-parse --short HEAD), $(clang --version | head -1)"
  rustc --version
  ! has zig || echo "zig $(zig version)"
  ! has go || go version
  ! has nim || nim --version | head -1
  ! has odin || odin version
  ! has crystal || crystal --version | head -1
  ! has blood || blood --version
  ! has swiftc || swiftc --version 2>/dev/null | head -1
  ! has "$mojo" || "$mojo" --version 2>/dev/null
  ! has java || java --version | head -1
  ! has dotnet || echo "dotnet $(dotnet --version)"
  ! has bun || echo "bun $(bun --version)"
  ! has node || echo "node $(node --version)"
  uptime | sed 's/.*load/load/'
} | tee $results/machine.txt

# Prints one line for each version of the benchmark $1: its language, then the command.
build() {
  source=benchmarks/$1/$1
  program=$out/$1
  ./target/release/amy build $source.amy -o $program-amy && echo "amy $program-amy"
  rustc -C opt-level=3 -C panic=abort -o $program-rust $source.rs && echo "rust $program-rust"
  if [ -f benchmarks/$1/tuned.rs ]; then
    rustc -C opt-level=3 -C panic=abort -o $program-rust-tuned benchmarks/$1/tuned.rs && echo "rust-tuned $program-rust-tuned"
  fi
  clang++ -std=c++20 -O3 -o $program-cpp $source.cpp && echo "cpp $program-cpp"
  if has zig; then
    zig build-exe -O ReleaseFast -femit-bin=$program-zig $source.zig && echo "zig $program-zig"
    zig build-exe -O ReleaseSafe -femit-bin=$program-zig-safe $source.zig && echo "zig-safe $program-zig-safe"
  fi
  ! has go || { go build -o $program-go $source.go && echo "go $program-go"; }
  ! has nim || { nim c -d:release --hints:off --nimcache:$out/nim-$1 -o:$program-nim $source.nim && echo "nim $program-nim"; }
  ! has odin || { odin build $source.odin -file -o:speed -out:$program-odin && echo "odin $program-odin"; }
  ! has crystal || { crystal build --release -o $program-crystal $source.cr && echo "crystal $program-crystal"; }
  ! has blood || { benchmarks/blood.sh $source.blood $program-blood && echo "blood $program-blood"; }
  # Swift has no version of `text`: BENCHMARKS.md says why.
  if has swiftc && [ -f $source.swift ]; then
    swiftc -O -o $program-swift $source.swift && echo "swift $program-swift"
  fi
  ! has "$mojo" || { "$mojo" build -o $program-mojo $source.mojo 2>/dev/null && echo "mojo $program-mojo"; }
  ! has javac || { javac -d $out/java $source.java && echo "java java -cp $out/java $1"; }
  # As usual, for the machine of .NET and not `PublishAot`.
  ! has dotnet || { dotnet build $source.cs -c Release -o $out/cs-$1 -p:PublishAot=false > /dev/null && echo "cs $out/cs-$1/$1"; }
  ! has bun || echo "bun bun $source.js"
  ! has node || echo "node node $source.js"
}

for name; do
  input=
  if [ -f benchmarks/$name/input.py ]; then
    input=$out/$name.txt
    [ -f $input ] || python3 benchmarks/$name/input.py > $input
  fi
  build $name > $out/$name.versions
  $out/$name-rust $input > $out/expected
  set --
  while read -r language command; do
    # Through a file, since Node loses some of `lines` now and then if a shell reads it.
    $command $input > $out/printed
    [ "$(cat $out/printed)" = "$(cat $out/expected)" ] || { echo "$command prints something else"; exit 1; }
    set -- "$@" --command-name "$language" "$command $input"
  done < $out/$name.versions
  hyperfine --shell=none --output pipe --warmup 1 --runs "${RUNS:-10}" --export-json $results/$name.json "$@" > /dev/null 2>&1
  python3 benchmarks/report.py > /dev/null
done
python3 benchmarks/report.py
