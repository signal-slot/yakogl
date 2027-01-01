/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2027 Signal Slot, Inc. */
/*
 * The self-test's client. `commits <device> <other file>` makes four commits:
 *
 *   0  one piece
 *   1  a list of two pieces, the second one at an offset into its buffer
 *   2  a list of two sub-commits
 *   3  one piece at an address that is not mapped
 *
 * and fails if a call's result or the memory after it is not what the fake
 * device alone would leave.
 */
#include <errno.h>
#include <fcntl.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/ioctl.h>
#include <unistd.h>

#include "fake.h"

#define CHECK(x) do { if (!(x)) { fprintf(stderr, "commits.c:%d: %s\n", __LINE__, #x); exit(1); } } while (0)
#define ADDR(p) ((uint64_t)(uintptr_t)(p))
#define HEAD 2 /* words */
#define TAIL 4
#define OLD 0x5a5a5a5au /* what the reserved ends hold before the driver */

static uint32_t buffer[2][32];

/* Two state writes in one load, one with a pad, a stall, a nop and its pad. */
static const uint32_t first[] = {0x08020e02, 0x00000705, 0x00000c23, 0xdeadbeef, 0x48000000, 0x00000705,
				 0x18000000, 0xffffffff};
/* A draw; then a fixed-point write to a state no table names. */
static const uint32_t second[] = {0x60040001, 0x00000006, 0x00000000, 0x00000000, 0x0c01fffe, 0x3f800000};

static struct piece fill(int n, const uint32_t *words, uint32_t bytes, uint32_t start)
{
	uint32_t *at = buffer[n] + start / 4;
	struct piece p = {.gpu = 0x10000000u * (unsigned)(n + 1), .cpu = ADDR(buffer[n]), .start = start,
			  .bytes = (HEAD + TAIL) * 4 + bytes, .head = HEAD * 4, .tail = TAIL * 4};

	for (int i = 0; i < 32; i++)
		buffer[n][i] = OLD;
	memcpy(at + HEAD, words, bytes);
	return p;
}

static void check_after(int n, const uint32_t *words, uint32_t bytes, uint32_t start)
{
	uint32_t want[32];

	for (int i = 0; i < 32; i++)
		want[i] = OLD;
	uint32_t *at = want + start / 4;
	memset(at, 0xee, HEAD * 4);
	memcpy(at + HEAD, words, bytes);
	memset(at + HEAD + bytes / 4, 0xee, TAIL * 4);
	CHECK(!memcmp(want, buffer[n], sizeof(want)));
}

static void commit(int fd, struct block *b)
{
	struct block before = *b;
	struct arg arg = {ADDR(b), sizeof(*b), ADDR(b), sizeof(*b)}, arg_before = arg;

	errno = 77;
	CHECK(ioctl(fd, REQUEST, &arg) == 0);
	CHECK(errno == 77);
	CHECK(!memcmp(&before, b, sizeof(before)));
	CHECK(!memcmp(&arg_before, &arg, sizeof(arg)));
}

int main(int argc, char **argv)
{
	CHECK(argc == 3);
	int fd = open(argv[1], O_RDWR), other = open(argv[2], O_RDWR);
	CHECK(fd >= 0 && other >= 0);
	char text[16];
	snprintf(text, sizeof(text), "%d", fd);
	setenv("FAKE_FD", text, 1);

	/* Static: the same addresses in every run (selftest.py compares them). */
	static struct block b;
	static struct piece more;
	static struct sub sub;
	b.command = COMMIT;
	b.u.sub.piece = fill(0, first, sizeof(first), 0);
	commit(fd, &b);
	check_after(0, first, sizeof(first), 0);

	more = fill(1, second, sizeof(second), 16);
	b.u.sub.piece = fill(0, first, sizeof(first), 0);
	b.u.sub.piece.next = ADDR(&more);
	commit(fd, &b);
	check_after(0, first, sizeof(first), 0);
	check_after(1, second, sizeof(second), 16);

	sub.core = 1;
	sub.piece = fill(1, second, sizeof(second), 16);
	b.u.sub.piece = fill(0, first, sizeof(first), 0);
	b.u.sub.next = ADDR(&sub);
	commit(fd, &b);
	check_after(0, first, sizeof(first), 0);
	check_after(1, second, sizeof(second), 16);

	b.u.sub.next = 0;
	b.u.sub.piece.cpu = 16;
	commit(fd, &b);

	/* Calls that are not the driver's keep their result and errno. */
	struct arg arg = {ADDR(&b), sizeof(b), ADDR(&b), sizeof(b)};
	CHECK(ioctl(other, REQUEST, &arg) == -1 && errno == ENOTTY);
	int ends[2], waiting = 0;
	CHECK(!pipe(ends) && write(ends[1], "abc", 3) == 3);
	CHECK(ioctl(ends[0], FIONREAD, &waiting) == 0 && waiting == 3);
	return 0;
}
