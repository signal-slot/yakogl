/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2027 Signal Slot, Inc. */
/*
 * The fake device: preloaded after the capture library, so it gets each call
 * as the driver would. It appends the block and every whole buffer it is
 * given to $FAKE_LOG, then fills the buffers' reserved ends as the driver
 * does. $FAKE_BUILD is the build number it answers a version query with.
 */
#define _GNU_SOURCE
#include <dlfcn.h>
#include <fcntl.h>
#include <stdarg.h>
#include <stdlib.h>
#include <string.h>
#include <sys/ioctl.h>
#include <unistd.h>

#include "fake.h"

static void log_bytes(const void *p, size_t n)
{
	int fd = open(getenv("FAKE_LOG"), O_WRONLY | O_CREAT | O_APPEND, 0644);

	if (fd < 0 || write(fd, p, n) != (ssize_t)n)
		abort();
	close(fd);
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
	if (b->command == VERSION) {
		uint32_t v[4] = {6, 4, 11, (uint32_t)atoi(getenv("FAKE_BUILD"))};
		memcpy(b->u.version, v, sizeof(v));
		b->status = 0;
		return 0;
	}
	log_bytes(arg, sizeof(*arg));
	log_bytes(b, sizeof(*b));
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
