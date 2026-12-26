/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/*
 * opi_disp_link: PLL_VIDEO0, the TCON for its timing, the HDMI controller and
 * its PHY from cold; the display engine and PLL_DE stay off. It records the
 * controller's identity, the PHY's lock, hot-plug and receiver sense, and
 * whether the TCON counts lines at 60 Hz. A sink sees a valid signal; what
 * colour it has is not defined.
 */
#include <yakogl_drivers.h>

#include "disp_run.h"

int main(void)
{
	disp_run("opi_disp_link", OPI_DISP_BUILD, YD_H618_DISP_LINK, 0);
}
