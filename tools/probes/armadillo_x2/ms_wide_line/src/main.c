/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2027 Signal Slot, Inc. */
/*
 * ms_wide_line on the Armadillo-X2 under Zephyr: an ES 3.0 context of YakoGL
 * on a small pbuffer, the pictures of ms_wide_line.c on the console, then the
 * board layer's end of a run. Nothing is shown on the screen.
 */
#include <zephyr/kernel.h>
#include <zephyr/sys/printk.h>
#include <errno.h>

#include <EGL/egl.h>

#include <yakogl_board.h>
#include <yakogl_record.h>

#include "ms_wide_line.h"

#define NAME "ms_wide_line"

static void print_line(const char *line)
{
	printk("%s\n", line);
}

static int egl_fail(const char *call)
{
	printk(NAME ": %s failed: EGL error 0x%x\n", call, (unsigned int)eglGetError());
	return -EIO;
}

static int egl_up(void)
{
	static const EGLint cfg_attribs[] = {
		EGL_RED_SIZE, 8, EGL_GREEN_SIZE, 8, EGL_BLUE_SIZE, 8, EGL_ALPHA_SIZE, 8,
		EGL_SURFACE_TYPE, EGL_PBUFFER_BIT, EGL_RENDERABLE_TYPE, EGL_OPENGL_ES3_BIT,
		EGL_NONE,
	};
	static const EGLint surf_attribs[] = {EGL_WIDTH, 16, EGL_HEIGHT, 16, EGL_NONE};
	static const EGLint ctx_attribs[] = {EGL_CONTEXT_CLIENT_VERSION, 3, EGL_NONE};
	EGLDisplay dpy = eglGetDisplay(EGL_DEFAULT_DISPLAY);
	EGLConfig cfg;
	EGLSurface surf;
	EGLContext ctx;
	EGLint n = 0;

	if (!eglInitialize(dpy, NULL, NULL)) {
		return egl_fail("eglInitialize");
	}
	if (!eglChooseConfig(dpy, cfg_attribs, &cfg, 1, &n) || n < 1) {
		return egl_fail("eglChooseConfig");
	}
	surf = eglCreatePbufferSurface(dpy, cfg, surf_attribs);
	if (surf == EGL_NO_SURFACE) {
		return egl_fail("eglCreatePbufferSurface");
	}
	ctx = eglCreateContext(dpy, cfg, EGL_NO_CONTEXT, ctx_attribs);
	if (ctx == EGL_NO_CONTEXT) {
		return egl_fail("eglCreateContext");
	}
	if (!eglMakeCurrent(dpy, surf, surf, ctx)) {
		return egl_fail("eglMakeCurrent");
	}
	return 0;
}

static int run(void)
{
	int rc;

	board_progress(YK_RECORD_WHERE_STAGE | 1u);
	rc = egl_up();
	if (rc != 0) {
		return rc;
	}
	board_progress(YK_RECORD_WHERE_STAGE | 2u);
	return ms_wide_line_run(print_line, board_watchdog_feed) == 0 ? 0 : -EIO;
}

int main(void)
{
	board_finish(NAME, run());
}
