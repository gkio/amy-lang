#!/bin/zsh
cd ${0:a:h}; LL=/opt/homebrew/opt/llvm@22/bin; AC=$(xcrun -f clang)
mkdir -p json; sysctl -n vm.loadavg
for f in empty s50 m2k l20k; do n=15; [ $f = l20k ] && n=10
 for O in 0 1 2 3; do
  hyperfine -N --style none --warmup 2 --runs $n --export-json json/$f.O$O.json -n apple "$AC -Wno-override-module -O$O -c $f.ll -o x.o" -n llvm22 "$LL/clang -Wno-override-module -O$O -c $f.ll -o x.o" >/dev/null 2>&1 || echo fail $f $O
 done; done
for f in s50 m2k l20k; do hyperfine -N --style none --warmup 2 --runs 15 --export-json json/$f.bc.json -n ll-O0 "$LL/clang -Wno-override-module -O0 -c $f.ll -o x.o" -n bc-O0 "$LL/clang -Wno-override-module -O0 -c $f.bc -o x.o" -n verify-only "$LL/opt -passes=verify -disable-output $f.ll" -n verify-bc "$LL/opt -passes=verify -disable-output $f.bc" -n shim-O0 "/usr/bin/clang -Wno-override-module -O0 -c $f.ll -o x.o" >/dev/null 2>&1 || echo fail bc $f; done
sysctl -n vm.loadavg
