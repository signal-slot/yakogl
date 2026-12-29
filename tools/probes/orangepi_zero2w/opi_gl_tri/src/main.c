/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/*
 * opi_gl_tri: an OpenGL ES 2.0 program on the Mali-G31, its picture on the
 * HDMI output (gl_scene.h says what is to be seen).
 *
 *   101-134  the display on (disp_common), showing the window, black
 *   1-6      the GL program (GL_SCENE_STEP_*): the GPU comes up in 1, the
 *            shaders become its code in 3, the frame is drawn in 5, into the
 *            memory the display is reading
 *   140-142  the registers printed, the picture held, the memory read again
 *
 * The window is the last bytes of the OSAL's carve-out. A window surface is
 * drawn with its first line the top one, so the picture is upright.
 *
 * However the run ends, the display is turned off, then the GPU, before the
 * reset.
 */
#include <zephyr/kernel.h>
#include <zephyr/sys/printk.h>
#include <zephyr/sys/util.h>

#include <EGL/egl.h>
#include <yakogl_drivers.h>
#include <noua.h>

#include "disp_run.h"
#include "gl_scene.h"
#include "osal_internal.h" /* osal_mali_diag_print */
#include "zephyr_mali_jm_board.h"

#define NAME "opi_gl_tri"

/* The display's steps, after the program's. */
#define DISP_STEP0 100

/* The uptime the picture ends at: what follows is done by 13 s. */
#define HOLD_END_MS 12000

BUILD_ASSERT(CONFIG_YAKOGL_MALI_WINDOW_BYTES == GL_SCENE_BYTES);
BUILD_ASSERT(!IS_ENABLED(CONFIG_OPI_DISP_1080P), "the program draws 1280x720");

static void step(uint32_t n)
{
	noua_step((uint8_t)n);
	printk(NAME ": step %u at %lld ms\n", n, (long long)k_uptime_get());
}

static void line(const char *text)
{
	printk(NAME ": %s\n", text);
}

static uint64_t now_us(void)
{
	return k_ticks_to_us_floor64((uint64_t)k_uptime_ticks());
}

int main(void)
{
	static const struct gl_scene_host host = {.step = step, .line = line, .now_us = now_us};
	struct gles_native_window win = {
		.width = GL_SCENE_WIDTH,
		.height = GL_SCENE_HEIGHT,
		.stride_bytes = GL_SCENE_WIDTH * 4u,
		.format = GLES_NATIVE_FORMAT_RGBA8888 | GLES_NATIVE_WINDOW_SCANOUT,
	};
	struct yd_h618_disp d;
	uint32_t crc = 0, again = 0, wrong;
	uintptr_t phys;
	size_t bytes;
	void *px;
	bool good;
	int rc;

	disp_open(NAME, OPI_DISP_BUILD, DISP_STEP0);
	rc = osal_zephyr_mali_window_mem(&phys, &px, &bytes);
	printk(NAME ": the window: rc %d, %zu bytes at 0x%lx\n", rc, bytes, (unsigned long)phys);
	if (rc != 0) {
		disp_end(false, "no window memory");
	}
	win.phys = phys;
	d = disp_config(YD_H618_DISP_WINDOW);
	d.fb_pa = (uint32_t)phys;
	d.width = GL_SCENE_WIDTH;
	d.height = GL_SCENE_HEIGHT;
	d.pitch = GL_SCENE_WIDTH * 4u;
	d.format = YD_H618_DISP_XBGR8888;
	disp_up(&d);

	rc = gl_scene_run(&win, &host);
	osal_mali_diag_print();
	if (rc != 0) {
		printk(NAME ": stopped at step %d\n", rc);
		disp_end(false, "the GL program failed");
	}
	printk(NAME ": the frame is on the screen at %lld ms\n", (long long)k_uptime_get());
	wrong = gl_scene_check(px, &crc, &host);
	printk(NAME ": %u points wrong, CRC-32 0x%08x, at %lld ms\n", wrong, crc,
	       (long long)k_uptime_get());

	good = disp_hold(&d, HOLD_END_MS);
	disp_step(STEP_REREAD);
	wrong += gl_scene_check(px, &again, &host);
	printk(NAME ": again: CRC-32 0x%08x\n", again);
	disp_end(good && wrong == 0u && again == crc, "the picture was held");
}
