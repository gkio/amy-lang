import json,subprocess,sys,os,re
sys.path.insert(0,'.')
from progs import P
A='/private/tmp/claude-501/s/301537859722/scratchpad/audit/target/release/amy'
d='/private/tmp/claude-501/s/301537859722/scratchpad/audit/p/'
only=sys.argv[1:]
res=json.load(open('out/progs.json')) if os.path.exists('out/progs.json') else {}
for k,(least,body) in P.items():
    id=k.split()[0]
    if only and id not in only: continue
    lines={i+1 for i,l in enumerate(body.split('\n')) if '//!' in l}
    r={}
    for n in (1000,4000):
        o=subprocess.run([A,'profile','run','--collect','memory',id+'.amy','--',str(n)],cwd=d,capture_output=True,text=True)
        try: j=json.loads(o.stdout)
        except Exception: print(id,'FAILED',o.stdout[:300],o.stderr[:600]); break
        if j['status'] not in('ok',): print(id,j['status'],j.get('message','')[:600]); 
        if o.stderr.strip(): print(id,'stderr:',o.stderr[:200])
        m=j.get('metrics')
        if not m: break
        run=j['run']; rows=[]; off=0
        while True:
            t=json.loads(subprocess.run([A,'profile','show',run,'--focus','operations','--limit','50','--offset',str(off)],cwd=d,capture_output=True,text=True).stdout)
            rows+=t['rows']; off+=len(t['rows'])
            if off>=t['total_rows'] or not t['rows']: break
        s={'allocations':0,'allocated_bytes':0,'copied_bytes':0,'copies':0,'implicit':0}; ops=set()
        for x in rows:
            at=x.get('at') or ''
            q=at.split(':')
            if len(q)>1 and q[1].isdigit() and int(q[1]) in lines:
                for f in ('allocations','allocated_bytes','copied_bytes','copies'): s[f]+=x.get(f,0) or 0
                if x['operation']=='implicit-copy': s['implicit']+=x.get('copies',0) or 0
                if x.get('allocations') or x.get('copied_bytes'): ops.add(x['operation']+':'+str(x.get('via')))
        s['total']={f:m.get(f,0) for f in ('allocations','allocated_bytes','copied_bytes','peak_live_bytes')}
        s['ops']=sorted(ops); s['findings']=[(f.get('operation') or f.get('kind')) for f in j['findings']][:4]
        r[str(n)]=s
    if len(r)==2: res[k]=r; a,b=r['1000'],r['4000']; print(f"{k[:70]:70} al {a['allocations']}→{b['allocations']} by {a['allocated_bytes']}→{b['allocated_bytes']} cp {a['copied_bytes']}→{b['copied_bytes']} impl {a['implicit']}→{b['implicit']} | {b['ops'][:4]}")
json.dump(res,open('out/progs.json','w'))
