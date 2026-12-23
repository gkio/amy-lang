#!/bin/sh
# Compares Amy with Rust and Bun. Every program must print the same before anything is timed.
#
#   benchmarks/run.sh [name...]
#
# Needs hyperfine 2, rustc and bun. Raw results go to benchmarks/results.
set -eu
cd "$(dirname "$0")/.."
out=target/bench
results=benchmarks/results
mkdir -p $out $results
cargo build --release --quiet
[ $# -gt 0 ] || set -- fib collatz sieve sort strings text wc

{
  date -u +%Y-%m-%d
  uname -srm
  sysctl -n machdep.cpu.brand_string 2>/dev/null || grep -m1 'model name' /proc/cpuinfo
  echo "amy $(git rev-parse --short HEAD), $(clang --version | head -1)"
  rustc --version
  echo "bun $(bun --version)"
  uptime | sed 's/.*load/load/'
} | tee $results/machine.txt

for name; do
  dir=benchmarks/$name
  ./target/release/amy build $dir/$name.amy -o $out/$name-amy
  rustc -C opt-level=3 -C panic=abort -o $out/$name-rust $dir/$name.rs
  input=
  if [ -f $dir/input.py ]; then
    input=$out/$name.txt
    [ -f $input ] || python3 $dir/input.py > $input
  fi
  expected=$($out/$name-rust $input)
  for command in "$out/$name-amy" "bun $dir/$name.js"; do
    [ "$($command $input)" = "$expected" ] || { echo "$command prints something else"; exit 1; }
  done
  hyperfine --shell=none --warmup 1 --runs "${RUNS:-10}" --export-json $results/$name.json \
    --command-name amy "$out/$name-amy $input" \
    --command-name rust "$out/$name-rust $input" \
    --command-name bun "bun $dir/$name.js $input" > /dev/null 2>&1
done
python3 benchmarks/report.py $results/*.json
