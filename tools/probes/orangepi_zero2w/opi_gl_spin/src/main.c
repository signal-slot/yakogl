/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/*
 * opi_gl_spin: an animated OpenGL ES 2.0 program on the HDMI output for
 * RUN_S seconds, over the board layer (yakogl_board.h): eglSwapBuffers shows
 * each frame in a vertical blanking, and its board_show() feeds the watchdog.
 * spin_scene.h says what is to be seen. The board layer prints a line a second.
 *
 *   step 121-134  the display on, black
 *   step 1        EGL, the GPU, the program
 *   step 2        the animation
 *   step 3        frame 0 drawn once more, read back and shown for the hold
 */
#include <zephyr/kernel.h>
#include <zephyr/sys/printk.h>

#include <yakogl_board.h>
#include <yakogl_record.h>

#include "spin_scene.h"

#define NAME  "opi_gl_spin"
#define RUN_S 60

BUILD_ASSERT(CONFIG_YAKOGL_BOARD_LIFETIME_S >= RUN_S + CONFIG_YAKOGL_BOARD_HOLD_S + 10,
	     "the lifetime must hold the start, the run and the hold");

static void line(const char *text)
{
	printk(NAME ": %s\n", text);
}

static int run(void)
{
	struct gles_native_window win;
	struct board_window w;
	uint32_t n = 0, wrong;
	int64_t t0, ms;
	int rc;

	rc = board_window(SPIN_WIDTH, SPIN_HEIGHT, &w);
	if (rc != 0) {
		printk(NAME ": board_window: %d\n", rc);
		return rc;
	}
	win = (struct gles_native_window){
		.phys = w.phys,
		.width = w.w,
		.height = w.h,
		.stride_bytes = w.stride,
		.format = w.format,
	};
	board_progress(YK_RECORD_WHERE_STAGE | 1u);
	rc = spin_scene_open(&win, line, board_watchdog_feed);
	if (rc != 0) {
		return rc;
	}

	board_progress(YK_RECORD_WHERE_STAGE | 2u);
	t0 = k_uptime_get();
	do {
		board_watchdog_feed();
		spin_scene_draw(n++);
		if (spin_scene_swap() != 0) {
			return -1;
		}
		ms = k_uptime_get() - t0;
	} while (ms < RUN_S * MSEC_PER_SEC);
	printk(NAME ": %u frames in %lld ms, %lld.%02lld a second\n", n, (long long)ms,
	       (long long)(n * 1000LL / ms), (long long)(n * 100000LL / ms % 100));

	board_progress(YK_RECORD_WHERE_STAGE | 3u);
	spin_scene_draw(0);
	wrong = spin_scene_check();
	printk(NAME ": frame 0 again: %u points wrong\n", wrong);
	/* a swap shows the frame before it: the second one shows this frame */
	rc = spin_scene_swap();
	spin_scene_draw(0);
	rc = rc != 0 ? rc : spin_scene_swap();
	return rc != 0 ? rc : (int)wrong;
}

int main(void)
{
	printk(NAME ": build %s\n", OPI_GL_SPIN_BUILD);
	board_finish(NAME, run());
}
