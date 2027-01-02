/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/*
 * show_model: driver/zephyr/lib/board/stm32mp2/board_stm32mp2.c, compiled
 * unchanged, against a fake LTDC on a simulated clock (plan #375, item
 * p8-present-wait; docs/notes/stm32mp257f-dk-glmark2.md 6.3), with
 * display_power_mp2.c, also unchanged, as its board hooks over a fake of the
 * crate's soc::stm32mp2::display C ABI that logs as the crate does.
 *
 * The fake implements yakogl_drv/stm32_ltdc.h the way the driver behaves
 * (display_yakogl_stm32_ltdc.c over driver/rust/src/ip/stm32_ltdc.rs):
 * the display period is T and every vertical blanking is at a multiple of
 * T. stm32_ltdc_set_fb() writes the address and waits for the reload,
 * which the LTDC takes at the next vertical blanking: it returns there,
 * with that address scanned from then on. stm32_ltdc_wait_frame() waits for
 * the next frame event, a whole frame after the reload. The fake counts
 * both.
 *
 * Checked at board_window(), in every run: the chain is on when it returns,
 * brought up once, and the driver's buffer, which the run filled with old
 * bytes, was zero over the whole mode at that moment with a barrier issued
 * after the zeros; no show brings it up again.
 *
 * Checked, per show:
 *   - in place (a window of the mode's width at the chain's pitch, split
 *     into two parts as a sample double-buffers it): one set_fb, one reload
 *     wait, no frame wait; on return the LTDC scans the part shown and no
 *     longer the part shown before (the GPU may render into it), and the
 *     return is at the first vertical blanking after the call;
 *   - the copy path (a window of another width): the same, with the
 *     window's rows in the driver's buffer before the reload and the copy
 *     counted (board_show_copied);
 * and the pace: a frame that renders in D takes ceil(D / T) periods (one
 * frame boundary per show), so D = 0.3 T is 1 period and D = 1.5 T is 2 (a
 * second, full-frame wait made them 2 and 3: glmark2's 50 ms at 60 Hz).
 *
 * With the argument "window" (a second run: board_window() makes one window
 * per run), a window smaller than the mode (glmark2's 800x600 on 1920x1080,
 * docs/notes/stm32mp257f-dk-glmark2.md P1), shown the way EGL shows it: a
 * ring of three buffers, the window's and two of the carve-out, presented
 * in turn. Checked, per show: the same one set_fb, one reload wait and no
 * frame wait, the LTDC scanning the buffer shown through a layer window of
 * its size and pitch taken with that reload, nothing copied, each ring
 * buffer's LTDC check made once (the carve-out's blocks are aligned to what
 * was asked and no further, 64 bytes for EGL's, and the check is the
 * driver's rule, soc/stm32mp2/display.rs fb_check); a buffer shown twice in a row (rendered in
 * place) copied into the board's second buffer, or into the driver's when
 * the second is scanned, never scanned itself; a buffer the LTDC may not
 * scan copied with the full-screen layer back; and the pace of the flips.
 *
 * With the argument "mode" (a third run), a window of the mode's size (a
 * 1920x1080 window on 1920x1080) in the same ring of three. Checked, per
 * show: one set_fb, one reload wait and no frame wait, the full-screen layer
 * on the buffer shown, nothing copied, each buffer EGL added checked once;
 * the board's window and a ring buffer, each shown twice in a row, copied as
 * in the "window" run and the rotation scanned in place again after them;
 * a ring buffer the LTDC may not scan copied into the driver's buffer, and
 * the others still scanned in place after it.
 *
 * The console, which is polled on the board: the RIF report at boot and the
 * check of board_window()'s buffers are printed; the shows that check EGL's
 * two buffers print nothing; a buffer refused inside a show (its range, or a
 * RIF entry) prints the range and what refused it.
 *
 * With the argument "fail" (a fourth run), a chain that does not come up
 * twice: board_window() prints the chain's line and still returns the window,
 * the first show tries again, fails and flips nothing, and the second brings
 * the chain up (the buffer zeroed at each try) and is scanned in place.
 *
 * With the argument "nomode" (a fifth run), a chain that cannot choose its
 * mode at board_window(): the chain's line, the window returned with one
 * buffer, no bring-up; the first show brings the chain up and copies the
 * window (made without a mode, it has no layer window).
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

#include "stm32mp2_display.h"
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

/* What was printed since hush(), and in how many calls. */
static char said[8192];
static size_t said_len;
static unsigned int printks;

static void hush(void)
{
	said[0] = '\0';
	said_len = 0u;
	printks = 0u;
}

void printk(const char *fmt, ...)
{
	va_list ap;
	int n;

	va_start(ap, fmt);
	printf("  | ");
	vprintf(fmt, ap);
	va_end(ap);
	va_start(ap, fmt);
	n = vsnprintf(said + said_len, sizeof(said) - said_len, fmt, ap);
	va_end(ap);
	if (n > 0) {
		said_len = MIN(said_len + (size_t)n, sizeof(said) - 1u);
	}
	printks++;
}

/* display_power_mp2.c's SYS_INIT (shim/zephyr/kernel.h) */
extern int (*const model_display_power_init_fn)(void);
#define model_display_power_init() model_display_power_init_fn()

/* ---- the devices and the board layer's other files ------------------------- */

const struct device model_dev_yakogl_stm32_ltdc = { "ltdc" };
const struct device model_dev_vivante_gc = { "gpu" };

bool device_is_ready(const struct device *d)
{
	return d != NULL;
}

static unsigned int copies;
static const char *copy_why = ""; /* the last copy's reason */
#define WHY_PITCH   "not the mode's width at the LTDC's pitch"
#define WHY_ROWS    "not the mode's rows of the board's window"
#define WHY_ALIGN   "a misaligned address or pitch"
#define WHY_REFUSED "the LTDC may not read this buffer"
#define WHY_FULL    "the table of checked buffers is full"
#define WHY_SINGLE_BACK "rendered in place; copied into the second buffer"
#define WHY_SINGLE_DRV  "rendered in place; copied into the driver's buffer"
#define CHECK_WHY(what, want)                                                  \
	CHECK(strcmp(copy_why, want) == 0, "%s: copied as \"%s\", want \"%s\"",   \
	      what, copy_why, want)
void board_show_copied(uint32_t w, uint32_t h, const char *why)
{
	(void)w;
	(void)h;
	copy_why = why;
	copies++;
}

FUNC_NORETURN void mp2_reset_to_linux(const char *why)
{
	printf("stm32mp2_show_model: reset (%s)\n", why);
	exit(1);
}

/* ---- the GPU carve-out: the heap, at the glmark2 overlay's address ----------- */

#define WIN_PHYS 0xb0000000ull
static uint64_t next_phys = WIN_PHYS;

int gc_render_init(const struct device *dev)
{
	return dev != NULL ? 0 : -ENODEV;
}

/* One arena: a buffer's CPU address is its physical one's offset in it. */
#define ARENA_BYTES (1u << 20)
static uint8_t *arena;

/* A block is aligned to `align` and to no more: a base that also met
 * 2 * align would hide a caller that relies on it. */
int gc_render_alloc(size_t size, size_t align, struct gc_bo *out)
{
	memset(out, 0, sizeof(*out));
	if (align == 0u || (align & (align - 1u)) != 0u) {
		return -EINVAL;
	}
	next_phys = ROUND_UP(next_phys, (uint64_t)align);
	if (next_phys % (2u * (uint64_t)align) == 0u) {
		next_phys += align;
	}
	if (arena == NULL) {
		arena = calloc(1, ARENA_BYTES);
	}
	if (arena == NULL || next_phys - WIN_PHYS + size > ARENA_BYTES) {
		return -ENOMEM;
	}
	out->cpu = arena + (next_phys - WIN_PHYS);
	out->phys = next_phys;
	out->size = size;
	next_phys += size;
	return 0;
}

void gc_render_free(struct gc_bo *bo)
{
	bo->cpu = NULL; /* the arena is freed at the end */
}

/* ---- the fake LTDC ---------------------------------------------------------- */

#define MODE_W  64u
#define MODE_H  48u
#define PITCH   ROUND_UP(MODE_W * 4u, 64u)
#define FB_PHYS 0xbf000000ull /* ltdc_fb */
#define T_US    16667 /* the display period (60 Hz) */

static int64_t now_us;
static struct stm32_ltdc_status st;
static uint8_t drv_fb[PITCH * MODE_H];
static uint64_t scanning; /* the address the LTDC fetches, 0 before the chain is up */
static unsigned int set_fb_calls, reload_waits, frame_waits;
static int64_t set_fb_at; /* the clock when set_fb was called last */
/* the layer window: set_window's (pending until a reload), and the one the
 * LTDC scans with (0 x 0: the full screen configure set) */
static uint32_t win_w, win_h, win_pitch, layer_w, layer_h, layer_pitch;
static bool win_pending;
static unsigned int set_window_calls, fb_checks;
/* the in-place check, made in set_fb: the shown buffer's rows at the reload */
static const struct board_window *scan_win;
static const void *scan_cpu;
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

static unsigned int mode_fails; /* how many of the next calls fail */

int stm32_ltdc_framebuffer(const struct device *dev, struct stm32_ltdc_fb *fb)
{
	if (dev != &model_dev_yakogl_stm32_ltdc) {
		return -ENODEV;
	}
	if (mode_fails != 0u) {
		mode_fails--;
		st.step = 3u; /* STM32_LTDC_STEP_ADV_INIT */
		st.err = -EIO;
		return -EIO;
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

/* display_blanking_off: its calls, how many of the next ones fail, and how
 * many found the driver's buffer not zeroed with a barrier after it */
static unsigned int blanking_calls, blanking_fails, blanking_dirty;
static bool barrier_saw_zero;

static bool drv_fb_is_zero(void)
{
	for (size_t i = 0; i < sizeof(drv_fb); i++) {
		if (drv_fb[i] != 0u) {
			return false;
		}
	}
	return true;
}

void barrier_dsync_fence_full(void)
{
	barrier_saw_zero = drv_fb_is_zero();
}

int display_blanking_off(const struct device *dev)
{
	if (dev != &model_dev_yakogl_stm32_ltdc) {
		return -ENODEV;
	}
	blanking_calls++;
	if (!barrier_saw_zero || !drv_fb_is_zero()) {
		blanking_dirty++;
	}
	barrier_saw_zero = false;
	if (blanking_fails != 0u) {
		blanking_fails--;
		st.step = 10u; /* STM32_LTDC_STEP_DSI */
		st.err = -EIO;
		return -EIO;
	}
	/* the chain comes up scanning the driver's buffer, at a frame boundary */
	st.on = 1;
	st.pixel_clock_hz = 74250000u;
	st.fb_phys = FB_PHYS;
	scanning = FB_PHYS;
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
	set_fb_calls++;
	set_fb_at = now_us;
	if (copy_win != NULL) {
		copy_seen_at_reload = fb_phys == FB_PHYS && rows_equal(copy_win);
	}
	if (scan_win != NULL) {
		/* what the LTDC fetches from this reload on: the shown rows at the
		 * layer's pitch, wherever they were put */
		const struct board_window *w = scan_win;
		uint32_t pitch = win_pending ? win_pitch : (layer_w != 0u ? layer_pitch : PITCH);

		scan_cpu = NULL;
		if (fb_phys == FB_PHYS) {
			scan_cpu = drv_fb;
		} else if (fb_phys >= WIN_PHYS && fb_phys < next_phys) {
			scan_cpu = arena + (fb_phys - WIN_PHYS);
		}
		copy_seen_at_reload = scan_cpu != NULL;
		for (uint32_t y = 0; copy_seen_at_reload && y < w->h; y++) {
			copy_seen_at_reload =
				memcmp((const uint8_t *)scan_cpu + (size_t)y * pitch,
				       (const uint8_t *)w->cpu + (size_t)y * w->stride, (size_t)w->w * 4u) == 0;
		}
	}
	/* L1CFBAR, L1RCR.VBR, then the wait: taken at the next blanking, with
	 * the layer window set before it */
	reload_waits++;
	now_us = next_vblank(now_us);
	if (win_pending) {
		bool full = win_w == MODE_W && win_h == MODE_H && win_pitch == PITCH;

		layer_w = full ? 0u : win_w;
		layer_h = full ? 0u : win_h;
		layer_pitch = full ? 0u : win_pitch;
		win_pending = false;
	}
	scanning = fb_phys;
	st.fb_phys = fb_phys;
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

int stm32_ltdc_set_window(const struct device *dev, uint32_t width, uint32_t height,
			  uint32_t pitch)
{
	if (dev != &model_dev_yakogl_stm32_ltdc || !st.on) {
		return -ENODEV;
	}
	/* ip/stm32_ltdc.rs set_window's refusals, with the 8-byte bus */
	if (width == 0u || height == 0u || width > MODE_W || height > MODE_H ||
	    pitch < width * 4u || pitch % 8u != 0u) {
		return -EINVAL;
	}
	set_window_calls++;
	win_w = width;
	win_h = height;
	win_pitch = pitch;
	win_pending = true;
	return 0;
}

/* ---- the crate's display C ABI, as display_power_mp2.c calls it ------------- */

/* soc/stm32mp2/display.rs fb_check: the base on the LTDC's 8-byte bus, the
 * range in RISAF4 regions 9 and 10 (0x84000000 to 0xfe800000, the secure
 * layer above them) and clear of the image. */
#define FB_BUS_BYTES 8u
#define IMAGE_PHYS   0xa0000000ull
#define IMAGE_END    0xb0000000ull
#define I2C2_RIF_ID  42u

static bool rif_foreign; /* I2C2's RIFSC entry is another compartment's */

static void crate_log(const struct yd_mp2_display *d, const char *line)
{
	if (d->log != NULL) {
		d->log(d->log_ctx, line, strlen(line));
	}
}

/* display_ffi.rs rif_check_with: every RIFSC and RIMU entry logged, then the
 * range; the lines go through the caller's callback, none without one. */
int32_t yd_mp2_display_rif_check(const struct yd_mp2_display *d, uint64_t phys, uint64_t size,
				 struct yd_mp2_display_rif *out)
{
	bool ok;

	memset(out, 0, sizeof(*out));
	for (int i = 0; i < 8; i++) {
		crate_log(d, "rif rifsc entry");
	}
	for (int i = 0; i < 3; i++) {
		crate_log(d, "rif rimu entry");
	}
	out->fb_verdict = YD_MP2_DISPLAY_FB_SKIPPED;
	ok = phys % FB_BUS_BYTES == 0u && phys >= 0x84000000ull && phys + size <= 0xfe800000ull &&
	     !(phys < IMAGE_END && phys + size > IMAGE_PHYS);
	if (size != 0u) {
		fb_checks++;
		out->fb_region = ok ? 9u : 0u;
		out->fb_verdict = ok ? YD_MP2_DISPLAY_FB_OK : YD_MP2_DISPLAY_FB_IMAGE;
		crate_log(d, ok ? "fb: risaf4 region 9" : "fb refused");
	}
	if (rif_foreign) {
		out->err = (struct yd_mp2_display_err){
			.kind = YD_MP2_DISPLAY_ERR_RIF,
			.id = I2C2_RIF_ID,
			.a = YD_MP2_DISPLAY_RIF_FOREIGN_CID,
		};
		return -EIO;
	}
	if (size != 0u && !ok) {
		out->err = (struct yd_mp2_display_err){
			.kind = YD_MP2_DISPLAY_ERR_FB,
			.a = YD_MP2_DISPLAY_FB_IMAGE,
		};
		return -ERANGE;
	}
	return 0;
}

int32_t yd_mp2_display_power_on(const struct yd_mp2_display *d, struct yd_mp2_display_power *out)
{
	memset(out, 0, sizeof(*out));
	out->rate_hz[4] = (uint32_t)d->ltdc_rate_hz;
	return 0;
}

int32_t yd_mp2_display_pins(const struct yd_mp2_display *d, struct yd_mp2_display_pins *out)
{
	(void)d;
	memset(out, 0, sizeof(*out));
	return 0;
}

int32_t yd_mp2_display_adv_reset(const struct yd_mp2_display *d, struct yd_mp2_display_pins *out)
{
	(void)d;
	(void)out;
	return 0;
}

/* The lines a refused check of [phys, phys + size) prints. */
static void check_said_refused(const char *what, uint64_t phys, uint64_t size, int rc,
			       uint32_t kind, uint32_t id, uint32_t a)
{
	char want[160];

	snprintf(want, sizeof(want), "display_power: fb 0x%llx + 0x%llx: region ",
		 (unsigned long long)phys, (unsigned long long)size);
	CHECK(strstr(said, want) != NULL, "%s: no line with the range", what);
	snprintf(want, sizeof(want), "display_power: REFUSED fb rc=%d kind=%u step=0 id=%u a=0x%x ",
		 rc, kind, id, a);
	CHECK(strstr(said, want) != NULL, "%s: no \"%s\"", what, want);
}

/* the cycle counter: the simulated clock, 1 MHz */
uint64_t k_cycle_get_64(void)
{
	return (uint64_t)now_us;
}

uint32_t sys_clock_hw_cycles_per_sec(void)
{
	return 1000000u;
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
	if (prev != want_scan) {
		CHECK(scanning != prev, "%s: the buffer shown before is still scanned", what);
	}
}

static int cases_run;

/* board_window()'s window (one per run), freed at the end */
static struct board_window win;

/* After board_window(): the chain up, brought up once, on a black buffer. */
static void check_chain_up(void)
{
	CHECK(st.on && scanning == FB_PHYS, "board_window returned with the chain down");
	CHECK(blanking_calls == 1u, "board_window: %u bring-ups, want 1", blanking_calls);
	CHECK(blanking_dirty == 0u, "the chain came up on a buffer not zeroed before a barrier");
}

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
	check_chain_up();
	/* two parts of the mode's size, as a sample double-buffers the window */
	for (int i = 0; i < 2; i++) {
		part[i] = win;
		part[i].h = MODE_H;
		part[i].phys = win.phys + (uintptr_t)i * MODE_H * win.stride;
		part[i].cpu = (uint8_t *)win.cpu + (size_t)i * MODE_H * win.stride;
	}
	/* the chain is up, on the driver's buffer */
	one_show("in place, part 0", &part[0], part[0].phys, FB_PHYS);
	for (int f = 1; f < 6; f++) {
		const struct board_window *p = &part[f & 1];

		one_show("in place, flip", p, p->phys, part[(f + 1) & 1].phys);
	}
	CHECK(copies == 0u, "in place: %u copies", copies);
	/* the same part again (rendered in place): copied, into the driver's
	 * buffer each time, a window of two screens has no second buffer */
	for (int f = 0; f < 2; f++) {
		copy_win = &part[1];
		copy_seen_at_reload = false;
		one_show("in place, same part: copied", &part[1], FB_PHYS, scanning);
		copy_win = NULL;
		CHECK(copy_seen_at_reload, "same part: the driver's buffer is not the part");
		CHECK_WHY("same part", WHY_SINGLE_DRV);
	}
	CHECK(copies == 2u, "same part: %u copies, want 2", copies);
}

static void case_copy(void)
{
	static uint32_t pix[24][32];
	struct board_window w = {
		.phys = 0x98000000u,
		.cpu = pix,
		.w = 32,
		.h = 24,
		.stride = sizeof(pix[0]),
		.format = GLES_NATIVE_FORMAT_XRGB8888,
	};
	unsigned int before = copies;

	cases_run++;
	for (int f = 0; f < 4; f++) {
		for (int y = 0; y < 24; y++) {
			for (int x = 0; x < 32; x++) {
				pix[y][x] = 0xff000000u | (uint32_t)(f << 16 | y << 8 | x);
			}
		}
		copy_win = &w;
		copy_seen_at_reload = false;
		one_show("copy", &w, FB_PHYS, scanning);
		copy_win = NULL;
		CHECK_WHY("copy", WHY_PITCH);
		CHECK(copy_seen_at_reload, "copy %d: the driver's buffer at the reload is not the window",
		      f);
	}
	CHECK(copies - before == 4u, "copy: %u copies counted, want 4", copies - before);
	/* the mode's width at the pitch, outside the board's window and short of
	 * the mode's rows */
	static uint32_t part[MODE_H / 2u][PITCH / 4u];
	struct board_window outside = {
		.phys = 0x98000000u, .cpu = part, .w = MODE_W, .h = MODE_H / 2u, .stride = PITCH,
		.format = GLES_NATIVE_FORMAT_XRGB8888,
	};

	one_show("outside the window: copied", &outside, FB_PHYS, scanning);
	CHECK_WHY("outside the window", WHY_ROWS);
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
	static uint32_t pix[24][32];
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

/* ---- a window smaller than the mode (the "window" run) ----------------------- */

#define SW 32u /* the window: half the mode's width and height */
#define SH 24u

/* EGL's ring: [0] the native window (board_window's), [1] and [2] the
 * library's, from the carve-out */
static struct board_window ring[3];

static void fill(const struct board_window *w, uint32_t tag)
{
	for (uint32_t y = 0; y < w->h; y++) {
		uint32_t *row = (uint32_t *)((uint8_t *)w->cpu + (size_t)y * w->stride);

		for (uint32_t x = 0; x < w->w; x++) {
			row[x] = 0xff000000u | tag << 16 | y << 8 | x;
		}
	}
}

/* One show of a window smaller than the mode: one boundary, the LTDC on
 * `want_scan` with the layer window `lw` x `lh` at `lpitch` (0 x 0 the full
 * screen), the shown rows what it fetches. */
static void window_show(const char *what, const struct board_window *w, uint64_t want_scan,
			uint32_t lw, uint32_t lh, uint32_t lpitch)
{
	scan_win = w;
	copy_seen_at_reload = false;
	one_show(what, w, want_scan, scanning);
	scan_win = NULL;
	CHECK(layer_w == lw && layer_h == lh && layer_pitch == lpitch,
	      "%s: the layer window is %ux%u pitch %u, want %ux%u pitch %u", what, layer_w, layer_h,
	      layer_pitch, lw, lh, lpitch);
	CHECK(!win_pending, "%s: a layer window left for a later reload", what);
	CHECK(copy_seen_at_reload, "%s: the LTDC does not fetch the shown rows", what);
}

static uintptr_t back_phys(void)
{
	return win.phys + (uintptr_t)win.stride * win.h; /* board_window's second buffer */
}

/* board_window(w, h) and the two buffers EGL adds to it; false: no ring. */
static bool make_ring(uint32_t w, uint32_t h)
{
	int rc;
	struct gc_bo bo;

	hush();
	rc = board_window(w, h, &win);
	CHECK(rc == 0, "board_window %d", rc);
	if (rc != 0) {
		return false;
	}
	/* w * 4 is a multiple of the LTDC's 64-byte line alignment: EGL may
	 * double-buffer the window */
	CHECK(win.stride == w * 4u && (win.format & GLES_NATIVE_WINDOW_SCANOUT) == 0u,
	      "stride %u format 0x%x", win.stride, win.format);
	/* the board's buffers (one, or two in one block) are checked once */
	CHECK(fb_checks == 1u, "%u LTDC checks at board_window, want 1", fb_checks);
	CHECK(strstr(said, "display_power: fb 0x") != NULL &&
		      strstr(said, "verdict 0 rc 0") != NULL,
	      "board_window: its check is not on the console");
	check_chain_up();
	ring[0] = win;
	for (int i = 1; i < 3; i++) {
		rc = gc_render_alloc((size_t)win.stride * win.h, 64u, &bo);
		CHECK(rc == 0, "ring buffer %d: %d", i, rc);
		if (rc != 0) {
			return false;
		}
		ring[i] = win;
		ring[i].phys = (uintptr_t)bo.phys;
		ring[i].cpu = bo.cpu;
		/* EGL's buffers are not on a page (the board's 2026-12-28 run) */
		CHECK(bo.phys % 4096u != 0u, "ring buffer %d is page aligned", i);
	}
	return true;
}

static void case_window_ring(void)
{
	unsigned int checks_before;

	cases_run++;
	if (!make_ring(SW, SH)) {
		return;
	}
	checks_before = fb_checks;
	for (int f = 0; f < 9; f++) {
		const struct board_window *p = &ring[f % 3];

		fill(p, (uint32_t)f);
		window_show("ring", p, p->phys, SW, SH, SW * 4u);
		if (f == 0) {
			hush(); /* the first show's own lines */
		}
	}
	/* EGL's two buffers are checked at shows 2 and 3, in silence */
	CHECK(printks == 0u, "ring: the shows that check a buffer printed:\n%s", said);
	/* a window first: the layer window set once, at the first show */
	CHECK(set_window_calls == 1u, "%u set_window calls, want 1", set_window_calls);
	CHECK(fb_checks - checks_before == 2u, "%u LTDC checks for the two ring buffers, want 2",
	      fb_checks - checks_before);
	CHECK(copies == 0u, "ring: %u copies", copies);
}

static void case_window_single(void)
{
	/* the ring's buffer 1, shown again and again: rendered in place */
	const struct board_window *x = &ring[1];
	unsigned int before = copies;

	cases_run++;
	fill(x, 0x20u);
	window_show("single, first", x, x->phys, SW, SH, SW * 4u);
	fill(x, 0x21u);
	window_show("single, again: the second buffer", x, back_phys(), SW, SH, SW * 4u);
	fill(x, 0x22u);
	window_show("single, again: the driver's buffer", x, FB_PHYS, SW, SH, PITCH);
	fill(x, 0x23u);
	window_show("single, again: the second buffer", x, back_phys(), SW, SH, SW * 4u);
	CHECK(copies - before == 3u, "single: %u copies counted, want 3", copies - before);
	/* another ring buffer is scanned in place again */
	window_show("ring after single", &ring[2], ring[2].phys, SW, SH, SW * 4u);
}

static void case_window_refused(void)
{
	static uint32_t pix[SH][SW + 1u]; /* a pitch of 132 bytes: not the bus's multiple */
	struct board_window odd = {
		.phys = 0x98000000u, .cpu = pix, .w = SW, .h = SH, .stride = sizeof(pix[0]),
		.format = GLES_NATIVE_FORMAT_XRGB8888,
	};
	static uint32_t own[SH][SW]; /* a buffer in the image's own memory */
	struct board_window refused = ring[2];
	unsigned int before = copies, checks_before;

	cases_run++;
	fill(&odd, 0x30u);
	copy_win = &odd;
	one_show("an odd pitch: copied", &odd, FB_PHYS, scanning);
	copy_win = NULL;
	CHECK(copy_seen_at_reload, "an odd pitch: the driver's buffer is not the window");
	CHECK_WHY("an odd pitch", WHY_ALIGN);
	CHECK(layer_w == 0u, "an odd pitch: the layer is %ux%u, not the full screen", layer_w,
	      layer_h);
	/* a buffer the LTDC's check refuses: copied, checked once */
	refused.phys = IMAGE_PHYS + 0x100040u;
	refused.cpu = own;
	checks_before = fb_checks;
	for (int f = 0; f < 2; f++) {
		fill(&refused, 0x31u + (uint32_t)f);
		copy_win = &refused;
		hush();
		one_show("refused by the LTDC's check: copied", &refused, FB_PHYS, scanning);
		if (f == 0) {
			check_said_refused("refused", refused.phys,
					   (uint64_t)refused.stride * refused.h, -ERANGE,
					   YD_MP2_DISPLAY_ERR_FB, 0u, YD_MP2_DISPLAY_FB_IMAGE);
		}
		copy_win = NULL;
		CHECK(copy_seen_at_reload, "refused: the driver's buffer is not the window");
		/* the second show takes the table's answer */
		CHECK_WHY("refused", WHY_REFUSED);
	}
	CHECK(fb_checks - checks_before == 1u, "refused: %u LTDC checks, want 1",
	      fb_checks - checks_before);
	CHECK(copies - before == 3u, "refused: %u copies counted, want 3", copies - before);
	/* an address off the bus, at a pitch on it */
	refused.phys = 0x98000004u;
	one_show("an odd address: copied", &refused, FB_PHYS, scanning);
	CHECK_WHY("an odd address", WHY_ALIGN);
	/* the table (8: ring[1], ring[2] and the refused one are in it) filled
	 * by five more buffers; the next one is not checked and is copied */
	checks_before = fb_checks;
	for (unsigned int i = 0; i < 5u; i++) {
		refused.phys = 0x98001000u + i * 0x1000u;
		one_show("a new buffer: flipped", &refused, refused.phys, scanning);
	}
	refused.phys = 0x98001000u + 5u * 0x1000u;
	one_show("the table full: copied", &refused, FB_PHYS, scanning);
	CHECK_WHY("the table full", WHY_FULL);
	CHECK(fb_checks - checks_before == 5u, "table: %u LTDC checks, want 5",
	      fb_checks - checks_before);
	CHECK(copies - before == 5u, "table: %u copies counted, want 5", copies - before);
	/* the ring again: the layer window back, in place */
	window_show("ring after the copies", &ring[0], ring[0].phys, SW, SH, SW * 4u);
}

static void case_window_pace(void)
{
	static const struct {
		int tenths;
		double periods;
	} rows[] = { { 3, 1.0 }, { 9, 1.0 }, { 15, 2.0 }, { 25, 3.0 } };
	unsigned int before = copies;
	unsigned int k = 1; /* ring[0] was shown last */

	cases_run++;
	for (size_t i = 0; i < ARRAY_SIZE(rows); i++) {
		int64_t start;
		double got;

		(void)board_show(&ring[k++ % 3u]); /* aligned to a blanking */
		start = now_us;
		for (int f = 0; f < 60; f++) {
			now_us += (int64_t)rows[i].tenths * T_US / 10;
			(void)board_show(&ring[k++ % 3u]);
		}
		got = (double)(now_us - start) / (60.0 * T_US);
		printf("window pace: draw %.1f T -> %.2f periods/frame\n", rows[i].tenths / 10.0, got);
		CHECK(got > rows[i].periods - 0.005 && got < rows[i].periods + 0.005,
		      "draw %.1f T: %.2f periods/frame, want %.2f", rows[i].tenths / 10.0, got,
		      rows[i].periods);
	}
	CHECK(copies == before, "window pace: %u copies, want 0", copies - before);
	/* a repeat once (a swap that showed the same buffer): copied, then the
	 * rotation is scanned in place again */
	window_show("a repeat", &ring[(k - 1u) % 3u], back_phys(), SW, SH, SW * 4u);
	window_show("the rotation again", &ring[k % 3u], ring[k % 3u].phys, SW, SH, SW * 4u);
	CHECK(copies - before == 1u, "a repeat: %u copies, want 1", copies - before);
}

/* ---- a window of the mode's size (the "mode" run) ---------------------------- */

static void case_mode_ring(void)
{
	unsigned int checks_before;

	cases_run++;
	if (!make_ring(MODE_W, MODE_H)) {
		return;
	}
	checks_before = fb_checks;
	for (int f = 0; f < 9; f++) {
		const struct board_window *p = &ring[f % 3];

		fill(p, (uint32_t)f);
		window_show("mode ring", p, p->phys, 0u, 0u, 0u);
		if (f == 0) {
			hush(); /* the first show's own lines */
		}
	}
	/* EGL's two buffers are checked at shows 2 and 3, in silence */
	CHECK(printks == 0u, "mode ring: the shows that check a buffer printed:\n%s", said);
	CHECK(copies == 0u, "mode ring: %u copies", copies);
	/* the window was checked by board_window(), EGL's two at their first show */
	CHECK(fb_checks - checks_before == 2u, "%u LTDC checks for the two ring buffers, want 2",
	      fb_checks - checks_before);
}

static void case_mode_single(void)
{
	/* the board's window, then one of EGL's buffers, each shown again and
	 * again: rendered in place */
	static const int shown[] = { 0, 1 };

	cases_run++;
	if (ring[2].cpu == NULL) {
		return; /* no ring: case_mode_ring failed */
	}
	for (size_t i = 0; i < ARRAY_SIZE(shown); i++) {
		const struct board_window *x = &ring[shown[i]];
		unsigned int before = copies;

		fill(x, 0x20u);
		window_show("mode single, first", x, x->phys, 0u, 0u, 0u);
		fill(x, 0x21u);
		window_show("mode single, again: the second buffer", x, back_phys(), 0u, 0u, 0u);
		CHECK_WHY("mode single, second", WHY_SINGLE_BACK);
		fill(x, 0x22u);
		window_show("mode single, again: the driver's buffer", x, FB_PHYS, 0u, 0u, 0u);
		CHECK_WHY("mode single, driver's", WHY_SINGLE_DRV);
		fill(x, 0x23u);
		window_show("mode single, again: the second buffer", x, back_phys(), 0u, 0u, 0u);
		CHECK(copies - before == 3u, "mode single %d: %u copies counted, want 3", shown[i],
		      copies - before);
		/* the ring rotates again: in place, no copy */
		before = copies;
		for (int f = 1; f <= 3; f++) {
			const struct board_window *p = &ring[(shown[i] + f) % 3];

			fill(p, 0x30u + (uint32_t)f);
			window_show("mode ring after single", p, p->phys, 0u, 0u, 0u);
		}
		CHECK(copies == before, "mode ring after single: %u copies", copies - before);
	}
}

static void case_mode_refused(void)
{
	static uint32_t own[MODE_H][PITCH / 4u]; /* a buffer in the image's own memory */
	struct board_window bad = ring[2];
	unsigned int before = copies, checks_before = fb_checks;

	cases_run++;
	if (ring[2].cpu == NULL) {
		return; /* no ring: case_mode_ring failed */
	}
	bad.phys = IMAGE_PHYS + 0x100040u;
	bad.cpu = own;
	for (int f = 0; f < 6; f++) {
		const struct board_window *p = f % 3 == 2 ? &bad : &ring[f % 3];

		fill(p, 0x40u + (uint32_t)f);
		hush();
		window_show("mode ring, one refused", p, p == &bad ? FB_PHYS : p->phys, 0u, 0u, 0u);
		if (f == 2) {
			check_said_refused("mode ring, refused", bad.phys,
					   (uint64_t)bad.stride * bad.h, -ERANGE,
					   YD_MP2_DISPLAY_ERR_FB, 0u, YD_MP2_DISPLAY_FB_IMAGE);
		}
		if (p == &bad) {
			CHECK_WHY("mode ring, refused", WHY_REFUSED);
		}
	}
	CHECK(fb_checks - checks_before == 1u, "mode ring, refused: %u LTDC checks, want 1",
	      fb_checks - checks_before);
	CHECK(copies - before == 2u, "mode ring, refused: %u copies, want 2", copies - before);
	/* an address off the bus: copied without asking */
	bad.phys = 0x98000004u;
	window_show("mode ring, an odd address", &bad, FB_PHYS, 0u, 0u, 0u);
	CHECK_WHY("mode ring, an odd address", WHY_ALIGN);
	CHECK(fb_checks - checks_before == 1u, "mode ring, an odd address: checked");
	/* a RIF entry that is not ours, seen by a new buffer's check */
	bad.phys = 0x98000000u;
	rif_foreign = true;
	hush();
	window_show("mode ring, a foreign RIF entry", &bad, FB_PHYS, 0u, 0u, 0u);
	rif_foreign = false;
	CHECK_WHY("mode ring, a foreign RIF entry", WHY_REFUSED);
	check_said_refused("a foreign RIF entry", bad.phys, (uint64_t)bad.stride * bad.h, -EIO,
			   YD_MP2_DISPLAY_ERR_RIF, I2C2_RIF_ID, YD_MP2_DISPLAY_RIF_FOREIGN_CID);
	window_show("mode ring after the copies", &ring[1], ring[1].phys, 0u, 0u, 0u);
}

/* ---- a chain that does not come up (the "fail" run) -------------------------- */

static void case_chain_fail(void)
{
	int rc;

	cases_run++;
	blanking_fails = 2u;
	hush();
	rc = board_window(SW, SH, &win);
	CHECK(rc == 0 && win.phys != 0u && win.cpu != NULL, "board_window %d", rc);
	if (rc != 0) {
		return;
	}
	CHECK(blanking_calls == 1u && !st.on, "board_window: %u bring-ups, chain %u", blanking_calls,
	      st.on);
	CHECK(strstr(said, "board: display chain: step 10 err -5") != NULL,
	      "board_window: no chain line");
	fill(&win, 1u);
	memset(drv_fb, 0xa5, sizeof(drv_fb));
	hush();
	rc = board_show(&win);
	CHECK(rc == -ENODEV, "a show with the chain down: %d, want -ENODEV", rc);
	CHECK(blanking_calls == 2u && set_fb_calls == 0u, "failed show: %u bring-ups, %u set_fb",
	      blanking_calls, set_fb_calls);
	CHECK(strstr(said, "board: display chain: step 10 err -5") != NULL,
	      "the failed show: no chain line");
	memset(drv_fb, 0xa5, sizeof(drv_fb));
	window_show("the chain up at the next show", &win, win.phys, SW, SH, SW * 4u);
	CHECK(blanking_calls == 3u && st.on, "%u bring-ups, chain %u", blanking_calls, st.on);
	CHECK(blanking_dirty == 0u, "a bring-up on a buffer not zeroed before a barrier");
}

static void case_no_mode(void)
{
	int rc;

	cases_run++;
	mode_fails = 1u;
	hush();
	rc = board_window(SW, SH, &win);
	CHECK(rc == 0 && win.phys != 0u && win.cpu != NULL, "board_window %d", rc);
	if (rc != 0) {
		return;
	}
	CHECK(blanking_calls == 0u && !st.on, "board_window: %u bring-ups, chain %u", blanking_calls,
	      st.on);
	CHECK(strstr(said, "board: display chain: step 3 err -5") != NULL,
	      "board_window: no chain line");
	fill(&win, 1u);
	copy_win = &win;
	one_show("the chain up at the first show: copied", &win, FB_PHYS, FB_PHYS);
	copy_win = NULL;
	CHECK(copy_seen_at_reload, "the driver's buffer at the reload is not the window");
	CHECK_WHY("a window made without a mode", WHY_PITCH);
	CHECK(blanking_calls == 1u && st.on, "%u bring-ups, chain %u", blanking_calls, st.on);
	CHECK(blanking_dirty == 0u, "a bring-up on a buffer not zeroed before a barrier");
}

int main(int argc, char **argv)
{
	static void (*const screen[])(void) = { case_in_place, case_copy, case_pace };
	static void (*const window[])(void) = { case_window_ring, case_window_single,
						 case_window_refused, case_window_pace };
	static void (*const mode[])(void) = { case_mode_ring, case_mode_single,
					       case_mode_refused };
	static void (*const fail[])(void) = { case_chain_fail };
	static void (*const nomode[])(void) = { case_no_mode };
	const char *run = argc > 1 ? argv[1] : "";
	void (*const *cases)(void) = screen;
	size_t n = ARRAY_SIZE(screen);

	if (strcmp(run, "window") == 0) {
		cases = window;
		n = ARRAY_SIZE(window);
	} else if (strcmp(run, "mode") == 0) {
		cases = mode;
		n = ARRAY_SIZE(mode);
	} else if (strcmp(run, "fail") == 0) {
		cases = fail;
		n = ARRAY_SIZE(fail);
	} else if (strcmp(run, "nomode") == 0) {
		cases = nomode;
		n = ARRAY_SIZE(nomode);
	}
	memset(drv_fb, 0xa5, sizeof(drv_fb)); /* the buffer's old memory */

	/* boot: the board's power-on, which prints the RIF report */
	CHECK(model_display_power_init() == 0 && stm32_ltdc_board_ready() == 0,
	      "the display power-on");
	CHECK(strstr(said, "display_power: rif rifsc entry") != NULL &&
		      strstr(said, "display_power: rif refused 0x0, rimc") != NULL,
	      "boot: no RIF report");

	for (size_t i = 0; i < n; i++) {
		cases[i]();
	}
	if (cases != fail) {
		CHECK(blanking_calls == 1u, "%u bring-ups in the run, want 1", blanking_calls);
	}
	CHECK(cases_run == (int)n, "%d of %zu cases ran", cases_run, n);
	free(arena);
	printf("stm32mp2_show_model: %d checks, %d failed\n", checks, failed);
	return failed == 0 ? 0 : 1;
}
