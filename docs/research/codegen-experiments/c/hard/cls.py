import re,statistics as st
ir=open('k.opt.ll').read(); r={}
for l in open('runs.txt'):
    p=l.split(); r.setdefault(p[0],[]).append((float(p[1]),float(p[2])))
src=open('k.c').read().split('\n'); fn={i+1:re.match(r'FN\((\w+)\)',l).group(1) for i,l in enumerate(src) if l.startswith('FN(')}
rem={}
for l in open('rem.txt'):
    m=re.match(r'k\.c:(\d+):\d+: remark: loop not vectorized: (.*?) \[',l)
    if m: rem.setdefault(fn[int(m.group(1))],[]).append(m.group(2))
for f in re.split(r'\ndefine ',ir)[1:]:
    n=re.search(r'@(\w+)\(',f).group(1)
    if n in r: print(f'{n:16s} {"VEC" if "vector.body" in f else "libcall" if "llvm.mem" in f else "no":8s} med {st.median(x[0] for x in r[n]):.3f} min {min(x[1] for x in r[n]):.3f} {"; ".join(dict.fromkeys(rem.get(n,[])))[:170]}')
