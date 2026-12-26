/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/*
 * opi_disp_bars: the whole chain, the display engine scanning a framebuffer
 * the CPU filled (board::orangepi_zero2w_bars), held for 8 s: from the left
 * red, green, blue, cyan, magenta, yellow, grey, black; a white line one pixel
 * wide around the edge; in the top left corner a black square whose own top
 * left quarter is white.
 */
#include <yakogl_drivers.h>

#include "disp_run.h"

int main(void)
{
	disp_run("opi_disp_bars", OPI_DISP_BUILD, YD_H618_DISP_LAYER, 0);
}
