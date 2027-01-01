/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2027 Signal Slot, Inc. */
/*
 * The self-test's own view of a commit, as structures: the compiler places
 * the fields, so it checks the numbers of ../galcore_layout.h too.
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

struct block {
	uint32_t command, type, device, core_index;
	int32_t status;
	uint32_t engine;
	int32_t flags[2];
	uint64_t os_context;
	union {
		uint32_t version[4];
		struct sub sub;
		uint8_t room[344];
	} u;
};

struct arg {
	uint64_t in, in_size, out, out_size;
};

enum { REQUEST = 30000, VERSION = 1, COMMIT = 18 };
_Static_assert(sizeof(struct block) == 384, "the interface block's size");
#endif
