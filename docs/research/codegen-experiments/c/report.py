#!/usr/bin/env python3
"""report.py <outdir> [runs]: run driver, classify from optimised IR, print table"""
import sys, re, subprocess, pathlib, statistics as st, os
o = pathlib.Path(sys.argv[1]); runs = int(sys.argv[2]) if len(sys.argv)>2 else 5
med, mn = {}, {}
for _ in range(runs):
    for l in subprocess.run([o/'drv'],capture_output=True,text=True,check=True).stdout.split('\n'):
        if l: a,b,c = l.split(); med.setdefault(a,[]).append(float(b)); mn.setdefault(a,[]).append(float(c))
print('load', os.getloadavg())
for n in med:
    ir = (o/f'{n}.opt.ll').read_text()
    vec = 'vector.body' in ir
    vf = re.findall(r'load <(\d+) x (\w+)>', ir.split('vector.body:')[1].split('middle.block')[0]) if vec else []
    memchk = 'vector.memcheck' in ir
    rem = sorted(set(re.findall(r'loop not vectorized: ([^\[]+) \[', (o/f'{n}.rem').read_text())))
    print(f'{n:26s} {"VEC "+str(len(vf))+"x"+vf[0][0]+vf[0][1] if vf else ("VEC?" if vec else "no"):12s} {"memchk" if memchk else "":7s} med {st.median(med[n]):.3f} min {min(mn[n]):.3f}  {"; ".join(rem)[:110]}')
