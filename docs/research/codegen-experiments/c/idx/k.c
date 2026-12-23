#include "k.h"
#define W(x,y) ((i32)((uint32_t)(x)+(uint32_t)(y)))
static inline i32 ck(i32 x,i32 y){ i32 r; if(__builtin_expect(__builtin_sadd_overflow(x,y,&r),0)) panic0(); return r; }
FN(st_i64){ for(i64 i=1;i<n-1;i++){ CK(i-1,la);CK(i,la);CK(i+1,la);CK(i,lb); b[i]=a[i-1]+a[i]+a[i+1]; } return 0; }
FN(st_i32_nsw){ i32 m=(i32)n-1; for(i32 i=1;i<m;i++){ CK((i64)(i-1),la);CK((i64)i,la);CK((i64)(i+1),la);CK((i64)i,lb); b[i]=a[i-1]+a[i]+a[i+1]; } return 0; }
FN(st_i32_wrap){ i32 m=(i32)n-1; for(i32 i=1;i<m;i=W(i,1)){ i64 p=W(i,-1),q=W(i,1); CK(p,la);CK((i64)i,la);CK(q,la);CK((i64)i,lb); b[i]=a[p]+a[i]+a[q]; } return 0; }
FN(st_i32_checked){ i32 m=(i32)n-1; for(i32 i=1;i<m;i=ck(i,1)){ i64 p=ck(i,-1),q=ck(i,1); CK(p,la);CK((i64)i,la);CK(q,la);CK((i64)i,lb); b[i]=a[p]+a[i]+a[q]; } return 0; }
FN(row_i64){ i32 s=0; for(i64 y=0;y<n/64;y++) for(i64 x=0;x<64;x++){ i64 k=y*64+x; CK(k,la); s=W(s,a[k]); } return s; }
FN(row_i32_wrap){ i32 s=0,h=(i32)(n/64); for(i32 y=0;y<h;y=W(y,1)) for(i32 x=0;x<64;x=W(x,1)){ i64 k=W((uint32_t)y*64u,x); CK(k,la); s=W(s,a[k]); } return s; }
FN(row_i32_checked){ i32 s=0,h=(i32)(n/64); for(i32 y=0;y<h;y=ck(y,1)) for(i32 x=0;x<64;x=ck(x,1)){ i32 t; if(__builtin_mul_overflow(y,64,&t)) panic0(); i64 k=ck(t,x); CK(k,la); s=W(s,a[k]); } return s; }
