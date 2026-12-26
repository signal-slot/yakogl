/* SPDX-License-Identifier: Apache-2.0
 * SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
 */

/* Host generator: writes the picture as a binary PPM (P6) to the file named
 * by argv[1] (stdout if absent), the format tools/cts/kvm-region-compare.py
 * reads. Built by selftest.sh with the host cc. */
#include <stdio.h>
#include "pattern.h"

int main(int argc, char **argv)
{
	static uint32_t px[IMX8MN_PATTERN_SIZE * IMX8MN_PATTERN_SIZE];
	static unsigned char row[IMX8MN_PATTERN_SIZE * 3];
	FILE *f = argc > 1 ? fopen(argv[1], "wb") : stdout;

	if (!f) {
		perror(argv[1]);
		return 1;
	}
	imx8mn_pattern_800(px, IMX8MN_PATTERN_SIZE);
	fprintf(f, "P6\n# SPDX-License-Identifier: Apache-2.0\n# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.\n"
		   "# imx8mn_pattern_800, written by gen_reference.c\n%d %d\n255\n",
		IMX8MN_PATTERN_SIZE, IMX8MN_PATTERN_SIZE);
	for (int y = 0; y < IMX8MN_PATTERN_SIZE; y++) {
		for (int x = 0; x < IMX8MN_PATTERN_SIZE; x++) {
			uint32_t p = px[y * IMX8MN_PATTERN_SIZE + x];
			row[x * 3] = p >> 16;
			row[x * 3 + 1] = p >> 8;
			row[x * 3 + 2] = p;
		}
		if (fwrite(row, 1, sizeof row, f) != sizeof row)
			return 1;
	}
	return fclose(f) ? 1 : 0;
}
