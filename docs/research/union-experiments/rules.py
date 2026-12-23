# Checks the boxing rules on random type graphs. struct = list of field types, choice = frozenset of struct names (+ 'null').
import random
def reach(g):
    r={k:set(v) for k,v in g.items()}
    ch=True
    while ch:
        ch=False
        for k in r:
            n=set().union(*[r[x] for x in r[k]]) if r[k] else set()
            if not n<=r[k]: r[k]|=n; ch=True
    return r
def graph(S):
    g={}
    for s,fs in S.items():
        g[s]={f for f in fs if f!='num'}
        for f in fs:
            if isinstance(f,frozenset): g[f]={m for m in f if m!='null'}
    return g
def finite(g,cut):
    r=reach({k:{x for x in v if not cut(k,x)} for k,v in g.items()})
    return all(k not in r[k] for k in r)
def buildable(g,S):
    ok=set(); ch=True
    while ch:
        ch=False
        for k in g:
            if k in ok: continue
            b=('null' in k or any(m in ok for m in k)) if isinstance(k,frozenset) else all(f=='num' or f in ok for f in S[k])
            if b: ok.add(k); ch=True
    return ok
random.seed(1); N=60000; bad=dict(rule4=0,rule5=0,edge_vs_struct_finite=0,widen=0); err=0
ex={}
for _ in range(N):
    names='ABCD'[:random.randint(1,4)]; S={}
    for s in names:
        fs=[]
        for _ in range(random.randint(0,2)):
            k=random.random()
            if k<.2: fs.append('num')
            elif k<.35: fs.append(random.choice(names))
            else:
                m=set(random.sample(names,random.randint(1,len(names))))
                if random.random()<.4 or len(m)==1: m.add('null')
                fs.append(frozenset(m))
        S[s]=fs
    g=graph(S); r=reach(g); C=lambda k:isinstance(k,frozenset)
    allcut=lambda k,x:C(k)            # box every member: finite iff no struct-only cycle
    edge=lambda k,x:C(k) and k in r[x]
    st=lambda k,x:C(k) and x in r[x]
    ok=finite(g,allcut)
    if finite(g,edge)!=ok or finite(g,st)!=ok: bad['edge_vs_struct_finite']+=1
    scc_no_choice=any(k in r[k] and not any(C(x) and k in r[x] for x in r[k]) for k in g)
    if scc_no_choice!=(not ok): bad['rule4']+=1; ex.setdefault('rule4',S)
    if not ok: err+=1; continue
    b=buildable(g,S)
    for k in g:
        if C(k):
            if ('null' not in k and all(edge(k,m) for m in k))!=(k not in b): bad['rule5']+=1; ex.setdefault('rule5',S)
            w=k|{'null'}
            if w!=k and w in g and any(edge(k,m)!=edge(w,m) for m in k if m!='null'): bad['widen']+=1; ex.setdefault('widen',S)
print(N,'graphs; infinite',err,bad)
for k,v in ex.items(): print(k,{s:[f if isinstance(f,str) else '|'.join(sorted(f)) for f in fs] for s,fs in v.items()})
