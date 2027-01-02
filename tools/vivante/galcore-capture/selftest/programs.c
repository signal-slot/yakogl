/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2027 Signal Slot, Inc. */
/*
 * The self-test's client for GALCORE_CAPTURE_CODE. `programs <device>` makes
 * buffers and commits that draw with programs in them. Each commit's comment
 * says what the library has to do; selftest.py checks that it did.
 * `programs <device> <command> <in> <out>` instead makes the one call of that
 * command with blocks of those sizes, then a commit.
 */
#include <fcntl.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/ioctl.h>
#include <sys/mman.h>
#include <unistd.h>

#include "fake.h"

#define CHECK(x) do { if (!(x)) { fprintf(stderr, "programs.c:%d: %s\n", __LINE__, #x); exit(1); } } while (0)
#define ADDR(p) ((uint64_t)(uintptr_t)(p))
#define GPU 0x581b0000u
#define VS (GPU + 0x6400)
#define PS (GPU + 0x6800)
#define STATE(address, value) (0x08010000u | (address) >> 2), (value)
#define VERTEX(gpu, n) STATE(0x0086c, gpu), STATE(0x008bc, n)
#define PIXEL(gpu, n) STATE(0x01028, gpu), STATE(0x01090, n)
#define DRAW 0x60040001, 6, 0, 0
#define COMMIT_WORDS(context, ...) do { \
		static const uint32_t w[] = {__VA_ARGS__}; \
		commit(context, w, sizeof(w)); \
	} while (0)

/* Words at a CPU address that is also a 32-bit number: a program address that
 * is no buffer's must not be read, even where that would work. */
static uint32_t decoy[64];

static int fd;
static struct block b;
static struct arg arg;

/* The sizes of a call's two blocks, as NXP's driver passes them on the
 * i.MX 8M Nano. It made no wrap there: that one has the whole of its fields. */
static struct {
	uint32_t in, out;
} sizes[] = {
	[ALLOCATE] = {80, 80}, [WRAP] = {96, 96}, [RELEASE] = {44, 40},
	[LOCK] = {88, 88}, [UNLOCK] = {80, 40}, [COMMIT] = {sizeof(struct block), sizeof(struct block)},
};

/* The ends of two pages, each with an unmapped page after it: a block put
 * there faults whoever reads or writes past its size. */
static uint8_t *end_in, *end_out;

static uint8_t *guarded(uintptr_t at)
{
	size_t page = (size_t)sysconf(_SC_PAGESIZE);
	uint8_t *p = mmap((void *)at, 2 * page, PROT_READ | PROT_WRITE,
			  MAP_PRIVATE | MAP_ANONYMOUS | MAP_FIXED_NOREPLACE, -1, 0);

	CHECK(p != MAP_FAILED && !mprotect(p + page, page, PROT_NONE));
	return p + page;
}

static void call(uint32_t command, int32_t status)
{
	uint32_t in = sizes[command].in, out = sizes[command].out;

	b.command = command;
	b.type = 2;
	memcpy(end_in - in, &b, in);
	arg = (struct arg){ADDR(end_in - in), in, ADDR(end_out - out), out};
	/* A commit's one block is both: its sizes are the structure's. */
	if (command == COMMIT)
		arg.out = arg.in;
	CHECK(ioctl(fd, REQUEST, &arg) == 0);
	memcpy(&b, (void *)(uintptr_t)arg.out, out);
	CHECK(b.status == status);
}

static void commit(uint64_t context, const uint32_t *words, uint32_t bytes)
{
	static uint32_t buffer[64];

	memcpy(buffer + 2, words, bytes);
	memset(&b, 0, sizeof(b));
	b.u.sub.context = context;
	b.u.sub.piece = (struct piece){.gpu = 0x10000000, .cpu = ADDR(buffer), .bytes = bytes + 24, .head = 8, .tail = 16};
	call(COMMIT, 0);
}

static uint32_t allocate(void)
{
	memset(&b, 0, sizeof(b));
	b.u.allocate.bytes = 0x7001; /* comes back as 0x8000 */
	call(ALLOCATE, 0);
	CHECK(b.u.allocate.bytes == 0x8000);
	return b.u.allocate.node;
}

static uint32_t *lock(uint32_t node, uint64_t gpu, uint32_t op)
{
	memset(&b, 0, sizeof(b));
	b.u.lock.node = node;
	b.u.lock.physical = gpu;
	b.u.lock.op = op;
	call(LOCK, gpu ? 0 : -3);
	return (uint32_t *)(uintptr_t)b.u.lock.cpu;
}

static void unlock(uint32_t node, uint32_t op)
{
	memset(&b, 0, sizeof(b));
	b.u.unlock.node = node;
	b.u.unlock.op = op;
	call(UNLOCK, 0);
}

static void fill(uint32_t *at, uint32_t first, int words)
{
	for (int i = 0; i < words; i++)
		at[i] = first + (uint32_t)i;
}

/* One call with blocks of the given sizes; the commit after it makes the
 * library's report and index, whatever became of the call. */
static void one_call(uint32_t command, uint32_t in, uint32_t out)
{
	static uint32_t own[16];

	CHECK(command >= ALLOCATE && command <= UNLOCK);
	sizes[command].in = in;
	sizes[command].out = out;
	memset(&b, 0, sizeof(b));
	if (command == ALLOCATE) {
		b.u.allocate.bytes = 0x7001;
	} else if (command == WRAP) {
		b.u.wrap.logical = ADDR(own);
		b.u.wrap.size = sizeof(own);
	} else if (command == LOCK) {
		b.u.lock = (struct lock){.node = 1, .physical = GPU, .op = OP_LOCK};
	} else if (command == UNLOCK) {
		b.u.unlock.node = 1;
		b.u.unlock.op = OP_UNLOCK;
	} else {
		b.u.release = 1;
	}
	call(command, 0);
	COMMIT_WORDS(7, DRAW);
}

int main(int argc, char **argv)
{
	CHECK(argc == 2 || argc == 5);
	fd = open(argv[1], O_RDWR);
	CHECK(fd >= 0 && ADDR(decoy) < 1ull << 32);
	char text[16];
	snprintf(text, sizeof(text), "%d", fd);
	setenv("FAKE_FD", text, 1);
	fill(decoy, 0xbad00000, 64);
	end_in = guarded(0x30000000);
	end_out = guarded(0x31000000);
	if (argc == 5) {
		one_call((uint32_t)atoi(argv[2]), (uint32_t)atoi(argv[3]), (uint32_t)atoi(argv[4]));
		return 0;
	}

	uint32_t a = allocate();
	uint32_t *at = lock(a, GPU, OP_LOCK | OP_MAP);
	fill(at + 0x6400 / 4, 0x11110000, 12);
	fill(at + 0x6800 / 4, 0x22220000, 8);

	/* 0, skipped: only sets the programs. */
	COMMIT_WORDS(7, VERTEX(VS, 3), PIXEL(PS, 2));
	/* 1: both are saved, once. */
	COMMIT_WORDS(7, STATE(0x001ac, 0x5), DRAW, DRAW);
	/* 2: no buffer has the vertex program's address. */
	static uint32_t words[] = {VERTEX(0, 3), DRAW};
	words[1] = (uint32_t)ADDR(decoy);
	commit(7, words, sizeof(words));
	/* 3: the CPU mapping is gone. */
	unlock(a, OP_UNMAP);
	COMMIT_WORDS(7, VERTEX(VS, 3), DRAW);
	/* 4: mapped again: saved. */
	lock(a, GPU, OP_MAP);
	COMMIT_WORDS(7, DRAW);
	/* 5: the buffer is freed. The fake device keeps its memory readable. */
	memset(&b, 0, sizeof(b));
	b.u.release = a;
	call(RELEASE, 0);
	COMMIT_WORDS(7, DRAW);
	/* 6: another buffer has the address now, locked and mapped in two calls. */
	uint32_t c = allocate();
	lock(c, GPU, OP_LOCK);
	at = lock(c, GPU, OP_MAP);
	fill(at + 0x6400 / 4, 0x33330000, 12);
	fill(at + 0x6800 / 4, 0x44440000, 8);
	COMMIT_WORDS(7, DRAW);
	/* 7: the vertex program is longer than what is left of its buffer. */
	COMMIT_WORDS(7, VERTEX(GPU + 0x7ff0, 2), DRAW);
	/* 8: a context that has set no program. */
	COMMIT_WORDS(8, DRAW);
	/* 9: a buffer takes the address without a word about the last one's end,
	 * and has no CPU mapping. */
	uint32_t d = allocate();
	lock(d, GPU, OP_LOCK);
	COMMIT_WORDS(7, VERTEX(VS, 3), DRAW);
	/* 10: memory of the caller's own. */
	static uint32_t own[16];
	fill(own, 0x55550000, 16);
	memset(&b, 0, sizeof(b));
	b.u.wrap.logical = ADDR(own);
	b.u.wrap.size = sizeof(own);
	call(WRAP, 0);
	uint32_t e = b.u.wrap.node;
	lock(e, 0x60000000, OP_LOCK | OP_MAP);
	COMMIT_WORDS(7, VERTEX(0x60000000, 4), PIXEL(0x60000030, 1), DRAW);
	/* 11: what follows an unknown command may be no command: the programs are
	 * not known from there on. */
	COMMIT_WORDS(7, 0xf8000000, 0, DRAW);
	COMMIT_WORDS(7, DRAW);
	/* 13: the GPU address is gone, the mapping is not. */
	unlock(e, OP_UNLOCK);
	COMMIT_WORDS(7, VERTEX(0x60000000, 4), PIXEL(0x60000030, 1), DRAW);
	/* 14: a lock that failed gives nothing, whatever its block holds. */
	uint32_t f = allocate();
	memset(&b, 0, sizeof(b));
	b.u.lock = (struct lock){.node = f, .op = OP_LOCK | OP_MAP};
	b.u.lock.gpu = 0x60000000;
	b.u.lock.cpu = ADDR(own);
	call(LOCK, -3);
	COMMIT_WORDS(7, DRAW);
	return 0;
}
