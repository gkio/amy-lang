#!/bin/zsh
# usage: run.sh <clang> <outdir>   compile every formulation at -O3, classify, time
set -e
CC=$1; O=$2; D=${0:a:h}; rm -rf $O; mkdir -p $O; python3 -I $D/gen.py $O
for f in $O/*.ll; do b=${f:t:r}
  $CC -O3 -Wno-override-module -c $f -o $O/$b.o -Rpass-missed=loop-vectorize -Rpass-analysis=loop-vectorize 2> $O/$b.rem || { echo FAIL $b; cat $O/$b.rem; }
  $CC -O3 -Wno-override-module -S -emit-llvm $f -o $O/$b.opt.ll 2>/dev/null
done
clang -O2 -I $O $D/drv.c $O/*.o -o $O/drv
sysctl -n vm.loadavg > $O/load.txt
