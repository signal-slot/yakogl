/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/*
 * The i.MX 8M Nano EVK's screen for the board layer (yakogl_board.h,
 * CONFIG_YAKOGL_BOARD_IMX8MN_SCREEN): LCDIF -> DSIM -> ADV7535 -> HDMI, the
 * crate's soc::imx8mn::display.
 *
 * The first show brings the display up in the mode the sink's EDID prefers
 * (the crate's 1920x1080 fallback when there is none it can send) and scans
 * the window itself. Nothing is scaled or copied: the LCDIF has no stride
 * register, so a window is shown only when it has the mode's size and packed
 * rows. Any other window is -ENOTSUP, with one line naming it and the mode.
 *
 * A later show is a flip, and it waits until the LCDIF has taken the buffer
 * at its next frame boundary, as the i.MX8MP's in-place show does. So when it
 * returns, the buffer shown before is free: two windows drawn in turn are
 * enough, EGL's ring of three is safe, and CONFIG_YAKOGL_BOARD_DISPLAY_BUSY
 * (for a show that does not wait) is not selected.
 *
 * Memory: a window is in the GPU carve-out, which the CPU maps Normal
 * non-cacheable (gc_render.c) and the GPU writes, so there is nothing to
 * clean from the CPU's caches before the LCDIF reads it.
 *
 * Byte order: board_window() hands out XRGB8888 (B, G, R, X in memory), the
 * order the LCDIF reads by default; a GLES_NATIVE_FORMAT_RGBA8888 window
 * (R, G, B, A) is scanned with the LCDIF's BGR pattern. The first window
 * shown fixes the order for the run.
 */
#include <zephyr/kernel.h>
#include <zephyr/sys/printk.h>

#include <errno.h>
#include <stdbool.h>
#include <stdint.h>

#include <EGL/eglplatform.h>
#include <yakogl_drivers.h>

#include "display_imx8mn.h"
#include "screen_imx8mn.h"

/* The largest buffer board_window() gives (4096 x 4096): the window is
 * checked against the mode, so the mode is not limited by a buffer here. */
#define MODE_BYTES_MAX ((size_t)4096u * 4096u * 4u)

/* A flip is taken at the end of the frame being scanned, 42 ms at 24 Hz. Past
 * this bound the LCDIF does not end its frames. */
#define FLIP_BOUND_MS 100
#define FLIP_POLL_US  200

enum state {
	SCREEN_NEW,    /* nothing touched yet */
	SCREEN_MODE,   /* the mode is chosen, nothing is scanned */
	SCREEN_UP,     /* s_shown is scanned */
	SCREEN_FAILED, /* a step of the bring-up failed: final */
};

/* Serialises the crate's calls and guards what follows. */
static K_MUTEX_DEFINE(s_lock);
static enum state s_state;
static struct yd_imx8mn_display_bases s_bases;
static struct yd_imx8mn_display_mode s_mode;
static uint32_t s_format;  /* YD_IMX8MN_DISPLAY_FMT_*, fixed by the first show */
static uintptr_t s_shown;
/* The last show ended at a frame boundary that no wait_vblank has counted. */
static bool s_show_vblank;
static bool s_refusal_said;

/* The LCDIF's byte order for a window's format, or -1 (RGB565, bottom-up). */
static int lcdif_format(uint32_t format)
{
	switch (format & ~GLES_NATIVE_WINDOW_PIPELINED) {
	case GLES_NATIVE_FORMAT_XRGB8888:
		return YD_IMX8MN_DISPLAY_FMT_XRGB8888;
	case GLES_NATIVE_FORMAT_RGBA8888:
		return YD_IMX8MN_DISPLAY_FMT_XBGR8888;
	default:
		return -1;
	}
}

/* Whether the LCDIF can scan the window as it lies in memory. */
static bool fits(const struct board_window *win)
{
	int format = lcdif_format(win->format);

	return win->w == s_mode.hactive && win->h == s_mode.vactive && win->stride == win->w * 4u &&
	       win->phys % 4u == 0u && (uint64_t)win->phys + (uint64_t)win->stride * win->h <= BIT64(32) &&
	       format >= 0 && (s_state != SCREEN_UP || (uint32_t)format == s_format);
}

static int failed(const char *what, uint32_t stage, int rc)
{
	printk("board: first show: the display did not come up: %s, stage %u (errno %d)\n", what, stage, rc);
	s_state = SCREEN_FAILED;
	return -ENODEV;
}

static int choose_mode(void)
{
	int rc = imx8mn_display_map(&s_bases);

	if (rc != 0) {
		return failed("I2C2 pads", 0, rc);
	}
	rc = yd_imx8mn_display_prepare(&imx8mn_display_env, &s_bases, MODE_BYTES_MAX, &s_mode);
	if (rc != 0) {
		return failed("prepare", s_mode.stage, rc);
	}
	s_state = SCREEN_MODE;
	return 0;
}

static int start(const struct board_window *win)
{
	int rc;

	s_format = (uint32_t)lcdif_format(win->format);
	rc = yd_imx8mn_display_start_format(&imx8mn_display_env, &s_bases, &s_mode, win->phys, s_format);
	if (rc != 0) {
		return failed("start", s_mode.stage, rc);
	}
	s_state = SCREEN_UP;
	s_shown = win->phys;
	s_show_vblank = true;
	printk("board: first show: the %ux%u window at 0x%lx is scanned in place, %u lanes at %u a lane, rc 0\n",
	       win->w, win->h, (unsigned long)win->phys, s_mode.lanes, s_mode.lane_rate_hz);
	return 0;
}

static int flip(uintptr_t phys)
{
	int64_t end;
	int rc;

	if (phys == s_shown) {
		return 0; /* the one window of a single-buffered sample: scanned already */
	}
	rc = yd_imx8mn_display_flip(&imx8mn_display_env, &s_bases, phys);
	if (rc != 0) {
		return rc;
	}
	end = k_uptime_get() + FLIP_BOUND_MS;
	for (;;) {
		/* the time first: a poll after the bound still decides */
		bool late = k_uptime_get() > end;

		rc = yd_imx8mn_display_flip_done(&imx8mn_display_env, &s_bases);
		if (rc == 1) {
			s_shown = phys;
			s_show_vblank = true;
			return 0;
		}
		if (rc < 0) {
			return rc;
		}
		if (late) {
			/* which buffer is scanned is not known: the next show
			 * must write its address, whatever it is */
			s_shown = 0u;
			return -EIO;
		}
		k_usleep(FLIP_POLL_US);
	}
}

int imx8mn_screen_show(const struct board_window *win)
{
	int rc = 0;

	k_mutex_lock(&s_lock, K_FOREVER);
	if (s_state == SCREEN_NEW) {
		rc = choose_mode();
	} else if (s_state == SCREEN_FAILED) {
		rc = -ENODEV;
	}
	if (rc == 0 && !fits(win)) {
		rc = -ENOTSUP;
		if (!s_refusal_said) {
			s_refusal_said = true;
			printk("board: board_show: the %ux%u window (stride %u, format 0x%x, at 0x%lx) cannot be scanned "
			       "in the mode %ux%u: rc %d\n",
			       win->w, win->h, win->stride, win->format, (unsigned long)win->phys, s_mode.hactive,
			       s_mode.vactive, rc);
		}
	} else if (rc == 0) {
		rc = s_state == SCREEN_UP ? flip(win->phys) : start(win);
	}
	k_mutex_unlock(&s_lock);
	return rc;
}

/* yakogl_zephyr_wait_vblank (../imx8mp/board_imx8mp.c has the contract). The
 * first call after a show returns at once: the show waited for that frame's
 * boundary. A further one, or one after a show that had nothing to flip,
 * sleeps one frame of the mode: the crate reports no vertical blanking of its
 * own, only that a flip was taken. */
int imx8mn_screen_wait_vblank(int64_t timeout_us)
{
	uint64_t pixels, frame_us;
	bool counted;

	k_mutex_lock(&s_lock, K_FOREVER);
	if (s_state != SCREEN_UP) {
		k_mutex_unlock(&s_lock);
		return -ENOTSUP;
	}
	counted = s_show_vblank;
	s_show_vblank = false;
	pixels = (uint64_t)(s_mode.hactive + s_mode.hfront + s_mode.hsync + s_mode.hback) *
		 (s_mode.vactive + s_mode.vfront + s_mode.vsync + s_mode.vback);
	frame_us = pixels * USEC_PER_SEC / s_mode.pixel_clock_hz;
	k_mutex_unlock(&s_lock);
	if (counted) {
		return 0;
	}
	if (timeout_us >= 0 && (uint64_t)timeout_us < frame_us) {
		k_sleep(K_USEC(timeout_us));
		return -ETIMEDOUT;
	}
	k_sleep(K_USEC(frame_us));
	return 0;
}
