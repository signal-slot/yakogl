/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/*
 * dk_board.c - GM2_DK_POOL=1: the STM32MP257F-DK's board layer
 * (board_stm32mp2.c, included unchanged, against the headers of its own show
 * model, driver/zephyr/lib/board/stm32mp2/host/shim) over an LTDC that
 * accepts every buffer. board_window() takes the window's buffers from the
 * GPU's pool before EGL takes anything, and its present makes EGL
 * double-buffer the window, as on the board. Nothing is scanned out.
 */
#include <stdio.h>
#include <stdlib.h>

#include "board_stm32mp2.c"

#include <gles_osal.h>

#include "shim.h"

const struct device model_dev_yakogl_stm32_ltdc = { "ltdc" };
const struct device model_dev_vivante_gc = { "gpu" };

bool device_is_ready(const struct device *d)
{
	return d != NULL;
}

uint64_t k_cycle_get_64(void)
{
	return 0;
}

uint32_t sys_clock_hw_cycles_per_sec(void)
{
	return 1000000u;
}

/* ---- the LTDC ------------------------------------------------------------- */

static struct stm32_ltdc_status dk_ltdc;

const struct stm32_ltdc_status *stm32_ltdc_status(const struct device *dev)
{
	(void)dev;
	return &dk_ltdc;
}

int display_blanking_off(const struct device *dev)
{
	(void)dev;
	dk_ltdc.on = 1;
	return 0;
}

/* board_stm32mp2.c's barrier before the chain comes up: nothing is scanned. */
void barrier_dsync_fence_full(void)
{
}

/* The mode the board's runs have, 1920x1080. board_show() writes the
 * driver's own buffer only when it copies a window. */
int stm32_ltdc_framebuffer(const struct device *dev, struct stm32_ltdc_fb *fb)
{
	static uint8_t pixels[1920 * 1080 * 4];

	(void)dev;
	*fb = (struct stm32_ltdc_fb){
		.virt = pixels, .phys = 0xbf000000u, .size = sizeof(pixels),
		.pitch = 1920 * 4, .width = 1920, .height = 1080, .bpp = 4,
	};
	return 0;
}

int stm32_ltdc_set_fb(const struct device *dev, uint64_t fb_phys)
{
	(void)dev;
	dk_ltdc.fb_phys = fb_phys;
	return 0;
}

int stm32_ltdc_set_window(const struct device *dev, uint32_t w, uint32_t h, uint32_t pitch)
{
	(void)dev; (void)w; (void)h; (void)pitch;
	return 0;
}

int stm32_ltdc_board_fb_check(uint64_t phys, uint64_t size)
{
	(void)phys; (void)size;
	return 0;
}

int stm32_ltdc_board_fb_check_quiet(uint64_t phys, uint64_t size)
{
	return stm32_ltdc_board_fb_check(phys, size);
}

/* ---- the rest of the board library (common/board.c, stm32mp2.c) ----------- */

void board_show_copied(uint32_t w, uint32_t h, const char *why)
{
	fprintf(stderr, "gm2: dk-board the %ux%u window is copied: %s\n", w, h, why);
}

FUNC_NORETURN void mp2_reset_to_linux(const char *why)
{
	fprintf(stderr, "gm2: dk-board reset (%s)\n", why);
	exit(1);
}

/* ---- what the harness calls ----------------------------------------------- */

int gm2_dk_window(uint32_t w, uint32_t h, struct gles_native_window *out)
{
	struct board_window win;
	const int rc = board_window(w, h, &win);

	if (rc == 0)
		*out = (struct gles_native_window){
			.phys = win.phys, .width = win.w, .height = win.h,
			.stride_bytes = win.stride, .format = win.format,
		};
	return rc;
}

/* yakogl_zephyr_present() (common/board.c) */
int gm2_dk_present(const struct osal_gpu_mem *mem, uint32_t width, uint32_t height, uint32_t stride_bytes,
		   uint32_t format)
{
	const struct board_window win = {
		.phys = (uintptr_t)mem->phys, .cpu = mem->cpu, .w = width, .h = height,
		.stride = stride_bytes, .format = format,
	};

	return board_show(&win);
}
