/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/*
 * show_model: driver/zephyr/lib/board/stm32mp2/board_stm32mp2.c, compiled
 * unchanged, against a fake LTDC on a simulated clock (plan #375, item
 * p8-present-wait; docs/notes/stm32mp257f-dk-glmark2.md 6.3).
 *
 * The fake implements yakogl_drv/stm32_ltdc.h the way the driver behaves
 * (display_yakogl_stm32_ltdc.c over driver/rust/src/ip/stm32_ltdc.rs):
 * the display period is T and every vertical blanking is at a multiple of
 * T. stm32_ltdc_set_window() writes the layer window's shadow registers
 * (refused, as ip/stm32_ltdc.rs set_window, past the mode or for a pitch
 * not a multiple of the 8-byte bus) and stm32_ltdc_set_fb() the address,
 * then waits for the reload, which the LTDC takes at the next vertical
 * blanking: it returns there, with that window and address scanned from
 * then on. stm32_ltdc_wait_frame() waits for the next frame event, a whole
 * frame after the reload. stm32_ltdc_board_fb_check() refuses one range.
 * The fake counts all of them.
 *
 * Checked, per show:
 *   - in place (a window of the mode's width at the chain's pitch, split
 *     into two parts as a sample double-buffers it): one set_fb, one reload
 *     wait, no frame wait; on return the LTDC scans the part shown and no
 *     longer the part shown before (the GPU may render into it), and the
 *     return is at the first vertical blanking after the call;
 *   - in place through a layer window (a buffer smaller than the mode, as
 *     the 800x600 glmark2 window on the 1080p mode, in EGL's ring of three
 *     colour buffers outside board_window()'s window): the same, the layer
 *     window set once to the buffer's size and stride, the LTDC check
 *     asked once per buffer, no copy;
 *   - the copy path (a pitch the LTDC cannot take, or a buffer it is not
 *     allowed to fetch): the same, with the layer window back at the mode,
 *     the window's rows in the driver's buffer before the reload and the
 *     copy counted (board_show_copied);
 * and the pace: a frame that renders in D takes ceil(D / T) periods (one
 * frame boundary per show), so D = 0.3 T is 1 period and D = 1.5 T is 2 (a
 * second, full-frame wait made them 2 and 3: glmark2's 50 ms at 60 Hz).
 *
 * Build and run: run.sh beside this file (the gate row is in check.rows).
 * Prints "stm32mp2_show_model: N checks, 0 failed" and exits 0 when no check
 * failed and every case ran.
 */
#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include <zephyr/kernel.h>
#include <EGL/eglplatform.h>
#include <yakogl_drv/stm32_ltdc.h>

#include "yakogl_board.h"
#include "board_internal.h"
#include "stm32mp2.h"
#include "gc_render.h"

/* ---- the harness ------------------------------------------------------------ */

static int checks, failed;
#define CHECK(cond, ...)                                                       \
	do {                                                                   \
		checks++;                                                      \
		if (!(cond)) {                                                 \
			failed++;                                              \
			printf("  FAIL line %d: ", __LINE__);                  \
			printf(__VA_ARGS__);                                   \
			printf("\n");                                          \
		}                                                              \
	} while (0)

void printk(const char *fmt, ...)
{
	va_list ap;

	va_start(ap, fmt);
	printf("  | ");
	vprintf(fmt, ap);
	va_end(ap);
}

/* ---- the devices and the board layer's other files ------------------------- */

const struct device model_dev_yakogl_stm32_ltdc = { "ltdc" };
const struct device model_dev_vivante_gc = { "gpu" };

bool device_is_ready(const struct device *d)
{
	return d != NULL;
}

static unsigned int copies;
void board_show_copied(uint32_t w, uint32_t h, const char *why)
{
	(void)w;
	(void)h;
	(void)why;
	copies++;
}

FUNC_NORETURN void mp2_reset_to_linux(const char *why)
{
	printf("stm32mp2_show_model: reset (%s)\n", why);
	exit(1);
}

/* ---- the GPU carve-out: the heap, at made-up physical addresses -------------- */

#define WIN_PHYS 0x90000000ull

int gc_render_init(const struct device *dev)
{
	return dev != NULL ? 0 : -ENODEV;
}

int gc_render_alloc(size_t size, size_t align, struct gc_bo *out)
{
	(void)align;
	memset(out, 0, sizeof(*out));
	out->cpu = calloc(1, size);
	if (out->cpu == NULL) {
		return -ENOMEM;
	}
	out->phys = WIN_PHYS;
	out->size = size;
	return 0;
}

void gc_render_free(struct gc_bo *bo)
{
	free(bo->cpu);
	bo->cpu = NULL;
}

/* ---- the fake LTDC ---------------------------------------------------------- */

#define MODE_W  64u
#define MODE_H  48u
#define PITCH   ROUND_UP(MODE_W * 4u, 64u)
#define FB_PHYS 0xa0000000ull
#define T_US    16667 /* the display period (60 Hz) */

static int64_t now_us;

uint64_t k_cycle_get_64(void)
{
	return (uint64_t)now_us;
}

uint64_t k_cyc_to_us_floor64(uint64_t cyc)
{
	return cyc;
}
static struct stm32_ltdc_status st;
static uint8_t drv_fb[PITCH * MODE_H];
static uint64_t scanning; /* the address the LTDC fetches, 0 before the chain is up */
static unsigned int set_fb_calls, reload_waits, frame_waits, set_window_calls, fb_checks;
/* the layer window the LTDC scans through, and the one waiting for the reload */
static uint32_t layer_w, layer_h, layer_pitch;
static uint32_t pend_w, pend_h, pend_pitch;
static bool pend;
/* what stm32_ltdc_board_fb_check() refuses */
#define REFUSED_PHYS 0x9f000000ull
#define REFUSED_END  0xa0000000ull
static int64_t set_fb_at; /* the clock when set_fb was called last */
/* the copy path's check, made in set_fb: the driver's buffer at the reload */
static const struct board_window *copy_win;
static bool copy_seen_at_reload;

/* The first vertical blanking after now (a request at a blanking is taken at
 * the next one, as the reload bit is polled after the write). */
static int64_t next_vblank(int64_t t)
{
	return (t / T_US + 1) * T_US;
}

static bool rows_equal(const struct board_window *w)
{
	for (uint32_t y = 0; y < w->h; y++) {
		if (memcmp(drv_fb + (size_t)y * PITCH, (const uint8_t *)w->cpu + (size_t)y * w->stride,
			   (size_t)w->w * 4u) != 0) {
			return false;
		}
	}
	return true;
}

const struct stm32_ltdc_status *stm32_ltdc_status(const struct device *dev)
{
	return dev == &model_dev_yakogl_stm32_ltdc ? &st : NULL;
}

int stm32_ltdc_framebuffer(const struct device *dev, struct stm32_ltdc_fb *fb)
{
	if (dev != &model_dev_yakogl_stm32_ltdc) {
		return -ENODEV;
	}
	*fb = (struct stm32_ltdc_fb){
		.virt = drv_fb,
		.phys = FB_PHYS,
		.size = sizeof(drv_fb),
		.pitch = PITCH,
		.width = MODE_W,
		.height = MODE_H,
		.bpp = 4,
	};
	return 0;
}

int display_blanking_off(const struct device *dev)
{
	if (dev != &model_dev_yakogl_stm32_ltdc) {
		return -ENODEV;
	}
	/* the chain comes up scanning the driver's buffer, at a frame boundary */
	st.on = 1;
	st.pixel_clock_hz = 74250000u;
	st.fb_phys = FB_PHYS;
	st.ltdc.bus_bytes = 8u;
	scanning = FB_PHYS;
	layer_w = MODE_W;
	layer_h = MODE_H;
	layer_pitch = PITCH;
	now_us = next_vblank(now_us);
	return 0;
}

int stm32_ltdc_set_fb(const struct device *dev, uint64_t fb_phys)
{
	if (dev != &model_dev_yakogl_stm32_ltdc || !st.on) {
		return -ENODEV;
	}
	if (fb_phys == 0u) {
		fb_phys = FB_PHYS;
	}
	if (fb_phys % 8u != 0u || fb_phys >> 32 != 0u) {
		return -EINVAL;
	}
	set_fb_calls++;
	set_fb_at = now_us;
	if (copy_win != NULL) {
		copy_seen_at_reload = fb_phys == FB_PHYS && rows_equal(copy_win);
	}
	/* L1CFBAR, L1RCR.VBR, then the wait: taken at the next blanking */
	reload_waits++;
	now_us = next_vblank(now_us);
	scanning = fb_phys;
	st.fb_phys = fb_phys;
	if (pend) {
		layer_w = pend_w;
		layer_h = pend_h;
		layer_pitch = pend_pitch;
		pend = false;
	}
	return 0;
}

int stm32_ltdc_set_window(const struct device *dev, uint32_t width, uint32_t height,
			  uint32_t pitch)
{
	if (dev != &model_dev_yakogl_stm32_ltdc || !st.on) {
		return -ENODEV;
	}
	if (width == 0u && height == 0u) {
		width = MODE_W;
		height = MODE_H;
		pitch = PITCH;
	}
	if (pitch == 0u) {
		pitch = width * 4u;
	}
	if (width == 0u || height == 0u || width > MODE_W || height > MODE_H ||
	    pitch < width * 4u || pitch % 8u != 0u || pitch > 0xffffu) {
		return -EINVAL;
	}
	/* shadow registers: taken with the next set_fb's reload */
	set_window_calls++;
	pend_w = width;
	pend_h = height;
	pend_pitch = pitch;
	pend = true;
	return 0;
}

int stm32_ltdc_wait_frame(const struct device *dev, uint32_t *isr)
{
	if (dev != &model_dev_yakogl_stm32_ltdc || !st.on) {
		return -ENODEV;
	}
	/* the next frame event: a whole frame after the blanking just passed */
	frame_waits++;
	now_us = next_vblank(now_us);
	if (isr != NULL) {
		*isr = 1u; /* LIF */
	}
	return 0;
}

int stm32_ltdc_board_fb_check(uint64_t phys, uint64_t size)
{
	fb_checks++;
	return phys < REFUSED_END && phys + size > REFUSED_PHYS ? -ERANGE : 0;
}

/* ---- the cases -------------------------------------------------------------- */

/* One show of `w`, which the LTDC must then scan at `want_scan`; `prev` is
 * what it scanned before. */
static void one_show(const char *what, const struct board_window *w, uint64_t want_scan,
		     uint64_t prev)
{
	unsigned int sets = set_fb_calls, reloads = reload_waits, frames = frame_waits;
	int rc = board_show(w);

	CHECK(rc == 0, "%s: board_show %d", what, rc);
	CHECK(set_fb_calls - sets == 1u, "%s: %u set_fb calls", what, set_fb_calls - sets);
	CHECK(reload_waits - reloads == 1u, "%s: %u reload waits, want 1", what,
	      reload_waits - reloads);
	CHECK(frame_waits - frames == 0u, "%s: %u full-frame waits after the reload, want 0", what,
	      frame_waits - frames);
	CHECK(now_us == next_vblank(set_fb_at), "%s: returned at %lld us, the reload's blanking is %lld",
	      what, (long long)now_us, (long long)next_vblank(set_fb_at));
	CHECK(scanning == want_scan, "%s: the LTDC scans 0x%llx, want 0x%llx", what,
	      (unsigned long long)scanning, (unsigned long long)want_scan);
	CHECK(!pend, "%s: a layer window still waits for a reload", what);
	if (want_scan == FB_PHYS) {
		CHECK(layer_w == MODE_W && layer_h == MODE_H && layer_pitch == PITCH,
		      "%s: the driver's buffer through a %ux%u window at %u, want the mode", what,
		      layer_w, layer_h, layer_pitch);
	} else {
		CHECK(layer_w == w->w && layer_h == w->h && layer_pitch == w->stride,
		      "%s: the layer window is %ux%u at %u, want %ux%u at %u", what, layer_w,
		      layer_h, layer_pitch, w->w, w->h, w->stride);
	}
	if (prev != want_scan) {
		CHECK(scanning != prev, "%s: the buffer shown before is still scanned", what);
	}
}

static int cases_run;

/* board_window()'s window (one per run), freed at the end */
static struct board_window win;

static void case_in_place(void)
{
	struct board_window part[2];
	int rc = board_window(MODE_W, 2u * MODE_H, &win);

	cases_run++;
	CHECK(rc == 0, "board_window %d", rc);
	if (rc != 0) {
		return;
	}
	CHECK(win.stride == PITCH, "stride %u", win.stride);
	/* two parts of the mode's size, as a sample double-buffers the window */
	for (int i = 0; i < 2; i++) {
		part[i] = win;
		part[i].h = MODE_H;
		part[i].phys = win.phys + (uintptr_t)i * MODE_H * win.stride;
		part[i].cpu = (uint8_t *)win.cpu + (size_t)i * MODE_H * win.stride;
	}
	/* the first show brings the chain up (on the driver's buffer) */
	unsigned int windows = set_window_calls;

	one_show("in place, part 0", &part[0], part[0].phys, FB_PHYS);
	for (int f = 1; f < 6; f++) {
		const struct board_window *p = &part[f & 1];

		one_show("in place, flip", p, p->phys, part[(f + 1) & 1].phys);
	}
	/* the same part again (a single-buffered window): still one boundary */
	one_show("in place, same part", &part[1], part[1].phys, part[1].phys);
	CHECK(copies == 0u, "in place: %u copies", copies);
	CHECK(set_window_calls == windows, "in place: %u layer windows set for the mode's size",
	      set_window_calls - windows);
}

/* EGL's ring of three colour buffers of a window smaller than the mode
 * (src/gl/egl.rs next_window_buffer; the 800x600 glmark2 window on the
 * 1080p mode, here 32x24 on 64x48), outside board_window()'s window */
static void case_small_ring(void)
{
	struct board_window ring[3];
	unsigned int windows = set_window_calls, checked = fb_checks, before = copies;
	uint64_t prev = scanning;

	cases_run++;
	for (int k = 0; k < 3; k++) {
		ring[k] = (struct board_window){
			.phys = 0x91000000u + (uintptr_t)k * 0x10000u,
			.cpu = NULL, /* never read on this path */
			.w = 32,
			.h = 24,
			.stride = 32 * 4,
			.format = GLES_NATIVE_FORMAT_XRGB8888,
		};
	}
	for (int f = 0; f < 9; f++) {
		const struct board_window *b = &ring[f % 3];

		one_show("small, in place", b, b->phys, prev);
		prev = b->phys;
	}
	CHECK(copies == before, "small: %u copies", copies - before);
	CHECK(set_window_calls - windows == 1u, "small: %u layer windows set, want 1",
	      set_window_calls - windows);
	CHECK(fb_checks - checked == 3u, "small: the LTDC check asked %u times, want once a buffer",
	      fb_checks - checked);
}

static void case_copy(void)
{
	/* a 132-byte pitch (not a multiple of the 8-byte bus), then a buffer
	 * the LTDC is not allowed to fetch */
	static uint32_t pix[24][33];
	struct board_window ws[2] = {
		{
			.phys = 0x98000000u,
			.cpu = pix,
			.w = 32,
			.h = 24,
			.stride = sizeof(pix[0]),
			.format = GLES_NATIVE_FORMAT_XRGB8888,
		},
		{
			.phys = REFUSED_PHYS,
			.cpu = pix,
			.w = 32,
			.h = 24,
			.stride = 32 * 4,
			.format = GLES_NATIVE_FORMAT_XRGB8888,
		},
	};
	unsigned int before = copies, checked = fb_checks;

	cases_run++;
	for (int f = 0; f < 8; f++) {
		const struct board_window *w = &ws[f / 4];

		for (int y = 0; y < 24; y++) {
			for (int x = 0; x < 32; x++) {
				pix[y][x] = 0xff000000u | (uint32_t)(f << 16 | y << 8 | x);
			}
		}
		copy_win = w;
		copy_seen_at_reload = false;
		one_show("copy", w, FB_PHYS, scanning);
		copy_win = NULL;
		CHECK(copy_seen_at_reload, "copy %d: the driver's buffer at the reload is not the window",
		      f);
	}
	CHECK(copies - before == 8u, "copy: %u copies counted, want 8", copies - before);
	CHECK(fb_checks - checked == 1u, "copy: the LTDC check asked %u times, want once (the refused buffer)",
	      fb_checks - checked);
}

/* periods per frame of a loop whose frame renders in d_us, then shows */
static double pace(const struct board_window *w, int64_t d_us, int frames)
{
	int64_t start;

	(void)board_show(w); /* aligned to a blanking */
	start = now_us;
	for (int i = 0; i < frames; i++) {
		now_us += d_us;
		(void)board_show(w);
	}
	return (double)(now_us - start) / ((double)frames * T_US);
}

static void case_pace(void)
{
	static uint32_t pix[24][33];
	struct board_window copy = {
		.phys = 0x98000000u,
		.cpu = pix,
		.w = 32,
		.h = 24,
		.stride = sizeof(pix[0]),
		.format = GLES_NATIVE_FORMAT_XRGB8888,
	};
	/* render time in tenths of T and the periods a frame takes: ceil */
	static const struct {
		int tenths;
		double periods;
	} rows[] = { { 3, 1.0 }, { 9, 1.0 }, { 15, 2.0 }, { 25, 3.0 } };

	cases_run++;
	for (size_t i = 0; i < ARRAY_SIZE(rows); i++) {
		double got = pace(&copy, (int64_t)rows[i].tenths * T_US / 10, 60);

		printf("pace: draw %.1f T -> %.2f periods/frame (%.1f ms at 60 Hz)\n",
		       rows[i].tenths / 10.0, got, got * T_US / 1000.0);
		CHECK(got > rows[i].periods - 0.005 && got < rows[i].periods + 0.005,
		      "draw %.1f T: %.2f periods/frame, want %.2f", rows[i].tenths / 10.0, got,
		      rows[i].periods);
	}
}

int main(void)
{
	static void (*const cases[])(void) = { case_in_place, case_small_ring, case_copy,
						case_pace };

	for (size_t i = 0; i < ARRAY_SIZE(cases); i++) {
		cases[i]();
	}
	CHECK(cases_run == (int)ARRAY_SIZE(cases), "%d of %zu cases ran", cases_run,
	      ARRAY_SIZE(cases));
	free(win.cpu);
	printf("stm32mp2_show_model: %d checks, %d failed\n", checks, failed);
	return failed == 0 ? 0 : 1;
}
