// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#include "pattern.h"

static uint32_t px(unsigned r, unsigned g, unsigned b)
{
	return (r << 16) | (g << 8) | b;
}

static uint32_t colour(unsigned x, unsigned y)
{
	static const uint8_t bars[8][3] = {
		{255, 255, 255}, {255, 255, 0}, {0, 255, 255}, {0, 255, 0},
		{255, 0, 255}, {255, 0, 0}, {0, 0, 255}, {0, 0, 0},
	};
	const unsigned n = IMX8MN_PATTERN_SIZE;

	if (x == 0 || y == 0 || x == n - 1 || y == n - 1)
		return px(255, 255, 255);
	if (x >= 4 && x < 44 && y >= 4 && y < 44) {
		if (x >= 20 && x < 28 && y >= 20 && y < 28)
			return px(255, 255, 255);
		return px(255, 0, 0);
	}
	if (x >= n - 44 && x < n - 4 && y >= 4 && y < 44)
		return px(0, 255, 0);
	if (x >= 4 && x < 44 && y >= n - 44 && y < n - 4)
		return px(0, 0, 255);
	if (x >= n - 44 && x < n - 4 && y >= n - 44 && y < n - 4)
		return px(255, 255, 0);
	if (x % 100 == 0 || y % 100 == 0)
		return px(128, 128, 128);
	if (y >= 60 && y < 300) {
		const uint8_t *c = bars[x / 100];

		return px(c[0], c[1], c[2]);
	}
	if (y >= 300 && y < 790)
		return px(x * 255 / (n - 1), y * 255 / (n - 1), 128);
	return px(32, 32, 32);
}

void imx8mn_pattern_800(uint32_t *xrgb, unsigned stride_px)
{
	for (unsigned y = 0; y < IMX8MN_PATTERN_SIZE; y++)
		for (unsigned x = 0; x < IMX8MN_PATTERN_SIZE; x++)
			xrgb[(unsigned long)y * stride_px + x] = colour(x, y);
}
