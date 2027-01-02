/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2027 Signal Slot, Inc. */
/*
 * The fake device: preloaded after the capture library, so it gets each call
 * as the driver would. It appends the block and every whole buffer it is
 * given to $FAKE_LOG, then fills the buffers' reserved ends as the driver
 * does. Its buffers are at fixed CPU addresses and stay readable after they
 * are unlocked or freed, so that a library that still used one would be seen.
 * As galcore, it takes in_size bytes of a block and gives back out_size;
 * a buffer's GPU address is the `physical` its lock is called with.
 * $FAKE_BUILD is the build number it answers a version query with.
 */
#define _GNU_SOURCE
#include <dlfcn.h>
#include <fcntl.h>
#include <stdarg.h>
#include <stdlib.h>
#include <string.h>
#include <sys/ioctl.h>
#include <sys/mman.h>
#include <unistd.h>

#include "fake.h"

static void log_bytes(const void *p, size_t n)
{
	int fd = open(getenv("FAKE_LOG"), O_WRONLY | O_CREAT | O_APPEND, 0644);

	if (fd < 0 || write(fd, p, n) != (ssize_t)n)
		abort();
	close(fd);
}

/* The calls about a buffer; 1 when this was one. */
static int buffer_call(struct block *b)
{
	static uint32_t nodes;
	static uint64_t memory[64];

	switch (b->command) {
	case ALLOCATE:
		b->u.allocate.bytes = (b->u.allocate.bytes + 4095) & ~4095ull;
		b->u.allocate.node = ++nodes;
		memory[nodes] = (uint64_t)(uintptr_t)mmap((void *)(0x20000000ul + nodes * 0x100000ul),
			b->u.allocate.bytes, PROT_READ | PROT_WRITE,
			MAP_PRIVATE | MAP_ANONYMOUS | MAP_FIXED_NOREPLACE, -1, 0);
		break;
	case WRAP:
		b->u.wrap.node = ++nodes;
		b->u.wrap.bytes = b->u.wrap.size;
		memory[nodes] = b->u.wrap.logical;
		break;
	case LOCK:
		if (!b->u.lock.physical) {
			b->status = -3; /* the call itself succeeds */
			return 1;
		}
		if (b->u.lock.op & OP_LOCK) {
			b->u.lock.gpu = b->u.lock.physical;
			b->u.lock.cpu = 0;
		}
		if (b->u.lock.op & OP_MAP)
			b->u.lock.cpu = memory[b->u.lock.node];
		break;
	case RELEASE:
	case UNLOCK:
		break;
	default:
		return 0;
	}
	b->status = 0;
	return 1;
}

int ioctl(int fd, unsigned long request, ...)
{
	va_list ap;

	va_start(ap, request);
	struct arg *arg = va_arg(ap, void *);
	va_end(ap);
	if (request != REQUEST || fd != atoi(getenv("FAKE_FD"))) {
		int (*next)(int, unsigned long, ...) = (int (*)(int, unsigned long, ...))dlsym(RTLD_NEXT, "ioctl");
		return next(fd, request, arg);
	}
	struct block *b = (void *)(uintptr_t)arg->in;
	/* The caller's block may be shorter than the structure. */
	static struct block full;
	if (arg->in_size > sizeof(full) || arg->out_size > sizeof(full))
		abort();
	memset(&full, 0, sizeof(full));
	memcpy(&full, b, arg->in_size);
	if (full.command == VERSION) {
		uint32_t v[4] = {6, 4, 11, (uint32_t)atoi(getenv("FAKE_BUILD"))};
		memcpy(b->u.version, v, sizeof(v));
		b->status = 0;
		return 0;
	}
	log_bytes(arg, sizeof(*arg));
	log_bytes(b, arg->in_size);
	if (buffer_call(&full)) {
		memcpy((void *)(uintptr_t)arg->out, &full, arg->out_size);
		return 0;
	}
	for (struct sub *s = &b->u.sub; s; s = (void *)(uintptr_t)s->next)
		for (struct piece *p = &s->piece; p; p = (void *)(uintptr_t)p->next) {
			char *at = (char *)(uintptr_t)p->cpu + p->start;
			log_bytes(p, sizeof(*p));
			if (p->cpu < 4096)
				continue; /* the test's bad address */
			log_bytes(at, p->bytes);
			memset(at, 0xee, p->head);
			memset(at + p->bytes - p->tail, 0xee, p->tail);
		}
	return 0;
}
