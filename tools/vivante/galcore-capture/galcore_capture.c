/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2027 Signal Slot, Inc. */
/*
 * galcore_capture.c - an LD_PRELOAD library that copies the command buffers a
 * process commits to galcore into files. README.md has the use and the format.
 *
 *   GALCORE_CAPTURE_DIR   an existing directory; unset: nothing is captured
 *   GALCORE_CAPTURE_SKIP  commits to let pass first (default 0)
 *   GALCORE_CAPTURE_KEEP  commits to copy after those (default 16)
 *   GALCORE_CAPTURE_CODE  1: save the programs those commits draw with too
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

#include "../../../driver/src/vivante/hw/state_3d.xml.h"
#include "galcore_layout.h"

/* A longer list than this is a loop or not a list. */
#define MAX_CHAIN 1024

typedef int (*ioctl_fn)(int, unsigned long, ...);

static ioctl_fn real_ioctl;
static pthread_once_t once = PTHREAD_ONCE_INIT;
static pthread_mutex_t lock = PTHREAD_MUTEX_INITIALIZER;

/* Below: written by setup(), then only under the lock. */
static const char *dir; /* NULL: capture is off */
static uint64_t skip, keep = 16, seen, kept, programs;
static uint64_t code; /* not 0: programs are saved */
static int index_fd = -1, scratch_fd = -1;
static pid_t owner;

/* A call whose result is wanted once the driver has answered it. */
struct call {
	uint32_t command; /* 0: none */
	uint32_t node, op, type;
	const uint8_t *out;
};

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
	if (number("GALCORE_CAPTURE_SKIP", &skip) && number("GALCORE_CAPTURE_KEEP", &keep) &&
	    number("GALCORE_CAPTURE_CODE", &code))
		dir = getenv("GALCORE_CAPTURE_DIR");
	if (!dir)
		code = 0;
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

static void failed(const char *what, const char *why);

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
	if (code) {
		snprintf(path, sizeof(path), "%s/scratch", dir);
		scratch_fd = open(path, O_RDWR | O_CREAT | O_EXCL | O_CLOEXEC, 0600);
		if (scratch_fd < 0) {
			failed("programs, none is saved", strerror(errno));
			code = 0;
		} else {
			unlink(path);
		}
	}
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

/*
 * GALCORE_CAPTURE_CODE. The commands name a program by its GPU address only.
 * The process maps the memory itself, and the calls that do it pass here: the
 * buffers below are those calls' results, and no other address is read.
 */

struct buffer {
	uint32_t node, type; /* type: the hardware the GPU address is for */
	uint64_t bytes;      /* 0: not seen */
	uint64_t gpu, cpu;   /* 0: none now */
};

static struct buffer *buffers;
static size_t buffer_count, buffer_room;

static void code_off(const char *why)
{
	failed("programs", why);
	code = 0;
}

static struct buffer *buffer_of(uint32_t node)
{
	for (size_t i = 0; i < buffer_count; i++)
		if (buffers[i].node == node)
			return &buffers[i];
	return NULL;
}

static struct buffer *new_buffer(uint32_t node)
{
	struct buffer *b = buffer_of(node);

	if (!b) {
		if (buffer_count == buffer_room) {
			size_t room = buffer_room ? buffer_room * 2 : 256;
			struct buffer *more = realloc(buffers, room * sizeof(*more));
			if (!more) {
				code_off("no memory for the list of buffers, none is saved from here on");
				return NULL;
			}
			buffers = more;
			buffer_room = room;
		}
		b = &buffers[buffer_count++];
	}
	*b = (struct buffer){.node = node};
	return b;
}

/* Before the call: from here on the addresses may be taken away. */
static void forget(uint32_t command, const uint8_t *iface)
{
	int release = command == GC_COMMAND_RELEASE;
	struct buffer *b = buffer_of(u32(iface, release ? GC_RELEASE_NODE : GC_UNLOCK_NODE));

	if (!b)
		return;
	if (release) {
		*b = buffers[--buffer_count];
		return;
	}
	uint32_t op = u32(iface, GC_UNLOCK_OP);
	if (op & GC_OP_UNLOCK)
		b->gpu = 0;
	if (op & GC_OP_UNMAP)
		b->cpu = 0;
}

static uint64_t last(const struct buffer *b)
{
	return b->gpu + (b->bytes ? b->bytes - 1 : 0);
}

/* After a call that succeeded: what it returned. */
static void remember(const struct call *c)
{
	const uint8_t *out = c->out;
	struct buffer *b;

	if (c->command == GC_COMMAND_ALLOCATE || c->command == GC_COMMAND_WRAP) {
		int wrap = c->command == GC_COMMAND_WRAP;
		b = new_buffer(u32(out, wrap ? GC_WRAP_NODE : GC_ALLOCATE_NODE));
		if (b)
			b->bytes = u64(out, wrap ? GC_WRAP_BYTES : GC_ALLOCATE_BYTES);
		return;
	}
	b = buffer_of(c->node);
	if (!b)
		b = new_buffer(c->node); /* another process's, by name: no size */
	if (!b)
		return;
	if (c->op & GC_OP_MAP)
		b->cpu = u64(out, GC_LOCK_MEMORY);
	if (c->op & GC_OP_LOCK) {
		b->gpu = u64(out, GC_LOCK_ADDRESS);
		b->type = c->type;
		/* An address has one owner: the newest. */
		for (size_t i = 0; i < buffer_count; i++) {
			struct buffer *o = &buffers[i];
			if (o != b && o->type == b->type && o->gpu <= last(b) && b->gpu <= last(o))
				o->gpu = 0;
		}
	}
}

/* NULL and the CPU address of a GPU range, or why there is none. */
static const char *find(uint32_t type, uint64_t gpu, uint64_t bytes, uint64_t *cpu)
{
	for (size_t i = 0; i < buffer_count; i++) {
		const struct buffer *b = &buffers[i];
		if (!b->gpu || b->type != type || gpu < b->gpu || gpu > last(b))
			continue;
		if (!b->cpu)
			return "its buffer has no CPU mapping; not read";
		if (!b->bytes)
			return "its buffer's size was not seen; not read";
		if (bytes > b->bytes - (gpu - b->gpu))
			return "its buffer ends before it does; not read";
		*cpu = b->cpu + (gpu - b->gpu);
		return NULL;
	}
	return "no buffer was seen at that address; not read";
}

enum { VERTEX, PIXEL, STAGES };
enum { ADDRESS, LENGTH, VALUES };
static const char *const stage_name[STAGES] = {"vertex", "pixel"};
static const uint32_t stage_state[STAGES][VALUES] = {
	{VIVS_VS_INST_ADDR, VIVS_VS_HALTI5_RANGE_HIGH},
	{VIVS_PS_INST_ADDR, VIVS_PS_HALTI5_RANGE_HIGH},
};

/* What each of galcore's contexts has its program states at: a state stays
 * from one commit to the next. */
#define CONTEXTS 8
static struct context {
	uint64_t id;
	uint32_t value[STAGES][VALUES];
	uint8_t set[STAGES][VALUES];
} contexts[CONTEXTS];
static int context_count;

static struct context *context_of(uint64_t id)
{
	for (int i = 0; i < context_count && i < CONTEXTS; i++)
		if (contexts[i].id == id)
			return &contexts[i];
	struct context *c = &contexts[context_count++ % CONTEXTS];
	*c = (struct context){.id = id};
	return c;
}

/* The programs already saved, or reported, for this commit. */
#define TRIED 256
static struct { uint32_t stage, gpu, length; } tried[TRIED];
static int tried_count;

static void save_program(uint32_t type, int stage, const struct context *c)
{
	int known = c->set[stage][ADDRESS] && c->set[stage][LENGTH];
	uint32_t gpu = known ? c->value[stage][ADDRESS] : 0;
	uint32_t length = known ? c->value[stage][LENGTH] : 0;
	char what[64], path[4096];
	uint64_t cpu = 0;

	for (int i = 0; i < tried_count; i++)
		if (tried[i].stage == (uint32_t)stage && tried[i].gpu == gpu && tried[i].length == length)
			return;
	if (tried_count == TRIED) {
		failed("programs", "too many in one commit, one is left out");
		return;
	}
	tried[tried_count].stage = (uint32_t)stage;
	tried[tried_count].gpu = gpu;
	tried[tried_count++].length = length;

	snprintf(what, sizeof(what), "%s program", stage_name[stage]);
	if (!known) {
		failed(what, "no commit seen set its address and its length");
		return;
	}
	snprintf(what, sizeof(what), "%s program at 0x%08x, %u instructions", stage_name[stage], gpu, length);
	const char *why = length ? find(type, gpu, (uint64_t)length * 16, &cpu) : "it has no length";
	if (why) {
		failed(what, why);
		return;
	}
	snprintf(path, sizeof(path), "%s/commit-%06" PRIu64 ".%s-0x%08x-%u.bin", dir, seen, stage_name[stage], gpu,
		 length);
	int out = open(path, O_WRONLY | O_CREAT | O_EXCL | O_CLOEXEC, 0644);
	if (out < 0) {
		failed(what, strerror(errno));
		return;
	}
	int err = put(out, ptr(cpu), (size_t)length * 16);
	if (close(out) && !err)
		err = errno;
	if (err) {
		unlink(path);
		failed(what, strerror(err));
		return;
	}
	dprintf(index_fd, "program commit %" PRIu64 " stage %s gpu 0x%08x instructions %u\n", seen, stage_name[stage],
		gpu, length);
	programs++;
}

/* A command's words with its pad, 0 when not known: ../cs_decode.py's table. */
static uint32_t command_words(uint32_t word)
{
	switch (word >> 27) {
	case 0x01: /* states: the header and a count of values, 0 for 1024 */
		return (((word >> 16 & 0x3ff) ? (word >> 16 & 0x3ff) : 0x400) + 2) & ~1u;
	case 0x06:
		return 6;
	case 0x05: case 0x0a: case 0x0c:
		return 4;
	case 0x02: case 0x03: case 0x04: case 0x07: case 0x08: case 0x09: case 0x0b: case 0x0d: case 0x0f:
	case 0x10: case 0x13:
		return 2;
	}
	return 0;
}

/* NULL, or why the piece could not be followed to its end. */
static const char *follow_words(const uint32_t *w, uint32_t n, struct context *c, uint32_t type, int keeping)
{
	uint32_t size;

	for (uint32_t i = 0; i < n; i += size) {
		uint32_t op = w[i] >> 27;
		size = command_words(w[i]);
		if (!size)
			return "a command of unknown length";
		if (op == 0x01) {
			uint32_t count = w[i] >> 16 & 0x3ff, first = (w[i] & 0xffff) * 4;
			count = count ? count : 0x400;
			if (count >= n - i)
				return "its last command is cut off";
			for (int s = 0; s < STAGES; s++)
				for (int v = 0; v < VALUES; v++) {
					uint32_t at = stage_state[s][v];
					if (at < first || at - first >= count * 4)
						continue;
					c->value[s][v] = w[i + 1 + (at - first) / 4];
					c->set[s][v] = 1;
				}
		} else if (keeping && (op == 0x05 || op == 0x06 || op == 0x0c || op == 0x10)) { /* the draws */
			for (int s = 0; s < STAGES; s++)
				save_program(type, s, c);
		}
	}
	return NULL;
}

static const char *follow_piece(const uint8_t *piece, struct context *c, uint32_t type, int keeping)
{
	uint32_t bytes = u32(piece, GC_PIECE_BYTES), start = u32(piece, GC_PIECE_START);
	uint32_t head = u32(piece, GC_PIECE_HEAD), tail = u32(piece, GC_PIECE_TAIL);

	if (((bytes | start | head | tail) & 3) || (uint64_t)head + tail > bytes)
		return "its sizes do not fit together";
	uint32_t length = bytes - head - tail;
	if (!length)
		return NULL;
	/* Through a file, as the copy: an address that is not mapped is an error. */
	if (lseek(scratch_fd, 0, SEEK_SET))
		return strerror(errno);
	int err = put(scratch_fd, ptr(u64(piece, GC_PIECE_CPU) + start + head), length);
	if (err)
		return strerror(err);
	uint32_t *w = malloc(length);
	if (!w)
		return strerror(errno);
	const char *why = "its copy could not be read back";
	if (pread(scratch_fd, w, length, 0) == (ssize_t)length)
		why = follow_words(w, length / 4, c, type, keeping);
	free(w);
	return why;
}

static void follow_commit(const uint8_t *iface, int keeping)
{
	const uint8_t *sub = iface + GC_IFACE_BODY;
	int total = 0;

	tried_count = 0;
	for (; sub; sub = ptr(u64(sub, GC_SUB_NEXT))) {
		struct context *c = context_of(u64(sub, GC_SUB_CONTEXT));
		const uint8_t *piece = sub + GC_SUB_PIECE;
		for (; piece; piece = ptr(u64(piece, GC_PIECE_NEXT))) {
			const char *why = total++ == MAX_CHAIN ? "the list of pieces is too long"
				: follow_piece(piece, c, u32(iface, GC_IFACE_HARDWARE), keeping);
			if (!why)
				continue;
			/* What the rest sets is not known: nothing is, until it is set again. */
			failed("programs, a piece not followed to its end", why);
			memset(c->set, 0, sizeof(c->set));
			if (total > MAX_CHAIN)
				return;
		}
	}
}

static int is_memory(uint32_t command)
{
	return command >= GC_COMMAND_ALLOCATE && command <= GC_COMMAND_UNLOCK;
}

/* A call about a buffer, before the driver has it. A caller may pass blocks
 * shorter than GC_IFACE_SIZE: each call needs those that hold what is read of
 * it here and in remember(), and nothing past them is read. */
static void observe_memory(const uint8_t *iface, const uint64_t *arg, struct call *c)
{
	uint32_t command = u32(iface, GC_IFACE_COMMAND);
	/* Where the last field read ends; out 0: the reply is not read. */
	size_t in = GC_IFACE_BODY, out = 0;

	switch (command) {
	case GC_COMMAND_ALLOCATE:
		out = GC_ALLOCATE_NODE + sizeof(uint32_t);
		break;
	case GC_COMMAND_WRAP:
		out = GC_WRAP_BYTES + sizeof(uint64_t);
		break;
	case GC_COMMAND_RELEASE:
		in = GC_RELEASE_NODE + sizeof(uint32_t);
		break;
	case GC_COMMAND_LOCK:
		in = GC_LOCK_OP + sizeof(uint32_t);
		out = GC_LOCK_MEMORY + sizeof(uint64_t);
		break;
	case GC_COMMAND_UNLOCK:
		in = GC_UNLOCK_OP + sizeof(uint32_t);
		break;
	}
	if (arg[GC_ARG_IN_SIZE] < in || (out && (arg[GC_ARG_OUT_SIZE] < out || !arg[GC_ARG_OUT]))) {
		code_off("a call with a short interface block, none is saved from here on");
	} else if (command == GC_COMMAND_RELEASE || command == GC_COMMAND_UNLOCK) {
		forget(command, iface);
	} else {
		c->command = command;
		c->out = ptr(arg[GC_ARG_OUT]);
		if (command == GC_COMMAND_LOCK) { /* the others return their node */
			c->type = u32(iface, GC_IFACE_HARDWARE);
			c->node = u32(iface, GC_LOCK_NODE);
			c->op = u32(iface, GC_LOCK_OP);
		}
	}
}

static void observe(int fd, const void *argument, struct call *call)
{
	uint64_t arg[GC_ARG_WORDS];

	if (!is_galcore(fd))
		return;
	memcpy(arg, argument, sizeof(arg));
	const uint8_t *iface = ptr(arg[GC_ARG_IN]);
	if (!iface || arg[GC_ARG_IN_SIZE] < GC_IFACE_BODY)
		return;
	uint32_t command = u32(iface, GC_IFACE_COMMAND);
	int commit = command == GC_COMMAND_COMMIT && arg[GC_ARG_IN_SIZE] >= GC_IFACE_BODY + GC_SUB_SIZE;
	if (!commit && !is_memory(command))
		return;
	pthread_mutex_lock(&lock);
	/* With programs the capture starts at the first buffer, not at the first commit. */
	if (dir && (commit || code) && index_fd < 0 && !start(fd, iface)) {
		dir = NULL;
		code = 0;
	}
	if (dir && commit) {
		int keeping = seen >= skip && seen - skip < keep;
		if (keeping)
			copy_commit(iface, arg[GC_ARG_IN_SIZE]);
		if (code && keep && (keeping || seen < skip))
			follow_commit(iface, keeping);
		seen++;
	} else if (code && !commit) {
		observe_memory(iface, arg, call);
	}
	pthread_mutex_unlock(&lock);
}

__attribute__((visibility("default"))) int ioctl(int fd, unsigned long request, ...)
{
	va_list ap;

	va_start(ap, request);
	void *argument = va_arg(ap, void *);
	va_end(ap);
	struct call call = {0};
	int saved = errno;
	pthread_once(&once, setup);
	if (!real_ioctl) {
		errno = ENOSYS;
		return -1;
	}
	if (request == GC_REQUEST && argument && getpid() == owner)
		observe(fd, argument, &call);
	errno = saved;
	int result = real_ioctl(fd, request, argument);
	if (call.command && !result && !u32(call.out, GC_IFACE_STATUS)) {
		saved = errno;
		pthread_mutex_lock(&lock);
		if (code)
			remember(&call);
		pthread_mutex_unlock(&lock);
		errno = saved;
	}
	return result;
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
	if (code)
		say("%" PRIu64 " programs saved", programs);
	pthread_mutex_unlock(&lock);
}
