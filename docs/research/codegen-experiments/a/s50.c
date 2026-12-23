#include <stdint.h>
typedef struct{int32_t*p;int64_t len;}V;
_Noreturn void abort(void);
int32_t sum(V*v){ int32_t s=0; for(int64_t i=0;i<v->len;i++){ if((uint64_t)i>=(uint64_t)v->len) abort(); s+=v->p[i]; } return s; }
