#include "k.h"
#define DEREF(p,l) __builtin_assume_dereferenceable(p,(l)*4)
FN(find_d){ DEREF(a,la); for(i64 i=0;i<n;i++){ CK(i,la); if(a[i]==0x7fffffff) return i; } return -1; }
FN(find_alen_d){ DEREF(a,la); for(i64 i=0;i<la;i++){ CK(i,la); if(a[i]==0x7fffffff) return i; } return -1; }
FN(find_alen_nock_d){ DEREF(a,la); for(i64 i=0;i<la;i++){ if(a[i]==0x7fffffff) return i; } return -1; }
FN(find_alen_nock){ for(i64 i=0;i<la;i++){ if(a[i]==0x7fffffff) return i; } return -1; }
FN(add_ovf_xor){ for(i64 i=0;i<n;i++){ CK(i,la);CK(i,lb); i32 r=(i32)((uint32_t)a[i]+(uint32_t)b[i]); if(__builtin_expect(((a[i]^r)&(b[i]^r))<0,0)) panic0(); a[i]=r; } return 0; }
FN(add_ovf_xor_sticky){ i32 of=0; for(i64 i=0;i<n;i++){ CK(i,la);CK(i,lb); i32 r=(i32)((uint32_t)a[i]+(uint32_t)b[i]); of|=(a[i]^r)&(b[i]^r); a[i]=r; } if(of<0) panic0(); return 0; }
FN(sum_ovf_wide_chk){ i32 s=0; for(i64 i=0;i<n;i++){ CK(i,la); i64 t=(i64)s+a[i]; if(__builtin_expect(t!=(i32)t,0)) panic0(); s=(i32)t; } return s; }
FN(reverse_min){ i32 s=0; if(n>0 && (u64)(n-1)>=(u64)la) panic2(n-1,la); for(i64 i=n-1;i>=0;i--){ s+=(uint32_t)a[i]; } return s; }
FN(cond_store_split){ i64 m=n<0?0:n; if(m>la)m=la; if(m>lb)m=lb; for(i64 i=0;i<m;i++){ if(a[i]>3) b[i]=a[i]; } for(i64 i=m;i<n;i++){ CK(i,la); if(a[i]>3){ CK(i,lb); b[i]=a[i]; } } return 0; }
