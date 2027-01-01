/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2027 Signal Slot, Inc. */
/*
 * galcore_capture.c - an LD_PRELOAD library that copies the command buffers a
 * process commits to galcore into files. README.md has the use and the format.
 *
 *   GALCORE_CAPTURE_DIR   an existing directory; unset: nothing is captured
 *   GALCORE_CAPTURE_SKIP  commits to let pass first (default 0)
 *   GALCORE_CAPTURE_KEEP  commits to copy after those (default 16)
 *
 * The copy is made before the call goes on to the driver, and the library
 * only ever reads the caller's memory: the call, its argument and the buffers
 * reach the driver as the caller made them. Nothing that goes wrong here
 * stops a call. The one call of its own is a version query before the first
 * commit, which galcore answers without the GPU.
 */
#define _GNU_SOURCE
#include <dlfcn.h>
#include <errno.h>
#include <fcntl.h>
#include <inttypes.h>
#include <pthread.h>
#include <stdarg.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/ioctl.h>
#include <sys/syscall.h>
#include <time.h>
#include <unistd.h>

#include "galcore_layout.h"

/* A longer list than this is a loop or not a list. */
#define MAX_CHAIN 1024

typedef int (*ioctl_fn)(int, unsigned long, ...);

static ioctl_fn real_ioctl;
static pthread_once_t once = PTHREAD_ONCE_INIT;
static pthread_mutex_t lock = PTHREAD_MUTEX_INITIALIZER;

/* Below: written by setup(), then only under the lock. */
static const char *dir; /* NULL: capture is off */
static uint64_t skip, keep = 16, seen, kept;
static int index_fd = -1;
static pid_t owner;

static void say(const char *fmt, ...) __attribute__((format(printf, 1, 2)));
static void say(const char *fmt, ...)
{
	char text[512];
	va_list ap;

	va_start(ap, fmt);
	vsnprintf(text, sizeof(text), fmt, ap);
	va_end(ap);
	dprintf(STDERR_FILENO, "galcore-capture: %s\n", text);
}

static int number(const char *name, uint64_t *value)
{
	const char *s = getenv(name);
	uint64_t v = 0;

	if (!s)
		return 1;
	for (const char *c = s; *c || c == s; c++) {
		if (*c < '0' || *c > '9' || v > UINT64_MAX / 10 - 1) {
			say("%s=%s is not a count; nothing is captured", name, s);
			return 0;
		}
		v = v * 10 + (uint64_t)(*c - '0');
	}
	*value = v;
	return 1;
}

static void setup(void)
{
	real_ioctl = (ioctl_fn)dlsym(RTLD_NEXT, "ioctl");
	owner = getpid();
	if (number("GALCORE_CAPTURE_SKIP", &skip) && number("GALCORE_CAPTURE_KEEP", &keep))
		dir = getenv("GALCORE_CAPTURE_DIR");
}

static uint32_t u32(const uint8_t *p, size_t off)
{
	uint32_t v;
	memcpy(&v, p + off, sizeof(v));
	return v;
}

static uint64_t u64(const uint8_t *p, size_t off)
{
	uint64_t v;
	memcpy(&v, p + off, sizeof(v));
	return v;
}

static const void *ptr(uint64_t address)
{
	return (const void *)(uintptr_t)address;
}

static int is_galcore(int fd)
{
	char link[64], path[256];

	snprintf(link, sizeof(link), "/proc/self/fd/%d", fd);
	ssize_t n = readlink(link, path, sizeof(path) - 1);
	if (n <= 0)
		return 0;
	path[n] = 0;
	const char *base = strrchr(path, '/');
	return base && !strcmp(base + 1, "galcore");
}

/* The running galcore is the one the layout is for. */
static int version_matches(int fd, uint32_t device)
{
	uint64_t block[GC_IFACE_SIZE / 8] = {0};
	uint8_t *b = (uint8_t *)block;
	uint64_t arg[GC_ARG_WORDS] = {(uintptr_t)block, sizeof(block), (uintptr_t)block, sizeof(block)};
	uint32_t command = GC_COMMAND_VERSION;

	memcpy(b + GC_IFACE_COMMAND, &command, sizeof(command));
	memcpy(b + GC_IFACE_DEVICE, &device, sizeof(device));
	if (real_ioctl(fd, GC_REQUEST, arg) || u32(b, GC_IFACE_STATUS)) {
		say("galcore did not answer the version query; nothing is captured");
		return 0;
	}
	uint32_t major = u32(b, GC_IFACE_BODY), minor = u32(b, GC_IFACE_BODY + 4);
	uint32_t patch = u32(b, GC_IFACE_BODY + 8), build = u32(b, GC_IFACE_BODY + 12);
	if (major != GC_MAJOR || minor != GC_MINOR || patch != GC_PATCH || build != GC_BUILD) {
		say("galcore is %u.%u.%u.%u, the layout is for %u.%u.%u.%u; nothing is captured",
		    major, minor, patch, build, GC_MAJOR, GC_MINOR, GC_PATCH, GC_BUILD);
		return 0;
	}
	return 1;
}

static int start(int fd, const uint8_t *iface)
{
	char path[4096];

	if (!version_matches(fd, u32(iface, GC_IFACE_DEVICE)))
		return 0;
	snprintf(path, sizeof(path), "%s/index.txt", dir);
	index_fd = open(path, O_WRONLY | O_CREAT | O_EXCL | O_APPEND | O_CLOEXEC, 0644);
	if (index_fd < 0) {
		say("%s: %s; nothing is captured", path, strerror(errno));
		return 0;
	}
	dprintf(index_fd, "galcore-capture 1 version %u.%u.%u.%u skip %" PRIu64 " keep %" PRIu64 "\n",
		GC_MAJOR, GC_MINOR, GC_PATCH, GC_BUILD, skip, keep);
	return 1;
}

/* write(2) reads the caller's memory: an address that is not mapped is an
 * error here, not a fault in the process. */
static int put(int out, const void *from, size_t n)
{
	const uint8_t *p = from;

	while (n) {
		ssize_t w = write(out, p, n);
		if (w < 0 && errno == EINTR)
			continue;
		if (w <= 0)
			return w ? errno : EIO;
		p += w;
		n -= (size_t)w;
	}
	return 0;
}

static void failed(const char *what, const char *why)
{
	dprintf(index_fd, "error commit %" PRIu64 " %s: %s\n", seen, what, why);
	say("commit %" PRIu64 " %s: %s", seen, what, why);
}

static void copy_piece(int out, const uint8_t *iface, const uint8_t *sub, int s, const uint8_t *piece, int n)
{
	uint32_t bytes = u32(piece, GC_PIECE_BYTES), start = u32(piece, GC_PIECE_START);
	uint32_t head = u32(piece, GC_PIECE_HEAD), tail = u32(piece, GC_PIECE_TAIL);

	if (((bytes | start | head | tail) & 3) || (uint64_t)head + tail > bytes) {
		failed("piece", "its sizes do not fit together");
		return;
	}
	uint32_t length = bytes - head - tail;
	dprintf(index_fd,
		"piece commit %" PRIu64 " sub %d piece %d words %u core %u engine %u gpu 0x%" PRIx64
		" head %u tail %u entry_pipe %u exit_pipe %u patches %d\n",
		seen, s, n, length / 4, u32(sub, GC_SUB_CORE), u32(iface, GC_IFACE_ENGINE),
		u64(piece, GC_PIECE_GPU) + start + head, head, tail, u32(piece, GC_PIECE_ENTRY_PIPE),
		u32(piece, GC_PIECE_EXIT_PIPE), u64(piece, GC_PIECE_PATCHES) != 0);
	int err = put(out, &length, sizeof(length));
	if (!err)
		err = put(out, ptr(u64(piece, GC_PIECE_CPU) + start + head), length);
	if (err)
		failed("copy", strerror(err));
}

static void copy_commit(const uint8_t *iface, uint64_t in_size)
{
	char path[4096];
	struct timespec t;

	clock_gettime(CLOCK_MONOTONIC, &t);
	dprintf(index_fd, "commit %" PRIu64 " time %lld.%09ld thread %ld interface %" PRIu64 "\n", seen,
		(long long)t.tv_sec, t.tv_nsec, syscall(SYS_gettid), in_size);
	snprintf(path, sizeof(path), "%s/commit-%06" PRIu64 ".cs", dir, seen);
	int out = open(path, O_WRONLY | O_CREAT | O_EXCL | O_CLOEXEC, 0644);
	if (out < 0) {
		failed("file", strerror(errno));
		return;
	}
	const uint8_t *sub = iface + GC_IFACE_BODY;
	int total = 0;
	for (int s = 0; sub; s++) {
		const uint8_t *piece = sub + GC_SUB_PIECE;
		for (int n = 0; piece; n++) {
			if (total++ == MAX_CHAIN) {
				failed("list", "too long, the rest is left out");
				close(out);
				return;
			}
			copy_piece(out, iface, sub, s, piece, n);
			piece = ptr(u64(piece, GC_PIECE_NEXT));
		}
		sub = ptr(u64(sub, GC_SUB_NEXT));
	}
	if (close(out))
		failed("file", strerror(errno));
	else
		kept++;
}

static void observe(int fd, const void *argument)
{
	uint64_t arg[GC_ARG_WORDS];

	if (!is_galcore(fd))
		return;
	memcpy(arg, argument, sizeof(arg));
	const uint8_t *iface = ptr(arg[GC_ARG_IN]);
	if (!iface || arg[GC_ARG_IN_SIZE] < GC_IFACE_BODY + GC_SUB_SIZE ||
	    u32(iface, GC_IFACE_COMMAND) != GC_COMMAND_COMMIT)
		return;
	pthread_mutex_lock(&lock);
	if (dir && seen == 0 && !start(fd, iface))
		dir = NULL;
	if (dir) {
		if (seen >= skip && seen - skip < keep)
			copy_commit(iface, arg[GC_ARG_IN_SIZE]);
		seen++;
	}
	pthread_mutex_unlock(&lock);
}

__attribute__((visibility("default"))) int ioctl(int fd, unsigned long request, ...)
{
	va_list ap;

	va_start(ap, request);
	void *argument = va_arg(ap, void *);
	va_end(ap);
	int saved = errno;
	pthread_once(&once, setup);
	if (!real_ioctl) {
		errno = ENOSYS;
		return -1;
	}
	if (request == GC_REQUEST && argument && getpid() == owner)
		observe(fd, argument);
	errno = saved;
	return real_ioctl(fd, request, argument);
}

__attribute__((destructor)) static void finish(void)
{
	pthread_once(&once, setup);
	if (!dir || getpid() != owner)
		return;
	pthread_mutex_lock(&lock);
	if (index_fd >= 0)
		dprintf(index_fd, "end seen %" PRIu64 " kept %" PRIu64 "\n", seen, kept);
	say("%" PRIu64 " commits seen, %" PRIu64 " kept in %s", seen, kept, dir);
	pthread_mutex_unlock(&lock);
}
