/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/*
 * gl_test on the STM32MP257F-DK's A35: tools/pvrlab/gl_test.c on the DK's
 * Vivante GCNanoUltra31 (model 0x8000, revision 0x6205; #1281), through the
 * board layer (yakogl_board.h) as gc_fence and gc_clear are, not the
 * i.MX8MP's yakogl_gc_board.
 *
 * Before main() the board layer has powered the GPU for the driver
 * (driver/zephyr/lib/board/stm32mp2/gc_power_mp2.c: SCMI over OP-TEE, the
 * RCC; it refuses any part but 0x8000/0x6205 with a PSCI reset) and armed
 * OP-TEE's watchdog, which it
 * feeds until CONFIG_YAKOGL_STM32MP2_LIFETIME_S; there the layer resets the
 * board whatever the suite is doing. board_finish() ends the run with the
 * record and PSCI SYSTEM_RESET back into ST's Linux.
 *
 * The regression set is the i.MX8MP's (main_imx8mp.c): case 7, the runner's
 * SET_ORDER (50 cases) on one context, minus CONFIG_GL_TEST_MP2_SKIP. The
 * i.MX8MP leaves its list empty; the DK's GCNanoUltra31 has the same shader
 * and register limits (src/core/gpu/vivante/profile.rs: 512 instructions, 64 temps,
 * 320 constants, 16 varyings, one pixel pipe), so nothing else is left out.
 * Nothing is left out by default: case 10 (prims) was skipped while Q11
 * was open -- its frame 2 draws a 3 px wide LINE_LOOP on the part's
 * WIDELINE_TRIANGLE_EMU core (profile.rs:138, pre-study P9, Q11) -- and
 * passes on the DK. Case 16 (msaa) skips itself by name without a 4x
 * config, as on the i.MX8MP. Wide-line cases outside the set (103 maskdepth,
 * 231, 233, 235) are not walked here either; ask for one by number.
 * No case here needs a display window: gl_test_run() is called with panel 0
 * and draws to its own targets, so board_window()'s -ENOTSUP does not matter.
 *
 * CONFIG_GL_TEST_PANEL (0 by default) non-zero shows a picture on HDMI after
 * the suite (panel_*() below): the window comes from board_window() before
 * the suite, three colour bars are drawn into it and board_show()n after the
 * suite and its record, and CONFIG_GL_TEST_MP2_PANEL_HOLD_S seconds keep it
 * up, feeding the watchdog, inside the layer's lifetime. The runner's own
 * panel argument is not used (its demo scene sits at the AM62P's fixed
 * buffer). With the default 0 none of that code runs and no line is printed
 * that was not before.
 *
 * A reader's selector (board_selector(), the i.MX8MP's SNVS index; on the DK
 * CONFIG_YAKOGL_STM32MP2_SELECTOR, -1 by default) from 1 to 999 except 7 runs that one case alone instead.
 *
 * What runs: CONFIG_GL_TEST_MP2_CASE (7, the regression set, by default),
 * or with CONFIG_GL_TEST_MP2_SET_HEAD only the first
 * CONFIG_GL_TEST_MP2_SET_HEAD_CASES cases of the regression set, in its
 * order (1: case 1, "uniform", alone), so a first board run is one small
 * case rather than fifty.
 *
 * CONFIG_GL_TEST_MP2_CASES (empty by default) gives an explicit comma list
 * instead (a shard of tools/cts/mp2-gltest-shards.py): one number runs that
 * case alone, more are walked on one context; it overrides the SET_HEAD.
 * A one-case run prints the "gl_test: all: N of 1" tally itself.
 *
 * CONFIG_GL_TEST_MP2_VS_OUT_QUARTER_AB (off by default) runs what is selected
 * three times, under Mesa's VS_HALTI5_UNK008A0 word, the quarter word and
 * Mesa's again (gl_test.c, "VS-OUT A/B").
 *
 * CONFIG_GL_TEST_MP2_LANE_Z_AB (off by default) runs what is selected sixteen
 * times, under the modes 0, 5, 6, 0, 8, 0, 9, 0, 10, 0, 11, 0, 13, 0, 7, 0 of
 * the test knob gc_debug_set_lane_z_literals (0 the profile's, 5
 * dual16-sh-config, 6 ps-msaa-config-init, 8 vs-8b8-init, 9 usc-control-init,
 * 10 fs-dp-split, 11 vs-zw-split, 13 vs-out-split, 7 flop-reset, which sticks
 * until power-off and so runs after every other arm, then the profile's, whose
 * result the tally and the record carry); gl_test.c, "LANE-Z A/B".
 *
 * CONFIG_GL_TEST_GC_TS_PROBE (off by default) builds case 246 tsprobe, the
 * tile-status probe (docs/notes/gc-ts-probe.md): CONFIG_GL_TEST_MP2_CASE=246
 * runs it with the arm of CONFIG_GL_TEST_MP2_TS_PROBE_ARM. ts_probe_step()
 * names each step before it runs and ts_probe_report() gives the case's pages
 * as text.
 *
 * The console has every case's "gl_test: case N <name>: PASS/FAIL" line and
 * "gl_test: all:"; the record (yk-record on USART2) is kind CASE, as the
 * i.MX8MP's SNVS record: one case w1 = case << 16 | first bad check << 8 |
 * status (CASE_PASS, CASE_CHECK, CASE_NO_CHECK; check 255 none), w2/w3 the
 * checks made and 0 on a pass, else what the bad check read and wanted; a
 * set or a head of more than one case the set summary (CASE_SET); no GPU
 * CASE_NO_DEVICE with w2 = 0 (the device) or 1 (gc_render_init).
 */
#include <zephyr/kernel.h>
#include <zephyr/device.h>
#include <zephyr/devicetree.h>
#include <zephyr/sys/printk.h>
#include <zephyr/sys/util.h>
#include <errno.h>

#include <EGL/egl.h>
#include <EGL/eglplatform.h>
#include <GLES2/gl2.h>

#include <yakogl_board.h>
#include <yakogl_record.h>

#include <gc.h>
#include <gc_render.h>

#include "osal_internal.h" /* osal_zephyr_diag_print */
#include "stm32mp2.h"      /* mp2_lifetime_ms */

#ifdef CONFIG_GL_TEST_GC_TS_PROBE
#include "gl_test_probe_decode.inc" /* TSP_*, tsp_k3_expected_map */
#endif

#define NAME "gl_test"

int gl_test_run(int gl_case, int pretransform, unsigned int ppp_ctrl, int debug, int no_coalesce, int panel);
int gl_test_set_list(const int *cases, unsigned n, unsigned *stored);
unsigned gl_test_set_cases(const int **cases);
void gl_test_shc_stats(unsigned *hits, unsigned *runs);

extern const char *gl_test_skip;
extern unsigned int gl_test_lane_z_ab;
extern unsigned int gl_test_vs_out_quarter_ab;
extern unsigned int gl_test_passed, gl_test_total, gl_test_skipped;
extern int gl_test_first_fail, gl_test_second_fail, gl_test_first_skip;
extern volatile int gl_test_check_no, gl_test_first_bad_check;
extern volatile uint32_t gl_test_first_bad_got, gl_test_first_bad_want;

/* kind CASE's w1 (driver/rust/src/board/record.rs, case_w1) */
static uint32_t case_w1(int gl_case, int bad_check, uint32_t status)
{
	uint32_t check = bad_check < 0 || bad_check > 254 ? 255u : (uint32_t)bad_check;

	return ((uint32_t)gl_case & 0xffffu) << 16 | check << 8 | (status & 0xffu);
}

/* a case number in a set summary's field, CASE_SET_NONE when there is none */
static uint32_t set_case(int c)
{
	return c < 0 ? YK_RECORD_CASE_SET_NONE : MIN((uint32_t)c, YK_RECORD_CASE_SET_NONE - 1u);
}

/* "a,b,c" into out[]; the count, or -1 for anything but decimal case numbers */
static int parse_list(const char *s, int *out, int max)
{
	int n = 0;

	while (*s) {
		int v = 0, digits = 0;

		while (*s >= '0' && *s <= '9') {
			v = v * 10 + (*s++ - '0');
			digits++;
		}
		if (!digits || n >= max || (*s && *s != ',')) {
			return -1;
		}
		out[n++] = v;
		if (*s == ',') {
			s++;
			if (!*s) {
				return -1;
			}
		}
	}
	return n ? n : -1;
}

/* The runner's single() prints no tally, and the verdict tool reads the
 * "gl_test: all:" line (the runner's all_line, same fields) of every run, so
 * a one-case run prints it here: rc 0 passed, -3 skipped, else failed. */
static void one_case_tally(int gl_case, int rc)
{
	unsigned hits = 0, runs = 0;
	bool skipped = rc == -3, failed = rc != 0 && !skipped;

	gl_test_shc_stats(&hits, &runs);
	printk(NAME ": all: %u of 1 cases failed (%u passed; 0 timed out; first failure case %d at index %d; "
	       "second failure case -1; %u skipped, first skip case %d); precompiled hits %u, compiler runs %u\n",
	       failed ? 1u : 0u, rc == 0 ? 1u : 0u, failed ? gl_case : -1, failed ? 0 : -1,
	       skipped ? 1u : 0u, skipped ? gl_case : -1, hits, runs);
}

static void report(int gl_case, bool one, int rc)
{
	if (!one) {
		/* record.rs SetSummary::words: run = total minus skipped */
		uint32_t run = gl_test_total - MIN(gl_test_skipped, gl_test_total);

		board_result(YK_RECORD_KIND_CASE,
			     set_case(gl_test_first_fail) << 16 | MIN(gl_test_skipped, 0xffu) << 8 |
				     YK_RECORD_CASE_SET,
			     set_case(gl_test_second_fail) << 16 | MIN(gl_test_passed, 0xffffu),
			     set_case(gl_test_first_skip) << 16 | MIN(run, 0xffffu));
	} else if (rc == 0) {
		board_result(YK_RECORD_KIND_CASE, case_w1(gl_case, -1, YK_RECORD_CASE_PASS),
			     (uint32_t)gl_test_check_no, 0);
	} else if (gl_test_first_bad_check < 0) {
		board_result(YK_RECORD_KIND_CASE, case_w1(gl_case, -1, YK_RECORD_CASE_NO_CHECK),
			     (uint32_t)gl_test_check_no, 0);
	} else {
		board_result(YK_RECORD_KIND_CASE,
			     case_w1(gl_case, gl_test_first_bad_check, YK_RECORD_CASE_CHECK),
			     gl_test_first_bad_got, gl_test_first_bad_want);
	}
}

/* The panel: three colour bars after the suite (scissored clears, no
 * shader), as the Verdin iMX95's main does. 1280x720 fits both modes the
 * display chain picks (1920x1080 or 1280x720, the overlay): board_show()
 * scans a 1280x720 window in place on a 720p mode, and on a 1080p one
 * through the LTDC's layer window at the top left (the background colour
 * around it; board_stm32mp2.c). */
#define PANEL_W 1280
#define PANEL_H 720
/* seconds kept clear of the lifetime for the record and the reset */
#define PANEL_MARGIN_S 3

static struct board_window s_panel_win;
static int s_panel_win_rc = -1;

/* before the suite: the window memory is the board's */
static void panel_window(void)
{
	s_panel_win_rc = board_window(PANEL_W, PANEL_H, &s_panel_win);
	if (s_panel_win_rc) {
		printk(NAME ": panel: board_window(%d, %d) = %d (no picture)\n", PANEL_W, PANEL_H,
		       s_panel_win_rc);
	}
}

/* after the suite: 0 when the picture was shown for the whole hold, else
 * "gl_test: panel: FAIL (...)" and non-zero. */
static int panel_show(void)
{
	static const EGLint single_buffer[] = { EGL_RENDER_BUFFER, EGL_SINGLE_BUFFER, EGL_NONE };
	static const EGLint cfg_attribs[] = {
		EGL_RED_SIZE, 8, EGL_GREEN_SIZE, 8, EGL_BLUE_SIZE, 8, EGL_ALPHA_SIZE, 8,
		EGL_SURFACE_TYPE, EGL_WINDOW_BIT, EGL_RENDERABLE_TYPE, EGL_OPENGL_ES2_BIT,
		EGL_NONE,
	};
	static const EGLint ctx_attribs[] = { EGL_CONTEXT_CLIENT_VERSION, 2, EGL_NONE };
	static const float bar[3][3] = { {1, 0, 0}, {0, 1, 0}, {0, 0, 1} };
	static struct gles_native_window nw;
	EGLDisplay dpy;
	EGLSurface surf;
	EGLContext ctx;
	EGLConfig cfg;
	EGLint n = 0;
	int ret;
	int64_t left_s;
	int hold = CONFIG_GL_TEST_MP2_PANEL_HOLD_S;

	if (s_panel_win_rc || s_panel_win.phys == 0) {
		printk(NAME ": panel: FAIL (no window: board_window = %d)\n", s_panel_win_rc);
		return -ENODEV;
	}
	nw = (struct gles_native_window){
		.phys = s_panel_win.phys, .width = s_panel_win.w, .height = s_panel_win.h,
		.stride_bytes = s_panel_win.stride, .format = s_panel_win.format,
	};
	dpy = eglGetDisplay(EGL_DEFAULT_DISPLAY);
	if (!eglInitialize(dpy, NULL, NULL) || !eglChooseConfig(dpy, cfg_attribs, &cfg, 1, &n) ||
	    n != 1) {
		printk(NAME ": panel: FAIL (EGL config: 0x%x)\n", eglGetError());
		return -EIO;
	}
	surf = eglCreateWindowSurface(dpy, cfg, &nw, single_buffer);
	ctx = eglCreateContext(dpy, cfg, EGL_NO_CONTEXT, ctx_attribs);
	if (surf == EGL_NO_SURFACE || ctx == EGL_NO_CONTEXT ||
	    !eglMakeCurrent(dpy, surf, surf, ctx)) {
		printk(NAME ": panel: FAIL (EGL surface/context: 0x%x)\n", eglGetError());
		return -EIO;
	}
	glClearColor(0.f, 0.f, 0.f, 1.f);
	glClear(GL_COLOR_BUFFER_BIT);
	glEnable(GL_SCISSOR_TEST);
	for (int i = 0; i < 3; i++) {
		glScissor(i * (PANEL_W / 3) + 40, 40, PANEL_W / 3 - 80, PANEL_H - 80);
		glClearColor(bar[i][0], bar[i][1], bar[i][2], 1.f);
		glClear(GL_COLOR_BUFFER_BIT);
	}
	if (!eglSwapBuffers(dpy, surf)) {
		printk(NAME ": panel: FAIL (eglSwapBuffers: 0x%x)\n", eglGetError());
		return -EIO;
	}
	ret = board_show(&s_panel_win);
	printk(NAME ": panel: board_show = %d (%dx%d colour bars)\n", ret, PANEL_W, PANEL_H);
	if (ret) {
		printk(NAME ": panel: FAIL (board_show = %d)\n", ret);
		return ret;
	}
	/* the hold stays inside the layer's lifetime, which resets the board
	 * whatever is running */
	left_s = ((int64_t)mp2_lifetime_ms() - k_uptime_get()) / MSEC_PER_SEC - PANEL_MARGIN_S;
	if (hold > left_s) {
		hold = left_s > 0 ? (int)left_s : 0;
	}
	printk(NAME ": panel: holding %d s\n", hold);
	for (int t = 0; t < hold; t++) {
		board_watchdog_feed();
		k_sleep(K_SECONDS(1));
	}
	board_watchdog_feed();
	printk(NAME ": panel: OK\n");
	return 0;
}

#ifdef CONFIG_GL_TEST_GC_TS_PROBE
/*
 * Case 246 tsprobe (gl_test_tsprobe.inc, docs/notes/gc-ts-probe.md). The case
 * prints its page words itself; the text here reads them for a person.
 */
int gl_test_tsprobe_page(unsigned int tag, uint32_t *w);
extern unsigned int gl_test_tsprobe_arm;
extern void (*gl_test_probe_progress)(uint32_t where);

static const char *const ts_arm_name[4] = {
	"TILED, 128B",
	"TILED, 128B, auto-disable",
	"TILED, 256B, compression bits",
	"SUPER_TILED, 128B",
};

/* Before each step, `where` = 0x200 | arm << 4 | step: the PROGRESS record and
 * a line that names the step. The sleep lets the UART send both before a kick
 * that may take the bus down with it. */
static void ts_probe_step(uint32_t where)
{
	static const char *const step_name[] = {
		"?", "set-up done", "K0, the control resolve", "K1, the tile-status fill",
		"K2, the resolve through the tile status", "K3, the pattern resolve", "the readback",
	};
	uint32_t step = where & 0xfu;

	board_progress(where);
	printk(NAME ": tsprobe: arm %u: step %u: %s\n", (where >> 4) & 3u, step,
	       step_name[step < ARRAY_SIZE(step_name) ? step : 0]);
	board_watchdog_feed();
	k_msleep(20);
}

static const char *ts_outcome(uint32_t code)
{
	switch (code) {
	case TSP_HANG: return "HANG (a kick did not complete)";
	case TSP_GUARD: return "GUARD (a write outside its object, or the surface changed)";
	case TSP_NO_CONTROL: return "NO_CONTROL (the resolve without tile status is already wrong)";
	case TSP_FILL_MISS: return "FILL_MISS (the fill did not land in the tile-status buffer)";
	case TSP_YES: return "YES (tile status works: every pixel is the clear value)";
	case TSP_IGNORED: return "IGNORED (the resolve copied the surface, not the clear value)";
	case TSP_NO_WRITE: return "NO_WRITE (the resolve wrote nothing)";
	case TSP_MIXED: return "MIXED (only part of the pixels is the clear value)";
	default: return "?";
	}
}

/* After the run: the outcome, the K3 map and the first difference as text. */
static void ts_probe_report(void)
{
	const unsigned int arm = gl_test_tsprobe_arm;
	uint32_t w[3], steps;

	if (gl_test_tsprobe_page(TSP_TAG_P + arm, w)) {
		printk(NAME ": tsprobe: arm %u (%s): no outcome: the case did not run, or a step was refused\n",
		       arm, ts_arm_name[arm]);
		return;
	}
	steps = (w[0] >> 8) & 0xffu; /* the kicks that completed, K0 first */
	printk(NAME ": tsprobe: arm %u (%s): outcome %s\n", arm, ts_arm_name[arm], ts_outcome(w[0] & 0xfu));
	printk(NAME ": tsprobe: arm %u: %u kicks completed, %u fence timeouts, crc %08x\n", arm, steps,
	       w[0] >> 16, w[1]);
	if ((w[0] & 0xfu) == TSP_HANG) {
		printk(NAME ": tsprobe: arm %u: the kick that did not complete: K%u\n", arm, steps);
	}
	if (steps >= 3) {
		printk(NAME ": tsprobe: arm %u: K2: %u pixels the clear value, %u the surface's, of %u\n", arm,
		       w[2] >> 16, w[2] & 0xffffu, TSP_N);
	}

	if (gl_test_tsprobe_page(TSP_TAG_K3 + arm, w)) {
		printk(NAME ": tsprobe: arm %u: K3 map: none (K3 runs only after a YES)\n", arm);
	} else {
		uint32_t want = tsp_k3_expected_map(arm == 3 ? PD_SUPER_DRM : PD_TILED4, arm == 2 ? 256 : 128, 1);
		uint32_t order = (w[0] >> 8) & 0xffu;

		printk(NAME ": tsprobe: arm %u: K3 map 0x%02x, expected 0x%02x: %s; %u pixels the clear value, "
		       "%u the surface's\n", arm, w[0] & 0xffu, want,
		       (order & 0x80u) ? "no known order" : (order & 1u) ? "low nibble first" : "high nibble first",
		       w[2] >> 16, w[2] & 0xffffu);
	}

	if (gl_test_tsprobe_page(TSP_TAG_X + arm, w)) {
		return;
	}
	if (steps < 3) {
		printk(NAME ": tsprobe: arm %u: first difference: K2 did not complete\n", arm);
	} else if (w[0] == 0xffffffffu) {
		printk(NAME ": tsprobe: arm %u: first difference: none\n", arm);
	} else {
		uint32_t i = w[0] >> 16;

		printk(NAME ": tsprobe: arm %u: first difference: pixel (%u, %u), low half read %04x, clear value %08x\n",
		       arm, i % PD_W, i / PD_W, w[0] & 0xffffu, w[1]);
	}
	if (steps >= 2) {
		if ((w[2] >> 16) == TSP_NOT_FOUND) {
			printk(NAME ": tsprobe: arm %u: tile-status buffer: filled whole\n", arm);
		} else {
			printk(NAME ": tsprobe: arm %u: tile-status buffer: first wrong dword %u\n", arm, w[2] >> 16);
		}
	}
	printk(NAME ": tsprobe: arm %u: guard dwords changed: %u\n", arm, w[2] & 0xffffu);
}
#endif

static int run(void)
{
	const struct device *gpu = DEVICE_DT_GET_ONE(vivante_gc);
	int gl_case = CONFIG_GL_TEST_MP2_CASE;
	int sel = board_selector();
	bool one;
	int rc;

	if (sel >= 1 && sel <= 999) {
		gl_case = sel;
	}
	one = gl_case != 7;
	gl_test_skip = CONFIG_GL_TEST_MP2_SKIP;
#ifdef CONFIG_GL_TEST_MP2_LANE_Z_AB
	/* the lane-z A/B: every case under arms 0, 5 (dual16-sh-config), 6
	 * (ps-msaa-config-init), 0, 8 (vs-8b8-init), 0, 9 (usc-control-init), 0,
	 * 10 (fs-dp-split), 0, 11 (vs-zw-split), 0, 13 (vs-out-split), 0,
	 * 7 (flop-reset) and 0 (the table is in gl_test.c) */
	gl_test_lane_z_ab = 1;
#endif
#ifdef CONFIG_GL_TEST_MP2_VS_OUT_QUARTER_AB
	BUILD_ASSERT(!IS_ENABLED(CONFIG_GL_TEST_MP2_LANE_Z_AB), "one A/B an image");
	/* the vertex-output A/B: every case under Mesa's word, the quarter and
	 * Mesa's again (gl_test.c) */
	gl_test_vs_out_quarter_ab = 1;
#endif

#ifdef CONFIG_GL_TEST_MP2_SET_HEAD
	{
		const int *set = NULL;
		unsigned n = MIN(gl_test_set_cases(&set), (unsigned)CONFIG_GL_TEST_MP2_SET_HEAD_CASES);

		if (n == 1u) {
			/* one case alone, without the walk's list */
			gl_case = set[0];
			one = true;
		} else {
			unsigned stored = 0;

			gl_case = gl_test_set_list(set, n, &stored);
			n = stored;
			one = false;
		}
		printk(NAME ": the first %u case(s) of the regression set, from case %d\n", n, set[0]);
	}
#endif
	if (CONFIG_GL_TEST_MP2_CASES[0] != '\0') {
		static int list[64];
		int n = parse_list(CONFIG_GL_TEST_MP2_CASES, list, 64);

		if (n <= 0) {
			printk(NAME ": FAIL: CONFIG_GL_TEST_MP2_CASES is not a list of cases: %s\n",
			       CONFIG_GL_TEST_MP2_CASES);
			return -EINVAL;
		}
		if (n == 1) {
			gl_case = list[0];
			one = true;
		} else {
			unsigned stored = 0;

			gl_case = gl_test_set_list(list, (unsigned)n, &stored);
			one = false;
			printk(NAME ": the list %s (%u cases) on one context\n", CONFIG_GL_TEST_MP2_CASES,
			       stored);
		}
	}
	printk(NAME ": case %d on the STM32MP257F-DK's GPU%s%s (lifetime %u ms)\n", gl_case,
	       CONFIG_GL_TEST_MP2_SKIP[0] ? ", skipping " : "", CONFIG_GL_TEST_MP2_SKIP,
	       mp2_lifetime_ms());

	board_progress(YK_RECORD_WHERE_STAGE | YK_RECORD_STAGE_MAIN);
	if (!device_is_ready(gpu) || !gc_alive(gpu)) {
		printk(NAME ": FAIL: the GPU device did not initialise\n");
		board_result(YK_RECORD_KIND_CASE, case_w1(gl_case, -1, YK_RECORD_CASE_NO_DEVICE), 0, 0);
		return -ENODEV;
	}
	/* gl_test_run() brings the OSAL and the backend up itself; the render
	 * service has to exist first because the OSAL forwards to it. */
	rc = gc_render_init(gpu);
	if (rc) {
		printk(NAME ": FAIL: gc_render_init: %d\n", rc);
		board_result(YK_RECORD_KIND_CASE, case_w1(gl_case, -1, YK_RECORD_CASE_NO_DEVICE), 1, 0);
		return rc;
	}
	board_progress(YK_RECORD_WHERE_STAGE | YK_RECORD_STAGE_RENDER_INIT_DONE);
#ifdef CONFIG_GL_TEST_GC_TS_PROBE
	gl_test_tsprobe_arm = CONFIG_GL_TEST_MP2_TS_PROBE_ARM;
	gl_test_probe_progress = ts_probe_step;
#endif
	if (CONFIG_GL_TEST_PANEL) {
		panel_window();
	}

	{
		int64_t t0 = k_uptime_get();

		rc = gl_test_run(gl_case, 0, 0, 0, 0, 0);
		printk(NAME ": the suite took %lld ms\n", (long long)(k_uptime_get() - t0));
	}
#ifdef CONFIG_GL_TEST_GC_TS_PROBE
	ts_probe_report();
#endif
	/* the OSAL's close record: the pending-free queue's counters */
	osal_zephyr_diag_print();
	if (one) {
		one_case_tally(gl_case, rc);
	}
	report(gl_case, one, rc);
	if (rc != 0 && gc_render_ready()) {
		gc_render_stall_dump(NAME " failed");
	}
	if (CONFIG_GL_TEST_PANEL) {
		/* a failed panel step fails the run even when the suite passed */
		int prc = panel_show();

		if (rc == 0) {
			rc = prc;
		}
	}
	return rc;
}

int main(void)
{
	board_finish(NAME, run());
}
