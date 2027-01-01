/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/*
 * rpi5_tiled_target's cases: what each job clears, draws, loads and stores,
 * the pixels to expect, the comparison and the verdict lines. The board is
 * behind `struct tiled_ops`: src/main.c gives the Pi 5's, and
 * test/tiled_core_test.c a model's. Nothing here touches a register.
 */
#ifndef TILED_CORE_H
#define TILED_CORE_H

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#include "v3d_tex.h"

#define TILED_CPP   4u
/* bytes watched before and after the image */
#define TILED_GUARD (64u * 1024u)
/* 1600x1200 RGBA8 between two guards, in whole pages */
#define TILED_BUF_BYTES (1600u * 1200u * TILED_CPP + 2u * TILED_GUARD)

#define TILED_CASES     9u
#define TILED_MAX_RECTS 4u

/* V3D_MEMORY_FORMAT_*: raster, then enum v3d_tex_tiling's values
 * (src/main.c checks the two against each other) */
#define TILED_RASTER 0u

struct tiled_rect {
	uint32_t x0, y0, x1, y1; /* x1 and y1 exclusive */
};

/* One job: an RGBA8 target cleared or loaded, rectangles of
 * tiled_pattern(x, y, tag) drawn, the target stored. */
struct tiled_job {
	uint32_t width, height; /* the frame */
	uint32_t offset;        /* the image's first byte in the buffer */
	uint32_t memory_format;
	uint32_t size_field;    /* "Height in UB or Stride" of the store and load */
	bool load;              /* load the target; else clear it to `clear` */
	uint32_t clear;
	uint32_t tag;           /* the pattern's alpha */
	uint32_t rects;
	struct tiled_rect rect[TILED_MAX_RECTS];
};

struct tiled_ops {
	/* the CPU's cache: written back and dropped / dropped; 0 or an error */
	int (*clean)(void *p, size_t bytes);
	int (*inval)(void *p, size_t bytes);
	/* One job to its end: NULL, or why it did not get there. After a
	 * timeout or a fault the GPU is made ready for the next job. */
	const char *(*run)(const struct tiled_job *j);
};

struct tiled_case {
	const char *name;
	uint32_t width, height;             /* the image */
	uint32_t frame_width, frame_height; /* the job's frame, at most the image */
	uint32_t memory_format;             /* what the case is for */
};

/* An image's place and form in the buffer. */
struct tiled_image {
	struct v3d_tex_layout l; /* not read for raster */
	uint32_t memory_format;
	uint32_t size_field;
	uint32_t bytes;
};

struct tiled_diff {
	uint32_t pixels, bad;        /* of the frame */
	uint32_t x, y, got, want;    /* the first wrong one, by row; valid when bad */
	uint32_t past, past_x, past_y; /* changed pixels of the image past the frame, and the largest x and y */
	uint32_t outside;            /* changed words of the buffer outside the image */
};

struct tiled_report {
	bool store[TILED_CASES], load[TILED_CASES];
};

extern const struct tiled_case tiled_cases[TILED_CASES];

/* The pattern pixel at (x, y), below 4096 each (shaders/pattern.frag). */
uint32_t tiled_pattern(uint32_t x, uint32_t y, uint32_t tag);

/* The image of a case by the repository's layout code. False when it has none. */
bool tiled_layout(const struct tiled_case *c, struct tiled_image *im);

/* The case's first job (load false) or second (load true). */
void tiled_make_job(const struct tiled_case *c, const struct tiled_image *im, bool load, struct tiled_job *j);

/* The pixel of the frame after the first job, or after both. */
uint32_t tiled_expected(const struct tiled_case *c, bool after_load, uint32_t x, uint32_t y);

/* Every word of `buf` (TILED_BUF_BYTES, the image at TILED_GUARD) after the
 * first job or after both. */
void tiled_compare(const struct tiled_case *c, const struct tiled_image *im, bool after_load,
		   const uint32_t *buf, struct tiled_diff *d);

/* Every case, two verdict lines each, none left out. */
void tiled_run_all(const struct tiled_ops *ops, uint32_t *buf, struct tiled_report *rep);

/* The same lines when no job can run. */
void tiled_not_run(const char *why);

/* The steps that failed by name; true when none did. */
bool tiled_summary(const struct tiled_report *rep, char *out, size_t bytes);

#endif
