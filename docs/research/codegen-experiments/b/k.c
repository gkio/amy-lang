#include <stdint.h>
int32_t sum_i32(const int32_t*a,int64_t n){ uint32_t s=0; for(int64_t i=0;i<n;i++) s+=(uint32_t)a[i]; return s; }
void matmul_f64(const double*a,const double*b,double*c,int64_t n){ for(int64_t i=0;i<n;i++)for(int64_t j=0;j<n;j++){ double s=0; for(int64_t k=0;k<n;k++) s+=a[i*n+k]*b[k*n+j]; c[i*n+j]=s; } }
int64_t fib(int64_t n){ return n<2?n:fib(n-1)+fib(n-2); }
