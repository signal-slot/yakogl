/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/*
 * opi_disp_census: what U-Boot's `go` leaves of the Orange Pi Zero 2W's
 * display. It prints the CCU's display words and SRAM C's owner, then the
 * registers of each display block whose gate, reset and clock are open, in the
 * golden dumps' format (docs/notes/orange-pi-zero-2w-hdmi.md). It writes no
 * register of the display and none of the CCU.
 */
#include "disp_run.h"

int main(void)
{
	disp_census_run("opi_disp_census", OPI_DISP_BUILD);
}
