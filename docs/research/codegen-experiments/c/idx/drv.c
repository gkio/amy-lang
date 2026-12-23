#include "k.h"
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
enum{N=4096,SM=400,REP=16}; static i32 A[N],B[N];
void panic0(void){abort();} void panic2(i64 i,i64 l){printf("oob %lld %lld\n",i,l);abort();} i32*grow(i32*p,i64 c){(void)c;abort();}
static int cmp(const void*a,const void*b){double x=*(double*)a,y=*(double*)b;return(x>y)-(x<y);}
#define X(f) i64 f(ARGS);
#include "list.h"
#undef X
int main(void){ static double t[SM];
#define X(f) { memset(A,0,sizeof A); for(int i=0;i<N;i++)B[i]=0; for(int s=0;s<SM;s++){ double t0=clock_gettime_nsec_np(CLOCK_UPTIME_RAW); for(int r=0;r<REP;r++){ f(A,N,B,N,N); __asm__ volatile("":::"memory"); } t[s]=(clock_gettime_nsec_np(CLOCK_UPTIME_RAW)-t0)/(REP*(double)N);} qsort(t,SM,8,cmp); printf("%s %.4f %.4f\n",#f,t[SM/2],t[0]); }
#include "list.h"
}
