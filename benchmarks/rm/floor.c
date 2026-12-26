// The least that deleting a folder costs: amyrm can hardly be faster than this without putting the work off.
//
//   clang -O2 -o floor floor.c                     (Linux: add -D_GNU_SOURCE -pthread)
//   ./floor make   PLACE/amyrm-floor-1 FOLDERS FILES   a new tree: so many folders with so many files each
//   ./floor delete PLACE/amyrm-floor-1 THREADS         one folder at a time for each thread
//   ./floor split  PLACE/amyrm-floor-1 THREADS         all threads in one folder, for `make ... 1 FILES`
//   ./floor rename PLACE/amyrm-floor-1 PLACE/amyrm-floor-2
//
// It only touches trees with a name that begins with `amyrm-floor-` and with the mark that `make` puts into them.
// It is for measuring and has none of the protection against swapped links that amyrm needs.
#include <dirent.h>
#include <errno.h>
#include <fcntl.h>
#include <pthread.h>
#include <stdatomic.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <time.h>
#include <unistd.h>

#define MARK ".amyrm-floor"

typedef struct Folder {
  struct Folder *parent, *next;
  // Itself and the folders in it that are still there. Who takes the last one removes it.
  atomic_int left;
  char path[];
} Folder;

static pthread_mutex_t lock = PTHREAD_MUTEX_INITIALIZER;
static pthread_cond_t changed = PTHREAD_COND_INITIALIZER;
static Folder *waiting;
static long unfinished;
static atomic_int failed;

static double now(void) {
  struct timespec t;
  clock_gettime(CLOCK_MONOTONIC, &t);
  return t.tv_sec * 1e3 + t.tv_nsec / 1e6;
}

static void complain(const char *path) {
  fprintf(stderr, "%s: %s\n", path, strerror(errno));
  failed = 1;
}

static void stop(const char *path) {
  complain(path);
  exit(1);
}

static void add(Folder *parent, const char *path, const char *name) {
  Folder *folder = malloc(sizeof *folder + strlen(path) + strlen(name) + 2);
  folder->parent = parent;
  atomic_init(&folder->left, 1);
  sprintf(folder->path, *name ? "%s/%s" : "%s", path, name);
  if (parent) atomic_fetch_add(&parent->left, 1);
  pthread_mutex_lock(&lock);
  unfinished++;
  folder->next = waiting;
  waiting = folder;
  pthread_cond_signal(&changed);
  pthread_mutex_unlock(&lock);
}

static Folder *take(void) {
  pthread_mutex_lock(&lock);
  while (!waiting && unfinished > 0) pthread_cond_wait(&changed, &lock);
  Folder *folder = waiting;
  if (folder) waiting = folder->next;
  pthread_mutex_unlock(&lock);
  return folder;
}

// Removes the folder if nothing is left in it, and then those above it for which that was the last.
static void leave(Folder *folder) {
  while (folder && atomic_fetch_sub(&folder->left, 1) == 1) {
    if (rmdir(folder->path) != 0) complain(folder->path);
    Folder *parent = folder->parent;
    free(folder);
    folder = parent;
  }
}

static void *deleteFolders(void *unused) {
  (void)unused;
  for (Folder *folder; (folder = take());) {
    const int handle = open(folder->path, O_RDONLY | O_DIRECTORY | O_NOFOLLOW);
    DIR *listing = handle < 0 ? NULL : fdopendir(handle);
    if (!listing) complain(folder->path);
    struct dirent *entry;
    while (listing && (entry = readdir(listing))) {
      const char *name = entry->d_name;
      if (strcmp(name, ".") == 0 || strcmp(name, "..") == 0) continue;
      if (entry->d_type == DT_DIR) add(folder, folder->path, name);
      else if (unlinkat(handle, name, 0) != 0) complain(name);
    }
    if (listing) closedir(listing);
    leave(folder);
    pthread_mutex_lock(&lock);
    if (--unfinished == 0) pthread_cond_broadcast(&changed);
    pthread_mutex_unlock(&lock);
  }
  return NULL;
}

typedef struct {
  int handle;
  char **names;
  long from, count, step;
} Share;

static void *deleteShare(void *given) {
  const Share *share = given;
  for (long i = share->from; i < share->count; i += share->step)
    if (unlinkat(share->handle, share->names[i], 0) != 0) complain(share->names[i]);
  return NULL;
}

static void split(const char *path, int many) {
  const int handle = open(path, O_RDONLY | O_DIRECTORY | O_NOFOLLOW);
  DIR *listing = handle < 0 ? NULL : fdopendir(dup(handle));
  if (!listing) stop(path);
  char **names = NULL;
  long count = 0, room = 0;
  struct dirent *entry;
  while ((entry = readdir(listing))) {
    if (entry->d_type == DT_DIR) continue;
    if (count == room) names = realloc(names, (room = room ? room * 2 : 1024) * sizeof *names);
    names[count++] = strdup(entry->d_name);
  }
  closedir(listing);
  pthread_t threads[64];
  Share shares[64];
  for (int i = 0; i < many; i++) {
    shares[i] = (Share){ handle, names, i, count, many };
    pthread_create(&threads[i], NULL, deleteShare, &shares[i]);
  }
  for (int i = 0; i < many; i++) pthread_join(threads[i], NULL);
  close(handle);
  if (rmdir(path) != 0) stop(path);
}

static void writeFile(int folder, const char *name, const char *text, size_t size) {
  const int file = openat(folder, name, O_CREAT | O_EXCL | O_WRONLY, 0644);
  if (file < 0 || write(file, text, size) != (ssize_t)size || close(file) != 0) stop(name);
}

static void makeTree(const char *path, int folders, int files) {
  char body[600], name[4096];
  memset(body, 'x', sizeof body);
  if (mkdir(path, 0755) != 0) stop(path);
  snprintf(name, sizeof name, "%s/" MARK, path);
  writeFile(AT_FDCWD, name, "", 0);
  for (int i = 0; i < folders; i++) {
    // One folder means that the files are in the top one. Otherwise there is a level with 32 in each.
    if (folders == 1) snprintf(name, sizeof name, "%s", path);
    else {
      snprintf(name, sizeof name, "%s/%d", path, i / 32);
      if (mkdir(name, 0755) != 0 && errno != EEXIST) stop(name);
      snprintf(name, sizeof name, "%s/%d/folder%d", path, i / 32, i);
      if (mkdir(name, 0755) != 0) stop(name);
    }
    const int handle = open(name, O_RDONLY | O_DIRECTORY);
    if (handle < 0) stop(name);
    for (int k = 0; k < files; k++) {
      snprintf(name, sizeof name, "file%d.txt", k);
      writeFile(handle, name, body, sizeof body);
    }
    close(handle);
  }
}

static int hasOurName(const char *path) {
  const char *slash = strrchr(path, '/');
  return strncmp(slash ? slash + 1 : path, "amyrm-floor-", 12) == 0;
}

static int isOurs(const char *path) {
  char mark[4096];
  struct stat top, inside;
  snprintf(mark, sizeof mark, "%s/" MARK, path);
  return hasOurName(path) && lstat(path, &top) == 0 && S_ISDIR(top.st_mode) && lstat(mark, &inside) == 0 && S_ISREG(inside.st_mode);
}

int main(int argc, char **argv) {
  const char *mode = argc > 1 ? argv[1] : "", *path = argc > 2 ? argv[2] : "";
  if (strcmp(mode, "make") == 0 && argc == 5) {
    if (!hasOurName(path)) { fprintf(stderr, "the name has to begin with amyrm-floor-\n"); return 2; }
    makeTree(path, atoi(argv[3]), atoi(argv[4]));
    return 0;
  }
  if (argc != 4 || (strcmp(mode, "delete") != 0 && strcmp(mode, "split") != 0 && strcmp(mode, "rename") != 0)) {
    fprintf(stderr, "usage: floor make TREE FOLDERS FILES, floor delete|split TREE THREADS, floor rename TREE NEW\n");
    return 2;
  }
  if (!isOurs(path)) { fprintf(stderr, "%s was not made by this program\n", path); return 2; }
  int many = atoi(argv[3]);
  many = many < 1 ? 1 : many > 64 ? 64 : many;
  double start = now();
  if (strcmp(mode, "rename") == 0) {
    if (!hasOurName(argv[3])) { fprintf(stderr, "the new name has to begin with amyrm-floor-\n"); return 2; }
    start = now();
    if (rename(path, argv[3]) != 0) stop(path);
  } else if (strcmp(mode, "split") == 0) split(path, many);
  else {
    pthread_t threads[64];
    add(NULL, path, "");
    for (int i = 0; i < many; i++) pthread_create(&threads[i], NULL, deleteFolders, NULL);
    for (int i = 0; i < many; i++) pthread_join(threads[i], NULL);
  }
  printf("%.3f ms\n", now() - start);
  return failed;
}
