/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/*
 * z_arm64_el1_plat_init for the arm64 boards without one of their own
 * (CONFIG_YAKOGL_BOARD_OWN_EL1_PLAT_INIT unset): el1_align.h, nothing else.
 */
#include "el1_align.h"

/* Weak in Zephyr's arch/arm64/core/reset.c. */
void z_arm64_el1_plat_init(void);
void z_arm64_el1_plat_init(void)
{
	board_el1_allow_unaligned();
}
