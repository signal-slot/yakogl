/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/* The 800x800 reference picture (pattern.h). */
#include <stddef.h>

#include "pattern.h"

static uint32_t rgb(uint32_t r, uint32_t g, uint32_t b)
{
	return (r << 16) | (g << 8) | b;
}

uint32_t pattern_pixel(uint32_t x, uint32_t y)
{
	if (((x / 100u) + (y / 100u)) % 2u != 0u) {
		return rgb((x * 255u) / PATTERN_SIZE, (y * 255u) / PATTERN_SIZE, 200u);
	}
	return rgb(30u, (x + y) % 256u, 220u - y / 5u);
}

void pattern_draw(uint32_t *fb, uint32_t width, uint32_t height, uint32_t *ox, uint32_t *oy)
{
	uint32_t x0 = width > PATTERN_SIZE ? (width - PATTERN_SIZE) / 2u : 0u;
	uint32_t y0 = height > PATTERN_SIZE ? (height - PATTERN_SIZE) / 2u : 0u;

	for (uint32_t y = 0; y < height; y++) {
		uint32_t *line = fb + (size_t)y * width;

		for (uint32_t x = 0; x < width; x++) {
			uint32_t px = x - x0, py = y - y0;

			line[x] = (x >= x0 && y >= y0 && px < PATTERN_SIZE && py < PATTERN_SIZE)
					  ? pattern_pixel(px, py)
					  : PATTERN_BACKGROUND;
		}
	}
	if (ox != NULL) {
		*ox = x0;
	}
	if (oy != NULL) {
		*oy = y0;
	}
}
