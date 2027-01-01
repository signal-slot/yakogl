/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/*
 * The timing arithmetic of the late arms: no register and no clock, so
 * test/late_lead_test.c checks it with plain numbers. Times are in ns. "The
 * VSYNC" is the moment SHADOW_LOAD_EN is seen clear: the frame boundary as
 * software knows it.
 */
#ifndef LATE_LEAD_H
#define LATE_LEAD_H

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

/* When to write so that `lead` is left before the VSYNC after `vsync`. */
uint64_t late_write_at(uint64_t vsync, uint32_t period, uint32_t lead);

/* How far before its VSYNC a write at `written` fell, when the load was next
 * seen done at `seen`. *split: the load was asked again just after the VSYNC,
 * so `seen` is one frame after the VSYNC the write was meant for. */
uint32_t late_lead(uint64_t written, uint64_t seen, uint32_t period, bool *split);

struct late_summary {
	uint32_t smallest, middle, largest;
};

/* Sorts `leads`. The middle of an even count is the smaller of the two; no
 * lead at all gives zeros. */
struct late_summary late_summarise(uint32_t *leads, size_t n);

/* Pairs in `seconds` at one a frame, at most `max`. */
uint32_t late_pairs(uint32_t seconds, uint32_t period, uint32_t max);

#endif
