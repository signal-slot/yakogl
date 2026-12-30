// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//
// rowtrace.so: what a process tree reads, for the gate's record of the files
// each row reads (tools/check_reads.py, issue #25328).
//
// Loaded with LD_PRELOAD into every process of a recording run of
// tools/check.sh (YAKOGL_CHECK_READS_RECORD). Each process writes its own
// file in $ROWTRACE_DIR, named <pid>.<start time> (the start time from
// /proc, so a reused pid is another file). Its first line names the parent
// (`P <pid>.<start time>`); the other lines are one event each:
//
//   o <path>   opened (open, openat, fopen and their 64-bit forms)
//   s <path>   looked at (stat, lstat, statx, access and their at-forms):
//              a row that tests whether a file exists depends on it, and
//              cargo learns from it whether a source changed
//   d <path>   listed (opendir)
//   x <path>   run (execve)
//   e <path>   the program this process runs, at its start (any directory)
//   g <cwd><0x1f><word>...  a git process: its working directory and words,
//              0x1f between them (git reads the tree through its index and
//              objects, not by path)
//
// A git process writes no `o`, `s` or `d` line: the reader takes git's reads
// from its words and drops those lines, and one `git describe --dirty` made
// tens of thousands of them (issue #33659). Its `x` lines stay, the reader
// uses them. A process is git when its program's file name is `git`, the
// reader's rule (row_reads in tools/check_reads.py), decided once at the
// program's start: what git starts (a hook, a pager, ssh) is a program of
// its own and is traced in full.
//
// A relative path is written with the process's working directory in front
// (or the directory of the descriptor an at-call names). A process made by
// fork and not exec (a shell's subshell) notices its new pid at its next
// event and starts its own file: so the reads of bash builtins in a row's
// own shell are seen too. Nothing is written when ROWTRACE_DIR is unset;
// with ROWTRACE_ROOT set (directories, `:` between them), only the paths
// under them, and every program (`e`) and git command.
//
// A process whose ROWTRACE_DIR changes starts a file in the new directory
// at its next event: tools/check.sh gives each row a directory of its own
// (its shell exports ROWTRACE_DIR=<trace>/<row> before the row's command),
// so a row's process tree is the files of its directory, reduced and
// removed when the row ends. A line a process already wrote to its file is
// not written again (a shell loop that tests one file, cargo looking at a
// source once per unit): the record is a set.
//
// A process may have threads (git refreshes its index on up to 20, cargo and
// the test binaries have their own): the file, its descriptor and the table
// of written lines are one state under one lock. Without it the count of
// the table's entries lost increments, the table filled past its limit, and
// the search for a free slot never ended: on 2026-12-24 eight rows of the
// nightly hung so in `git describe --dirty`, once the tree and the refs
// passed the table's 65536 lines.
#define _GNU_SOURCE
#include <dirent.h>
#include <dlfcn.h>
#include <fcntl.h>
#include <errno.h>
#include <limits.h>
#include <pthread.h>
#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <sys/syscall.h>
#include <unistd.h>

// The lock of everything below. It is of the error-checking kind: a thread
// that holds it and comes here again (a signal handler that opens a file
// while its thread writes a line) is told so and leaves its event out,
// where a plain lock would wait for itself for ever. A fork takes the lock
// first, so no other thread is inside while the memory is copied; the
// parent releases it, and the child makes it anew: the child's one thread
// has another id than the one that took it, and a lock of this kind
// refuses a release by another thread (it would stay held for ever).
static pthread_mutex_t lock;
static pthread_once_t lock_once = PTHREAD_ONCE_INIT;
static void lock_take(void) { pthread_mutex_lock(&lock); }
static void lock_give(void) { pthread_mutex_unlock(&lock); }
static void lock_init(void) {
    pthread_mutexattr_t a;
    pthread_mutexattr_init(&a);
    pthread_mutexattr_settype(&a, PTHREAD_MUTEX_ERRORCHECK);
    pthread_mutex_init(&lock, &a);
    pthread_mutexattr_destroy(&a);
}
static void lock_make(void) {
    lock_init();
    pthread_atfork(lock_take, lock_give, lock_init);
}
// 1 with the lock held, 0 when this thread holds it already
static int locked(void) {
    pthread_once(&lock_once, lock_make);
    return pthread_mutex_lock(&lock) == 0;
}

static int out = -1;
static pid_t out_pid;
static dev_t out_dev;
static ino_t out_ino;
static char out_dir[PATH_MAX];
// this process runs git: set once at the program's start, before any thread
static int is_git;

// the lines this process wrote to its file, by a 64-bit hash: an entry is
// this file's when its generation is the file's (a new file, after a fork
// or a change of ROWTRACE_DIR, needs no clearing). Full, it writes every
// line: a repeated line costs room, never a read left out. Called with the
// lock held.
#define SEEN_SLOTS (1u << 16)
static struct { unsigned long long h; unsigned gen; } seen[SEEN_SLOTS];
static unsigned seen_gen, seen_used;

static unsigned long long fnv(const char *s, size_t n) {
    unsigned long long h = 1469598103934665603ull;
    for (size_t i = 0; i < n; i++) h = (h ^ (unsigned char)s[i]) * 1099511628211ull;
    return h ? h : 1;
}

// 1 when the line is new to this file (and now noted), 0 when it was written
static int first_time(const char *s, size_t n) {
    if (seen_used >= SEEN_SLOTS / 4 * 3) return 1;
    unsigned long long h = fnv(s, n);
    // at most one pass over the table: the limit above keeps free slots, and
    // the search ends without one too
    unsigned i = (unsigned)h & (SEEN_SLOTS - 1);
    for (unsigned k = 0; k < SEEN_SLOTS; k++, i = (i + 1) & (SEEN_SLOTS - 1)) {
        if (seen[i].gen != seen_gen) {
            seen[i].h = h;
            seen[i].gen = seen_gen;
            seen_used++;
            return 1;
        }
        if (seen[i].h == h) return 0;
    }
    return 1;
}

// starttime <pid>: field 22 of /proc/<pid>/stat, or 0
static unsigned long long starttime(pid_t pid) {
    char path[64], buf[1024];
    snprintf(path, sizeof path, "/proc/%d/stat", (int)pid);
    int fd = (int)syscall(SYS_openat, AT_FDCWD, path, O_RDONLY | O_CLOEXEC);
    if (fd < 0) return 0;
    ssize_t n = read(fd, buf, sizeof buf - 1);
    close(fd);
    if (n <= 0) return 0;
    buf[n] = 0;
    char *p = strrchr(buf, ')');  // the command may hold spaces
    if (!p) return 0;
    int field = 2;
    for (p++; *p && field < 22; p++)
        if (*p == ' ') field++;
    return strtoull(p, NULL, 10);
}

static void put(const char *s, size_t n) {
    while (n > 0) {
        ssize_t w = write(out, s, n);
        if (w <= 0) return;
        s += w;
        n -= (size_t)w;
    }
}

// the file of this process, opened (and its parent line written) once per
// pid. The descriptor is placed high (from 900) and checked before each use:
// a shell redirects to descriptors it does not know are taken (`exec 7> f`),
// and the events must never go to the row's own output. Called with the
// lock held.
static int ready(void) {
    pid_t pid = getpid();
    struct stat st;
    const char *dir = getenv("ROWTRACE_DIR");
    if (!dir || !*dir) return 0;
    if (out >= 0 && out_pid == pid && strcmp(dir, out_dir) == 0 && syscall(SYS_fstat, out, &st) == 0 &&
        st.st_dev == out_dev && st.st_ino == out_ino)
        return 1;
    // inherited from the parent (not ours), or the file of another directory
    if (out >= 0 && syscall(SYS_fstat, out, &st) == 0 && st.st_dev == out_dev && st.st_ino == out_ino) close(out);
    out = -1;
    seen_gen++;
    seen_used = 0;
    if (strlen(dir) >= sizeof out_dir) return 0;
    strcpy(out_dir, dir);
    char path[PATH_MAX], line[128];
    snprintf(path, sizeof path, "%s/%d.%llu", dir, (int)pid, starttime(pid));
    int fd = (int)syscall(SYS_openat, AT_FDCWD, path, O_WRONLY | O_APPEND | O_CREAT | O_CLOEXEC, 0644);
    if (fd < 0) return 0;
    out = fcntl(fd, F_DUPFD_CLOEXEC, 900);
    close(fd);
    if (out < 0 || syscall(SYS_fstat, out, &st) != 0) return 0;
    __atomic_store_n(&out_pid, pid, __ATOMIC_RELAXED);
    out_dev = st.st_dev;
    out_ino = st.st_ino;
    pid_t pp = getppid();
    int n = snprintf(line, sizeof line, "P %d.%llu\n", (int)pp, starttime(pp));
    put(line, (size_t)n);
    // the program, in each file of the process (`e`, whatever its directory)
    ssize_t m = readlink("/proc/self/exe", path, sizeof path - 1);
    if (m > 0) {
        path[m] = 0;
        char eline[PATH_MAX + 4];
        n = snprintf(eline, sizeof eline, "e %s\n", path);
        if (n > 0 && (size_t)n < sizeof eline) put(eline, (size_t)n);
    }
    return 1;
}

static void note(char kind, int dirfd, const char *p) {
    if (!p || !*p) return;
    const char *dir = getenv("ROWTRACE_DIR");
    if (!dir || !*dir) return;  // not recording: no line to make
    // git's own opens, looks and listings: no line. A fork of git that has no
    // file yet goes on and starts it (its parent and its `e` line are what
    // the reader knows it by), without the line.
    int dropped = is_git && kind != 'x';
    if (dropped && __atomic_load_n(&out_pid, __ATOMIC_RELAXED) == getpid()) return;
    char base[PATH_MAX], line[PATH_MAX * 2 + 8];
    int n;
    if (p[0] == '/') {
        n = snprintf(line, sizeof line, "%c %s\n", kind, p);
    } else {
        if (dirfd == AT_FDCWD) {
            if (!getcwd(base, sizeof base)) base[0] = 0;
        } else {
            char fdp[64];
            snprintf(fdp, sizeof fdp, "/proc/self/fd/%d", dirfd);
            ssize_t m = readlink(fdp, base, sizeof base - 1);
            base[m > 0 ? m : 0] = 0;
        }
        n = snprintf(line, sizeof line, "%c %s/%s\n", kind, base, p);
    }
    // only the paths under one of ROWTRACE_ROOT's directories (`:` between
    // them: the tree, the cargo target directory), when it is set
    const char *root = getenv("ROWTRACE_ROOT");
    if (root && *root) {
        int under = 0;
        for (const char *r = root; *r && !under;) {
            const char *e = strchr(r, ':');
            size_t rl = e ? (size_t)(e - r) : strlen(r);
            if (rl && strncmp(line + 2, r, rl) == 0 && (line[2 + rl] == '/' || line[2 + rl] == '\n')) under = 1;
            r += rl + (e ? 1 : 0);
        }
        if (!under) return;
    }
    if (n <= 0 || (size_t)n >= sizeof line || !locked()) return;
    if (ready() && !dropped && first_time(line, (size_t)n)) put(line, (size_t)n);
    lock_give();
}

// at the start of each program: its file (`e`, which ready() writes in each
// file it starts: an exec'd program is a fresh image, so ready() opens the
// file again, appended, and writes the new program), and for git its words,
// from /proc/self/cmdline (git may be started by any of exec's forms, or by
// posix_spawn, which skip the execve below)
__attribute__((constructor)) static void note_program(void) {
    char exe[PATH_MAX], args[8192], line[8192 + PATH_MAX], cwd[PATH_MAX];
    ssize_t n = readlink("/proc/self/exe", exe, sizeof exe - 1);
    if (n <= 0) return;
    exe[n] = 0;
    const char *b = strrchr(exe, '/');
    is_git = strcmp(b ? b + 1 : exe, "git") == 0;
    if (!locked()) return;
    if (!ready()) {
        lock_give();
        return;
    }
    lock_give();
    if (!is_git) return;
    int fd = (int)syscall(SYS_openat, AT_FDCWD, "/proc/self/cmdline", O_RDONLY | O_CLOEXEC);
    if (fd < 0) return;
    n = read(fd, args, sizeof args - 1);
    close(fd);
    if (n <= 0) return;
    if (!getcwd(cwd, sizeof cwd)) cwd[0] = 0;
    size_t o = (size_t)snprintf(line, sizeof line, "g %s", cwd);
    // the words after argv[0], NUL-separated in cmdline
    ssize_t i = (ssize_t)strnlen(args, (size_t)n) + 1;
    while (i < n && o < sizeof line - 2) {
        o += (size_t)snprintf(line + o, sizeof line - o, "\x1f%s", args + i);
        i += (ssize_t)strnlen(args + i, (size_t)(n - i)) + 1;
    }
    if (o > sizeof line - 2) o = sizeof line - 2;
    line[o++] = '\n';
    if (!locked()) return;
    if (ready()) put(line, o);
    lock_give();
}

#define REAL(name) \
    static __typeof__(name) *real_##name; \
    if (!real_##name) real_##name = (__typeof__(name) *)dlsym(RTLD_NEXT, #name)
#define MODE(fl) \
    mode_t m = 0; \
    if ((fl) & (O_CREAT | O_TMPFILE)) { va_list a; va_start(a, fl); m = (mode_t)va_arg(a, int); va_end(a); }

int open(const char *p, int fl, ...) { REAL(open); MODE(fl); note('o', AT_FDCWD, p); return real_open(p, fl, m); }
int open64(const char *p, int fl, ...) { REAL(open64); MODE(fl); note('o', AT_FDCWD, p); return real_open64(p, fl, m); }
int openat(int d, const char *p, int fl, ...) { REAL(openat); MODE(fl); note('o', d, p); return real_openat(d, p, fl, m); }
int openat64(int d, const char *p, int fl, ...) { REAL(openat64); MODE(fl); note('o', d, p); return real_openat64(d, p, fl, m); }
FILE *fopen(const char *p, const char *md) { REAL(fopen); note('o', AT_FDCWD, p); return real_fopen(p, md); }
FILE *fopen64(const char *p, const char *md) { REAL(fopen64); note('o', AT_FDCWD, p); return real_fopen64(p, md); }
DIR *opendir(const char *p) { REAL(opendir); note('d', AT_FDCWD, p); return real_opendir(p); }
int stat(const char *p, struct stat *b) { REAL(stat); note('s', AT_FDCWD, p); return real_stat(p, b); }
int stat64(const char *p, struct stat64 *b) { REAL(stat64); note('s', AT_FDCWD, p); return real_stat64(p, b); }
int lstat(const char *p, struct stat *b) { REAL(lstat); note('s', AT_FDCWD, p); return real_lstat(p, b); }
int lstat64(const char *p, struct stat64 *b) { REAL(lstat64); note('s', AT_FDCWD, p); return real_lstat64(p, b); }
int fstatat(int d, const char *p, struct stat *b, int f) { REAL(fstatat); note('s', d, p); return real_fstatat(d, p, b, f); }
int fstatat64(int d, const char *p, struct stat64 *b, int f) { REAL(fstatat64); note('s', d, p); return real_fstatat64(d, p, b, f); }
int statx(int d, const char *p, int f, unsigned int mask, struct statx *b) { REAL(statx); note('s', d, p); return real_statx(d, p, f, mask, b); }
int access(const char *p, int md) { REAL(access); note('s', AT_FDCWD, p); return real_access(p, md); }
int faccessat(int d, const char *p, int md, int f) { REAL(faccessat); note('s', d, p); return real_faccessat(d, p, md, f); }
int execve(const char *p, char *const av[], char *const ev[]) {
    REAL(execve);
    note('x', AT_FDCWD, p);
    return real_execve(p, av, ev);
}
