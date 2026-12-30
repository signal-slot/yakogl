/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/*
 * The LCDIFv3 flip experiment, without Zephyr: every register access and the
 * clock go through struct flip_io, so test/flip_trial_test.c runs the same
 * code on a model of the controller. ../README.md says what is measured.
 */
#ifndef FLIP_TRIAL_H
#define FLIP_TRIAL_H

#include <stdbool.h>
#include <stdint.h>

/* IMX8MPRM Rev. 3, 13.3.3.1.14 and .16; hal_nxp PERI_LCDIF.h */
#define FLIP_REG_ADDR_LOW 0x20cu /* CTRLDESCL_LOW0_4 */
#define FLIP_REG_CTRL5    0x214u /* CTRLDESCL0_5 */
#define FLIP_SHADOW_LOAD  0x40000000u

struct flip_io {
	uint32_t (*rd)(void *ctx, uint32_t off);
	void (*wr)(void *ctx, uint32_t off, uint32_t v);
	uint64_t (*now_ns)(void *ctx);
	/* nothing may run between lock and unlock but the few accesses there */
	void (*lock)(void *ctx);
	void (*unlock)(void *ctx);
	void *ctx;
};

/* What a read of the address register means, measured before any trial. */
enum flip_readback {
	FLIP_READS_ACTIVE,  /* the address being scanned: the trials can judge */
	FLIP_READS_WRITTEN, /* the last write: the registers cannot judge */
	FLIP_READS_UNCLEAR, /* neither, or not the same every time */
};

enum flip_verdict {
	FLIP_REPLACES = 1,
	FLIP_KEEPS_FIRST = 2,
	FLIP_MIXED = 3,
	FLIP_UNKNOWN = 4,
};

enum flip_outcome {
	FLIP_O_REPLACED, /* the frame after the writes scans the second address */
	FLIP_O_KEPT,     /* it scans the first one */
	FLIP_O_OTHER,    /* it scans neither, or a later frame lost the second */
	FLIP_O_RACED,    /* the VSYNC fell between the two writes' steps */
	FLIP_O_SKIPPED,  /* the first address was taken before the second write */
	FLIP_O_COUNT,
};

#define FLIP_TENTHS 10u

struct flip_result {
	uint32_t period_ns;
	enum flip_readback readback;
	uint32_t n[FLIP_O_COUNT];
	/* the same by where in the frame the second address was written */
	uint32_t at[FLIP_TENTHS][FLIP_O_COUNT];
	uint32_t queued;     /* of the kept: the second address came a frame later */
	uint32_t late;       /* SHADOW_LOAD_EN outlived the frame boundary */
	uint32_t raced_lost; /* of the raced: the second address never came */
	enum flip_verdict verdict;
};

/* Positions of one trial: the first write at first_pos / 8 of the frame, the
 * second at once, halfway to the boundary, or 1000, 200, 60, 20 or 5 us
 * before it. */
#define FLIP_FIRST_POSITIONS  8u
#define FLIP_SECOND_POSITIONS 7u

/* All return 0, or -1 when SHADOW_LOAD_EN did not clear in 200 ms (no frames). */

/* Show `phys` alone and return the time its load was seen (the boundary). */
int flip_single(const struct flip_io *io, uint32_t phys, uint64_t *boundary_ns);
int flip_period(const struct flip_io *io, uint32_t phys, uint32_t *period_ns);
int flip_readback(const struct flip_io *io, uint32_t base, uint32_t first,
		  enum flip_readback *out);
/* From `base`: `first` made pending, `second` written before the boundary.
 * *tenth is where in the frame the second write fell. */
int flip_pair(const struct flip_io *io, struct flip_result *r, uint32_t base, uint32_t first,
	      uint32_t second, unsigned int first_pos, unsigned int second_pos,
	      enum flip_outcome *out, unsigned int *tenth);
/* Period, readback, then `repeats` rounds of every position; fills *r. No
 * round is run, and the verdict is FLIP_UNKNOWN, unless the address register
 * reads the scanned address. */
int flip_run(const struct flip_io *io, uint32_t base, uint32_t first, uint32_t second,
	     unsigned int repeats, struct flip_result *r);
const char *flip_verdict_text(enum flip_verdict v);
const char *flip_readback_text(enum flip_readback r);

#endif
