#include <stdint.h>
#include <stdlib.h>
#include <stdio.h>
#include <string.h>
typedef struct { int32_t *p; int64_t len, cap; } Vec; typedef struct { char *p; int64_t len, cap; } Str;
typedef struct Node { struct Node *l, *r; int64_t key; double w; } Node; typedef struct { int32_t tag; union { int64_t i; double d; Vec *v; } u; } Val;
_Noreturn __attribute__((cold,noinline)) static void oob(int64_t i,int64_t n){ fprintf(stderr,"index %lld out of bounds %lld\n",i,n); abort(); }
static inline int32_t vget(Vec*v,int64_t i){ if((uint64_t)i>=(uint64_t)v->len) oob(i,v->len); return v->p[i]; }
static inline void vset(Vec*v,int64_t i,int32_t x){ if((uint64_t)i>=(uint64_t)v->len) oob(i,v->len); v->p[i]=x; }
static void vpush(Vec*v,int32_t x){ if(v->len==v->cap){ v->cap=v->cap?v->cap*2:4; v->p=realloc(v->p,v->cap*4); if(!v->p) abort(); } v->p[v->len++]=x; }
static void spush(Str*s,char c){ if(s->len==s->cap){ s->cap=s->cap?s->cap*2:16; s->p=realloc(s->p,s->cap); if(!s->p) abort(); } s->p[s->len++]=c; }
static int64_t f0(Vec*v, int64_t k){
 int64_t s=0; for(int64_t i=0;i<v->len;i++){ int32_t x=vget(v,i); s+=(x * ((x + 56) + (71 + x))); } return s+k*4;
}
static int64_t f1(Vec*v, int64_t k){
 for(int64_t i=0;i+1<v->len;i++){ if(vget(v,i)>vget(v,i+1)+81){ int32_t t=vget(v,i); vset(v,i,vget(v,i+1)); vset(v,i+1,t); } } return k*7;
}
static int64_t f2(Vec*v, int64_t k){
 Vec o={0}; for(int64_t i=0;i<v->len;i++){ int32_t x=vget(v,i); if((x&75)>3) vpush(&o,(int32_t)(k ^ 16)); } int64_t r=o.len; for(int64_t i=0;i<o.len;i++) r+=vget(&o,i); free(o.p); return r;
}
static int64_t f3(Vec*v, int64_t k){
 switch(k&15){ case 0: return 75; case 1: return ((71 + k) & (88 ^ v->len)); case 2: return ((k - k) + (v->len * v->len)); case 3: return ((16 ^ v->len) - (k | 10)); case 4: return ((v->len | 45) ^ (k + v->len)); case 5: return (94 * (v->len * v->len)); case 6: return ((v->len - k) ^ k); case 7: return ((k - v->len) & (v->len & 36)); case 8: return ((k - k) - (k ^ k)); default: return f0(v, k ^ 19); }
}
static int64_t f4(Vec*v, int64_t k){
 if(k<=2) return k; int64_t x=k&1023, y=54; while(x>1){ if(x%8==0) x/=8; else x=x-1; y+=((17 & 80) | (59 & y)); } return y+f0(v, k ^ 62);
}
static int64_t f5(Vec*v, int64_t k){
 double acc=0; for(int64_t i=0;i<v->len;i++){ double d=vget(v,i)*82.5; acc+=d*d/(52.0+i); if(acc>1e12) break; } return (int64_t)acc+f1(v, k ^ 57);
}
static int64_t f6(Vec*v, int64_t k){
 Str s={0}; int64_t x=k<0?-k:k; do{ spush(&s,(char)("0123456789abcdef"[x%9])); x/=9; }while(x); int64_t h=15; for(int64_t i=s.len-1;i>=0;i--) h=h*31+s.p[i]; free(s.p); return h;
}
static int64_t f7(Vec*v, int64_t k){
 Node*root=0; for(int64_t i=0;i<v->len;i++){ int64_t key=vget(v,i)^77; Node**q=&root; while(*q) q=key<(*q)->key?&(*q)->l:&(*q)->r; *q=calloc(1,sizeof(Node)); if(!*q) abort(); (*q)->key=key; } int64_t d=0; for(Node*m=root;m;m=(d&1)?m->l:m->r) d+=m->key; return d;
}
static int64_t f8(Vec*v, int64_t k){
 Val x; if(k&1){ x.tag=0; x.u.i=k*1; } else if(k&2){ x.tag=1; x.u.d=k/73.0; } else { x.tag=2; x.u.v=v; } switch(x.tag){ case 0: return x.u.i; case 1: return (int64_t)(x.u.d*20); default: return x.u.v->len+f5(v, k ^ 79); }
}
static int64_t f9(Vec*v, int64_t k){
 int64_t n=v->len, s=0; for(int64_t i=0;i<n;i++) for(int64_t j=0;j<n;j++) if(((i*j)^k)%4==0) s+=vget(v,i)*(int64_t)vget(v,j); return s+k*4;
}
static int64_t f10(Vec*v, int64_t k){
 int64_t s=0; for(int64_t i=0;i<v->len;i++){ int32_t x=vget(v,i); s+=((63 ^ (i + k)) | ((x - k) - (k | k))); } return s+f2(v, k ^ 46);
}
static int64_t f11(Vec*v, int64_t k){
 for(int64_t i=0;i+1<v->len;i++){ if(vget(v,i)>vget(v,i+1)+99){ int32_t t=vget(v,i); vset(v,i,vget(v,i+1)); vset(v,i+1,t); } } return f8(v, k ^ 43);
}
static int64_t f12(Vec*v, int64_t k){
 Vec o={0}; for(int64_t i=0;i<v->len;i++){ int32_t x=vget(v,i); if((x&82)>13) vpush(&o,(int32_t)((x ^ x) - (46 + k))); } int64_t r=o.len; for(int64_t i=0;i<o.len;i++) r+=vget(&o,i); free(o.p); return r;
}
static int64_t f13(Vec*v, int64_t k){
 switch(k&15){ case 0: return ((58 * k) - k); case 1: return ((k ^ v->len) | k); case 2: return ((k ^ v->len) | (v->len ^ 52)); case 3: return ((k + 20) ^ (19 & 61)); case 4: return (k + 93); case 5: return k; case 6: return ((k * v->len) & (v->len * v->len)); case 7: return (v->len ^ (v->len & 17)); case 8: return k; default: return k*9; }
}
static int64_t f14(Vec*v, int64_t k){
 if(k<=2) return k; int64_t x=k&1023, y=24; while(x>1){ if(x%3==0) x/=3; else x=x-1; y+=(y & (x * 88)); } return y+f7(v, k ^ 14);
}
static int64_t f15(Vec*v, int64_t k){
 double acc=0; for(int64_t i=0;i<v->len;i++){ double d=vget(v,i)*72.5; acc+=d*d/(8.0+i); if(acc>1e12) break; } return (int64_t)acc+f0(v, k ^ 99);
}
static int64_t f16(Vec*v, int64_t k){
 Str s={0}; int64_t x=k<0?-k:k; do{ spush(&s,(char)("0123456789abcdef"[x%15])); x/=15; }while(x); int64_t h=65; for(int64_t i=s.len-1;i>=0;i--) h=h*31+s.p[i]; free(s.p); return h;
}
static int64_t f17(Vec*v, int64_t k){
 Node*root=0; for(int64_t i=0;i<v->len;i++){ int64_t key=vget(v,i)^72; Node**q=&root; while(*q) q=key<(*q)->key?&(*q)->l:&(*q)->r; *q=calloc(1,sizeof(Node)); if(!*q) abort(); (*q)->key=key; } int64_t d=0; for(Node*m=root;m;m=(d&1)?m->l:m->r) d+=m->key; return d;
}
static int64_t f18(Vec*v, int64_t k){
 Val x; if(k&1){ x.tag=0; x.u.i=k*9; } else if(k&2){ x.tag=1; x.u.d=k/57.0; } else { x.tag=2; x.u.v=v; } switch(x.tag){ case 0: return x.u.i; case 1: return (int64_t)(x.u.d*42); default: return x.u.v->len+k*7; }
}
static int64_t f19(Vec*v, int64_t k){
 int64_t n=v->len, s=0; for(int64_t i=0;i<n;i++) for(int64_t j=0;j<n;j++) if(((i*j)^k)%78==0) s+=vget(v,i)*(int64_t)vget(v,j); return s+k*6;
}
static int64_t f20(Vec*v, int64_t k){
 int64_t s=0; for(int64_t i=0;i<v->len;i++){ int32_t x=vget(v,i); s+=(((i ^ 18) + (x | 31)) + ((i | k) - (18 - x))); } return s+f15(v, k ^ 21);
}
int main(int c,char**a){ Vec v={0}; for(int i=0;i<c*8;i++) vpush(&v,i*7); int64_t s=0;
 s+=f0(&v,s+c);
 s+=f1(&v,s+c);
 s+=f2(&v,s+c);
 s+=f3(&v,s+c);
 s+=f4(&v,s+c);
 s+=f5(&v,s+c);
 s+=f6(&v,s+c);
 s+=f7(&v,s+c);
 s+=f8(&v,s+c);
 s+=f9(&v,s+c);
 s+=f10(&v,s+c);
 s+=f11(&v,s+c);
 s+=f12(&v,s+c);
 s+=f13(&v,s+c);
 s+=f14(&v,s+c);
 s+=f15(&v,s+c);
 s+=f16(&v,s+c);
 s+=f17(&v,s+c);
 s+=f18(&v,s+c);
 s+=f19(&v,s+c);
 s+=f20(&v,s+c);
 printf("%lld\n",s); return 0; }
