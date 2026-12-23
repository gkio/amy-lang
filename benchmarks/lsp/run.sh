#!/bin/sh
# Compares Amy's language server with others, and its document code with small programs.
#
#   benchmarks/lsp/run.sh [document|editor]...
#
# Needs Rust with rust-analyzer, Go, Bun and Python 3, and about 20 quiet minutes. The first run downloads gopls,
# TypeScript and its language server into target/bench/lsp, in the versions below. Results go to benchmarks/lsp/results.
set -eu
cd "$(dirname "$0")/../.."
here=benchmarks/lsp
out=$PWD/target/bench/lsp
tools=$out/tools
results=$here/results
mkdir -p $results "$tools/ts"
[ $# -gt 0 ] || set -- document editor

for part; do
  case $part in
    document)
      python3 $here/document/run.py "$out/document" $results/document.json | tee $results/document.md
      ;;
    editor)
      [ -x "$tools/bin/gopls" ] || GOBIN=$tools/bin GOPATH=$tools/gopath go install golang.org/x/tools/gopls@v0.25.0
      [ -d "$tools/ts/node_modules" ] || (cd "$tools/ts" && echo '{}' > package.json && bun add --exact typescript@6.0.3 typescript-language-server@6.1.0)
      cargo build --release --locked --quiet
      # A copy, so that no other build can replace it meanwhile. macOS examines a new program before its first start.
      cp target/release/amy "$out/amy"
      "$out/amy" lsp < /dev/null || true
      (cd $here/editor && go build -o "$out/editor" .)
      "$out/editor" -tools "$tools" -amy "$out/amy" -work "$out/projects" -out $results
      ;;
    *)
      echo "error: there is no part called $part" >&2
      exit 1
      ;;
  esac
done
