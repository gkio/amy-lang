#!/usr/bin/env python3
"""genc.py <nfuncs> <seed>: C source, static functions of 10 families with random bodies, all reachable from main"""
import sys, random
nf=int(sys.argv[1]); R=random.Random(int(sys.argv[2]))
p=print
p('''#include <stdint.h>
#include <stdlib.h>
#include <stdio.h>
#include <string.h>
typedef struct { int32_t *p; int64_t len, cap; } Vec; typedef struct { char *p; int64_t len, cap; } Str;
typedef struct Node { struct Node *l, *r; int64_t key; double w; } Node; typedef struct { int32_t tag; union { int64_t i; double d; Vec *v; } u; } Val;
_Noreturn __attribute__((cold,noinline)) static void oob(int64_t i,int64_t n){ fprintf(stderr,"index %lld out of bounds %lld\\n",i,n); abort(); }
static inline int32_t vget(Vec*v,int64_t i){ if((uint64_t)i>=(uint64_t)v->len) oob(i,v->len); return v->p[i]; }
static inline void vset(Vec*v,int64_t i,int32_t x){ if((uint64_t)i>=(uint64_t)v->len) oob(i,v->len); v->p[i]=x; }
static void vpush(Vec*v,int32_t x){ if(v->len==v->cap){ v->cap=v->cap?v->cap*2:4; v->p=realloc(v->p,v->cap*4); if(!v->p) abort(); } v->p[v->len++]=x; }
static void spush(Str*s,char c){ if(s->len==s->cap){ s->cap=s->cap?s->cap*2:16; s->p=realloc(s->p,s->cap); if(!s->p) abort(); } s->p[s->len++]=c; }''')
def expr(d,vs):
    if d==0 or R.random()<.2: return R.choice(vs+[str(R.randint(1,97))])
    return f'({expr(d-1,vs)} {R.choice(["+","-","*","^","&","|"])} {expr(d-1,vs)})'
names=[]
def call(): 
    return f'{R.choice(names)}(v, k ^ {R.randint(1,99)})' if names and R.random()<.6 else f'k*{R.randint(3,9)}'
for i in range(nf):
    f=i%10; n=f'f{i}'; a,b,c=(R.randint(1,99) for _ in range(3))
    p(f'static int64_t {n}(Vec*v, int64_t k){{')
    if f==0: p(f' int64_t s=0; for(int64_t i=0;i<v->len;i++){{ int32_t x=vget(v,i); s+={expr(3,["x","i","k"])}; }} return s+{call()};')
    if f==1: p(f' for(int64_t i=0;i+1<v->len;i++){{ if(vget(v,i)>vget(v,i+1)+{a}){{ int32_t t=vget(v,i); vset(v,i,vget(v,i+1)); vset(v,i+1,t); }} }} return {call()};')
    if f==2: p(f' Vec o={{0}}; for(int64_t i=0;i<v->len;i++){{ int32_t x=vget(v,i); if((x&{a})>{b%16}) vpush(&o,(int32_t){expr(2,["x","k"])}); }} int64_t r=o.len; for(int64_t i=0;i<o.len;i++) r+=vget(&o,i); free(o.p); return r;')
    if f==3: p(' switch(k&15){'+''.join(f' case {j}: return {expr(2,["k","v->len"])};' for j in range(9))+f' default: return {call()}; }}')
    if f==4: p(f' if(k<=2) return k; int64_t x=k&1023, y={a}; while(x>1){{ if(x%{b%7+2}==0) x/={b%7+2}; else x=x-1; y+={expr(2,["x","y"])}; }} return y+{call()};')
    if f==5: p(f' double acc=0; for(int64_t i=0;i<v->len;i++){{ double d=vget(v,i)*{a}.5; acc+=d*d/({b}.0+i); if(acc>1e12) break; }} return (int64_t)acc+{call()};')
    if f==6: p(f' Str s={{0}}; int64_t x=k<0?-k:k; do{{ spush(&s,(char)("0123456789abcdef"[x%{a%14+2}])); x/={a%14+2}; }}while(x); int64_t h={b}; for(int64_t i=s.len-1;i>=0;i--) h=h*31+s.p[i]; free(s.p); return h;')
    if f==7: p(f' Node*root=0; for(int64_t i=0;i<v->len;i++){{ int64_t key=vget(v,i)^{a}; Node**q=&root; while(*q) q=key<(*q)->key?&(*q)->l:&(*q)->r; *q=calloc(1,sizeof(Node)); if(!*q) abort(); (*q)->key=key; }} int64_t d=0; for(Node*m=root;m;m=(d&1)?m->l:m->r) d+=m->key; return d;')
    if f==8: p(f' Val x; if(k&1){{ x.tag=0; x.u.i=k*{a}; }} else if(k&2){{ x.tag=1; x.u.d=k/{b}.0; }} else {{ x.tag=2; x.u.v=v; }} switch(x.tag){{ case 0: return x.u.i; case 1: return (int64_t)(x.u.d*{c}); default: return x.u.v->len+{call()}; }}')
    if f==9: p(f' int64_t n=v->len, s=0; for(int64_t i=0;i<n;i++) for(int64_t j=0;j<n;j++) if(((i*j)^k)%{a}==0) s+=vget(v,i)*(int64_t)vget(v,j); return s+{call()};')
    p('}'); names.append(n)
p('int main(int c,char**a){ Vec v={0}; for(int i=0;i<c*8;i++) vpush(&v,i*7); int64_t s=0;')
for n in names: p(f' s+={n}(&v,s+c);')
p(' printf("%lld\\n",s); return 0; }')
