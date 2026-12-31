/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/* The i.MX 8M Nano's half of ../imx8mp/board_imx8mp.c's screen
 * (CONFIG_YAKOGL_BOARD_IMX8MN_SCREEN; screen_imx8mn.c). */
#ifndef SCREEN_IMX8MN_H
#define SCREEN_IMX8MN_H

#include <stdint.h>

#include "yakogl_board.h"

/* board_show() and yakogl_zephyr_wait_vblank() on this board. */
int imx8mn_screen_show(const struct board_window *win);
int imx8mn_screen_wait_vblank(int64_t timeout_us);

#endif /* SCREEN_IMX8MN_H */
