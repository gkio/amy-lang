#include <stdio.h>
#include <stdlib.h>
#include <time.h>
#include <stdint.h>
enum{N=4096,SM=400,REP=16}; static int A[N]; void panic2(long i,long l){(void)i;(void)l;abort();}
static int cmp(const void*a,const void*b){double x=*(double*)a,y=*(double*)b;return(x>y)-(x<y);}
#define L X(f_len_plain) X(f_len_all) X(f_n_ck_all) X(f_n_ck_noassume) X(f_len_ck_all)
#define X(f) long f(int*,long,long);
L
#undef X
int main(void){static double t[SM];
#define X(f) for(int s=0;s<SM;s++){double t0=clock_gettime_nsec_np(CLOCK_UPTIME_RAW);for(int r=0;r<REP;r++){f(A,N,N);__asm__ volatile("":::"memory");}t[s]=(clock_gettime_nsec_np(CLOCK_UPTIME_RAW)-t0)/(REP*(double)N);}qsort(t,SM,8,cmp);printf("%-18s med %.3f min %.3f\n",#f,t[SM/2],t[0]);
L }
