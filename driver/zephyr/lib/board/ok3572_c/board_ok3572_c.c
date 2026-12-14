/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/*
 * The board layer on the Forlinx OK3572-C's A53 (yakogl_board.h;
 * CONFIG_YAKOGL_BOARD_OK3572_C), so that glmark2 builds for the board:
 *   window   the Mali carve-out's window memory (osal_zephyr_mali_window_mem:
 *            the carve-out's last CONFIG_YAKOGL_MALI_WINDOW_BYTES, never
 *            allocated, reached by the GPU through map_phys): the windows
 *            from its start, up to CONFIG_YAKOGL_BOARD_WINDOW_MAX_KB
 *   screen   none: the image brings no display up, board_show() refuses
 *   record   the yk-record line on the console UART (common/record.c)
 *   watchdog WDT0 (ok3572_c.c), fed up to CONFIG_YAKOGL_OK3572_C_LIFETIME_S
 *   reset    ok3572_c_reset(): PSCI SYSTEM_RESET
 * Built, not run on the board yet.
 */
#include <zephyr/kernel.h>
#include <zephyr/sys/printk.h>
#include <zephyr/sys/util.h>
#include <errno.h>
#include <string.h>
#include <EGL/eglplatform.h>

#include "yakogl_board.h"
#include "board_internal.h"
#include "ok3572_c.h"
#include "zephyr_mali_board.h"

#define WIN_BYTES ((size_t)CONFIG_YAKOGL_BOARD_WINDOW_MAX_KB * 1024u)

BUILD_ASSERT(WIN_BYTES % 4096u == 0, "the windows end on a page");
BUILD_ASSERT(WIN_BYTES <= CONFIG_YAKOGL_MALI_WINDOW_BYTES,
	     "the Mali carve-out's window memory holds the windows");

static uintptr_t s_mem_phys; /* the window memory, 0 before the first window */
static uint8_t *s_mem_cpu;
static size_t s_win_used; /* bytes the windows took from its start */

static int window_mem(void)
{
	size_t bytes = 0;
	void *cpu = NULL;
	int rc;

	if (s_mem_phys != 0u) {
		return 0;
	}
	rc = osal_zephyr_mali_window_mem(&s_mem_phys, &cpu, &bytes);
	if (rc != 0 || bytes < WIN_BYTES) {
		printk("ok3572_c: no window memory in the Mali carve-out: %d (%zu bytes)\n", rc,
		       bytes);
		s_mem_phys = 0u;
		return rc != 0 ? rc : -ENOMEM;
	}
	s_mem_cpu = cpu;
	return 0;
}

int board_window(uint32_t w, uint32_t h, struct board_window *out)
{
	size_t bytes = (size_t)w * h * 4u;

	memset(out, 0, sizeof(*out));
	if (w == 0u || h == 0u || w > 4096u || h > 4096u) {
		return -EINVAL;
	}
	if (window_mem() != 0) {
		return -ENOMEM;
	}
	bytes = ROUND_UP(bytes, 4096u);
	if (bytes > WIN_BYTES - s_win_used) {
		return -ENOMEM;
	}
	*out = (struct board_window){
		.phys = s_mem_phys + s_win_used,
		.cpu = s_mem_cpu + s_win_used,
		.w = w,
		.h = h,
		.stride = w * 4u,
		.format = GLES_NATIVE_FORMAT_XRGB8888,
	};
	s_win_used += bytes;
	return 0;
}

int board_show(const struct board_window *win)
{
	ARG_UNUSED(win);
	board_first_frame();
	return -ENOTSUP; /* no screen */
}

int board_selector(void)
{
	return -1;
}

void board_sink_store(const uint32_t w[4])
{
	ARG_UNUSED(w); /* the UART line is the sink */
}

FUNC_NORETURN void board_reset(void)
{
	ok3572_c_reset("board: run over");
}
