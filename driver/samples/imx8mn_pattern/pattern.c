/* SPDX-License-Identifier: Apache-2.0
 * SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
 */

/* The test picture, from top to bottom (all in 800x800, no channel is 0):
 *   y 0..399   eight colour bars of 90 px (white, yellow, cyan, green,
 *              magenta, red, blue, grey), 40 px margins left and right
 *   y 400..479 horizontal grey ramp, dark at the left (a mirror flips it)
 *   y 480..799 40 px grid of 1 px lines, one thick red line at x = 120 and
 *              one thick blue line at y = 640 (they mark left and top)
 *   1 px white border; 24x24 corner markers inside it: top left red, top
 *   right green, bottom left blue, bottom right yellow. */
#include "pattern.h"

#define RGB(r, g, b) (((uint32_t)(r) << 16) | ((uint32_t)(g) << 8) | (uint32_t)(b))
#define LO 16u
#define HI 255u

static uint32_t pixel(unsigned x, unsigned y)
{
	static const uint32_t bars[8] = {
		RGB(HI, HI, HI), RGB(HI, HI, LO), RGB(LO, HI, HI), RGB(LO, HI, LO),
		RGB(HI, LO, HI), RGB(HI, LO, LO), RGB(LO, LO, HI), RGB(128, 128, 128),
	};
	const unsigned n = IMX8MN_PATTERN_SIZE;

	if (x == 0 || y == 0 || x == n - 1 || y == n - 1)
		return RGB(HI, HI, HI);
	if (x >= 2 && x < 26 && y >= 2 && y < 26)
		return RGB(HI, LO, LO);
	if (x >= n - 26 && x < n - 2 && y >= 2 && y < 26)
		return RGB(LO, HI, LO);
	if (x >= 2 && x < 26 && y >= n - 26 && y < n - 2)
		return RGB(LO, LO, HI);
	if (x >= n - 26 && x < n - 2 && y >= n - 26 && y < n - 2)
		return RGB(HI, HI, LO);
	if (y < 400) {
		if (x < 40 || x >= 760)
			return RGB(32, 32, 32);
		return bars[(x - 40) / 90];
	}
	if (y < 480) {
		uint32_t v = LO + (x * 223u) / (n - 1);
		return RGB(v, v, v);
	}
	if (x >= 120 && x < 124)
		return RGB(HI, LO, LO);
	if (y >= 640 && y < 644)
		return RGB(LO, LO, HI);
	if (x % 40 == 0 || y % 40 == 0)
		return RGB(96, 96, 96);
	return RGB(32, 32, 32);
}

void imx8mn_pattern_800(uint32_t *xrgb, unsigned stride_px)
{
	for (unsigned y = 0; y < IMX8MN_PATTERN_SIZE; y++)
		for (unsigned x = 0; x < IMX8MN_PATTERN_SIZE; x++)
			xrgb[(unsigned long)y * stride_px + x] = pixel(x, y);
}
