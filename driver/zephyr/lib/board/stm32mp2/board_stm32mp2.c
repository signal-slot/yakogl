/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/*
 * The board layer on the STM32MP257F-DK's A35 (yakogl_board.h;
 * CONFIG_YAKOGL_BOARD_STM32MP2; plans #322 and #353, issues #7 and #1281):
 *   window   with the display (CONFIG_YAKOGL_STM32MP2_DISPLAY: the LTDC,
 *            DSI, ADV7535 and I2C drivers and the path's power-on) and the
 *            Vivante driver: a block of the GPU carve-out (gc_render_alloc,
 *            Normal non-cacheable, identity-mapped below 4 GiB) of
 *            XRGB8888 rows at the LTDC's pitch, ROUND_UP(w * 4, 64)
 *            (docs/notes/stm32mp257f-dk-display-bringup.md, "GPU buffer
 *            format"), 4 KiB aligned as gc_triangle's scan-out buffer, and
 *            allowed for the LTDC master (stm32_ltdc_board_fb_check,
 *            "Framebuffer memory and bus-master access"). A stride wider
 *            than w * 4 makes the window GLES_NATIVE_WINDOW_SCANOUT, as on
 *            the i.MX8MP. Without the display, or with its LTDC device not
 *            ready, board_window() refuses (-ENOTSUP), as before.
 *   screen   LTDC -> DSI -> ADV7535 -> HDMI through the LTDC driver
 *            (yakogl_drv/stm32_ltdc.h). board_window() brings the chain up
 *            (display_blanking_off), once the window is allocated and has
 *            passed its LTDC check, so that no show's time has the bring-up
 *            or its console lines in it. The driver's frame buffer, which the
 *            chain comes up scanning, is zeroed first (black, not old
 *            memory). A bring-up that fails prints its chain line and leaves
 *            the window as it is: a show with the chain down tries again.
 *            From board_window() on the LTDC reads memory, shown or not.
 *            A show has two in-place paths, one repeat rule for both, and a
 *            fallback:
 *            - a window (or a part of it) of the mode's width at the
 *              chain's pitch, with the mode's height of rows of this
 *              layer's window from its first row on, or any other buffer of
 *              exactly the mode's size at that pitch the LTDC may read (the
 *              two buffers EGL adds to a mode-sized window's ring, checked
 *              once each): stm32_ltdc_set_fb() points the full-screen layer
 *              at it. board_window() allocates the board's second buffer
 *              for a window of the mode's size too;
 *            - a window smaller than the mode (glmark2's 800x600 on the
 *              1920x1080 mode): board_window() allocates two window
 *              buffers, the one it hands out and the board's second, and a
 *              show points the layer at the buffer just rendered with its
 *              own size and pitch (stm32_ltdc_set_window(), the LTDC's
 *              layer window at the screen's top left with the background
 *              outside it, taken with set_fb's reload). EGL double-buffers
 *              such a window (its pitch is w * 4): it presents the buffers
 *              of its ring in turn and draws into the one the display gave
 *              up two presents ago, so the GPU never renders into the
 *              buffer scanned. Its ring buffers are scanned once the LTDC's
 *              RIF and RISAF checks passed for them (a few, checked once
 *              each);
 *            - on either in-place path, a buffer shown twice in a row is
 *              rendered in place (a single-buffered window): from then on it
 *              is copied into the board's second buffer, or into the
 *              driver's when the second is the one scanned, until another
 *              buffer is shown, so the GPU's next frame does not go into the
 *              scanned buffer (only the frame drawn before the repeat was
 *              seen could). A window taller than the mode (split into parts)
 *              has no second buffer: its repeated part goes into the
 *              driver's each time;
 *            - any other window is copied into the driver's own frame
 *              buffer (the fallback, counted: board_show_copied) and the
 *              full-screen layer pointed back at it.
 *            Either way the show is the vblank reload set_fb waits for: one
 *            frame boundary per show, and no further frame wait (a second
 *            one, stm32_ltdc_wait_frame, made a frame that renders in under
 *            two periods take three: docs/notes/stm32mp257f-dk-glmark2.md
 *            6.3, and the copy of a window into the driver's buffer took a
 *            period of its own, P1 there). When set_fb returns the LTDC has
 *            taken the new address at the vertical blanking, so a buffer
 *            shown before is no longer fetched and the GPU may render into
 *            it; the shown one is scanned from the next frame's first line.
 *            The show's time (the cycle counter) is printed at the first
 *            show and then every MP2_SHOW_TIME_EVERY shows. host/show_model.c
 *            pins the paths. Without the display, -ENOTSUP, as before.
 *   record   the yk-record line on USART2 (common/record.c)
 *   watchdog OP-TEE's arm,smc-wdt, armed at boot by stm32mp2_wdog.c
 *            (its "gc_wdog_arm: armed" line), and the layer's lifetime
 *            (CONFIG_YAKOGL_STM32MP2_LIFETIME_S)
 *   reset    mp2_reset_to_linux(): PSCI SYSTEM_RESET, back into ST's Linux
 */
#include <zephyr/kernel.h>
#include <zephyr/device.h>
#include <zephyr/devicetree.h>
#include <zephyr/sys/printk.h>
#include <zephyr/sys/util.h>
#include <errno.h>
#include <string.h>

#include "yakogl_board.h"
#include "board_internal.h"
#include "stm32mp2.h"

#if defined(CONFIG_YAKOGL_STM32MP2_DISPLAY) && defined(CONFIG_YAKOGL_DRV_GPU_VIVANTE) &&      \
	DT_HAS_COMPAT_STATUS_OKAY(yakogl_stm32_ltdc)
#define MP2_SCREEN 1
#include <zephyr/drivers/display.h>
#include <zephyr/sys/barrier.h>
#include <EGL/eglplatform.h>
#include <yakogl_drv/stm32_ltdc.h>
#include "gc_render.h"
#else
#define MP2_SCREEN 0
#endif

BUILD_ASSERT(IS_ENABLED(CONFIG_YAKOGL_STM32MP2_WDOG),
	     "a board-layer image on the DK runs under OP-TEE's watchdog");

#if MP2_SCREEN
/* The LTDC's line alignment (the driver's ltdc_pitch, ip/stm32_ltdc.rs) and
 * the pixel engine's. */
#define MP2_PITCH_ALIGN 64u
/* gc_triangle's scan-out buffer alignment, kept for the window. */
#define MP2_WINDOW_ALIGN 4096u
/* The LTDC's bus width on the MP25 (GC2R: 8 bytes): a layer's address and
 * pitch are multiples of it (ip/stm32_ltdc.rs set_fb, set_window). */
#define MP2_BUS_ALIGN 8u

static const struct device *ltdc_dev(void)
{
	return DEVICE_DT_GET_ONE(yakogl_stm32_ltdc);
}

/* The layer was pointed at a window or the driver's buffer at least once. */
static bool s_shown;
/* The in-place path's line was printed (once). */
static bool s_in_place_noted;
/* The window board_window() made: a show scans the mode's rows inside it in
 * place with no further check (a buffer outside it: scan_refusal). */
static uintptr_t s_win_phys;
static size_t s_win_bytes;
/* The board's second window buffer, s_win_bytes after the window (0: the
 * window is wider or taller than the mode). */
static uintptr_t s_back_phys;
static void *s_back_cpu;
/* The window is smaller than the mode: shown through the layer window. */
static bool s_small;
/* What the LTDC scans: the buffer last given to set_fb (0 the driver's). */
static uint64_t s_scanned;
/* A buffer shown twice in a row: rendered in place, copied until a show of
 * another buffer says the renderer rotates its buffers again. */
static uintptr_t s_single;
/* The layer window set last (w 0: the full-screen layer configure set). */
static uint32_t s_layer_w, s_layer_h, s_layer_pitch;

/* Buffers outside the window the LTDC's RIF and RISAF checks passed or
 * refused (EGL's ring), each checked once; a buffer past the table is
 * copied. */
#define MP2_CHECKED_MAX 8
static struct {
	uint64_t phys;
	size_t bytes;
	bool ok;
} s_checked[MP2_CHECKED_MAX];
static unsigned int s_n_checked;

/* The show's time, printed at the first show and then every
 * MP2_SHOW_TIME_EVERY shows (the mean and the worst of those). */
#define MP2_SHOW_TIME_EVERY 600u
static uint64_t s_show_sum, s_show_max;
static uint32_t s_show_n, s_show_flips, s_show_copies;

/* Why the LTDC does not scan this buffer in place, NULL when it may. */
static const char *scan_refusal(uint64_t phys, size_t bytes)
{
	static const char *const refused = "the LTDC may not read this buffer";
	/* the board's last buffer: the second one, or the window without it */
	uint64_t last = s_back_phys != 0u ? s_back_phys : s_win_phys;

	if (phys >= s_win_phys && phys + bytes <= last + s_win_bytes) {
		return NULL; /* the window and the second buffer, checked together */
	}
	for (unsigned int i = 0; i < s_n_checked; i++) {
		if (s_checked[i].phys == phys && s_checked[i].bytes == bytes) {
			return s_checked[i].ok ? NULL : refused;
		}
	}
	if (s_n_checked == MP2_CHECKED_MAX) {
		return "the table of checked buffers is full";
	}
	s_checked[s_n_checked].phys = phys;
	s_checked[s_n_checked].bytes = bytes;
	/* inside a show: a check that passes must print nothing */
	s_checked[s_n_checked].ok = stm32_ltdc_board_fb_check_quiet(phys, bytes) == 0;
	return s_checked[s_n_checked++].ok ? NULL : refused;
}

/* Why a layer of this window's size and pitch cannot scan its buffer, NULL
 * when it can. */
static const char *layer_refusal(const struct board_window *win)
{
	if (win->stride < win->w * 4u) {
		return "a pitch shorter than the window's row";
	}
	if (win->stride % MP2_BUS_ALIGN != 0u || win->phys % MP2_BUS_ALIGN != 0u) {
		return "a misaligned address or pitch";
	}
	return scan_refusal(win->phys, (size_t)win->stride * win->h);
}

/* The layer window for the next set_fb: w x h at pitch, or the full screen
 * (the mode's size at the chain's pitch) as configure left it. */
static int layer_window(const struct device *dev, const struct stm32_ltdc_fb *fb, uint32_t w,
			uint32_t h, uint32_t pitch)
{
	bool full = w == fb->width && h == fb->height && pitch == fb->pitch;
	int rc;

	if (full ? s_layer_w == 0u
		 : (w == s_layer_w && h == s_layer_h && pitch == s_layer_pitch)) {
		return 0;
	}
	rc = stm32_ltdc_set_window(dev, w, h, pitch);
	if (rc != 0) {
		printk("board: stm32_ltdc_set_window(%ux%u, pitch %u): %d\n", w, h, pitch, rc);
		return rc;
	}
	s_layer_w = full ? 0u : w;
	s_layer_h = full ? 0u : h;
	s_layer_pitch = full ? 0u : pitch;
	return 0;
}

static void chain_failed(const struct stm32_ltdc_status *st)
{
	if (st != NULL) {
		printk("board: display chain: step %u err %d\n", st->step, st->err);
	}
}

/* The chain up, if it is not: the driver's buffer `fb`, which it comes up
 * scanning, black over the whole mode first. 0, or -ENODEV with the chain's
 * line printed. */
static int chain_up(const struct device *dev, const struct stm32_ltdc_fb *fb)
{
	const struct stm32_ltdc_status *st = stm32_ltdc_status(dev);
	int rc;

	if (st == NULL) {
		return -ENODEV;
	}
	if (st->on) {
		return 0;
	}
	memset(fb->virt, 0, (size_t)fb->pitch * fb->height);
	barrier_dsync_fence_full();
	rc = display_blanking_off(dev);
	if (rc != 0) {
		chain_failed(st);
		return -ENODEV;
	}
	printk("board: display %ux%u pitch %u, pixel clock %u Hz\n", fb->width, fb->height,
	       fb->pitch, st->pixel_clock_hz);
	return 0;
}

static void copy_rows(void *dst, uint32_t dst_pitch, const struct board_window *win)
{
	for (uint32_t y = 0; y < win->h; y++) {
		memcpy((uint8_t *)dst + (size_t)y * dst_pitch,
		       (const uint8_t *)win->cpu + (size_t)y * win->stride, (size_t)win->w * 4u);
	}
}

static void show_time(uint64_t cycles, bool copied)
{
	static bool first_printed;
	uint64_t hz;

	s_show_sum += cycles;
	s_show_max = MAX(s_show_max, cycles);
	s_show_n++;
	if (copied) {
		s_show_copies++;
	} else {
		s_show_flips++;
	}
	if (first_printed && s_show_n < MP2_SHOW_TIME_EVERY) {
		return;
	}
	first_printed = true;
	hz = sys_clock_hw_cycles_per_sec();
	printk("board: show time: mean %llu us, worst %llu us over %u shows (%u in place, %u "
	       "copied)\n",
	       (unsigned long long)(s_show_sum * 1000000u / hz / s_show_n),
	       (unsigned long long)(s_show_max * 1000000u / hz), s_show_n, s_show_flips,
	       s_show_copies);
	s_show_sum = s_show_max = 0u;
	s_show_n = s_show_flips = s_show_copies = 0u;
}
#endif

int board_window(uint32_t w, uint32_t h, struct board_window *out)
{
	memset(out, 0, sizeof(*out));
#if MP2_SCREEN
	/* One window per run (yakogl_board.h); a sample splits it itself. */
	static bool taken;
	const struct device *gpu = DEVICE_DT_GET_ONE(vivante_gc);
	struct stm32_ltdc_fb fb;
	struct gc_bo bo;
	uint32_t stride;
	size_t bytes, alloc;
	bool pair;
	int rc, fb_rc;

	if (!device_is_ready(ltdc_dev())) {
		return -ENOTSUP;
	}
	if (w == 0u || h == 0u || w > 4096u || h > 4096u) {
		return -EINVAL;
	}
	if (taken) {
		return -ENOMEM;
	}
	if (!device_is_ready(gpu)) {
		return -ENODEV;
	}
	/* The window exists before EGL wraps it; gc_render_init is
	 * idempotent, eglInitialize calls it again through the OSAL. */
	rc = gc_render_init(gpu);
	if (rc != 0) {
		printk("board: gc_render_init: %d\n", rc);
		return -ENODEV;
	}
	stride = ROUND_UP(w * 4u, MP2_PITCH_ALIGN);
	bytes = (size_t)stride * h;
	/* A window that fits the mode gets two window buffers, the one handed
	 * out and the board's second (board_show's copy target for a buffer
	 * rendered in place); one smaller than the mode is scanned through the
	 * layer window. This call chooses the mode when it was not. */
	fb_rc = stm32_ltdc_framebuffer(ltdc_dev(), &fb);
	pair = fb_rc == 0 && fb.bpp == 4u && w <= fb.width && h <= fb.height;
	alloc = pair ? 2u * bytes : bytes;
	rc = gc_render_alloc(alloc, MP2_WINDOW_ALIGN, &bo);
	if (rc == 0 && bo.cpu == NULL) {
		rc = -EFAULT;
	}
	if (rc != 0) {
		printk("board: gc_render_alloc(%ux%u, stride %u%s): %d\n", w, h, stride,
		       pair ? ", two buffers" : "", rc);
		return -ENOMEM;
	}
	/* bo.phys is identity-mapped and below 4 GiB (gc_render.h): what the
	 * LTDC's L1CFBAR takes. The range must pass the LTDC master's RIF and
	 * RISAF4 checks, or the screen stays black with no error. */
	rc = stm32_ltdc_board_fb_check(bo.phys, alloc);
	if (rc != 0) {
		printk("board: the window at 0x%llx (%zu bytes) is not allowed for the LTDC: %d\n",
		       (unsigned long long)bo.phys, alloc, rc);
		gc_render_free(&bo);
		return -ENODEV;
	}
	taken = true;
	s_win_phys = (uintptr_t)bo.phys;
	s_win_bytes = bytes;
	if (pair) {
		s_back_phys = (uintptr_t)bo.phys + bytes;
		s_back_cpu = (uint8_t *)bo.cpu + bytes;
		s_small = w != fb.width || h != fb.height;
		printk("board: window %ux%u on the %ux%u mode: two buffers%s\n", w, h, fb.width,
		       fb.height, s_small ? ", scanned through the layer window" : "");
	}
	*out = (struct board_window){
		.phys = (uintptr_t)bo.phys,
		.cpu = bo.cpu,
		.w = w,
		.h = h,
		.stride = stride,
		.format = GLES_NATIVE_FORMAT_XRGB8888,
	};
	if (stride != w * 4u) {
		/* the LTDC scans this buffer at its own pitch: EGL must not
		 * double-buffer it */
		out->format |= GLES_NATIVE_WINDOW_SCANOUT;
	}
	printk("board: window %ux%u stride %u at 0x%llx\n", w, h, stride,
	       (unsigned long long)bo.phys);
	/* The chain now, not inside the first show. A failure has printed its
	 * line and the window stands: board_show() tries again. */
	if (fb_rc != 0) {
		/* no mode: the chain's own line says which step */
		chain_failed(stm32_ltdc_status(ltdc_dev()));
	} else if (fb.bpp == 4u) {
		(void)chain_up(ltdc_dev(), &fb);
	}
	return 0;
#else
	ARG_UNUSED(w);
	ARG_UNUSED(h);
	return -ENOTSUP;
#endif
}

int board_show(const struct board_window *win)
{
	board_first_frame();
#if MP2_SCREEN
	const struct device *dev = ltdc_dev();
	const struct stm32_ltdc_status *st;
	uint64_t t0;
	struct stm32_ltdc_fb fb;
	uint32_t lw, lh, lpitch;
	bool copied = false, in_place;
	const char *why = NULL; /* why the window is not scanned where it is */
	uint64_t scan;
	int rc;

	if (!device_is_ready(dev)) {
		return -ENOTSUP;
	}
	/* The mode (chosen at the first call) and the driver's own buffer. */
	rc = stm32_ltdc_framebuffer(dev, &fb);
	if (rc != 0) {
		printk("board: stm32_ltdc_framebuffer: %d\n", rc);
		return -ENODEV;
	}
	if (win->w > fb.width || win->h > fb.height ||
	    (win->format & GLES_NATIVE_WINDOW_BOTTOM_UP) != 0u || fb.bpp != 4u) {
		return -ENOTSUP;
	}
	st = stm32_ltdc_status(dev);
	if (st == NULL) {
		return -ENODEV;
	}
	/* board_window() brought the chain up; here only when it could not */
	rc = chain_up(dev, &fb);
	if (rc != 0) {
		return rc;
	}
	/* the show's time, from here: a bring-up is not a show's */
	t0 = k_cycle_get_64();
	in_place = win->w == fb.width && win->stride == fb.pitch && s_win_phys != 0u &&
		   win->phys >= s_win_phys &&
		   win->phys + (size_t)fb.height * fb.pitch <= s_win_phys + s_win_bytes;
	if (!in_place) {
		if (s_small) {
			why = layer_refusal(win);
		} else if (win->w != fb.width || win->stride != fb.pitch) {
			why = "not the mode's width at the LTDC's pitch";
		} else if (win->h != fb.height) {
			why = "not the mode's rows of the board's window";
		} else {
			/* a buffer of the mode's size outside the window: one of
			 * EGL's ring, flipped to like the window itself */
			why = layer_refusal(win);
			in_place = why == NULL;
		}
	}
	if (in_place) {
		/* the mode's width at the chain's pitch, with the mode's rows
		 * from the buffer's first row on: scanned in place (the flip
		 * keeps the chain's pitch and height) */
		scan = win->phys;
		lw = fb.width;
		lh = fb.height;
		lpitch = fb.pitch;
	} else if (why == NULL) {
		/* smaller than the mode: the layer window of the buffer's size
		 * and pitch */
		scan = win->phys;
		lw = win->w;
		lh = win->h;
		lpitch = win->stride;
	} else {
		/* the fallback: the window copied into the driver's buffer
		 * (Normal non-cacheable, so the barrier in set_fb is all the
		 * maintenance it needs), the rest of the screen kept */
		board_show_copied(win->w, win->h, why);
		copy_rows(fb.virt, fb.pitch, win);
		scan = 0u; /* the driver's own buffer */
		lw = fb.width;
		lh = fb.height;
		lpitch = fb.pitch;
		copied = true;
	}
	/* The repeat rule of both in-place paths (`why` is NULL on them). */
	if (why == NULL) {
		if (win->phys != s_single && win->phys != s_scanned) {
			s_single = 0u; /* another buffer: the renderer rotates */
		}
		if (win->phys == s_single || win->phys == s_scanned) {
			/* shown twice in a row (and again since, with no other
			 * buffer between): the GPU renders into it in place, so it
			 * is not scanned; its rows go into the buffer of the
			 * board's two that the LTDC does not scan */
			s_single = win->phys;
			if (s_back_phys != 0u && s_scanned != s_back_phys &&
			    (size_t)win->stride * win->h <= s_win_bytes) {
				board_show_copied(win->w, win->h,
						  "rendered in place; copied into the second buffer");
				copy_rows(s_back_cpu, win->stride, win);
				scan = s_back_phys;
			} else {
				board_show_copied(win->w, win->h,
						  "rendered in place; copied into the driver's buffer");
				copy_rows(fb.virt, fb.pitch, win);
				scan = 0u;
				lpitch = fb.pitch;
			}
			copied = true;
		}
	}
	if (!copied && !s_in_place_noted) {
		s_in_place_noted = true;
		printk("board: the window is scanned in place (no copy)\n");
	}
	/* The window the layer scans, taken with the reload below. */
	rc = layer_window(dev, &fb, lw, lh, lpitch);
	if (rc != 0) {
		return rc == -ENODEV ? -ENODEV : -EIO;
	}
	/* The present: the layer's address, taken by the LTDC at the vertical
	 * blanking (the one frame boundary of this show). No frame is waited
	 * for after it: the buffer shown before is no longer fetched once the
	 * reload is taken. */
	rc = stm32_ltdc_set_fb(dev, scan);
	if (rc != 0) {
		printk("board: stm32_ltdc_set_fb(0x%llx): %d\n", (unsigned long long)scan, rc);
		return rc == -ENODEV ? -ENODEV : -EIO;
	}
	s_scanned = scan;
	show_time(k_cycle_get_64() - t0, copied);
	if (!s_shown) {
		s_shown = true;
		printk("board: the LTDC scans 0x%llx\n", (unsigned long long)st->fb_phys);
	}
	return 0;
#else
	ARG_UNUSED(win);
	return -ENOTSUP;
#endif
}

/* The DK has no word that outlives the reset for a runner to write (the
 * i.MX8MP reads its SNVS LPGPR, imx8mp/gc_result.c), and the GCNANOULTRA31_VIP2
 * has no performance-counter page to select: the GM PERF page is glmark2's
 * software record (gm_perf_page.h), asked for by YK_RECORD_PERF_SEL | page.
 * So the selector is the image's (CONFIG_YAKOGL_STM32MP2_SELECTOR, -1 by
 * default: none). */
int board_selector(void)
{
	return CONFIG_YAKOGL_STM32MP2_SELECTOR;
}

void board_sink_store(const uint32_t w[4])
{
	ARG_UNUSED(w); /* the UART line is the sink */
}

FUNC_NORETURN void board_reset(void)
{
	mp2_reset_to_linux("board: run over");
}
