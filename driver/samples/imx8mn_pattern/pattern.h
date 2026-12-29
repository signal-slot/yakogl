/* SPDX-License-Identifier: Apache-2.0
 * SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
 */

/* The 800x800 test picture of the i.MX 8M Nano EVK's HDMI output
 * (tools/cts/kvm-region-compare.py compares it with reference.ppm). */
#ifndef IMX8MN_PATTERN_H
#define IMX8MN_PATTERN_H

#include <stdint.h>

#define IMX8MN_PATTERN_SIZE 800

/* Writes the picture to xrgb: 800 rows of 800 pixels, 0x00RRGGBB, row y at
 * xrgb + y * stride_px (stride_px >= 800). Pure: no allocation, no OS calls,
 * no state, every pixel a function of (x, y) alone. No colour channel is 0
 * (the reference file is then free of NUL bytes: tools/license_audit.py reads
 * such a file as text and finds its SPDX header). */
void imx8mn_pattern_800(uint32_t *xrgb, unsigned stride_px);

#endif
