// Own microbenchmark: 24-byte tree nodes; malloc vs thread-local size-class free list vs bump arena.
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
#include <stdint.h>
#include <sys/mman.h>
typedef struct N { struct N *l, *r; long v; } N;
static double now(void){struct timespec t;clock_gettime(CLOCK_MONOTONIC,&t);return t.tv_sec*1e3+t.tv_nsec/1e6;}
#define CHUNK (1u<<20)
static _Thread_local N *fl; static _Thread_local char *bp,*be;
static __attribute__((noinline)) N *refill(void){ char*c=mmap(0,CHUNK,PROT_READ|PROT_WRITE,MAP_ANON|MAP_PRIVATE,-1,0); bp=c+sizeof(N); be=c+CHUNK-sizeof(N); return (N*)c; }
static inline N *fa(void){ N*n=fl; if(__builtin_expect(n!=0,1)){fl=n->l;return n;} if(bp && bp<=be){n=(N*)bp;bp+=sizeof(N);return n;} return refill(); }
static inline void ff(N*n){ n->l=fl; fl=n; }
// arena with rewind
static char *ab,*ap; static inline N*aa(void){N*n=(N*)ap;ap+=sizeof(N);return n;}
// sharded: 64 KiB pages aligned, one free list and used count per page
typedef struct P { struct P*next; N*free; char*bp; uint32_t used; int inq; } P;
#define PG (1u<<16)
static P *cur; static P *avail; static char*pool,*pend;
static __attribute__((noinline)) N *pslow(void);
static inline N *pa(void){ P*p=cur; if(__builtin_expect(p && p->free!=0,1)){N*n=p->free;p->free=n->l;p->used++;return n;} return pslow(); }
static N *pslow(void){
  P*p=cur;
  if(p && p->bp+sizeof(N)<=(char*)p+PG){N*n=(N*)p->bp;p->bp+=sizeof(N);p->used++;return n;}
  if(avail){p=avail;avail=p->next;p->inq=0;cur=p;return pa();}
  if(pool==pend){char*c=mmap(0,CHUNK*65,PROT_READ|PROT_WRITE,MAP_ANON|MAP_PRIVATE,-1,0);pool=(char*)(((uintptr_t)c+PG-1)&~(uintptr_t)(PG-1));pend=pool+CHUNK*64;}
  p=(P*)pool;pool+=PG;p->bp=(char*)p+64;p->free=0;p->used=0;p->inq=0;cur=p;return pa();
}
static inline void pf(N*n){P*p=(P*)((uintptr_t)n&~(uintptr_t)(PG-1));n->l=p->free;p->free=n;p->used--;if(!p->inq&&p!=cur){p->inq=1;p->next=avail;avail=p;}}
#define BUILD(NAME,A) static N*NAME(int d){N*n=A;if(d==0){n->l=n->r=0;}else{N*a=NAME(d-1);N*b=NAME(d-1);n->l=a;n->r=b;}n->v=d;return n;}
BUILD(bm,malloc(sizeof(N))) BUILD(bf,fa()) BUILD(ba,aa()) BUILD(bp_,pa())
#define DROPR(NAME,F) static void NAME(N*n){if(!n)return;N*l=n->l,*r=n->r;NAME(l);NAME(r);F;}
static __attribute__((noinline)) void dm(N*n){while(n){N*r=n->r;if(n->l)dm(n->l);free(n);n=r;}}
static __attribute__((noinline)) void df(N*n){while(n){N*r=n->r;if(n->l)df(n->l);ff(n);n=r;}}   // last field by tail call
static __attribute__((noinline)) void dp(N*n){while(n){N*r=n->r;if(n->l)dp(n->l);pf(n);n=r;}}
// constant stack: a node whose left is being dropped keeps its right; its left slot links to the parent
static __attribute__((noinline)) void di(N*n){N*up=0;for(;;){while(n){N*l=n->l,*r=n->r;if(l&&r){n->l=up;up=n;n=l;}else{ff(n);n=l?l:r;}}if(!up)return;n=up;up=n->l;N*r=n->r;ff(n);n=r;}}
static __attribute__((noinline)) long sum(N*n){if(!n)return 0;return n->v+sum(n->l)+sum(n->r);}
static volatile long sink;
#define T(NAME,B,D) {double bb=1e9,bs=1e9,bd=1e9;for(int i=0;i<15;i++){double t0=now();N*t=B;double t1=now();sink=sum(t);double t2=now();D;double t3=now();if(t1-t0<bb)bb=t1-t0;if(t2-t1<bs)bs=t2-t1;if(t3-t2<bd)bd=t3-t2;}printf("%-34s build %6.2f  walk %6.2f  drop %6.2f ns/node\n",NAME,bb*1e6/nn,bs*1e6/nn,bd*1e6/nn);}
static uint64_t s=88172645463325252ull; static uint64_t rnd(void){s^=s<<13;s^=s>>7;s^=s<<17;return s;}
#define AGE(NAME,AL,FR,B,D) {size_t m=8u<<20;N**v=malloc(m*sizeof*v);for(size_t i=0;i<m;i++){v[i]=AL;v[i]->v=i;}for(size_t i=m-1;i>0;i--){size_t j=rnd()%(i+1);N*t=v[i];v[i]=v[j];v[j]=t;}for(size_t i=0;i<m;i++){N*n=v[i];if(i%4)FR;}double t0=now();N*t=B;double t1=now();sink=sum(t);double t2=now();sink=sum(t);double t3=now();D;double t4=now();printf("aged %-29s build %6.2f  walk %6.2f/%6.2f  drop %6.2f ns/node\n",NAME,(t1-t0)*1e6/nn,(t2-t1)*1e6/nn,(t3-t2)*1e6/nn,(t4-t3)*1e6/nn);free(v);}
#define AGET(NAME,B6,D6,B,D) {size_t m=1u<<16;N**v=malloc(m*sizeof*v);for(size_t i=0;i<m;i++)v[i]=B6;for(size_t i=m-1;i>0;i--){size_t j=rnd()%(i+1);N*t=v[i];v[i]=v[j];v[j]=t;}for(size_t i=0;i<m;i++){N*t=v[i];if(i%4)D6;}double t0=now();N*t=B;double t1=now();sink=sum(t);double t2=now();D;double t3=now();printf("tree-aged %-25s build %6.2f  walk %6.2f  drop %6.2f ns/node\n",NAME,(t1-t0)*1e6/nn,(t2-t1)*1e6/nn,(t3-t2)*1e6/nn);}
int main(int c,char**a){
  int d=c>2?atoi(a[2]):20; double nn=(double)((1l<<(d+1))-1);
  if(!strcmp(a[1],"fresh")){
    ab=ap=mmap(0,(size_t)(nn+1)*sizeof(N),PROT_READ|PROT_WRITE,MAP_ANON|MAP_PRIVATE,-1,0);
    T("malloc/free, tail drop",bm(d),dm(t)) T("free list, tail drop",bf(d),df(t)) T("free list, link-inversion drop",bf(d),di(t))
    T("sharded pages, tail drop",bp_(d),dp(t)) T("bump arena, reset",ba(d),ap=ab)
  } else if(!strcmp(a[1],"aged-m")) AGE("malloc",malloc(sizeof(N)),free(n),bm(d),dm(t))
  else if(!strcmp(a[1],"aged-f")) AGE("single free list",fa(),ff(n),bf(d),df(t))
  else if(!strcmp(a[1],"aged-p")) AGE("sharded pages",pa(),pf(n),bp_(d),dp(t))
  else if(!strcmp(a[1],"tree-m")) AGET("malloc",bm(6),dm(t),bm(d),dm(t))
  else if(!strcmp(a[1],"tree-f")) AGET("single free list",bf(6),df(t),bf(d),df(t))
  else if(!strcmp(a[1],"tree-p")) AGET("sharded pages",bp_(6),dp(t),bp_(d),dp(t))
  else { long n=atol(a[2]); int left=a[1][0]=='l'; N*t=0; for(long i=0;i<n;i++){N*x=fa();x->v=i;N*leaf=0; if(a[1][1]=='2'){leaf=fa();leaf->l=leaf->r=0;} if(left){x->l=t;x->r=leaf;}else{x->r=t;x->l=leaf;}t=x;}
    double t0=now(); if(a[3][0]=='t')df(t);else di(t); printf("%s n=%ld drop=%s ok %.2f ns/node\n",a[1],n,a[3],(now()-t0)*1e6/n); }
}
