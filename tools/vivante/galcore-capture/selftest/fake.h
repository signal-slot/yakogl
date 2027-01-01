/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2027 Signal Slot, Inc. */
/*
 * The self-test's own view of a commit and of the calls about a buffer, as
 * structures: the compiler places the fields, so it checks the numbers of ../galcore_layout.h too.
 */
#ifndef FAKE_H
#define FAKE_H
#include <stdint.h>

struct piece {
	uint32_t prio, channel, node;
	uint64_t gpu, cpu;
	uint32_t start, bytes, head, tail;
	uint64_t patches;
	uint32_t exit_index, entry_pipe, exit_pipe;
	uint64_t next;
};

struct sub {
	uint32_t core;
	uint64_t delta, context, events;
	struct piece piece;
	uint64_t next;
	int32_t local_memory;
};

struct allocate {
	uint64_t bytes;
	uint32_t alignment, type, flag, pool;
	int32_t sram[3];
	uint32_t node;
};

struct wrap {
	uint32_t flag, handle;
	uint64_t dmabuf, logical, physical, size;
	uint32_t type, node;
	uint64_t bytes;
};

struct lock {
	uint32_t node;
	int32_t cacheable;
	uint64_t gpu, cpu;
	uint32_t gid;
	uint64_t physical;
	uint32_t op;
};

struct unlock {
	uint64_t node;
	uint32_t type, pool;
	uint64_t bytes;
	int32_t later;
	uint32_t op;
	uint64_t mmu;
};

struct block {
	uint32_t command, type, device, core_index;
	int32_t status;
	uint32_t engine;
	int32_t flags[2];
	uint64_t os_context;
	union {
		uint32_t version[4];
		struct sub sub;
		struct allocate allocate;
		struct wrap wrap;
		struct lock lock;
		struct unlock unlock;
		uint32_t release;
		uint8_t room[344];
	} u;
};

struct arg {
	uint64_t in, in_size, out, out_size;
};

enum { REQUEST = 30000, VERSION = 1, COMMIT = 18 };
enum { ALLOCATE = 6, WRAP, RELEASE, LOCK, UNLOCK };
enum { OP_LOCK = 1, OP_MAP = 2, OP_UNLOCK = 4, OP_UNMAP = 8 };
_Static_assert(sizeof(struct block) == 384, "the interface block's size");
#endif
