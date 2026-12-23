#!/bin/bash
cd "$(dirname "$0")"; AC=$(xcrun -f clang); SDK=$(xcrun --show-sdk-path); LD=$(dirname $AC)/ld; LLD=/opt/homebrew/opt/lld@22/bin/ld64.lld
SYS="-syslibroot $SDK -lSystem -arch arm64 -platform_version macos 15.0 27.0"
for f in s50 l20k x200k; do ex=""; [ $f = s50 ] && ex=mainstub.o
[ $f = x200k ] && $AC -Wno-override-module -O3 -c x200k.ll -o x200k.O3.o
hyperfine -N --style none --warmup 3 --runs 20 --export-json json/link.$f.json -n apple-ld "$LD $SYS $f.O3.o $ex -o x" -n lld "$LLD $SYS $f.O3.o $ex -o x" -n clang-drv "$AC -isysroot $SDK $f.O3.o $ex -o x" -n clang+lld "$AC -isysroot $SDK --ld-path=$LLD $f.O3.o $ex -o x" -n shim-drv "/usr/bin/clang $f.O3.o $ex -o x" >/dev/null || echo linkfail $f
./x >/dev/null; echo "$f run exit $?"; ls -l $f.O3.o x | awk '{print $5,$9}'
done
hyperfine -N --style none --warmup 3 --runs 20 --export-json json/e2e.json -n e2e-O0-s50 "$AC -isysroot $SDK -Wno-override-module -O0 s50.ll mainstub.o -o x" -n e2e-O3-s50 "$AC -isysroot $SDK -Wno-override-module -O3 s50.ll mainstub.o -o x" -n e2e-O3-m2k "$AC -isysroot $SDK -Wno-override-module -O3 m2k.ll -o x" -n e2e-O0-m2k "$AC -isysroot $SDK -Wno-override-module -O0 m2k.ll -o x" -n firstrun "./x" >/dev/null
