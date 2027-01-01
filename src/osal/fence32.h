/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/*
 * fence32.h - the order of 32-bit fences across the wrap of their counter
 * (issue #29208; src/core/kick_order.rs is the rule for the GL core's ids).
 *
 * The PowerVR driver counts its kicks in 32 bits, the width of the
 * firmware's fence words; 0 is "no kick", so the kick after UINT32_MAX is 1
 * (next_seq, driver/rust/src/gpu/pvr/render.rs). Two fences are ordered by
 * distance, right for fences less than 2^31 kicks apart.
 *
 * The OSAL's own fences (gles_osal.h) are 64 bits wide and never wrap: the
 * number of the kick, 1 for the first. fence32_of and fence32_widen convert.
 *
 * Plain C with no OS in it, so the host checks it
 * (tools/osal/pending_frees_check.c).
 */
#ifndef FENCE32_H
#define FENCE32_H

#include <stdbool.h>
#include <stdint.h>

/* The fence of the kick after `last` (0: before the first). Never 0. */
static inline uint32_t fence32_next(uint32_t last)
{
	return last == UINT32_MAX ? 1u : last + 1u;
}

/* Is fence `a` fence `b`, or one before it? */
static inline bool fence32_at_or_before(uint32_t a, uint32_t b)
{
	return b - a < UINT32_C(1) << 31;
}

/* The driver's fence of kick number `n` (0 or less: none). */
static inline uint32_t fence32_of(int64_t n)
{
	return n <= 0 ? 0u : (uint32_t)((n - 1) % UINT32_MAX) + 1u;
}

/* The number of the kick with driver fence `f`, the one nearest to kick
 * number `near`. The value 0, which the wrap leaves out, is not counted. */
static inline int64_t fence32_widen(int64_t near, uint32_t f)
{
	const uint32_t n = fence32_of(near);

	if (fence32_at_or_before(f, n))
		return near - (int64_t)(uint32_t)(n - f) + (n < f);
	return near + (int64_t)(uint32_t)(f - n) - (f < n);
}

#endif
