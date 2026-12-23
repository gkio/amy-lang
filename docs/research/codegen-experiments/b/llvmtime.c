// in-process: parse .ll -> default<Ox> -> object in memory, n iterations. usage: llvmtime k.ll <0..3> <n>
#include <llvm-c/Core.h>
#include <llvm-c/IRReader.h>
#include <llvm-c/Target.h>
#include <llvm-c/TargetMachine.h>
#include <llvm-c/Transforms/PassBuilder.h>
#include <stdio.h>
#include <stdlib.h>
#include <time.h>
static double now(void){return clock_gettime_nsec_np(CLOCK_UPTIME_RAW)/1e3;} static int cmp(const void*a,const void*b){double x=*(double*)a,y=*(double*)b;return(x>y)-(x<y);}
int main(int c,char**v){ int O=atoi(v[2]),n=atoi(v[3]); LLVMInitializeNativeTarget(); LLVMInitializeNativeAsmPrinter(); char*e=0; LLVMTargetRef T; char*tr=LLVMGetDefaultTargetTriple(); if(LLVMGetTargetFromTriple(tr,&T,&e)){puts(e);return 1;}
 double*t=malloc(n*8),first=0; for(int i=0;i<n;i++){ double t0=now(); LLVMContextRef C=LLVMContextCreate(); LLVMMemoryBufferRef b; if(LLVMCreateMemoryBufferWithContentsOfFile(v[1],&b,&e)){puts(e);return 1;} LLVMModuleRef M; if(LLVMParseIRInContext(C,b,&M,&e)){puts(e);return 1;}
 LLVMTargetMachineRef TM=LLVMCreateTargetMachine(T,tr,"apple-m1","",O,LLVMRelocPIC,LLVMCodeModelDefault); if(O==0) LLVMSetTargetMachineFastISel(TM,1); char p[32]; snprintf(p,32,"default<O%d>",O); LLVMPassBuilderOptionsRef o=LLVMCreatePassBuilderOptions(); LLVMErrorRef er=LLVMRunPasses(M,p,TM,o); if(er){puts(LLVMGetErrorMessage(er));return 1;}
 LLVMMemoryBufferRef out; if(LLVMTargetMachineEmitToMemoryBuffer(TM,M,LLVMObjectFile,&e,&out)){puts(e);return 1;} LLVMDisposeMemoryBuffer(out); LLVMDisposePassBuilderOptions(o); LLVMDisposeTargetMachine(TM); LLVMDisposeModule(M); LLVMContextDispose(C); t[i]=now()-t0; if(!i) first=t[0]; }
 qsort(t,n,8,cmp); printf("O%d first=%.0fus median=%.0fus min=%.0fus n=%d\n",O,first,t[n/2],t[0],n); }
