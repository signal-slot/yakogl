/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/*
 * gm_frame_series.h: the glmark2 image's per-frame series
 * (CONFIG_GLMARK2_FRAME_SERIES): a fixed-size store of one scene's frame
 * costs, and the console lines it is printed as after the scene. Pure C, no
 * Zephyr. host/frame_series_test.c checks the store and the lines on the host.
 *
 * Entry k is the scene's frame k (0: the first) and covers the time from that
 * frame's start to the next frame's start:
 *   interval  that frame-to-frame time
 *   wait      the CPU's waits for GPU kicks that were counted in it
 *   busy      the GPU busy time counted in it (a kick's time is counted when
 *             it retires, so it can be the previous frame's)
 * all in microseconds, saturating at 2^32 - 1. The scene's last frame has no
 * next start, so a scene of N frames has N - 1 entries. The store keeps the
 * first GM_FRAME_SERIES_FRAMES entries and counts the later ones as left out.
 *
 * The lines, with NAME the scene's name in its other lines ("arm=off " or
 * "arm=on " first in an A/B image):
 *   glmark2-series: NAME: intervals T stored S left out L (us: interval/wait/busy)
 *   glmark2-series: NAME: @F: i/w/b i/w/b ...
 * F is the index of the line's first entry; a line holds up to
 * GM_FRAME_SERIES_PER_LINE consecutive entries, and S = T - L. NAME may hold
 * colons and spaces: a reader takes the fields from the right of the line's
 * last ": ".
 */
#ifndef GM_FRAME_SERIES_H
#define GM_FRAME_SERIES_H

#include <inttypes.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>

#ifdef __cplusplus
extern "C" {
#endif

/* over 30 s of frames at 60 Hz (a scene runs 10 s); 24 KiB */
#define GM_FRAME_SERIES_FRAMES 2048u
#define GM_FRAME_SERIES_PER_LINE 8u
/* a line's buffer: the values need under 300, the rest is for the name */
#define GM_FRAME_SERIES_LINE 640u

struct gm_frame_us {
	uint32_t interval, wait, busy;
};

struct gm_frame_series {
	uint32_t stored;   /* entries in f[] */
	uint32_t left_out; /* entries after the store was full */
	struct gm_frame_us f[GM_FRAME_SERIES_FRAMES];
};

static inline void gm_frame_series_reset(struct gm_frame_series *s)
{
	s->stored = 0u;
	s->left_out = 0u;
}

static inline uint32_t gm_frame_series_sat(uint64_t v)
{
	return v > UINT32_MAX ? UINT32_MAX : (uint32_t)v;
}

/* The next frame's entry. */
static inline void gm_frame_series_add(struct gm_frame_series *s, uint64_t interval_us,
				       uint64_t wait_us, uint64_t busy_us)
{
	if (s->stored >= GM_FRAME_SERIES_FRAMES) {
		if (s->left_out != UINT32_MAX) {
			s->left_out++;
		}
		return;
	}
	struct gm_frame_us *f = &s->f[s->stored++];

	f->interval = gm_frame_series_sat(interval_us);
	f->wait = gm_frame_series_sat(wait_us);
	f->busy = gm_frame_series_sat(busy_us);
}

/* The series' first line, without a newline. -1 when `len` is too small. */
static inline int gm_frame_series_head(char *buf, size_t len, const char *name,
				       const struct gm_frame_series *s)
{
	const int n = snprintf(buf, len,
			       "glmark2-series: %s: intervals %" PRIu64 " stored %" PRIu32
			       " left out %" PRIu32 " (us: interval/wait/busy)",
			       name, (uint64_t)s->stored + s->left_out, s->stored, s->left_out);

	return n < 0 || (size_t)n >= len ? -1 : 0;
}

/* The line of the entries from `first`, without a newline. Returns how many
 * entries it holds: up to GM_FRAME_SERIES_PER_LINE, fewer at the end of the
 * store or of `buf` (an entry is never cut). 0: no entry at `first`, or not
 * one fits. */
static inline uint32_t gm_frame_series_line(char *buf, size_t len, const char *name,
					    const struct gm_frame_series *s, uint32_t first)
{
	uint32_t k = 0u;

	if (first >= s->stored) {
		return 0u;
	}
	int n = snprintf(buf, len, "glmark2-series: %s: @%" PRIu32 ":", name, first);

	if (n < 0 || (size_t)n >= len) {
		return 0u;
	}
	size_t at = (size_t)n;

	while (k < GM_FRAME_SERIES_PER_LINE && first + k < s->stored) {
		const struct gm_frame_us *f = &s->f[first + k];

		n = snprintf(buf + at, len - at, " %" PRIu32 "/%" PRIu32 "/%" PRIu32, f->interval,
			     f->wait, f->busy);
		if (n < 0 || (size_t)n >= len - at) {
			buf[at] = '\0';
			break;
		}
		at += (size_t)n;
		k++;
	}
	return k;
}

#ifdef __cplusplus
}
#endif

#endif /* GM_FRAME_SERIES_H */
