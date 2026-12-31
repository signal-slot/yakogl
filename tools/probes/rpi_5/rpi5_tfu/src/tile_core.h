/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/*
 * rpi5_tfu's cases A1 to A7 and B1: does the TFU write a tiled level 0 from a
 * raster image? The job words, the expected bytes, the comparison and the
 * verdict lines. The board is behind `struct tile_ops`: src/main.c gives the
 * Pi 5's, test/tile_core_test.c a model's. Nothing here touches a register.
 */
#ifndef TILE_CORE_H
#define TILE_CORE_H

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#include "v3d_tfu71.h"

#define TILE_CPP       4u
/* 800x600 texels, and a page for a source off its alignment */
#define TILE_SRC_BYTES (800u * 600u * TILE_CPP + 4096u)
/* bytes watched before and after the image */
#define TILE_GUARD     (64u * 1024u)
/* 800x600 with its mip chain, between two guards */
#define TILE_DST_BYTES (3u * 1024u * 1024u + 2u * TILE_GUARD)

#define TILE_A_CASES 7u
#define TILE_CASES   (TILE_A_CASES + 1u) /* the last is B1 */
#define TILE_RUNS    2u /* A: R32F, RGBA8; B1: 64x64, 800x600 */

enum tile_end {
	TILE_END_DONE,
	TILE_END_TIMEOUT,
	TILE_END_FAULT, /* a hub MMU fault */
	TILE_END_DEAD,  /* not started: the GPU did not come back from a reset */
};

/* How one job ended, with the registers as they were then. */
struct tile_done {
	enum tile_end end;
	uint32_t ns; /* from the ICFG write to the end */
	uint32_t int_sts, cs_before, cs, su, vio_addr, vio_id;
	int reset; /* after a timeout or a fault: v3d_reset's answer */
};

struct tile_ops {
	/* the CPU's cache: written back and dropped / dropped; 0 or an error */
	int (*clean)(void *p, size_t bytes);
	int (*inval)(void *p, size_t bytes);
	uint32_t (*now_ns)(void); /* wraps; only differences are used */
	/* One job to its end. After a timeout or a fault the GPU is made ready
	 * for the next one. */
	void (*run)(const struct v3d_tfu71_job *j, struct tile_done *d);
};

struct tile_mem {
	/* cached, page-aligned; TILE_SRC_BYTES, then TILE_DST_BYTES each */
	uint32_t *src, *dst, *want, *mask;
	/* the same memory non-cacheable, as the driver maps its images: the
	 * CPU tiler is timed on these */
	uint32_t *nc_src, *nc_dst, *nc_want;
	uint32_t va_src, va_dst; /* the GPU's addresses */
};

struct tile_report {
	bool pass[TILE_CASES][TILE_RUNS];
};

/* Every case, one verdict line each ("v3d_tfu: A1 ..."), none skipped. */
void tile_run_all(const struct tile_ops *ops, const struct tile_mem *m, struct tile_report *rep);

/* The same lines when no job can run. */
void tile_not_run(const char *why);

/* What the A cases say about the data type of a level 0 copy, and which
 * cases stay on the CPU; true when every case passed. */
bool tile_summary(const struct tile_report *rep, char *out, size_t bytes);

/* The source texel at (x, y), below 1024 each: (x, y) can be read back from
 * it, and all of R32F's special values occur (tile_core.c). */
uint32_t tile_pattern(uint32_t x, uint32_t y);

#endif
