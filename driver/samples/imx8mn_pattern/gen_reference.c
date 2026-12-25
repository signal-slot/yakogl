// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
/* Host generator: writes the 800x800 pattern as a binary P6 PPM (the format
 * tools/cts/kvm-region-compare.py reads) to argv[1], or stdout. */
#include <stdint.h>
#include <stdio.h>
#include "pattern.h"

int main(int argc, char **argv)
{
	static uint32_t pic[IMX8MN_PATTERN_SIZE * IMX8MN_PATTERN_SIZE];
	FILE *f = argc > 1 ? fopen(argv[1], "wb") : stdout;

	if (!f)
		return 1;
	imx8mn_pattern_800(pic, IMX8MN_PATTERN_SIZE);
	fprintf(f, "P6\n%d %d\n255\n", IMX8MN_PATTERN_SIZE, IMX8MN_PATTERN_SIZE);
	for (unsigned i = 0; i < IMX8MN_PATTERN_SIZE * IMX8MN_PATTERN_SIZE; i++) {
		unsigned char c[3] = {pic[i] >> 16, pic[i] >> 8, pic[i]};

		if (fwrite(c, 1, 3, f) != 3)
			return 1;
	}
	return fclose(f) ? 1 : 0;
}
