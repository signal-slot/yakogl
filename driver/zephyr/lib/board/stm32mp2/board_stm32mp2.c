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
 *            (yakogl_drv/stm32_ltdc.h). The first show brings the chain up
 *            (display_blanking_off). A buffer of at most the mode's size
 *            that the LTDC can fetch (pitch and address multiples of its
 *            bus width, below 4 GiB, inside this layer's window or allowed
 *            by stm32_ltdc_board_fb_check, asked once per buffer) is
 *            scanned in place: stm32_ltdc_set_window() gives the layer a
 *            window of the buffer's w x h at its stride at the screen's top
 *            left (the background colour around it; the mode's own layer
 *            for a buffer of the mode's size at the chain's pitch), and
 *            stm32_ltdc_set_fb() points it at the buffer, both taken at one
 *            vertical blanking. That is the 800x600 glmark2 window on the
 *            1080p mode: the two flipped buffers are EGL's (a window EGL
 *            double-buffers, presented through yakogl_zephyr_present, its
 *            ring of three: the one shown, the one the GPU renders into,
 *            the one given up), or the two parts of a window a sample
 *            splits itself. Any other window is copied into the driver's
 *            own frame buffer (the fallback, counted: board_show_copied)
 *            and the layer pointed back at it with the mode's layer
 *            window. Either way the show is the vblank reload set_fb
 *            waits for: one frame boundary per show, and no further frame
 *            wait (a second one, stm32_ltdc_wait_frame, made a frame that
 *            renders in under two periods take three:
 *            docs/notes/stm32mp257f-dk-glmark2.md 6.3; the copy of the
 *            800x600 window, longer than a period, pushed the reload to
 *            the second blanking: 6.7, P1). When set_fb returns the LTDC
 *            has taken the new address at the vertical blanking, so a
 *            buffer shown before is no longer fetched and the GPU may
 *            render into it; the shown one is scanned from the next
 *            frame's first line. board_show's own time is printed at show
 *            128, 256, 512, ... (mean and worst since the line before).
 *            host/show_model.c pins both paths. Without the display,
 *            -ENOTSUP, as before.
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

static const struct device *ltdc_dev(void)
{
	return DEVICE_DT_GET_ONE(yakogl_stm32_ltdc);
}

/* The layer was pointed at a window or the driver's buffer at least once. */
static bool s_shown;
/* The in-place path's line was printed (once). */
static bool s_in_place_noted;
/* The window board_window() made (checked for the LTDC there). */
static uintptr_t s_win_phys;
static size_t s_win_bytes;

/* The layer window the LTDC scans through (stm32_ltdc_set_window): 0 x 0 is
 * the chain's own layer, the mode at its pitch, which the chain comes up
 * with; else a shown buffer's w x h at its stride, at the screen's top left. */
static uint32_t s_layer_w, s_layer_h, s_layer_pitch;

/* Buffers outside board_window()'s that stm32_ltdc_board_fb_check() was
 * asked about: EGL's own colour buffers of a double-buffered window (two
 * or three besides the window's, src/gl/egl.rs window_buffers_ready), shown
 * through yakogl_zephyr_present (common/board.c). Asked once per buffer, as
 * the check prints a line. */
#define MP2_CHECKED_MAX 4
static struct {
	uintptr_t phys;
	size_t bytes;
	bool ok;
} s_checked[MP2_CHECKED_MAX];
static unsigned int s_checked_n, s_checked_next;

/* board_show's own time (k_cycle_get_64), the reload wait included, printed
 * at show 128, 256, 512, ...: the mean and the worst since the line before,
 * and how those shows went. In place it is the wait for the next blanking,
 * under one period; a copy that takes more than the time to the blanking
 * pushes it past one. The chain's bring-up (the first show) is not in it. */
static uint32_t s_shows, s_report_at = 128u, s_report_from = 1u;
static uint64_t s_cyc_sum, s_cyc_max;
static uint32_t s_n_in_place, s_n_copied;
#endif

int board_window(uint32_t w, uint32_t h, struct board_window *out)
{
	memset(out, 0, sizeof(*out));
#if MP2_SCREEN
	/* One window per run (yakogl_board.h); a sample splits it itself. */
	static bool taken;
	const struct device *gpu = DEVICE_DT_GET_ONE(vivante_gc);
	struct gc_bo bo;
	uint32_t stride;
	size_t bytes;
	int rc;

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
	rc = gc_render_alloc(bytes, MP2_WINDOW_ALIGN, &bo);
	if (rc == 0 && bo.cpu == NULL) {
		rc = -EFAULT;
	}
	if (rc != 0) {
		printk("board: gc_render_alloc(%ux%u, stride %u): %d\n", w, h, stride, rc);
		return -ENOMEM;
	}
	/* bo.phys is identity-mapped and below 4 GiB (gc_render.h): what the
	 * LTDC's L1CFBAR takes. The range must pass the LTDC master's RIF and
	 * RISAF4 checks, or the screen stays black with no error. */
	rc = stm32_ltdc_board_fb_check(bo.phys, bytes);
	if (rc != 0) {
		printk("board: the window at 0x%llx (%zu bytes) is not allowed for the LTDC: %d\n",
		       (unsigned long long)bo.phys, bytes, rc);
		gc_render_free(&bo);
		return -ENODEV;
	}
	taken = true;
	s_win_phys = (uintptr_t)bo.phys;
	s_win_bytes = bytes;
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
	return 0;
#else
	ARG_UNUSED(w);
	ARG_UNUSED(h);
	return -ENOTSUP;
#endif
}

#if MP2_SCREEN
/* Whether the LTDC may fetch [phys, phys + bytes): inside board_window()'s
 * window (checked there), or a buffer stm32_ltdc_board_fb_check() allowed. */
static bool ltdc_may_scan(uintptr_t phys, size_t bytes)
{
	unsigned int k;
	int rc;

	if (s_win_phys != 0u && phys >= s_win_phys && phys + bytes <= s_win_phys + s_win_bytes) {
		return true;
	}
	for (k = 0; k < s_checked_n; k++) {
		if (s_checked[k].phys == phys && s_checked[k].bytes == bytes) {
			return s_checked[k].ok;
		}
	}
	rc = stm32_ltdc_board_fb_check(phys, bytes);
	k = s_checked_n < MP2_CHECKED_MAX ? s_checked_n++ : s_checked_next++ % MP2_CHECKED_MAX;
	s_checked[k].phys = phys;
	s_checked[k].bytes = bytes;
	s_checked[k].ok = rc == 0;
	return rc == 0;
}

/* Point the layer window at w x h at `pitch` (0 x 0: the chain's own
 * layer), when it is not that already. Taken at the next set_fb. */
static int layer_window(const struct device *dev, uint32_t w, uint32_t h, uint32_t pitch)
{
	int rc;

	if (w == s_layer_w && h == s_layer_h && pitch == s_layer_pitch) {
		return 0;
	}
	rc = stm32_ltdc_set_window(dev, w, h, pitch);
	if (rc == 0) {
		s_layer_w = w;
		s_layer_h = h;
		s_layer_pitch = pitch;
	}
	return rc;
}

static void show_time(uint64_t cyc, bool in_place)
{
	s_shows++;
	s_cyc_sum += cyc;
	s_cyc_max = MAX(s_cyc_max, cyc);
	if (in_place) {
		s_n_in_place++;
	} else {
		s_n_copied++;
	}
	if (s_shows != s_report_at) {
		return;
	}
	printk("board: board_show %u-%u: mean %llu us, worst %llu us; %u in place, %u copied\n",
	       s_report_from, s_shows,
	       (unsigned long long)k_cyc_to_us_floor64(s_cyc_sum / (s_shows - s_report_from + 1u)),
	       (unsigned long long)k_cyc_to_us_floor64(s_cyc_max), s_n_in_place, s_n_copied);
	s_report_from = s_shows + 1u;
	s_report_at = s_report_at < (1u << 30) ? s_report_at * 2u : s_report_at;
	s_cyc_sum = 0u;
	s_cyc_max = 0u;
	s_n_in_place = 0u;
	s_n_copied = 0u;
}
#endif

int board_show(const struct board_window *win)
{
	board_first_frame();
#if MP2_SCREEN
	const struct device *dev = ltdc_dev();
	const struct stm32_ltdc_status *st;
	struct stm32_ltdc_fb fb;
	uint64_t t0 = k_cycle_get_64();
	bool timed = true;
	bool in_place;
	uint64_t scan;
	size_t bytes;
	uint32_t bus;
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
	if (win->w == 0u || win->h == 0u || win->w > fb.width || win->h > fb.height ||
	    (win->format & GLES_NATIVE_WINDOW_BOTTOM_UP) != 0u || fb.bpp != 4u) {
		return -ENOTSUP;
	}
	st = stm32_ltdc_status(dev);
	if (st == NULL) {
		return -ENODEV;
	}
	if (!st->on) {
		rc = display_blanking_off(dev);
		if (rc != 0) {
			printk("board: display chain: step %u err %d\n", st->step, st->err);
			return -ENODEV;
		}
		printk("board: display %ux%u pitch %u, pixel clock %u Hz\n", fb.width, fb.height,
		       fb.pitch, st->pixel_clock_hz);
		/* the chain came up with its own layer */
		s_layer_w = 0u;
		s_layer_h = 0u;
		s_layer_pitch = 0u;
		timed = false;
	}
	/* In place: any buffer of at most the mode's size whose rows the LTDC
	 * can fetch (pitch and address multiples of its bus width, below
	 * 4 GiB, allowed for its master), scanned through a layer window of the
	 * buffer's w x h at its stride at the screen's top left, the
	 * background colour around it (stm32_ltdc_set_window; the mode's own
	 * layer when it is the mode's size at the chain's pitch). The window
	 * and the address are taken at the same vertical blanking. */
	bus = st->ltdc.bus_bytes != 0u ? st->ltdc.bus_bytes : 8u;
	bytes = (size_t)(win->h - 1u) * win->stride + (size_t)win->w * 4u;
	in_place = win->stride >= win->w * 4u && win->stride % bus == 0u && win->phys % bus == 0u &&
		   (uint64_t)win->phys + bytes <= (1ull << 32) && ltdc_may_scan(win->phys, bytes);
	if (in_place) {
		if (win->w == fb.width && win->h == fb.height && win->stride == fb.pitch) {
			rc = layer_window(dev, 0u, 0u, 0u);
		} else {
			rc = layer_window(dev, win->w, win->h, win->stride);
		}
		in_place = rc == 0;
	}
	if (in_place) {
		scan = win->phys;
		if (!s_in_place_noted) {
			s_in_place_noted = true;
			printk("board: the window is scanned in place (no copy)\n");
		}
	} else {
		/* the fallback: the chain's own layer, the window copied into
		 * the driver's buffer (Normal non-cacheable, so the barrier in
		 * set_fb is all the maintenance it needs), the rest of the
		 * screen kept */
		rc = layer_window(dev, 0u, 0u, 0u);
		if (rc != 0) {
			printk("board: stm32_ltdc_set_window(the mode): %d\n", rc);
			return rc == -ENODEV ? -ENODEV : -EIO;
		}
		board_show_copied(win->w, win->h, "a buffer the LTDC cannot scan as it is");
		for (uint32_t y = 0; y < win->h; y++) {
			memcpy((uint8_t *)fb.virt + (size_t)y * fb.pitch,
			       (const uint8_t *)win->cpu + (size_t)y * win->stride,
			       (size_t)win->w * 4u);
		}
		scan = 0u; /* the driver's own buffer */
	}
	/* The present: the layer's address (and window), taken by the LTDC at
	 * the vertical blanking (the one frame boundary of this show). No
	 * frame is waited for after it: the buffer shown before is no longer
	 * fetched once the reload is taken, so the GPU may render into it. */
	rc = stm32_ltdc_set_fb(dev, scan);
	if (rc != 0) {
		printk("board: stm32_ltdc_set_fb(0x%llx): %d\n", (unsigned long long)scan, rc);
		return rc == -ENODEV ? -ENODEV : -EIO;
	}
	if (!s_shown) {
		s_shown = true;
		printk("board: the LTDC scans 0x%llx\n", (unsigned long long)st->fb_phys);
	}
	if (timed) {
		show_time(k_cycle_get_64() - t0, in_place);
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
