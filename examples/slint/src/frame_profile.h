/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/*
 * frame_profile.h - where a frame's time goes on the Orange Pi Zero 2W
 * (CONFIG_SLINT_FRAME_PROFILE, a measurement; frame_profile.c has the lines).
 */
#ifndef SLINT_FRAME_PROFILE_H
#define SLINT_FRAME_PROFILE_H

#include <stdint.h>

/* Once, after the first frame: the clocks, the caches and what a load costs.
 * `window` is a window's memory as the CPU has it (uncached). */
void frame_profile_start(const volatile void *window);

/* A frame's five times (k_cycle_get_32): before the drawing, after it, after
 * the swap, after the wait for the frame before and after that one's show. Prints at most once in ten seconds. */
void frame_profile_frame(uint32_t draw, uint32_t swap, uint32_t wait, uint32_t show, uint32_t end);

#endif
