#include "k.h"
FN(stencil){ for(i64 i=1;i<n-1;i++){ CK(i-1,la);CK(i,la);CK(i+1,la);CK(i,lb); b[i]=a[i-1]+a[i]+a[i+1]; } return 0; }
FN(stencil_alen){ for(i64 i=1;i<la-1;i++){ CK(i-1,la);CK(i,la);CK(i+1,la);CK(i,lb); b[i]=a[i-1]+a[i]+a[i+1]; } return 0; }
FN(reverse_sum){ i32 s=0; for(i64 i=n-1;i>=0;i--){ CK(i,la); s+=(uint32_t)a[i]; } return s; }
FN(reverse_alen){ i32 s=0; for(i64 i=la-1;i>=0;i--){ CK(i,la); s+=(uint32_t)a[i]; } return s; }
FN(stride2){ i32 s=0; for(i64 i=0;i<n;i+=2){ CK(i,la); s+=(uint32_t)a[i]; } return s; }
FN(indirect){ i32 s=0; for(i64 i=0;i<n;i++){ CK(i,lb); i64 j=b[i]; CK(j,la); s+=(uint32_t)a[j]; } return s; }
FN(indirect_nock){ i32 s=0; for(i64 i=0;i<n;i++){ s+=(uint32_t)a[b[i]]; } return s; }
FN(cond_sum){ i32 s=0; for(i64 i=0;i<n;i++){ CK(i,la); if(a[i]>3){ CK(i,la); s+=(uint32_t)a[i]; } } return s; }
FN(cond_store){ for(i64 i=0;i<n;i++){ CK(i,la); if(a[i]>3){ CK(i,lb); b[i]=a[i]; } } return 0; }
FN(find){ for(i64 i=0;i<n;i++){ CK(i,la); if(a[i]==0x7fffffff) return i; } return -1; }
FN(find_alen){ for(i64 i=0;i<la;i++){ CK(i,la); if(a[i]==0x7fffffff) return i; } return -1; }
FN(add_ovf){ for(i64 i=0;i<n;i++){ CK(i,la);CK(i,lb); i32 r; if(__builtin_expect(__builtin_sadd_overflow(a[i],b[i],&r),0)) panic0(); a[i]=r; } return 0; }
FN(add_ovf_sticky){ bool of=0; for(i64 i=0;i<n;i++){ CK(i,la);CK(i,lb); i32 r; of|=__builtin_sadd_overflow(a[i],b[i],&r); a[i]=r; } if(of) panic0(); return 0; }
FN(sum_ovf_i64acc){ i64 s=0; for(i64 i=0;i<n;i++){ CK(i,la); s+=a[i]; } if(s!=(i32)s) panic0(); return s; }
FN(push){ i64 len=0; i32*o=b; i64 cap=lb; for(i64 i=0;i<n;i++){ CK(i,la); if(__builtin_expect(len==cap,0)){ o=grow(o,cap*2); cap*=2; } o[len++]=a[i]*3; } return len; }
FN(mat_row){ i64 w=64; i32 s=0; for(i64 y=0;y<n/64;y++) for(i64 x=0;x<w;x++){ i64 k=y*w+x; CK(k,la); s+=(uint32_t)a[k]; } return s; }
FN(copy_loop){ for(i64 i=0;i<n;i++){ CK(i,la);CK(i,lb); b[i]=a[i]; } return 0; }
FN(fill_loop){ for(i64 i=0;i<n;i++){ CK(i,lb); b[i]=0; } return 0; }
