/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/*
 * The frame imx8mn_display800 shows, as XRGB8888: the 800x800 test picture of
 * ../../imx8mn_pattern centred in a (40, 40, 40) background. No Zephyr
 * header: ../../imx8mn_pattern/selftest.sh builds frame.c with the host cc.
 */
#ifndef IMX8MN_DISPLAY800_FRAME_H
#define IMX8MN_DISPLAY800_FRAME_H

#include <stdint.h>

/*
 * Fill a width x height buffer (a line is width pixels): the background, and
 * the picture with its top left corner at ((width - 800) / 2,
 * (height - 800) / 2), 0 where the frame is smaller than 800, the picture cut
 * at the edges there. A 1920x1080 frame puts it at (560, 140), the origin
 * kvm-region-compare.py takes by default; an 800x800 frame is the picture.
 * The origin is returned in *ox, *oy.
 */
void frame_draw(uint32_t *fb, uint32_t width, uint32_t height, uint32_t *ox, uint32_t *oy);

#endif
