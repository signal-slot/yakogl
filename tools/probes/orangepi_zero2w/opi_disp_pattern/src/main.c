/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/*
 * opi_disp_pattern: opi_disp_link's chain with the TCON's own test pattern
 * (CONFIG_OPI_DISP_PATTERN), held for 8 s. It splits a black screen in two: a
 * pattern here means that everything from the TCON to the sink works.
 */
#include <yakogl_drivers.h>

#include "disp_run.h"

int main(void)
{
	disp_run("opi_disp_pattern", OPI_DISP_BUILD, YD_H618_DISP_PATTERN, CONFIG_OPI_DISP_PATTERN);
}
