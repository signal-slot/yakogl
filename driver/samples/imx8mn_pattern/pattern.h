// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
/* The 800x800 test picture of the i.MX 8M Nano display session (c11): pure,
 * freestanding, no allocation, no OS calls. */
#ifndef IMX8MN_PATTERN_H
#define IMX8MN_PATTERN_H

#include <stdint.h>

#define IMX8MN_PATTERN_SIZE 800

/* Fill the top-left 800x800 pixels of xrgb (0x00RRGGBB per pixel, row pitch
 * stride_px pixels, stride_px >= 800). Layout: 1-px white border; corner
 * markers 40x40 at inset 4 (TL red with a white centre, TR green, BL blue,
 * BR yellow); 8 colour bars (white yellow cyan green magenta red blue black)
 * at y 60..299; an R=x, G=y gradient at y 300..789; 1-px grey grid every 100
 * px. No mirror, shift or channel swap of it looks like itself. */
void imx8mn_pattern_800(uint32_t *xrgb, unsigned stride_px);

#endif
