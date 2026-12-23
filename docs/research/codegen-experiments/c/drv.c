#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
#include "table.h"
enum { N = 4096, SAMPLES = 400, REP = 16 };
static double A[N], B[N]; static S HA = {A, N}, HB = {B, N}; static void *KEEP;
void panic0(void){ abort(); } void panic1(int s){ (void)s; abort(); } void panic2(long i,long l){ (void)i;(void)l; abort(); }
static int cmp(const void*a,const void*b){ double x=*(double*)a,y=*(double*)b; return (x>y)-(x<y); }
static double now(void){ return (double)clock_gettime_nsec_np(CLOCK_UPTIME_RAW); }
int main(void){
  static double t[SAMPLES];
#define ROW(nm, call) { memset(A,0,sizeof A); memset(B,0,sizeof B); \
    for(int s=0;s<SAMPLES;s++){ double t0=now(); for(int r=0;r<REP;r++){ (void)call; __asm__ volatile("":::"memory"); } t[s]=(now()-t0)/(REP*(double)N);} \
    qsort(t,SAMPLES,sizeof *t,cmp); printf("%s %.4f %.4f\n", nm, t[SAMPLES/2], t[0]); }
  ROWS
}
