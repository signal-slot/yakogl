/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/* The frame around the 800x800 test picture (frame.h). */
#include <stddef.h>

#include "frame.h"
#include "pattern.h"

#define BACKGROUND 0x00282828u

void frame_draw(uint32_t *fb, uint32_t width, uint32_t height, uint32_t *ox, uint32_t *oy)
{
	/* imx8mn_pattern_800 writes all 800x800 pixels, and a sink's mode may be smaller. */
	static uint32_t picture[IMX8MN_PATTERN_SIZE * IMX8MN_PATTERN_SIZE];
	const uint32_t n = IMX8MN_PATTERN_SIZE;
	uint32_t x0 = width > n ? (width - n) / 2u : 0u;
	uint32_t y0 = height > n ? (height - n) / 2u : 0u;

	imx8mn_pattern_800(picture, n);
	for (uint32_t y = 0; y < height; y++) {
		uint32_t *line = fb + (size_t)y * width;

		for (uint32_t x = 0; x < width; x++) {
			uint32_t px = x - x0, py = y - y0;

			line[x] = (x >= x0 && y >= y0 && px < n && py < n)
					  ? picture[(size_t)py * n + px]
					  : BACKGROUND;
		}
	}
	*ox = x0;
	*oy = y0;
}
