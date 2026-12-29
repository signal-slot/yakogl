/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/*
 * The 800x800 reference picture and the background around it, as XRGB8888.
 * The picture is the one tools/cts/kvm-region-compare-selftest.sh builds
 * (ref_rows): 100-pixel squares, alternately (x*255/800, y*255/800, 200) and
 * (30, (x+y) mod 256, 220 - y/5); the background is its (40, 40, 40).
 */
#ifndef IMX8MN_DISPLAY800_PATTERN_H
#define IMX8MN_DISPLAY800_PATTERN_H

#include <stdint.h>

#define PATTERN_SIZE 800u

/* The background around the picture. */
#define PATTERN_BACKGROUND 0x00282828u

/* The picture's pixel at (x, y), 0 <= x, y < PATTERN_SIZE. */
uint32_t pattern_pixel(uint32_t x, uint32_t y);

/*
 * Fill a width x height XRGB8888 buffer (a line is width pixels): the
 * background, and the picture with its top left corner at the centre's
 * offset ((width - 800) / 2, (height - 800) / 2), cut at the edges when the
 * buffer is smaller. A 1920x1080 buffer puts it at (560, 140), the origin
 * kvm-region-compare.py takes by default; an 800x800 buffer is the picture.
 * The origin is returned in *ox, *oy (either may be NULL).
 */
void pattern_draw(uint32_t *fb, uint32_t width, uint32_t height, uint32_t *ox, uint32_t *oy);

#endif
