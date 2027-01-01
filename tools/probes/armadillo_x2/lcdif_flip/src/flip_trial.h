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

#include "late_lead.h"

/* IMX8MPRM Rev. 3, 13.3.3.1.8, .14 and .16; hal_nxp PERI_LCDIF.h */
#define FLIP_REG_INT_STATUS 0x024u /* INT_STATUS_D0, write 1 to clear */
#define FLIP_REG_ADDR_LOW 0x20cu /* CTRLDESCL_LOW0_4 */
#define FLIP_REG_CTRL5    0x214u /* CTRLDESCL0_5 */
#define FLIP_SHADOW_LOAD  0x40000000u
#define FLIP_INT_VSYNC    0x1u

struct flip_io {
	uint32_t (*rd)(void *ctx, uint32_t off);
	void (*wr)(void *ctx, uint32_t off, uint32_t v);
	uint64_t (*now_ns)(void *ctx);
	/* nothing else may run between lock and unlock: a few accesses, or in
	 * flip_late the last 0.3 ms of a frame */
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

/* Where the controller's own VSYNC flag rises against the load: `smallest` to
 * `largest` ns after SHADOW_LOAD_EN is seen clear (negative: before it). Not
 * `seen`: the flag did not rise near every load. */
struct flip_phase {
	bool seen;
	int32_t smallest_ns, largest_ns;
};

int flip_phase(const struct flip_io *io, uint32_t phys, uint32_t period_ns,
	       struct flip_phase *p);

/* The late arms: the second address this long before the expected VSYNC. */
#define FLIP_LATE_ARMS 4u
extern const uint32_t flip_late_arm_us[FLIP_LATE_ARMS];

struct flip_late {
	uint32_t pairs;
	struct late_summary lead; /* ns before the VSYNC, of the timed pairs */
	uint32_t timed;   /* pairs whose second write was in before the VSYNC */
	uint32_t split;   /* of the timed: the load was asked again after it */
	uint32_t raced;   /* the VSYNC fell before the look after the write */
	uint32_t skipped; /* the first address was taken before the second write */
	uint32_t first_scanned; /* of the timed: the frame scanned the first
				 * address. Only with FLIP_READS_ACTIVE. */
};

/* `pairs` pairs, one in every frame: `first` pending from a quarter of the
 * frame on, `second` written lead_ns before the expected VSYNC. `first` is on
 * the screen for one frame for each timed pair that loaded late, and for at
 * most one frame for each raced or skipped pair. `leads` holds `pairs`
 * values. Leaves `second` on the screen. */
int flip_late(const struct flip_io *io, uint32_t period_ns, enum flip_readback readback,
	      uint32_t first, uint32_t second, uint32_t lead_ns, uint32_t pairs, uint32_t *leads,
	      struct flip_late *l);

const char *flip_verdict_text(enum flip_verdict v);
const char *flip_readback_text(enum flip_readback r);

#endif
