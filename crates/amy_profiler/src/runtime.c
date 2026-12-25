// Observes a program from the inside, for `amy profile`. It is linked with programs that are built for that and with no
// others. `amy_profile_begin` runs before `main` does anything.
//
// Everything it learns goes straight into a file that is mapped into memory, so what there is by then survives any way
// a program can end. `raw.rs` reads the file and says what the numbers mean; both change together.
//
// Two things happen. A thread of its own looks every now and then where the others are (on Linux, it asks them with a
// signal). And calls of the program to the system, such as `malloc` and `read`, come here first: only those of the
// program and Amy's library, not those that the system makes itself.
//
// Nothing here may use what the loader in `object.rs` does not know: variables of the system, thread-local variables and
// addresses of the system's functions.
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <poll.h>
#include <pthread.h>
#include <sched.h>
#include <stdatomic.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/socket.h>
#include <sys/uio.h>
#include <time.h>
#include <unistd.h>

#ifdef __APPLE__
#include <mach/mach.h>
#include <mach/mach_vm.h>
#include <signal.h>
#include <mach/mach_time.h>
#include <malloc/malloc.h>
#include <pthread/qos.h>
#include <sys/event.h>
// `object.rs` renames what the program asks for.
#define OWN(name) amy_profile_##name
#define REAL(name) name
#else
#include <malloc.h>
#include <signal.h>
#include <sys/epoll.h>
#include <sys/select.h>
#include <stdio.h>
#include <sys/prctl.h>
#include <sys/resource.h>
#include <sys/syscall.h>
#include <ucontext.h>
// The linker does, with `--wrap`.
#define malloc_size malloc_usable_size
#define OWN(name) __wrap_##name
#define REAL(name) __real_##name
extern __typeof__(malloc) __real_malloc;
extern __typeof__(calloc) __real_calloc;
extern __typeof__(realloc) __real_realloc;
extern __typeof__(free) __real_free;
extern __typeof__(read) __real_read;
extern __typeof__(write) __real_write;
extern __typeof__(writev) __real_writev;
extern __typeof__(recv) __real_recv;
extern __typeof__(send) __real_send;
extern __typeof__(accept) __real_accept;
extern __typeof__(poll) __real_poll;
extern __typeof__(usleep) __real_usleep;
extern __typeof__(nanosleep) __real_nanosleep;
extern __typeof__(clock_nanosleep) __real_clock_nanosleep;
extern __typeof__(epoll_wait) __real_epoll_wait;
extern __typeof__(sleep) __real_sleep;
extern __typeof__(select) __real_select;
extern __typeof__(execve) __real_execve;
extern __typeof__(execv) __real_execv;
extern __typeof__(execvp) __real_execvp;
extern __typeof__(pthread_create) __real_pthread_create;
extern __typeof__(pthread_join) __real_pthread_join;
extern __typeof__(pthread_mutex_lock) __real_pthread_mutex_lock;
extern __typeof__(pthread_mutex_unlock) __real_pthread_mutex_unlock;
extern __typeof__(pthread_cond_wait) __real_pthread_cond_wait;
extern __typeof__(pthread_cond_timedwait) __real_pthread_cond_timedwait;
#ifdef AMY_PATH
extern __typeof__(pthread_cond_signal) __real_pthread_cond_signal;
extern __typeof__(pthread_cond_broadcast) __real_pthread_cond_broadcast;
#endif
extern __typeof__(exit) __real_exit;
extern __typeof__(_exit) __real__exit;
#ifdef AMY_COPIES
extern __typeof__(memcpy) __real_memcpy;
extern __typeof__(memmove) __real_memmove;
// Clang calls these for large structs as well. The linker would lead such a call to the functions here, which then wait for a
// lock that their own thread has.
__asm__(".set memcpy, __real_memcpy\n.set memmove, __real_memmove");
#endif
#endif

typedef uint64_t u64;
typedef _Atomic uint64_t shared;

// How often a thread is asked where it is, and after how much processor time it says so by itself.
#define INTERVAL_NS 1000000
#define TIMER_NS 2000000

// ---- the file ----

enum { MAGIC, PID, BEGIN, END, MAIN, OWN_CPU, TICKS, INTERVAL, RATE, LOST_STACKS, LOST_THREADS, LOST_BLOCKS, CUT_STACKS, THREADS_USED,
       ADDRESSES_USED, LIVE, PEAK, PEAK_AT, UNKNOWN_FREES, COUNTS_SIZE, FAILED, OWN_CODE, OWN_CODE_END, OWN_SYSTEM, OWN_SWITCHES,
       OWN_FORCED, MOMENTS_USED, UNSEEN, UNSEEN_WALL, NOTES_USED, STACK_SIZE, MOMENTS = 64, HEADER = 2048 };

// What there was by a moment, from the beginning. There are always enough of them and never too many.
enum { WHEN, CPU_BY_THEN, BUSY_BY_THEN, LIVE_THEN, ALLOCATED_BY_THEN, MOMENT = 8, MOST_MOMENTS = 128 };

// Of each thread. Only the thread itself changes them, but for `CPU` and `SAMPLES`. `DOING` is the call to the system that
// it is in, by the numbers below. `QUEUED` is one more than it was, or 0 if the system does not say. `ASKED` is set by
// the signal that asks where the thread is. `LATEST` is the processor time of the last sample until it is shared out, and
// `LATEST_STACK` where that was. The last three are copies that `stacks` does not have yet: of which stack, how many,
// and their bytes. `SHARED_BY` is how many threads had this place, one after the other. `LATEST_UNSEEN` is the part of
// `LATEST` in which nobody knows where the thread was. The last four are for `note`: the light task that the thread is busy with, or 0,
// the one that stands for the thread itself, what the next call waits for, and whether it brings news from outside.
enum { ID, STARTED, ENDED, CPU, SAMPLES, ALLOCATIONS, ALLOCATED, FREES, REALLOCATIONS, COPIES, COPIED, READS, READ_BYTES, WRITES,
       WRITTEN, IO_TIME, WAITS, WAITED, LOCKS, LOCKS_WAITED, LOCK_TIME, UNTIL, RANDOM, LOW, HIGH, CPU_BEFORE, DOING, QUEUED, ASKED,
       LATEST, LATEST_STACK, COPY_STACK, COPY_CALLS, COPY_BYTES, SHARED_BY, LATEST_UNSEEN, TASK, OWN_TASK, AWAITED, NEWS, THREAD = 40 };

// Of each stack. Numbers of allocations count in parts of 256, since each one that is recorded can stand for others.
enum { HASH, PLACE, CPU_SAMPLES, CPU_TIME, ALLOCS, ALLOC_BYTES, HELD, HELD_BYTES, HELD_AT_PEAK, MOVES, MOVED_BYTES, FREED, FREED_BYTES,
       CALLS, CALL_BYTES, CALL_TIME, RECORDED, FIRST_TIME, WALL, TEMPORARY, FREED_ELSEWHERE, OTHERS_WAITED,
       // Only with `AMY_WASTE`, in the order of `WASTE` in `raw.rs`.
       UNUSED, UNTOUCHED, NEVER_USED, OVERSIZED, ENDED_ARRAYS, WHOLE_COPIES, WHOLE_BYTES, NEEDLESS, NEEDLESS_BYTES, MOVABLE, MOVABLE_BYTES, NEEDLESS_AT_PEAK,
       ENTRIES, LOST_ENTRIES, MORE_ENTRIES, MORE_HELD,
#ifdef AMY_WASTE
       STACK = 40 };
#else
       STACK = 24 };
#endif

// What a stack ends with, if that is a call to the system instead of an address.
enum { MALLOC = 1, CALLOC, REALLOC, FREE, MEMCPY, MEMMOVE, READ, WRITE, WRITEV, RECV, SEND, ACCEPT, POLL, SLEEP, EVENTS, JOIN, LOCK, WAIT, UNLOCK, SELECT };

enum { TAKEN = 1, MAX_THREADS = 256, MAX_STACKS = 1 << 15, MAX_ADDRESSES = 1 << 20, DEPTH = 96, PAGE = 16 << 10 };
// The register that holds where a function returns to is not always in use. This marks an address from it.
#define MAYBE (1ull << 63)
#define WHOLE 256
#define MAGIC_NUMBER 0x31464f5250594d41ull // "AMYPROF1"
// Addresses have 48 bits. Above, processors of Arm can keep signatures.
#define ADDRESS 0xffffffffffff

struct File {
  shared header[HEADER];
  u64 threads[MAX_THREADS + 1][THREAD]; // The last is for all those that have no place of their own.
  shared stacks[MAX_STACKS + 1][STACK]; // The last is for those that have no place any more.
  u64 addresses[MAX_ADDRESSES];
};

static struct File *file;
static pthread_key_t key; // Its value is the place of the thread in `threads`, and `thread_ended` gets it.
#ifdef __APPLE__
// Programs that are loaded into memory cannot have variables of threads.
#define SELF ((u64 *)pthread_getspecific(key))
#define SET_SELF(me)
#else
// Asking for the key would be a call of the system for each call that is watched, and would count for that one.
static __thread u64 *self;
#define SELF self
// Asks a thread where it is. No program uses this signal; SIGPROF belongs to other profilers.
#define LOOK (SIGRTMAX - 2)
static __thread int timer = -1;
// The system looks at that timer at every tick while the thread runs, so there are two samples in this time. If there are
// not, the thread did not run at all: the host of a virtual machine can stop it, and the clock of the thread goes on.
static u64 longest_gap = 2 * (TIMER_NS + 10000000);

// Lets the thread itself get that signal after some processor time. On a busy computer, the thread that asks the others
// gets a processor too late, and all that a thread did in between would count for the place where it is seen then.
static void start_timer(u64 random) {
  struct sigevent event = {.sigev_notify = SIGEV_THREAD_ID, .sigev_signo = LOOK};
  event._sigev_un._tid = gettid();
  // In place of the function of the C library, which older versions have in a library of its own.
  if (syscall(SYS_timer_create, CLOCK_THREAD_CPUTIME_ID, &event, &timer)) { timer = -1; return; }
  // The first one comes at any time, so that short threads are seen as often as they should be.
  struct itimerspec times = {{0, TIMER_NS}, {0, 1 + random % TIMER_NS}};
  syscall(SYS_timer_settime, timer, 0, &times, NULL);
}

static void stop_timer(void) {
  if (timer >= 0) syscall(SYS_timer_delete, timer);
  timer = -1;
}
#define SET_SELF(me) self = me
#endif
static atomic_int over;
static pthread_t looker; // The thread that looks at the others, or 0.
static pid_t parent; // Whoever asked for this. Without it, nobody would stop the program.
static u64 rate; // Bytes from one recorded allocation to the next, or 0 to record all.
// The file, while someone looks from outside, see `outside.rs`. Then `file` is NULL, so nothing here does more than to
// pass calls on: what it did would be counted as well.
static struct File *held;

static u64 now(void) {
#ifdef __APPLE__
  return clock_gettime_nsec_np(CLOCK_UPTIME_RAW);
#else
  struct timespec t;
  clock_gettime(CLOCK_MONOTONIC, &t);
  return t.tv_sec * 1000000000ull + t.tv_nsec;
#endif
}

static u64 own_cpu(void) {
  struct timespec t;
  clock_gettime(CLOCK_THREAD_CPUTIME_ID, &t);
  return t.tv_sec * 1000000000ull + t.tv_nsec;
}

#define NOBODY (file->threads[MAX_THREADS])

static void add(shared *number, u64 more) { atomic_fetch_add_explicit(number, more, memory_order_relaxed); }

// ---- threads ----

// A place for one more thread. If there is none left, it goes on with the numbers of one that ended.
static u64 *place_for_thread(void) {
  u64 number = atomic_fetch_add(&file->header[THREADS_USED], 1);
  if (number < MAX_THREADS) return file->threads[number];
  for (u64 i = 0; i < MAX_THREADS; i++) {
    u64 ended = atomic_load((shared *)&file->threads[i][ENDED]);
    if (ended > TAKEN && atomic_compare_exchange_strong((shared *)&file->threads[i][ENDED], &ended, TAKEN)) return file->threads[i];
  }
  add(&file->header[LOST_THREADS], 1);
  return NOBODY; // Several use it at the same time, so its numbers can be too low.
}

static u64 *register_thread(void) {
  u64 *me = place_for_thread();
  if (me == NOBODY) {
    add((shared *)&me[SHARED_BY], 1);
    if (!me[STARTED]) me[STARTED] = now();
    pthread_setspecific(key, me);
    SET_SELF(me);
    return me;
  }
  char here;
#ifdef __APPLE__
  uint64_t id;
  pthread_threadid_np(NULL, &id);
  me[ID] = id;
  me[HIGH] = (u64)pthread_get_stackaddr_np(pthread_self());
  me[LOW] = me[HIGH] - pthread_get_stacksize_np(pthread_self());
#else
  me[ID] = gettid();
  pthread_attr_t attributes;
  void *low;
  size_t size;
  if (pthread_getattr_np(pthread_self(), &attributes) == 0) {
    pthread_attr_getstack(&attributes, &low, &size);
    pthread_attr_destroy(&attributes);
    me[LOW] = (u64)low;
    me[HIGH] = (u64)low + size;
  }
#endif
  if ((u64)&here < me[LOW] || (u64)&here >= me[HIGH]) me[LOW] = me[HIGH] = 0;
  me[RANDOM] = now() * 2654435761u | 1;
  me[UNTIL] = rate ? me[RANDOM] % rate : 0;
  // What the process did before that is not the program's. What others did here before stays.
  me[CPU_BEFORE] = own_cpu() - me[CPU];
  if (!me[STARTED]) me[STARTED] = now();
  me[DOING] = me[ASKED] = me[TASK] = me[OWN_TASK] = me[AWAITED] = me[NEWS] = 0;
  me[SHARED_BY]++;
  atomic_store((shared *)&me[ENDED], 0);
  pthread_setspecific(key, me);
  SET_SELF(me);
#ifndef __APPLE__
  start_timer(me[RANDOM]);
#endif
  return me;
}

static inline u64 *mine(void) {
  u64 *me = SELF;
  return me ? me : register_thread();
}

#ifdef __APPLE__
static u64 queued(u64 id) { return 0; } // It says so for the whole process, see `system.rs`.
#else
// Reads the start of a small file that the kernel makes up. Leaves room for a 0 at its end.
static int read_start(const char *path, char *text, size_t size) {
  int source = open(path, O_RDONLY | O_CLOEXEC);
  if (source < 0) return 0;
  ssize_t got = REAL(read)(source, text, size - 1);
  close(source);
  text[got > 0 ? got : 0] = 0;
  return got > 0;
}

// How long a thread was ready but had no processor, and 1. Not every kernel says so.
static u64 queued(u64 id) {
  char path[64], text[128];
  unsigned long long ran, waited;
  snprintf(path, sizeof path, "/proc/self/task/%d/schedstat", (int)id);
  return read_start(path, text, sizeof text) && sscanf(text, "%llu %llu", &ran, &waited) == 2 ? waited + 1 : 0;
}
#endif

static void add_queued(u64 *me) {
  u64 more = queued(me[ID]);
  if (more) me[QUEUED] += me[QUEUED] ? more - 1 : more;
}

static void thread_ended(void *it) {
  u64 *me = it;
#ifndef __APPLE__
  stop_timer();
#endif
  SET_SELF(NULL);
  if (!file) return;
  if (me == NOBODY) {
    add((shared *)&me[CPU], own_cpu());
    me[ENDED] = now();
    return;
  }
  me[CPU] = own_cpu() - me[CPU_BEFORE];
  add_queued(me);
  atomic_store((shared *)&me[ENDED], now()); // From here on, another one can have this place.
}

// ---- stacks ----

static shared *stack_of(const u64 *addresses, u64 depth, int cut) {
  u64 hash = depth;
  for (u64 i = 0; i < depth; i++) hash = (hash ^ addresses[i]) * 0x9e3779b97f4a7c15ull, hash ^= hash >> 32;
  hash |= 1;
  if (cut) add(&file->header[CUT_STACKS], 1);
  for (u64 i = 0; i < 64; i++) {
    shared *stack = file->stacks[(hash >> 8) + i & MAX_STACKS - 1];
    u64 seen = atomic_load_explicit(&stack[HASH], memory_order_acquire);
    if (seen == 0 && atomic_compare_exchange_strong(&stack[HASH], &seen, hash)) {
      u64 at = atomic_fetch_add(&file->header[ADDRESSES_USED], depth);
      if (at + depth > MAX_ADDRESSES) {
        add(&file->header[LOST_STACKS], 1);
        return stack;
      }
      for (u64 j = 0; j < depth; j++) file->addresses[at + j] = addresses[j];
      atomic_store(&stack[PLACE], at << 16 | (u64)!!cut << 15 | depth);
      return stack;
    }
    if (seen == hash) return stack;
  }
  add(&file->header[LOST_STACKS], 1);
  return file->stacks[MAX_STACKS];
}

// Less than a page, and little enough for a stack that nobody has to check.
enum { PIECE = 2048 };

// Copies `PIECE` bytes of this program. Fails where there is nothing to read, instead of ending the program.
static int copy_piece(u64 from, u64 *to) {
#ifdef __APPLE__
  static mach_port_t task;
  if (!task) task = task_self_trap();
  vm_size_t copied;
  return vm_read_overwrite(task, from, PIECE, (vm_address_t)to, &copied) == 0 && copied == PIECE;
#else
  // Containers often forbid process_vm_readv. This does nothing, since there is no such way to change the mask, but the
  // kernel reads the mask before it says so. A piece is part of one page, so one look is enough, and the thread is on
  // this stack, so it stays.
  int before = errno, there = syscall(SYS_rt_sigprocmask, ~0, from, 0, 8) == -1 && errno == EINVAL;
  errno = before;
  if (!there) return 0;
  // Not with memcpy, which can be the one here that asks for the stack.
  for (int i = 0; i < PIECE / 8; i++) to[i] = ((volatile u64 *)from)[i];
  return 1;
#endif
}

// Adds where the function with this frame returns to. Returns the frame of its caller, or 0 at the end of the chain.
static inline u64 step(const u64 *at, u64 frame, u64 *addresses, u64 *depth, int *cut) {
  u64 next = at[0], back = at[1] & ADDRESS;
  if (back < 4096) return 0;
  if (*depth == DEPTH) {
    *cut = 1;
    return 0;
  }
  addresses[(*depth)++] = back;
  return next > frame ? next : 0;
}

// What each thread has read of such stacks before, since asking the system takes long. The stack that a thread is on stays,
// and the frames of a call from the program are good ones, so nothing that is gone meanwhile is read.
enum { KNOWN_PIECES = 512 };
static u64 pieces[MAX_THREADS][KNOWN_PIECES];

// The same for a stack that the thread did not begin with. Nobody says where it ends.
// `known` is the row of `pieces` for the thread, or null if the frame is not certain to be a good one.
static __attribute__((noinline)) u64 follow_elsewhere(u64 frame, u64 *known, u64 *addresses, u64 depth, int *cut) {
  u64 piece[PIECE / 8], from = 0;
  while (frame >= 4096 && frame % 16 == 0) {
    u64 begin = frame / PIECE * PIECE, *seen = known ? &known[begin / PIECE % KNOWN_PIECES] : &from;
    if (known && *seen == begin) {
      frame = step((u64 *)frame, frame, addresses, &depth, cut);
      continue;
    }
    if (begin != from && !copy_piece(begin, piece)) break;
    *seen = from = begin;
    frame = step(&piece[(frame - begin) / 8], frame, addresses, &depth, cut);
  }
  return depth;
}

// Follows the chain of frames. Stops at anything that does not look like one, and never reads what is not there.
static u64 follow(u64 frame, u64 low, u64 high, u64 *known, u64 *addresses, u64 depth, int *cut) {
  // The register can hold any number, so nothing may be added to it.
#define INSIDE(frame) (frame >= low && frame < high && high - frame >= 16)
  if (!INSIDE(frame)) return follow_elsewhere(frame, known, addresses, depth, cut);
  while (INSIDE(frame) && frame % 8 == 0) frame = step((u64 *)frame, frame, addresses, &depth, cut);
  return depth;
}

// The stack of a call of the program that came here. `frame` is that of the function here.
static shared *caller(u64 *me, u64 what, void *frame) {
  u64 addresses[DEPTH];
  int cut = 0;
  addresses[0] = what;
  u64 *known = me == NOBODY ? NULL : pieces[(me - file->threads[0]) / THREAD];
  u64 depth = follow((u64)frame, me[LOW], me[HIGH], known, addresses, 1, &cut);
  return stack_of(addresses, depth, cut);
}
#define CALLER(me, what) caller(me, what, __builtin_frame_address(0))

// ---- who waits for whom ----

#ifdef AMY_PATH
// What threads and light tasks waited for and who ended that, for `path.rs`, which goes back from the end. If there is more
// than fits, the oldest is gone. A cause is always noted before what it leads to, so its number is lower.
// `BEGAN`: does what was `OFFERED`. `WAITED`: for a call. `ENDED_WAIT`: of whoever waits for this signal, lock or thread. `PARKED`:
// a light task did, until `MADE_READY`. `JOINED`: waited for a task or a group, until the last one was `OVER`.
enum { SEEN = 1, BEGAN, OFFERED, WAITED_FOR, ENDED_WAIT, PARKED, MADE_READY, JOINED, OVER, CAME_TO_END };
enum { NOTES = 1 << 19, NOTED = 0, BEFORE, WHO, WHAT, WHERE, NOTE_SIZE };
static shared (*notes)[NOTE_SIZE];

// `key` is what the note is about, and `before` when it began.
static void note(u64 *me, u64 what, u64 key, u64 before, shared *stack) {
  if (!notes || me == NOBODY) return;
  shared *note = notes[atomic_fetch_add_explicit(&file->header[NOTES_USED], 1, memory_order_relaxed) % NOTES];
  // ponytail: when over 256 threads come and go, one can have the number of another that is gone; then the way can lead to that one.
  u64 who = me[TASK] ? me[TASK] : (me - file->threads[0]) / THREAD + 1;
  u64 values[] = {now(), before, who, key, (u64)(stack - file->stacks[0]) / STACK << 8 | what};
  for (int i = 0; i < NOTE_SIZE; i++) atomic_store_explicit(&note[i], values[i], memory_order_relaxed);
}
#define NOTE_THAT(me, what, key, before) note(me, what, (u64)(key), before, caller(me, 0, __builtin_frame_address(0)))

// Calls of these are put into the library for tasks, see `path.rs`.
u64 amy_path_now(void) { return now(); }
void amy_path_note(u64 what, void *key, u64 before) {
  if (!file) return;
  u64 *me = mine();
  // A socket or the clock has made it ready, and not what this thread did before.
  NOTE_THAT(me, what, key, what == MADE_READY ? me[NEWS] : before);
}
void amy_path_news(u64 are) { if (file) mine()[NEWS] = are; }
void amy_path_change(void *from, void *to) {
  if (!file) return;
  u64 *me = mine();
  if (!me[OWN_TASK]) me[OWN_TASK] = (u64)from;
  me[TASK] = (u64)to == me[OWN_TASK] ? 0 : (u64)to;
}
#else
#define note(me, what, key, before, stack)
#define NOTE_THAT(me, what, key, before)
#endif

static void sampled(u64 *thread, u64 pc, u64 link, u64 frame, u64 low, u64 high, u64 time) {
  u64 addresses[DEPTH];
  int cut = 0;
  addresses[0] = pc & ADDRESS;
  addresses[1] = link & ADDRESS | MAYBE;
  u64 depth = 2;
  if (thread && thread[DOING]) addresses[depth++] = thread[DOING];
  depth = follow(frame, low, high, NULL, addresses, depth, &cut);
  shared *stack = stack_of(addresses, depth, cut);
  add(&stack[CPU_SAMPLES], 1);
  add(&stack[CPU_TIME], time);
  if (!thread) return;
  note(thread, SEEN, 0, 0, stack);
  thread[SAMPLES]++, thread[CPU] += time;
  thread[LATEST_STACK] = (stack - file->stacks[0]) / STACK;
  atomic_fetch_add((shared *)&thread[LATEST], time);
}

// ---- how the program goes on ----

// Shares the time since the last look among the threads that ran, so that what runs alone gets all of it, and what runs
// next to others a part. Also notes from time to time how far the program is. Only the thread that looks calls this.
static void share_out(void) {
  static u64 last, next, every = 1000000, cpu, busy, idle;
  u64 current = now(), gone = current - (last ? last : atomic_load(&file->header[BEGIN])), sum = 0;
  u64 used = atomic_load(&file->header[THREADS_USED]);
  if (used > MAX_THREADS) used = MAX_THREADS;
  last = current;
  static u64 ran[MAX_THREADS], unseen[MAX_THREADS], late[MAX_THREADS];
  for (u64 i = 0; i < used; i++) {
    u64 *thread = file->threads[i];
    unseen[i] = atomic_exchange((shared *)&thread[LATEST_UNSEEN], 0);
    ran[i] = atomic_exchange((shared *)&thread[LATEST], 0);
    // One that was not seen for a while has more than there was time. It was at work while nobody seemed to be, as when a
    // virtual machine pauses only its processor. What is more than that counts in the next round.
    late[i] = 0;
    if (ran[i] > gone) {
      u64 rest = ran[i] - gone;
      late[i] = rest < idle ? rest : idle;
      idle -= late[i], rest -= late[i];
      u64 unseen_rest = rest < unseen[i] ? rest : unseen[i];
      add((shared *)&thread[LATEST], rest), add((shared *)&thread[LATEST_UNSEEN], unseen_rest);
      ran[i] = gone, unseen[i] -= unseen_rest;
    }
    if (unseen[i] > ran[i] + late[i]) unseen[i] = ran[i] + late[i];
    cpu += ran[i] + late[i], sum += ran[i], busy += late[i];
  }
  for (u64 i = 0; i < used; i++) {
    if (!ran[i]) continue;
    u64 wall = late[i] + (sum > gone ? (u64)((__uint128_t)ran[i] * gone / sum) : ran[i]);
    u64 unseen_wall = (u64)((__uint128_t)wall * unseen[i] / (ran[i] + late[i]));
    add(&file->stacks[file->threads[i][LATEST_STACK]][WALL], wall - unseen_wall);
    add(&file->header[UNSEEN_WALL], unseen_wall);
  }
  busy += sum > gone ? gone : sum;
  idle += sum > gone ? 0 : gone - sum;
  if (current < next) return;
  next = current + every;
  u64 count = atomic_load(&file->header[MOMENTS_USED]);
  if (count == MOST_MOMENTS) {
    // Every second one is enough from now on.
    for (u64 i = 0; i < MOST_MOMENTS / 2; i++)
      for (u64 j = 0; j < MOMENT; j++) atomic_store(&file->header[MOMENTS + i * MOMENT + j], atomic_load(&file->header[MOMENTS + (2 * i + 1) * MOMENT + j]));
    count /= 2, every *= 2;
  }
  shared *moment = &file->header[MOMENTS + count * MOMENT];
  u64 allocated = 0;
  for (u64 i = 0; i < used; i++) allocated += file->threads[i][ALLOCATED];
  atomic_store(&moment[WHEN], current), atomic_store(&moment[CPU_BY_THEN], cpu), atomic_store(&moment[BUSY_BY_THEN], busy);
  atomic_store(&moment[LIVE_THEN], atomic_load(&file->header[LIVE])), atomic_store(&moment[ALLOCATED_BY_THEN], allocated);
  atomic_store(&file->header[MOMENTS_USED], count + 1);
}

// ---- where the threads are ----

#ifdef __APPLE__
struct Seen {
  mach_port_t port;
  u64 cpu;
  u64 *thread;
  u64 round;
};

static u64 *thread_with(u64 id) {
  u64 used = atomic_load(&file->header[THREADS_USED]);
  for (u64 i = 0; i < used && i < MAX_THREADS; i++)
    if (file->threads[i][ID] == id && !file->threads[i][ENDED]) return file->threads[i];
  return NULL;
}

static int times(mach_port_t port, u64 *cpu, int *waiting) {
  thread_basic_info_data_t info;
  mach_msg_type_number_t count = THREAD_BASIC_INFO_COUNT;
  if (thread_info(port, THREAD_BASIC_INFO, (thread_info_t)&info, &count)) return 0;
  *cpu = (info.user_time.seconds + info.system_time.seconds) * 1000000000ull + (info.user_time.microseconds + info.system_time.microseconds) * 1000ull;
  *waiting = info.run_state == TH_STATE_WAITING;
  return 1;
}

static void look_at(mach_port_t port, struct Seen *seen) {
  u64 cpu;
  int waiting;
  if (!times(port, &cpu, &waiting)) return;
  if (!seen->thread) {
    thread_identifier_info_data_t id;
    mach_msg_type_number_t count = THREAD_IDENTIFIER_INFO_COUNT;
    if (thread_info(port, THREAD_IDENTIFIER_INFO, (thread_info_t)&id, &count) == 0) seen->thread = thread_with(id.thread_id);
    if (!seen->thread) return; // It has not come here yet, or is none of the program's.
    seen->cpu = seen->thread[CPU_BEFORE] + seen->thread[CPU];
  }
  // Whoever waits used its time somewhere else. That counts for where it is seen running next.
  if (waiting) return;
  arm_thread_state64_t state;
  mach_msg_type_number_t count = ARM_THREAD_STATE64_COUNT;
  if (thread_suspend(port)) return;
  // Only now is the time of a running thread exact. Nothing that takes a lock may be called before it goes on.
  int known = times(port, &cpu, &waiting) && !thread_get_state(port, ARM_THREAD_STATE64, (thread_state_t)&state, &count);
  if (known && cpu > seen->cpu) {
    // A thread that ends gives its stack back before it is gone, so its stack is never read without asking the system.
    sampled(seen->thread, state.__pc, state.__lr, state.__fp, 0, 0, cpu - seen->cpu);
    seen->cpu = cpu;
  }
  thread_resume(port);
}

static void *look(void *unused) {
  static struct Seen all[MAX_THREADS];
  pthread_set_qos_class_self_np(QOS_CLASS_USER_INTERACTIVE, 0);
  mach_port_t task = task_self_trap(), me = pthread_mach_thread_np(pthread_self());
  mach_timebase_info_data_t base;
  mach_timebase_info(&base);
  u64 random = now() | 1, next = mach_absolute_time(), used = 0;
  // The first thread was at work before this one was there.
  for (u64 round = 1; !atomic_load(&over); round++) {
    // Never at the same distance, so that work that comes back regularly is not always seen, or never.
    random ^= random << 13, random ^= random >> 7, random ^= random << 17;
    u64 pause = INTERVAL_NS / 2 + random % INTERVAL_NS;
    next += pause * base.denom / base.numer;
    u64 current = mach_absolute_time();
    if (next < current) next = current;
    mach_wait_until(next);
    if (getppid() != parent) kill(getpid(), SIGTERM);
    thread_act_array_t threads;
    mach_msg_type_number_t count;
    if (task_threads(task, &threads, &count)) break;
    for (u64 i = 0; i < count; i++) {
      if (threads[i] != me) {
        u64 at = 0;
        while (at < used && all[at].port != threads[i]) at++;
        if (at == used && used < MAX_THREADS) all[used++] = (struct Seen){.port = threads[i]};
        if (at < MAX_THREADS) look_at(threads[i], &all[at]), all[at].round = round;
      }
      mach_port_deallocate(task, threads[i]);
    }
    vm_deallocate(task, (vm_address_t)threads, count * sizeof(thread_act_t));
    // The number of a thread that is gone can come back.
    for (u64 i = 0; i < used; i++)
      if (all[i].round != round) all[i--] = all[--used];
    share_out();
    thread_basic_info_data_t own;
    mach_msg_type_number_t size = THREAD_BASIC_INFO_COUNT;
    if (thread_info(me, THREAD_BASIC_INFO, (thread_info_t)&own, &size) == 0)
      atomic_store(&file->header[OWN_SYSTEM], own.system_time.seconds * 1000000000ull + own.system_time.microseconds * 1000ull);
    add(&file->header[TICKS], 1);
    atomic_store(&file->header[OWN_CPU], own_cpu());
  }
  return NULL;
}

static void start_looking(void) {
  if (pthread_create(&looker, NULL, look, NULL)) looker = 0, add(&file->header[FAILED], 1);
}
#else
// Whether a thread runs, or would if it had a processor.
static int is_ready(u64 id) {
  char path[64], text[128];
  snprintf(path, sizeof path, "/proc/self/task/%d/stat", (int)id);
  // Its name is in parentheses, and can have some itself.
  char *state = read_start(path, text, sizeof text) ? strrchr(text, ')') : NULL;
  return state && state[1] == ' ' && state[2] == 'R';
}

// Whether the thread comes back from the system, which can take long without a look at the timer. If the call begins
// again, `pc` is still at it.
static int was_in_system(u64 pc) {
#if defined(__aarch64__)
  const uint32_t *code = (const uint32_t *)pc, call = 0xd4000001; // svc #0
  return *code == call || (pc % 4096 >= 4 && code[-1] == call);
#else
  const unsigned char *code = (const unsigned char *)pc; // syscall
  return (code[0] == 0x0f && code[1] == 0x05) || (pc % 4096 >= 2 && code[-2] == 0x0f && code[-1] == 0x05);
#endif
}

// Runs in the thread that is asked.
static void answer(int number, siginfo_t *information, void *context) {
  int before = errno;
  u64 *me = SELF;
  if (!me) return;
  me[ASKED] = 1;
  mcontext_t *machine = &((ucontext_t *)context)->uc_mcontext;
#if defined(__aarch64__)
  u64 pc = machine->pc, frame = machine->regs[29], link = machine->regs[30];
#else
  // A function without a frame that called nothing yet still has its caller at the top of the stack.
  u64 pc = machine->gregs[REG_RIP], frame = machine->gregs[REG_RBP], link = *(u64 *)machine->gregs[REG_RSP];
#endif
  u64 cpu = own_cpu() - me[CPU_BEFORE], time = cpu > me[CPU] ? cpu - me[CPU] : 0;
  if (time > longest_gap && timer >= 0 && !me[DOING] && !was_in_system(pc)) {
    // Where the thread is now says nothing about all this time, so it is shared among all places in the end.
    u64 unseen = time - TIMER_NS;
    add(&file->header[UNSEEN], unseen);
    me[CPU] += unseen, time = TIMER_NS;
    add((shared *)&me[LATEST_UNSEEN], unseen), add((shared *)&me[LATEST], unseen);
  }
  if (time) sampled(me, pc, link, frame, me[LOW], me[HIGH], time);
  errno = before;
}

static void *look(void *unused) {
  static u64 seen[MAX_THREADS];
  u64 random = now() | 1;
  while (!atomic_load(&over)) {
    // Never at the same distance, so that work that comes back regularly is not always seen, or never.
    random ^= random << 13, random ^= random >> 7, random ^= random << 17;
    struct timespec pause = {0, INTERVAL_NS / 2 + random % INTERVAL_NS};
    REAL(nanosleep)(&pause, NULL);
    u64 used = atomic_load(&file->header[THREADS_USED]);
    for (u64 i = 0; i < used && i < MAX_THREADS; i++) {
      u64 id = file->threads[i][ID];
      struct timespec t;
      // The clock of a thread has a number that is made of its own.
      if (!id || file->threads[i][ENDED] || clock_gettime(~(clockid_t)id * 8 | 6, &t)) continue;
      u64 cpu = t.tv_sec * 1000000000ull + t.tv_nsec;
      // Most threads wait most of the time, and are not worth more than this. Whoever waits used its time somewhere else.
      // That counts for where it is seen running next.
      if (cpu == seen[i]) continue;
      seen[i] = cpu;
      if (is_ready(id)) syscall(SYS_tgkill, getpid(), (pid_t)id, LOOK);
    }
    // Of those that were asked before this time. The others have not answered yet.
    share_out();
    struct rusage usage;
    getrusage(RUSAGE_THREAD, &usage);
    add(&file->header[TICKS], 1);
    atomic_store(&file->header[OWN_CPU], own_cpu());
    atomic_store(&file->header[OWN_SYSTEM], usage.ru_stime.tv_sec * 1000000000ull + usage.ru_stime.tv_usec * 1000ull);
    atomic_store(&file->header[OWN_SWITCHES], usage.ru_nvcsw);
    atomic_store(&file->header[OWN_FORCED], usage.ru_nivcsw);
  }
  return NULL;
}

static struct sigaction asking = {.sa_sigaction = answer, .sa_flags = SA_SIGINFO | SA_RESTART};

static void start_looking(void) {
  prctl(PR_SET_PDEATHSIG, SIGTERM);
  // This clock goes on at every tick.
  struct timespec tick;
  if (clock_getres(CLOCK_MONOTONIC_COARSE, &tick) == 0) longest_gap = 2 * (TIMER_NS + tick.tv_nsec);
  if (getppid() != parent) kill(getpid(), SIGTERM);
  if (REAL(pthread_create)(&looker, NULL, look, NULL)) looker = 0, add(&file->header[FAILED], 1);
}
#endif

// ---- memory ----

struct Block {
  u64 address, size;
  // Who allocated it, and how many allocations that thread had made by then.
  uint32_t stack, weight, thread, born;
#ifdef AMY_WASTE
  struct Origin {
    // Tells blocks apart that had the same address, and stays the same when a block grows.
    u64 number;
    // The block that this one was filled from: the number of the copy, how many bytes, their hash, how much the other one used,
    // and which stack asked.
    u64 from, from_number, copy, copied, hash, from_used, stack;
    // The same for the last copy that was made of this one.
    u64 given_copy, given, given_hash, given_used;
    // The last look at all blocks that saw this one, how much of it had memory and was free, the most that its array had used
    // by then, and the most since the look before.
    u64 seen, free, used, lately;
  } origin;
#endif
};
// Which recorded allocations are not freed yet, in parts, so that threads rarely meet at a lock.
static struct Part {
  atomic_flag held;
  struct Block *blocks;
  u64 room, used;
} parts[64];
static u64 spread(u64 address) { return (address >> 4) * 0x9e3779b97f4a7c15ull; }

// How many of them have an address with the same hash, which tells of nearly all others at once that they are not among
// them. One that got to 255 stays there, and then only costs time.
static atomic_uchar known[1 << 17];
static inline atomic_uchar *alike(u64 address) { return &known[spread(address) >> 47]; }
// Stacks that allocated something, for a picture of who holds how much when the program needs the most.
static atomic_uint allocators[MAX_STACKS];
static atomic_uint allocators_used;
static shared pictured;
static atomic_flag picturing;

static struct Part *part_of(u64 address) {
  struct Part *part = &parts[spread(address) >> 58];
  while (atomic_flag_test_and_set_explicit(&part->held, memory_order_acquire)) sched_yield();
  return part;
}

static void let_go(struct Part *part) { atomic_flag_clear_explicit(&part->held, memory_order_release); }

static void put(struct Block *blocks, u64 room, struct Block block) {
  u64 at = spread(block.address) >> 20 & room - 1;
  while (blocks[at].address) at = at + 1 & room - 1;
  blocks[at] = block;
}

static void remember(struct Block block) {
  struct Part *part = part_of(block.address);
  if (part->used * 4 >= part->room * 3) {
    u64 room = part->room ? part->room * 2 : PAGE / sizeof(struct Block);
    while (room & room - 1) room &= room - 1;
    struct Block *blocks = mmap(NULL, room * sizeof(struct Block), PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANON, -1, 0);
    if (blocks == MAP_FAILED) {
      add(&file->header[LOST_BLOCKS], 1);
      let_go(part);
      return;
    }
    for (u64 i = 0; i < part->room; i++)
      if (part->blocks[i].address) put(blocks, room, part->blocks[i]);
    if (part->room) munmap(part->blocks, part->room * sizeof(struct Block));
    part->blocks = blocks, part->room = room;
  }
  put(part->blocks, part->room, block);
  part->used++;
  atomic_uchar *same = alike(block.address);
  uint8_t count = atomic_load_explicit(same, memory_order_relaxed);
  while (count < 255 && !atomic_compare_exchange_weak_explicit(same, &count, count + 1, memory_order_relaxed, memory_order_relaxed)) {}
  let_go(part);
}

// Takes a block out again. Its address is 0 if there is none.
static struct Block forget(u64 address) {
  struct Block found = {0};
  atomic_uchar *same = alike(address);
  uint8_t count = atomic_load_explicit(same, memory_order_relaxed);
  if (!count) return found;
  struct Part *part = part_of(address);
  if (part->room) {
    u64 mask = part->room - 1, at = spread(address) >> 20 & mask;
    while (part->blocks[at].address && part->blocks[at].address != address) at = at + 1 & mask;
    found = part->blocks[at];
    if (found.address) {
      part->used--;
      // Those after it that would not be found any more move up.
      for (u64 next = at + 1 & mask; part->blocks[next].address; next = next + 1 & mask) {
        u64 home = spread(part->blocks[next].address) >> 20 & mask;
        if ((next - home & mask) >= (next - at & mask)) part->blocks[at] = part->blocks[next], at = next;
      }
      part->blocks[at].address = 0;
      while (count < 255 && !atomic_compare_exchange_weak_explicit(same, &count, count - 1, memory_order_relaxed, memory_order_relaxed)) {}
    }
  }
  let_go(part);
  return found;
}

#ifdef AMY_WASTE
// ---- waste: room that no array used, and copies that nobody needed ----

// Each block has this behind it: how many bytes of it are in use and were at most, the size of an item, and how many bytes
// were in use once and then not any more. Arrays and maps write it themselves, see `amy_use` in `amy_codegen`. In any other
// block, the first two are negative, and in one of a map, `item` is.
struct Use { int64_t now, most, item, lost; };
#define BEHIND sizeof(struct Use)

typedef struct Use __attribute__((aligned(1))) AnyUse;

static struct Use use_of(u64 address, u64 size) {
  struct Use use;
  __builtin_memcpy_inline(&use, (void *)(address + size), BEHIND);
  return use;
}

static inline void *unused(void *memory, u64 size) {
  if (memory) *(AnyUse *)((char *)memory + size) = (struct Use){-1, -1, 0, 0};
  return memory;
}

static u64 hash_of(u64 address, u64 size) {
  u64 hash = size, at = 0;
  for (; at + 8 <= size; at += 8) hash = (hash ^ *(u64 __attribute__((aligned(1))) *)(address + at)) * 0x9e3779b97f4a7c15ull, hash ^= hash >> 32;
  for (; at < size; at++) hash = (hash ^ *(uint8_t *)(address + at)) * 0x9e3779b97f4a7c15ull;
  return hash | 1;
}

// Calls for the block at this address with its part locked, so that it stays, if there is one.
#define WITH_BLOCK(block, at, what)                                                      \
  if (atomic_load_explicit(alike(at), memory_order_relaxed)) {                           \
    struct Part *part = part_of(at);                                                     \
    u64 mask = part->room - 1, i = spread(at) >> 20 & mask;                              \
    while (part->room && part->blocks[i].address && part->blocks[i].address != at) i = i + 1 & mask; \
    if (part->room && part->blocks[i].address) {                                         \
      struct Block *block = &part->blocks[i];                                            \
      what;                                                                              \
    }                                                                                    \
    let_go(part);                                                                        \
  }

// The last copies of originals that ended and had not changed since. One that ended long ago gives its place to another.
enum { ENDED_ORIGINALS = 1 << 16 };
static shared ended_originals[ENDED_ORIGINALS];

static void note_copy(u64 to, u64 from, u64 size, u64 stack) {
  struct Origin origin = {0};
  if (!size || to == from || !atomic_load_explicit(alike(to), memory_order_relaxed)) return;
  WITH_BLOCK(source, from, ({
    struct Use use = use_of(from, source->size);
    if (use.now >= (int64_t)size) {
      static shared copies;
      origin = (struct Origin){.from = from, .from_number = source->origin.number, .copy = atomic_fetch_add(&copies, 1) + 1, .copied = size, .hash = hash_of(from, size), .from_used = use.now, .stack = stack};
      source->origin.given_copy = origin.copy, source->origin.given = size, source->origin.given_hash = origin.hash, source->origin.given_used = use.now;
    }
  }));
  if (!origin.from) return;
  WITH_BLOCK(copy, to, ({
    origin.number = copy->origin.number, origin.seen = copy->origin.seen, origin.free = copy->origin.free, origin.used = copy->origin.used, origin.lately = copy->origin.lately;
    origin.given_copy = copy->origin.given_copy, origin.given = copy->origin.given, origin.given_hash = copy->origin.given_hash, origin.given_used = copy->origin.given_used;
    copy->origin = origin;
    add(&file->stacks[stack][WHOLE_COPIES], 1), add(&file->stacks[stack][WHOLE_BYTES], size);
  }));
}

static shared looks, looked_at;

// Before the memory of an array goes, or at the end of the program: how much of it was never used, and whether it had to be
// a copy.
static void ends(struct Block block, uint32_t thread) {
  struct Origin origin = block.origin;
  struct Use use = use_of(block.address, block.size);
  if (use.now < 0) return;
  shared *stack = file->stacks[block.stack];
  if (use.item) add(&stack[ENTRIES], use.now / llabs(use.item)), add(&stack[LOST_ENTRIES], use.lost / llabs(use.item));
  // Maps have a rule of their own for how much room they take, and nobody can change it.
  if (use.item < 0) return;
  int at_peak = origin.seen && origin.seen == atomic_load(&looks);
  // An array that doubles when it is full has up to half of its room left. One that is empty at the peak, but was not shortly
  // before or later, is a buffer and needs its room.
  u64 most = (u64)use.most > origin.used ? use.most : origin.used, used = (u64)use.most > origin.lately ? use.most : origin.lately;
  add(&stack[ENDED_ARRAYS], 1);
  if (block.size > 2 * most) add(&stack[OVERSIZED], 1), add(&stack[NEVER_USED], block.size - most);
  if (at_peak && block.size > 2 * used) add(&stack[UNUSED], origin.free < block.size - used ? origin.free : block.size - used);
  if (origin.given) {
    int same = origin.given_used == (u64)use.now && hash_of(block.address, origin.given) == origin.given_hash;
    if (same) atomic_store(&ended_originals[origin.given_copy % ENDED_ORIGINALS], origin.given_copy);
  }
  // What another thread gives back was sent there.
  if (!origin.from || block.thread != thread) return;
  int there = 0, same = 0;
  WITH_BLOCK(source, origin.from, ({
    there = source->origin.number == origin.from_number;
    same = there && source->thread == thread && use_of(source->address, source->size).now == (int64_t)origin.from_used && hash_of(origin.from, origin.copied) == origin.hash;
  }));
  shared *copier = file->stacks[origin.stack];
  if (there) {
    if (!same || (u64)use.now != origin.copied || hash_of(block.address, origin.copied) != origin.hash) return;
    add(&copier[NEEDLESS], 1), add(&copier[NEEDLESS_BYTES], origin.copied);
    if (at_peak) add(&copier[NEEDLESS_AT_PEAK], block.size);
  } else {
    // Only the last copy, and only one of the whole: any other was followed by one more look at the original.
    if (origin.copied != origin.from_used || atomic_load(&ended_originals[origin.copy % ENDED_ORIGINALS]) != origin.copy) return;
    add(&copier[MOVABLE], 1), add(&copier[MOVABLE_BYTES], origin.copied);
  }
}

// Bytes of whole pages that nobody touched, so that they have no memory.
static u64 untouched(u64 from, u64 to) {
  u64 page = getpagesize(), count = 0;
#ifdef __APPLE__
  int there[256];
#else
  unsigned char there[256];
#endif
  from = (from + page - 1) / page * page, to = to / page * page;
  for (u64 pages; from < to; from += pages * page) {
    pages = (to - from) / page < 256 ? (to - from) / page : 256;
#ifdef __APPLE__
    // To `mincore`, new pages are there already.
    mach_vm_size_t asked = pages;
    if (mach_vm_page_range_query(mach_task_self(), from, pages * page, (mach_vm_address_t)there, &asked) || asked != pages) break;
#else
    if (mincore((void *)from, pages * page, there)) break;
#endif
    for (u64 i = 0; i < pages; i++) count += !there[i];
  }
  return count * page;
}

static void for_all_blocks(void (*what)(struct Block *, u64), u64 with) {
  for (u64 i = 0; i < 64; i++) {
    struct Part *part = &parts[i];
    while (atomic_flag_test_and_set_explicit(&part->held, memory_order_acquire)) sched_yield();
    for (u64 at = 0; at < part->room; at++)
      if (part->blocks[at].address) what(&part->blocks[at], with);
    let_go(part);
  }
}

static void weigh(struct Block *block, u64 look) {
  block->origin.seen = look;
  shared *stack = file->stacks[block->stack];
  struct Use use = use_of(block->address, block->size);
  u64 end = block->address + block->size, without = untouched(block->address + (use.now < 0 ? 0 : use.now), end);
  add(&stack[UNTOUCHED], without);
  if (use.now < 0 || use.item < 0) return;
  block->origin.free = block->size - use.now - without;
  block->origin.lately = use.most;
  if ((u64)use.most > block->origin.used) block->origin.used = use.most;
  // From here on, the most that it still needs.
  ((AnyUse *)end)->most = use.now;
}

// Called before anything is freed. If the program never held more than now, this is what it holds at its peak, unless that
// is hardly more than the last time.
static void look_at_peak(int at_end) {
  u64 peak = atomic_load(&file->header[PEAK]), last = atomic_load(&looked_at);
  if (atomic_load(&file->header[LIVE]) < peak || peak < last + (at_end ? 1 : last / 32 + 4096) || atomic_flag_test_and_set(&picturing)) return;
  atomic_store(&looked_at, peak);
  u64 used = atomic_load(&allocators_used), look = atomic_fetch_add(&looks, 1) + 1;
  for (u64 i = 0; i < MAX_STACKS; i++) atomic_store_explicit(&file->stacks[i][NEEDLESS_AT_PEAK], 0, memory_order_relaxed);
  for (u64 i = 0; i < used && i < MAX_STACKS; i++) {
    shared *stack = file->stacks[atomic_load(&allocators[i])];
    atomic_store(&stack[UNUSED], 0), atomic_store(&stack[UNTOUCHED], 0);
  }
  for_all_blocks(weigh, look);
  atomic_flag_clear(&picturing);
}

// Looks at regular distances, for which the clock is how much the program has allocated: how many entries the arrays and maps
// of each stack have, how many bytes it holds, and how many arrays and maps there are.
enum { MARKS = 16, SERIES = 3 };
static u64 marks[MARKS][SERIES][MAX_STACKS];
static u64 marked, distance = 1 << 16;
static shared clock_bytes, next_mark = 1 << 16;
static atomic_flag marking;
static void count_entries(struct Block *block, u64 mark) {
  struct Use use = use_of(block->address, block->size);
  if (use.now > 0 && use.item) marks[mark][0][block->stack] += use.now / llabs(use.item), marks[mark][2][block->stack]++;
}

static u64 stacks_known(void) {
  u64 used = atomic_load(&allocators_used);
  return used < MAX_STACKS ? used : MAX_STACKS;
}

static void mark(u64 size) {
  if (atomic_fetch_add_explicit(&clock_bytes, size, memory_order_relaxed) + size < atomic_load_explicit(&next_mark, memory_order_relaxed)) return;
  if (atomic_flag_test_and_set(&marking)) return;
  u64 used = stacks_known();
  if (marked == MARKS) {
    // Every second one is enough from now on.
    for (u64 i = 0; i < MARKS / 2; i++)
      for (u64 j = 0; j < used; j++)
        for (u64 of = 0, stack = atomic_load(&allocators[j]); of < SERIES; of++) marks[i][of][stack] = marks[2 * i + 1][of][stack];
    marked /= 2, distance *= 2;
  }
  for (u64 i = 0; i < used; i++) {
    u64 stack = atomic_load(&allocators[i]);
    marks[marked][0][stack] = marks[marked][2][stack] = 0, marks[marked][1][stack] = atomic_load(&file->stacks[stack][HELD_BYTES]);
  }
  for_all_blocks(count_entries, marked++);
  atomic_store(&next_mark, atomic_load(&clock_bytes) + distance);
  atomic_flag_clear(&marking);
}

// What never got less, and still got more in nearly every distance of the second half, in which the program also did much that
// is gone again. A program that only builds something large allocates little more than that.
static void judge_growth(void) {
  enum { ENOUGH = 10 };
  u64 used = stacks_known(), half = marked / 2, all = 0;
  if (marked < MARKS / 2) return;
  for (u64 i = 0; i < used; i++) {
    u64 stack = atomic_load(&allocators[i]);
    for (u64 of = 0; of < 2; of++) {
      u64 rises = 0, before = 0, falls = 0;
      for (u64 at = 0; at < marked; at++) {
        u64 now = marks[at][of][stack];
        falls += now < before, rises += at > half && now > before, before = now;
      }
      if (falls || !rises) continue;
      u64 more = before - marks[half][of][stack];
      if (of) {
        atomic_store(&file->stacks[stack][MORE_HELD], more), all += more;
        continue;
      }
      // Memory grows in steps, but entries do not. More arrays of the same size are no array that grows.
      u64 had = marks[half][0][stack], were = marks[half][2][stack], are = marks[marked - 1][2][stack];
      if (rises * 4 < (marked - 1 - half) * 3 || !were || are > were && more * were < 2 * (are - were) * had) continue;
      atomic_store(&file->stacks[stack][MORE_ENTRIES], more);
    }
  }
  if (all * ENOUGH > distance * (marked - 1 - half))
    for (u64 i = 0; i < used; i++) atomic_store(&file->stacks[atomic_load(&allocators[i])][MORE_ENTRIES], 0);
}

// Blocks that are never freed end with the program. Each is judged by itself, without the lock of its part.
static struct Block *left;
static u64 left_count;
static void collect_left(struct Block *block, u64 room) { if (left_count < room) left[left_count++] = *block; }
static void end_all(u64 *me) {
  judge_growth();
  look_at_peak(1);
  u64 room = 0;
  for (u64 i = 0; i < 64; i++) room += parts[i].used;
  if (!room) return;
  left = mmap(NULL, room * sizeof(struct Block), PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANON, -1, 0);
  if (left == MAP_FAILED) return;
  for_all_blocks(collect_left, room);
  uint32_t thread = (me - file->threads[0]) / THREAD;
  for (u64 i = 0; i < left_count; i++) ends(left[i], thread);
}
#else
#define BEHIND 0
#define unused(memory, size) memory
#define note_copy(to, from, size, stack) (void)stack
#define mark(size) (void)0
#endif

static u64 bytes_of(struct Block block) { return block.size * block.weight / WHOLE; }

static void picture(u64 held) {
  if (held < atomic_load(&pictured) + atomic_load(&pictured) / 128 + 16384 || atomic_flag_test_and_set(&picturing)) return;
  atomic_store(&pictured, held);
  u64 used = atomic_load(&allocators_used);
  for (u64 i = 0; i < used && i < MAX_STACKS; i++) {
    shared *stack = file->stacks[atomic_load(&allocators[i])];
    atomic_store_explicit(&stack[HELD_AT_PEAK], atomic_load_explicit(&stack[HELD_BYTES], memory_order_relaxed), memory_order_relaxed);
  }
  atomic_flag_clear(&picturing);
}

static void hold(struct Block block) {
  shared *stack = file->stacks[block.stack];
  add(&stack[HELD], block.weight);
  add(&stack[HELD_BYTES], bytes_of(block));
  u64 held = atomic_fetch_add_explicit(&file->header[LIVE], bytes_of(block), memory_order_relaxed) + bytes_of(block);
  u64 peak = atomic_load_explicit(&file->header[PEAK], memory_order_relaxed);
  while (held > peak && !atomic_compare_exchange_weak(&file->header[PEAK], &peak, held)) {}
  remember(block);
  picture(held);
}

static void release(u64 *me, struct Block block, void *frame) {
  shared *from = file->stacks[block.stack];
  add(&from[HELD], -(u64)block.weight);
  add(&from[HELD_BYTES], -bytes_of(block));
  add(&file->header[LIVE], -bytes_of(block));
  if (!frame) return;
  // What the thread did meanwhile needed at most one other block, so the memory could have been used again.
  if (&file->threads[block.thread][0] != me) add(&from[FREED_ELSEWHERE], block.weight);
  else if ((uint32_t)me[ALLOCATIONS] - block.born <= 1) add(&from[TEMPORARY], block.weight);
  shared *stack = caller(me, FREE, frame);
  add(&stack[FREED], block.weight);
  add(&stack[FREED_BYTES], bytes_of(block));
}

// `before` is the size of the block that this one takes the place of, or `NEW`.
#define NEW (~0ull)
static __attribute__((noinline)) void record(u64 *me, u64 what, void *frame, void *memory, u64 size, u64 weight, u64 before, int moved, const struct Block *was) {
  // Something that is not watched, such as a library, gave this memory back before.
  struct Block gone = forget((u64)memory);
  if (gone.address) release(me, gone, NULL), add(&file->header[UNKNOWN_FREES], 1);
  shared *stack = caller(me, what, frame);
  uint32_t number = (stack - file->stacks[0]) / STACK;
  if (atomic_fetch_add(&stack[RECORDED], 1) == 0) {
    u64 next = atomic_fetch_add(&allocators_used, 1);
    if (next < MAX_STACKS) atomic_store(&allocators[next], number);
  }
  add(&stack[ALLOCS], weight);
  add(&stack[ALLOC_BYTES], size * weight / WHOLE);
  if (before != NEW) add(&stack[MOVES], weight);
  if (before != NEW && moved) add(&stack[MOVED_BYTES], (before < size ? before : size) * weight / WHOLE);
  struct Block block = {(u64)memory, size, number, weight, (me - file->threads[0]) / THREAD, me[ALLOCATIONS]};
#ifdef AMY_WASTE
  static shared numbers;
  // It was full, so all of its room was needed.
  if (was) block.origin = was->origin, block.origin.free = block.origin.used = block.origin.lately = 0;
  else block.origin.number = atomic_fetch_add(&numbers, 1) + 1;
#endif
  hold(block);
  mark(size);
}

// The points at which one is recorded have distances of `rate` bytes on average. What an allocation has beyond a point
// counts for the way to the next, or else those of some sizes would be seen too rarely.
static __attribute__((noinline)) u64 drawn(u64 *me, u64 cost) {
  u64 points = 0, left = cost;
  while (me[UNTIL] <= left) {
    left -= me[UNTIL], points++;
    me[RANDOM] ^= me[RANDOM] << 13, me[RANDOM] ^= me[RANDOM] >> 7, me[RANDOM] ^= me[RANDOM] << 17;
    me[UNTIL] = rate / 2 + me[RANDOM] % rate;
  }
  me[UNTIL] -= left;
  return points * rate * WHOLE / cost;
}

// How many allocations this one stands for, in parts of 256, or 0 if it is not to be recorded. That costs little.
static inline u64 due(u64 *me, u64 size) {
  u64 cost = size + 128;
  if (cost >= rate) return WHOLE; // Also if all are recorded.
  if (me == NOBODY) {
    u64 before = atomic_fetch_add((shared *)&me[UNTIL], cost);
    return ((before + cost) / rate - before / rate) * rate * WHOLE / cost;
  }
  if (me[UNTIL] > cost) return me[UNTIL] -= cost, 0;
  return drawn(me, cost);
}

static inline void *taken(u64 *me, u64 what, void *frame, void *memory, u64 size) {
  me[ALLOCATIONS]++, me[ALLOCATED] += size;
  u64 weight = memory ? due(me, size) : 0;
  if (weight) record(me, what, frame, memory, size, weight, NEW, 0, NULL);
  return memory;
}

// Says what the thread is doing while it does. Clang knows that `malloc` never reads this, so it would leave it out.
#define NOTE(me, what)              \
  *(volatile u64 *)&me[DOING] = what; \
  __asm__ volatile("" ::: "memory")
#define DURING(me, what, call) \
  NOTE(me, what);             \
  call;                       \
  __asm__ volatile("" ::: "memory"); \
  NOTE(me, 0)

void *OWN(malloc)(size_t size) {
  if (!file) return unused(REAL(malloc)(size + BEHIND), size);
  u64 *me = mine();
  DURING(me, MALLOC, void *memory = REAL(malloc)(size + BEHIND));
  unused(memory, size);
  return taken(me, MALLOC, __builtin_frame_address(0), memory, size);
}

void *OWN(calloc)(size_t count, size_t size) {
#ifdef AMY_WASTE
  if (size && count > (~0ull >> 1) / size) return NULL;
  size *= count, count = 1;
#endif
  if (!file) return unused(REAL(calloc)(count, size + BEHIND), size);
  // If this is too much for a number, there is no memory either.
  u64 *me = mine();
  DURING(me, CALLOC, void *memory = REAL(calloc)(count, size + BEHIND));
  unused(memory, size);
  return taken(me, CALLOC, __builtin_frame_address(0), memory, count * size);
}

void *OWN(realloc)(void *memory, size_t size) {
  if (!file) return unused(REAL(realloc)(memory, size + BEHIND), size);
  u64 *me = mine();
  void *frame = __builtin_frame_address(0);
  if (!memory) {
    DURING(me, MALLOC, void *result = REAL(realloc)(NULL, size + BEHIND));
    unused(result, size);
    return taken(me, MALLOC, frame, result, size);
  }
  me[REALLOCATIONS]++, me[ALLOCATED] += size;
  // Before the memory is given back, since another thread can get it at once.
  struct Block old = forget((u64)memory);
  if (!old.address && !rate) add(&file->header[UNKNOWN_FREES], 1);
  // The new block counts by its own size, whether or not the old one did. A small one that was recorded and stands for
  // many others would otherwise do so for as many large ones once it has grown.
  u64 weight = due(me, size);
  u64 before = old.address ? old.size : weight ? malloc_size(memory) : 0;
#ifdef AMY_WASTE
  struct Use use = old.address ? use_of(old.address, old.size) : (struct Use){-1, -1, 0, 0};
#endif
  DURING(me, REALLOC, void *result = REAL(realloc)(memory, size + BEHIND));
#ifdef AMY_WASTE
  if (result) *(AnyUse *)((char *)result + size) = use;
#endif
  if (!result && size) {
    if (old.address) remember(old);
    return NULL;
  }
  if (old.address) release(me, old, NULL);
  if (result && weight) record(me, REALLOC, frame, result, size, weight, before, result != memory, old.address ? &old : NULL);
  return result;
}

void OWN(free)(void *memory) {
  if (!file || !memory) return REAL(free)(memory);
  u64 *me = mine();
  me[FREES]++;
#ifdef AMY_WASTE
  look_at_peak(0);
#endif
  struct Block block = forget((u64)memory);
#ifdef AMY_WASTE
  if (block.address) ends(block, (me - file->threads[0]) / THREAD);
#endif
  if (block.address) release(me, block, __builtin_frame_address(0));
  else if (!rate) add(&file->header[UNKNOWN_FREES], 1);
  DURING(me, FREE, REAL(free)(memory));
}

#ifdef AMY_COPIES
static inline u64 copied(u64 what, void *frame, u64 size) {
  if (!file) return 0;
  u64 *me = mine();
  me[COPIES]++, me[COPIED] += size;
  // There can be very many, and threads that write to the same place wait for each other. So each keeps its own until it
  // copies somewhere else. They are in the file, so nothing is lost.
  u64 stack = (caller(me, what, frame) - file->stacks[0]) / STACK;
  if (me == NOBODY) {
    add(&file->stacks[stack][CALLS], 1), add(&file->stacks[stack][CALL_BYTES], size);
    return stack;
  }
  if (stack != me[COPY_STACK]) {
    shared *before = file->stacks[me[COPY_STACK]];
    u64 calls = me[COPY_CALLS], bytes = me[COPY_BYTES];
    me[COPY_CALLS] = me[COPY_BYTES] = 0;
    if (calls) add(&before[CALLS], calls), add(&before[CALL_BYTES], bytes);
    me[COPY_STACK] = stack;
  }
  me[COPY_CALLS]++, me[COPY_BYTES] += size;
  return stack;
}

/// A shorter copy takes less time than this call, and in an ordinary build LLVM makes a load and a store of it. The budgets of
/// tests leave out the same ones: `LONGEST_FREE_COPY` in `std/test.amy`.
#define LONGEST_FREE_COPY 16

void *OWN(memcpy)(void *to, const void *from, size_t size) {
  if (size <= LONGEST_FREE_COPY) return REAL(memcpy)(to, from, size);
  u64 stack = copied(MEMCPY, __builtin_frame_address(0), size);
  if (file) note_copy((u64)to, (u64)from, size, stack);
  return REAL(memcpy)(to, from, size);
}

void *OWN(memmove)(void *to, const void *from, size_t size) {
  if (size <= LONGEST_FREE_COPY) return REAL(memmove)(to, from, size);
  u64 stack = copied(MEMMOVE, __builtin_frame_address(0), size);
  if (file) note_copy((u64)to, (u64)from, size, stack);
  return REAL(memmove)(to, from, size);
}
#endif

// ---- calls that can wait ----

static void called(u64 *me, u64 what, void *frame, u64 begin, int64_t bytes, int count, int size) {
  int before = errno;
  u64 time = now() - begin;
  me[count]++;
  if (size && bytes > 0) me[size] += bytes;
  me[size ? IO_TIME : WAITED] += time;
  shared *stack = caller(me, what, frame);
  add(&stack[CALLS], 1);
  if (size && bytes > 0) add(&stack[CALL_BYTES], bytes);
  add(&stack[CALL_TIME], time);
  if (me == file->threads[0]) add(&stack[FIRST_TIME], time);
#ifdef AMY_PATH
  // Short ones are part of the work.
  if (me[AWAITED] || time > 20000) note(me, WAITED_FOR, me[AWAITED], begin, stack);
  me[AWAITED] = 0;
#endif
  errno = before;
}
#ifdef AMY_PATH
#define AWAITS(what) if (file) mine()[AWAITED] = (u64)(what)
#else
#define AWAITS(what)
#endif

#define WATCHED(type, what, call, count, size)                                \
  u64 *me = mine(), begin = now();                                            \
  DURING(me, what, type result = call);                                       \
  called(me, what, __builtin_frame_address(0), begin, (int64_t)result, count, size); \
  return result
// `watched` is the same call, made so that nobody notices who else is there.
#define CALLED_AS(type, what, call, watched, count, size) \
  if (!file) return call;                                 \
  WATCHED(type, what, watched, count, size)
#define CALLED(type, what, call, count, size) CALLED_AS(type, what, call, call, count, size)

// Any signal ends a call that waits for a time, and some others. That of `answer` must not, so such a call goes on.
#define GO_ON(type, call, interrupted)       \
  ({                                         \
    type ended;                              \
    do me[ASKED] = 0, ended = call;          \
    while (me[ASKED] && (interrupted));      \
    ended;                                   \
  })
#define BY_ERRNO (ended == -1 && errno == EINTR)
#define WHOLE_TIME(call) GO_ON(int, call, BY_ERRNO)

// A signal also ends a call that has written a part. `flags` are those of `send`, or -1 for a file.
static ssize_t write_all(u64 *me, int file_, const char *from, size_t size, int flags) {
  size_t done = 0;
  ssize_t ended;
  do {
    me[ASKED] = 0;
    ended = flags == -1 ? REAL(write)(file_, from + done, size - done) : REAL(send)(file_, from + done, size - done, flags);
    if (ended > 0) done += ended;
  } while (me[ASKED] && done < size && (ended > 0 || BY_ERRNO));
  return done ? (ssize_t)done : ended;
}

static ssize_t write_pieces(u64 *me, int file_, const struct iovec *pieces, int count) {
  ssize_t done = GO_ON(ssize_t, REAL(writev)(file_, pieces, count), BY_ERRNO);
  if (done <= 0 || !me[ASKED]) return done;
  size_t before = done;
  for (int i = 0; i < count; i++) {
    size_t size = pieces[i].iov_len, skip = before < size ? before : size;
    before -= skip;
    if (skip == size) continue;
    ssize_t more = write_all(me, file_, (const char *)pieces[i].iov_base + skip, size - skip, -1);
    if (more > 0) done += more;
    if (more != (ssize_t)(size - skip)) break;
  }
  return done;
}

// What is left of a time in milliseconds that began at `begin`. Less than 0 stands for no end.
static int rest(u64 begin, int time) {
  u64 gone = (now() - begin) / 1000000;
  return time <= 0 ? time : gone < (u64)time ? time - (int)gone : 0;
}

ssize_t OWN(read)(int file_, void *to, size_t size) { CALLED_AS(ssize_t, READ, REAL(read)(file_, to, size), GO_ON(ssize_t, REAL(read)(file_, to, size), BY_ERRNO), READS, READ_BYTES); }
ssize_t OWN(write)(int file_, const void *from, size_t size) { CALLED_AS(ssize_t, WRITE, REAL(write)(file_, from, size), write_all(me, file_, from, size, -1), WRITES, WRITTEN); }
ssize_t OWN(writev)(int file_, const struct iovec *pieces, int count) { CALLED_AS(ssize_t, WRITEV, REAL(writev)(file_, pieces, count), write_pieces(me, file_, pieces, count), WRITES, WRITTEN); }
ssize_t OWN(recv)(int file_, void *to, size_t size, int flags) { CALLED_AS(ssize_t, RECV, REAL(recv)(file_, to, size, flags), GO_ON(ssize_t, REAL(recv)(file_, to, size, flags), BY_ERRNO), READS, READ_BYTES); }
ssize_t OWN(send)(int file_, const void *from, size_t size, int flags) { CALLED_AS(ssize_t, SEND, REAL(send)(file_, from, size, flags), write_all(me, file_, from, size, flags), WRITES, WRITTEN); }
int OWN(accept)(int file_, struct sockaddr *address, socklen_t *size) { CALLED_AS(int, ACCEPT, REAL(accept)(file_, address, size), GO_ON(int, REAL(accept)(file_, address, size), BY_ERRNO), WAITS, 0); }
int OWN(poll)(struct pollfd *files, nfds_t count, int time) {
  if (!file) return REAL(poll)(files, count, time);
  WATCHED(int, POLL, WHOLE_TIME(REAL(poll)(files, count, rest(begin, time))), WAITS, 0);
}
// Sleeps for `more`, and leaves there what was left when a signal of the program came.
#define SLEEP_FOR(more, left)                                          \
  ({                                                                   \
    int early = WHOLE_TIME(REAL(nanosleep)(&more, &more));             \
    if (early && left) *(left) = more;                                 \
    early;                                                             \
  })
int OWN(nanosleep)(const struct timespec *time, struct timespec *left) {
  if (!file) return REAL(nanosleep)(time, left);
  struct timespec more = *time;
  WATCHED(int, SLEEP, SLEEP_FOR(more, left), WAITS, 0);
}
int OWN(usleep)(useconds_t time) {
  if (!file) return REAL(usleep)(time);
  struct timespec more = {time / 1000000, time % 1000000 * 1000}, *left = NULL;
  WATCHED(int, SLEEP, SLEEP_FOR(more, left), WAITS, 0);
}
unsigned OWN(sleep)(unsigned time) {
  if (!file) return REAL(sleep)(time);
  struct timespec more = {time, 0}, *left = NULL;
  WATCHED(unsigned, SLEEP, SLEEP_FOR(more, left) ? (unsigned)(more.tv_sec + (more.tv_nsec >= 500000000)) : 0, WAITS, 0);
}
int OWN(pthread_join)(pthread_t thread, void **result_) {
  // Threads of the library without work end when it tells them to, so what they did last is not what this waits for.
  AWAITS(mine()[NEWS] ? 0 : (u64)thread);
  CALLED(int, JOIN, REAL(pthread_join)(thread, result_), WAITS, 0);
}
static inline void gives_back(u64 *me, const pthread_mutex_t *lock, void *frame);
int OWN(pthread_cond_wait)(pthread_cond_t *signal, pthread_mutex_t *lock) {
  if (file) gives_back(mine(), lock, __builtin_frame_address(0));
  AWAITS(signal);
  CALLED(int, WAIT, REAL(pthread_cond_wait)(signal, lock), WAITS, 0);
}
#ifdef AMY_PATH
int OWN(pthread_cond_signal)(pthread_cond_t *signal) {
  if (file) NOTE_THAT(mine(), ENDED_WAIT, signal, 0);
  return REAL(pthread_cond_signal)(signal);
}
int OWN(pthread_cond_broadcast)(pthread_cond_t *signal) {
  if (file) NOTE_THAT(mine(), ENDED_WAIT, signal, 0);
  return REAL(pthread_cond_broadcast)(signal);
}
#endif
#ifdef __APPLE__
int OWN(pthread_cond_timedwait_relative_np)(pthread_cond_t *signal, pthread_mutex_t *lock, const struct timespec *time) {
  if (file) gives_back(mine(), lock, __builtin_frame_address(0));
  AWAITS(signal);
  CALLED(int, WAIT, REAL(pthread_cond_timedwait_relative_np)(signal, lock, time), WAITS, 0);
}
int OWN(kevent)(int queue, const struct kevent *changes, int changed, struct kevent *events, int room, const struct timespec *time) {
  // Only says what to wait for later.
  if (!room) return REAL(kevent)(queue, changes, changed, events, room, time);
  CALLED(int, EVENTS, REAL(kevent)(queue, changes, changed, events, room, time), WAITS, 0);
}
#else
int OWN(pthread_cond_timedwait)(pthread_cond_t *signal, pthread_mutex_t *lock, const struct timespec *until) {
  if (file) gives_back(mine(), lock, __builtin_frame_address(0));
  AWAITS(signal);
  CALLED(int, WAIT, REAL(pthread_cond_timedwait)(signal, lock, until), WAITS, 0);
}
int OWN(epoll_wait)(int queue, struct epoll_event *events, int room, int time) {
  if (!file) return REAL(epoll_wait)(queue, events, room, time);
  WATCHED(int, EVENTS, WHOLE_TIME(REAL(epoll_wait)(queue, events, room, rest(begin, time))), WAITS, 0);
}
int OWN(select)(int count, fd_set *in, fd_set *out, fd_set *other, struct timeval *time) {
  // The system writes to `time` what is left of it, and leaves the sets as they are.
  CALLED_AS(int, SELECT, REAL(select)(count, in, out, other, time), WHOLE_TIME(REAL(select)(count, in, out, other, time)), WAITS, 0);
}
// A signal on its way would end the program that takes over. That one ignores it from the start, which nobody notices.
#define REPLACED(call)                           \
  if (!file) return call;                        \
  signal(LOOK, SIG_IGN);                         \
  int result = call, before = errno;             \
  sigaction(LOOK, &asking, NULL);                \
  errno = before;                                \
  return result
int OWN(execve)(const char *path, char *const *arguments, char *const *environment) { REPLACED(REAL(execve)(path, arguments, environment)); }
int OWN(execv)(const char *path, char *const *arguments) { REPLACED(REAL(execv)(path, arguments)); }
int OWN(execvp)(const char *name, char *const *arguments) { REPLACED(REAL(execvp)(name, arguments)); }
int OWN(clock_nanosleep)(clockid_t clock, int flags, const struct timespec *time, struct timespec *left) {
  if (!file) return REAL(clock_nanosleep)(clock, flags, time, left);
  // A moment stays the same. Of a distance, only what is left of it counts, which the system writes to `more`.
  struct timespec more = *time;
  WATCHED(int, SLEEP, ({
    // This one returns what went wrong.
    int early = GO_ON(int, REAL(clock_nanosleep)(clock, flags, &more, &more), ended == EINTR);
    if (early && left) *left = more;
    early;
  }), WAITS, 0);
}
#endif

// Whoever gives a lock back has kept those waiting who wait for it, since the last one did or since they came. Locks with
// the same hash are taken for one.
static struct Contended {
  atomic_flag held;
  shared waiting;
  u64 since, owed; // For how long all that wait have waited together since then.
} contended[1024];
static inline struct Contended *of_lock(const void *lock) { return &contended[(u64)lock / 8 * 0x9e3779b97f4a7c15ull >> 54]; }

// Brings `owed` up to date and changes how many wait. Returns what was owed, and leaves that if `keep`.
static u64 settle(struct Contended *lock, int more, int keep) {
  while (atomic_flag_test_and_set_explicit(&lock->held, memory_order_acquire)) sched_yield();
  u64 current = now(), waiting = atomic_load(&lock->waiting), owed = lock->owed + waiting * (current - lock->since);
  lock->since = current;
  atomic_store(&lock->waiting, waiting + more);
  // To wake up takes time as well, which nobody is to blame for.
  lock->owed = keep && waiting + more ? owed : 0;
  atomic_flag_clear_explicit(&lock->held, memory_order_release);
  return owed;
}

static inline void gives_back(u64 *me, const pthread_mutex_t *mutex, void *frame) {
  struct Contended *lock = of_lock(mutex);
  if (!atomic_load_explicit(&lock->waiting, memory_order_relaxed)) return;
  u64 owed = settle(lock, 0, 0);
  shared *stack = caller(me, UNLOCK, frame);
  add(&stack[OTHERS_WAITED], owed);
  note(me, ENDED_WAIT, (u64)mutex, 0, stack);
}

int OWN(pthread_mutex_lock)(pthread_mutex_t *lock) {
  if (!file) return REAL(pthread_mutex_lock)(lock);
  u64 *me = mine();
  me[LOCKS]++;
  // Only who has to wait for it is worth a look at the clock.
  int tried = pthread_mutex_trylock(lock);
  if (tried != EBUSY) return tried;
  settle(of_lock(lock), 1, 1);
  u64 begin = now();
  DURING(me, LOCK, int result = REAL(pthread_mutex_lock)(lock));
  u64 time = now() - begin;
  settle(of_lock(lock), -1, 1);
  me[LOCKS_WAITED]++, me[LOCK_TIME] += time;
  shared *stack = CALLER(me, LOCK);
  add(&stack[CALLS], 1);
  add(&stack[CALL_TIME], time);
  if (me == file->threads[0]) add(&stack[FIRST_TIME], time);
  note(me, WAITED_FOR, (u64)lock, begin, stack);
  return result;
}

int OWN(pthread_mutex_unlock)(pthread_mutex_t *lock) {
  if (file) gives_back(mine(), lock, __builtin_frame_address(0));
  return REAL(pthread_mutex_unlock)(lock);
}

struct Start {
  void *(*run)(void *);
  void *argument;
};

static void *run_thread(void *it) {
  struct Start start = *(struct Start *)it;
  NOTE_THAT(mine(), BEGAN, it, 0);
  REAL(free)(it);
  mine();
  void *result = start.run(start.argument);
  NOTE_THAT(mine(), ENDED_WAIT, pthread_self(), 0);
  return result;
}

int OWN(pthread_create)(pthread_t *thread, const pthread_attr_t *attributes, void *(*run)(void *), void *argument) {
  struct Start *start = file ? REAL(malloc)(sizeof(struct Start)) : NULL;
  if (!start) return REAL(pthread_create)(thread, attributes, run, argument);
  *start = (struct Start){run, argument};
  NOTE_THAT(mine(), OFFERED, start, 0);
  int result = REAL(pthread_create)(thread, attributes, run_thread, start);
  if (result) REAL(free)(start);
  return result;
}

// ---- beginning and end ----

void OWN(_exit)(int status);

// The child of a fork is another process, although it shares the file, and none of the threads here are in it.
static struct {
  void *at;
  u64 size;
} counters;
static void forked(void) {
  file = held = NULL, looker = 0;
#ifndef __APPLE__
  timer = -1; // It has none, and one that it makes can get the same number.
#endif
  if (counters.size) mmap(counters.at, counters.size, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANON | MAP_FIXED, -1, 0);
}

void amy_profile_begin(void *main, void *counts, u64 counts_size) {
  const char *path = getenv("AMY_PROFILE"), *every = getenv("AMY_PROFILE_RATE"), *hold = getenv("AMY_PROFILE_HOLD");
  if (!path) return;
  int target = open(path, O_RDWR | O_CREAT | O_TRUNC | O_CLOEXEC, 0600);
  rate = every ? strtoull(every, NULL, 10) : 0;
  // The program and what it starts should not see these.
  unsetenv("AMY_PROFILE");
  unsetenv("AMY_PROFILE_RATE");
  unsetenv("AMY_PROFILE_HOLD");
  parent = getppid();
  u64 size = (sizeof(struct File) + PAGE - 1) / PAGE * PAGE;
#ifdef AMY_PATH
  counts_size = NOTES * NOTE_SIZE * sizeof(u64); // There are no other counts in such a program.
#endif
  if (target < 0 || ftruncate(target, size + counts_size)) return;
#ifndef __APPLE__
  // If there is no room on the disk, the first use of a page would end the program.
  if (fallocate(target, 0, 0, size + counts_size) && errno == ENOSPC) return;
#endif
  struct File *mapped = mmap(NULL, size, PROT_READ | PROT_WRITE, MAP_SHARED, target, 0);
  if (mapped == MAP_FAILED || pthread_key_create(&key, thread_ended)) return;
#ifdef AMY_PATH
  notes = mmap(NULL, counts_size, PROT_READ | PROT_WRITE, MAP_SHARED, target, size);
  if (notes == MAP_FAILED) return;
  counts = notes;
#else
  if (counts_size && mmap(counts, counts_size, PROT_READ | PROT_WRITE, MAP_SHARED | MAP_FIXED, target, size) == MAP_FAILED) return;
#endif
#ifndef __APPLE__
  // Without this, the signal of the first timer would end the program.
  if (sigaction(LOOK, &asking, NULL)) return;
#endif
  counters.at = counts, counters.size = counts_size;
  close(target);
  file = mapped;
  atomic_store(&file->header[PID], getpid());
  atomic_store(&file->header[MAIN], (u64)main);
  atomic_store(&file->header[INTERVAL], INTERVAL_NS);
  atomic_store(&file->header[RATE], rate);
  atomic_store(&file->header[COUNTS_SIZE], counts_size);
  atomic_store(&file->header[STACK_SIZE], STACK);
  // From the first function here to the last. Clang puts static ones after the first that uses them.
  atomic_store(&file->header[OWN_CODE], (u64)OWN(malloc));
  atomic_store(&file->header[OWN_CODE_END], (u64)OWN(_exit) + 64);
  if (hold) {
    held = file, file = NULL;
    pthread_atfork(NULL, NULL, forked);
    // Whoever looks from outside is not ready yet, and says when to go on.
    raise(SIGSTOP);
    atomic_store(&held->header[BEGIN], now());
    atomic_store(&held->header[MAGIC], MAGIC_NUMBER);
    return;
  }
  mine();
  atomic_store(&file->header[BEGIN], now());
  pthread_atfork(NULL, NULL, forked);
  // Signals are for the threads of the program.
  sigset_t all, before;
  sigfillset(&all);
  pthread_sigmask(SIG_SETMASK, &all, &before);
  start_looking();
  pthread_sigmask(SIG_SETMASK, &before, NULL);
  atomic_store(&file->header[MAGIC], MAGIC_NUMBER);
}

void amy_profile_end(void) {
  if (held) atomic_store(&held->header[END], now());
  if (!file || atomic_exchange(&over, 1)) return;
  u64 *me = mine();
  NOTE_THAT(me, CAME_TO_END, 0, 0);
  thread_ended(me);
  SET_SELF(me); // What it still does is not one more thread.
  u64 used = atomic_load(&file->header[THREADS_USED]);
  for (u64 i = 0; i < used && i < MAX_THREADS; i++)
    if (!file->threads[i][ENDED]) add_queued(file->threads[i]);
  atomic_store(&file->header[END], now());
#ifdef AMY_WASTE
  end_all(me);
#endif
  // `amy load` gives the memory of this code back once the program is over, so nobody may be in it by then.
#ifndef __APPLE__
  signal(LOOK, SIG_IGN); // Threads that go on still have their timers.
#endif
  if (looker) REAL(pthread_join)(looker, NULL);
}

void OWN(exit)(int status) {
  amy_profile_end();
  REAL(exit)(status);
  __builtin_unreachable();
}

void OWN(_exit)(int status) {
  amy_profile_end();
  REAL(_exit)(status);
  __builtin_unreachable();
}
