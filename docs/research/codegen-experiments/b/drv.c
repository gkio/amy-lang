#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <time.h>
int32_t sum_i32(const int32_t*,int64_t); void matmul_f64(const double*,const double*,double*,int64_t); int64_t fib(int64_t);
static double now(void){return (double)clock_gettime_nsec_np(CLOCK_UPTIME_RAW);} static int cmp(const void*a,const void*b){double x=*(double*)a,y=*(double*)b;return(x>y)-(x<y);}
int main(void){ enum{N=4096,M=200,S=21}; static int32_t a[N]; static double x[M*M],y[M*M],z[M*M],t[2000]; for(int i=0;i<N;i++)a[i]=i*7-3; for(int i=0;i<M*M;i++){x[i]=i%7;y[i]=i%5;}
 volatile int64_t sink=0; for(int s=0;s<1000;s++){double t0=now();for(int r=0;r<16;r++){sink+=sum_i32(a,N);}t[s]=(now()-t0)/16/N;} qsort(t,1000,8,cmp); printf("sum ns/elem med %.3f min %.3f | ",t[500],t[0]);
 for(int s=0;s<S;s++){double t0=now();matmul_f64(x,y,z,M);t[s]=(now()-t0)/1e6;} qsort(t,S,8,cmp); printf("matmul200 ms med %.2f min %.2f | ",t[S/2],t[0]);
 for(int s=0;s<S;s++){double t0=now();sink+=fib(32);t[s]=(now()-t0)/1e6;} qsort(t,S,8,cmp); printf("fib32 ms med %.2f min %.2f | chk %d %.0f %lld\n",t[S/2],t[0],sum_i32(a,N),z[777],fib(20)); }
