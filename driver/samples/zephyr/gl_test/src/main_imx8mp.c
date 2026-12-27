/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/*
 * gc_gl_test - the GL test suite on the i.MX8MP's Vivante GC7000UL.
 *
 * tools/pvrlab/gl_test.c is the on-silicon suite the PowerVR side is held to:
 * forty-odd cases, every one of them checked by reading pixels back, covering
 * uniforms, textures, depth and stencil, cull, scissor, FBOs, blending and
 * colour masks, every primitive mode, client arrays, VAOs, EGLImage and the
 * stencil-then-cover fills FemtoVG draws with. The same file compiles here:
 * it is GL-level and portable, and only the few lines that start the backend
 * know which GPU this is.
 *
 * Running it is the point. A triangle proves the pipe; this proves the
 * backend, and it does it case by case, so a failure names itself instead of
 * arriving as "the UI is black".
 *
 * Reading a run, on a board with no console: the result record in the SNVS
 * (report_result: the case, or the set's counts and first two failures),
 * which survives the SoC reset. The image resets the SoC right after the
 * record is written (gc_sample_finish_recorded), so a one-case run costs its
 * boot and the case, not a hold. Only the diagnostic knobs whose answer has
 * no record field (REPORT_COUNTERS, DEPTH_VALUE, DEPTH_PROBE,
 * REPORT_CHECK_COLOUR) still put a code in the return time
 * (gc_sample_hold_code: 70 s + CONFIG_GC_SAMPLE_HOLD_CODE_STEP s * code).
 */
#include <zephyr/kernel.h>
#include <zephyr/device.h>
#include <zephyr/devicetree.h>
#include <zephyr/logging/log.h>
#include <zephyr/sys/printk.h>
#include <zephyr/sys/util.h>

#include <gc_render.h>

#if defined(CONFIG_YAKOGL_VIVANTE_DEPTH_GUARD)
/* For the depth canary only; the probe lives in the backend, which is where
 * the depth allocation's shape is known. */
#include "backend.h"
#endif

#include "gc_sample.h"
#include "gc_result.h"
#include "osal_internal.h" /* osal_zephyr_diag_print */
#ifdef CONFIG_YAKOGL_DRV_DISPLAY_IMX8MP
#include "imx8mp_display.h"
#endif
#if CONFIG_GC_GL_TEST_SHOW_SECONDS > 0
#include <gc_draw.h>
#endif

LOG_MODULE_REGISTER(gc_gl_test, LOG_LEVEL_INF);

/*
 * The suite takes longer than the watchdog Linux left armed, so it cannot be
 * fed from the work: a thread of its own does it, and past a deadline it
 * gives up on the suite and resets the SoC rather than leaving the board to
 * the watchdog's two silent minutes. Its deadline is bounded, which is the
 * lab rule -- feeding that watchdog forever once cost a day of board time.
 *
 * The first run of this sample came back in 132 s, which is WDOG1's 124..128
 * plus the boot: the suite had been cut off part way through and said
 * nothing about how far it got.
 */
/*
 * The case the suite was in when a fence first failed to complete, or -1.
 *
 * A kick that never completes costs two seconds and, because gc_isr frees a
 * hardware event only when its interrupt arrives, leaks its event for good.
 * Thirty of those and every later submit pays a second as well. That reads
 * from the outside as "the suite got slow", which is how it has been read so
 * far. Naming the case it started in turns a hang back into a hang.
 */
static volatile int s_hang_case = -1;

/* The select only exists when the counters are asked for; this function is
 * compiled either way. */
#ifndef CONFIG_GC_GL_TEST_COUNTER_SELECT
#define CONFIG_GC_GL_TEST_COUNTER_SELECT 0
#endif

/*
 * What the run spent its waiting on, as six bits: bit 5 says at least one
 * submit found all thirty hardware events in flight (a 1 s wait), and the low
 * five are how many 2 s fence waits gave up, saturating at 31.
 *
 * The regression set does not finish inside its deadline while every case on
 * its own finishes in seconds, so something accumulates across the cases. The
 * two waits long enough to account for that are the only ones in the path,
 * and this is the only way to tell them apart on a board with no console.
 */
static unsigned int counter_code(void)
{
	uint32_t fence_timeouts = 0, event_busy = 0, wait_ms = 0;

	gc_render_counters(&fence_timeouts, &event_busy, &wait_ms);
	LOG_INF("gc_gl_test: %u fence timeouts, %u event starvations, %u ms waiting",
		fence_timeouts, event_busy, wait_ms);

	if (CONFIG_GC_GL_TEST_COUNTER_SELECT == 1) {
		/* Seconds spent in the two waits, which is the question the
		 * flags only stand in for. 63 means "63 or more", which is
		 * where a regression set lands: use select 2 to see past it. */
		return MIN(wait_ms / 1000u, 63u);
	}
	if (CONFIG_GC_GL_TEST_COUNTER_SELECT == 3) {
		/* The case a kick first failed to complete in; 63 when none
		 * did, because a case number of 0 is a real answer. */
		return s_hang_case < 0 || s_hang_case > 62 ? 63u
						           : (unsigned int)s_hang_case;
	}
	if (CONFIG_GC_GL_TEST_COUNTER_SELECT == 2) {
		/* The same in units of eight seconds, so the scale reaches the
		 * 400 s a set is given instead of saturating a sixteenth of
		 * the way in. One code step is 8 s; 63 means 504 s or more. */
		return MIN(wait_ms / 8000u, 63u);
	}
	return (event_busy ? 32u : 0u) | MIN(fence_timeouts, 31u);
}

static volatile bool s_suite_done;
static volatile unsigned int s_stage;   /* 0 before the suite, 1 inside, 2 after */


/* Which case the suite is in, set by run_case() in gl_test.c. */
extern volatile int gl_test_current_case;

#define SUPERVISOR_TICK_MS 250
#define SUPERVISOR_STACK   2048

static void supervisor(void *a, void *b, void *c)
{
	const int64_t deadline_ms = (int64_t)CONFIG_GC_GL_TEST_DEADLINE_SECONDS * 1000;

	ARG_UNUSED(a);
	ARG_UNUSED(b);
	ARG_UNUSED(c);
	while (true) {
		gc_sample_service_wdog();
		if (s_hang_case < 0) {
			uint32_t fence_timeouts = 0;

			gc_render_counters(&fence_timeouts, NULL, NULL);
			if (fence_timeouts) {
				s_hang_case = gl_test_current_case;
				LOG_ERR("gc_gl_test: a kick did not complete in case %d",
					s_hang_case);
			}
		}
		if (!s_suite_done && k_uptime_get() > deadline_ms) {
			int c = gl_test_current_case;

			LOG_ERR("gc_gl_test: the suite did not finish in %d s (stage %u, "
				"case %d); resetting", CONFIG_GC_GL_TEST_DEADLINE_SECONDS,
				s_stage, c);
			gc_sample_verdict("gc_gl_test", false, "the suite did not finish in time");
			/* A sweep keeps its own record: the cases it finished,
			 * and by the count in w0, which case it hung in. */
			if (!IS_ENABLED(CONFIG_GC_GL_TEST_SWEEP)) {
				gc_result_case(c < 0 ? 0xffffu : (unsigned int)c, -1,
					       GC_RESULT_CASE_UNFINISHED, s_stage, 0);
			}
			/* The record names the case (UNFINISHED); the counters
			 * have no record field, so they keep the coded hold. */
			if (IS_ENABLED(CONFIG_GC_GL_TEST_REPORT_COUNTERS)) {
				gc_sample_hold_code(counter_code());
			}
			gc_sample_finish_recorded();
		}
		k_sleep(K_MSEC(SUPERVISOR_TICK_MS));
	}
}

K_THREAD_DEFINE(gc_gl_test_supervisor, SUPERVISOR_STACK, supervisor, NULL, NULL, NULL,
		K_PRIO_COOP(1), 0, 0);

int gl_test_run(int gl_case, int pretransform, unsigned int ppp_ctrl, int debug, int no_coalesce, int panel);

extern unsigned int gl_test_passed, gl_test_total, gl_test_skipped;
extern int gl_test_first_fail, gl_test_first_fail_at, gl_test_second_fail, gl_test_first_skip;
extern volatile int gl_test_check_no, gl_test_first_bad_check;
extern const char *gl_test_skip;
extern volatile uint32_t gl_test_first_bad_got, gl_test_first_bad_want;
int gl_test_msaa_page(unsigned int tag, uint32_t *w);
int gl_test_kick_diff_page(unsigned int tag, uint32_t *w);
extern unsigned int gl_test_kick_diff_cases;
#ifdef CONFIG_GL_TEST_GC_TS_PROBE
/* cases 246 tsprobe and 247 dlayout (gl_test_tsprobe.inc) */
int gl_test_tsprobe_page(unsigned int tag, uint32_t *w);
extern unsigned int gl_test_tsprobe_arm;
extern void (*gl_test_probe_progress)(uint32_t where);
extern uint32_t (*gl_test_probe_timeouts)(void);
#endif
/* case 222 dtpu's page of every check (gl_test_dtpu.inc): selector
 * GC_RESULT_PERF_SEL | 0xb0 */
int gl_test_dtpu_page(unsigned int tag, uint32_t *w);

/* A colour as six bits: the marker, then one bit per channel at half scale.
 * Enough to tell red from green from blue, which is what a texture or a mip
 * level failing usually comes down to. 32 black .. 39 white.
 *
 * gl_test's pixels are 0xAABBGGRR, the order read_topdown() leaves them in
 * and the order its expectations are written in (red is 0xff0000ff). */
static unsigned int colour_code(uint32_t px)
{
	return 32u | ((px & 0xffu) >= 128u ? 4u : 0u)
		   | (((px >> 8) & 0xffu) >= 128u ? 2u : 0u)
		   | (((px >> 16) & 0xffu) >= 128u ? 1u : 0u);
}

/*
 * The record Linux reads back from the SNVS after the reset (gc_result.h):
 * got and want exactly, where the hold time can carry six bits of one of them.
 * Written whatever the hold then reports, so it never depends on which
 * reporting option the image was built with.
 */
#ifdef CONFIG_GC_GL_TEST_SWEEP
int gl_test_set_list(const int *cases, unsigned n, unsigned *stored);

static uint32_t s_sweep_w[3];
static uint32_t s_sweep_done;
static uint64_t s_sweep_pass;   /* bit i: case FIRST + i passed */
static int s_sweep_last = -1;   /* the last case run */
extern uint32_t gl_test_leaked_error_cases[4];

#ifdef CONFIG_GL_TEST_GC_TILED_RT_AB
/*
 * CONFIG_GL_TEST_GC_TILED_RT_AB: the run's case list is the chosen cases
 * twice over, on one context in one boot. The knob is off for the first
 * half and is switched on after the first half's last case; the walker
 * calls gl_test_case_result after every case, which is the only hook
 * between two cases. Console lines, one per case and one per arm:
 *   gc_gl_test: CASE <n> arm=off|on <PASS|FAIL|SKIP>
 *   gc_gl_test: AB arm=off|on: <p> of <t> passed
 */
extern void gc_debug_set_tiled_rt(int on);
static unsigned s_ab_half;     /* cases per arm */
static unsigned s_ab_seen;     /* cases finished, both arms */
static unsigned s_ab_pass[2];

static void ab_case_done(int c, int rc)
{
	unsigned arm = s_ab_half && s_ab_seen >= s_ab_half ? 1u : 0u;

	if (s_ab_half == 0) {
		return;
	}
	if (rc == 0) {
		s_ab_pass[arm]++;
	}
	LOG_INF("gc_gl_test: CASE %d arm=%s %s", c, arm ? "on" : "off",
		rc == 0 ? "PASS" : rc == -3 ? "SKIP" : "FAIL");
	s_ab_seen++;
	if (s_ab_seen == s_ab_half || s_ab_seen == 2 * s_ab_half) {
		LOG_INF("gc_gl_test: AB arm=%s: %u of %u passed", arm ? "on" : "off",
			s_ab_pass[arm], s_ab_half);
	}
	if (s_ab_seen == s_ab_half) {
		gc_debug_set_tiled_rt(1);
		LOG_INF("gc_gl_test: gc_tiled_rt=1 (arm on)");
	}
}
#endif

/* gl_test's walker calls this after each case (the weak default is a no-op). */
void gl_test_case_result(int c, int rc)
{
	int i = c - CONFIG_GC_GL_TEST_SWEEP_FIRST;
	uint32_t st = rc == 0 ? 1u : rc == -1 ? 2u : 3u;

#ifdef CONFIG_GL_TEST_GC_TILED_RT_AB
	ab_case_done(c, rc);
#endif
	if (i < 0 || i >= GC_RESULT_SWEEP_CASES) {
		return;
	}
#ifdef CONFIG_GL_TEST_GC_TILED_RT_AB
	/* one record, two arms: a case's two bits keep the first arm that did
	 * not pass (arm off first), so the second arm cannot hide a failure */
	if (((s_sweep_w[i / 16] >> (2 * (i % 16))) & 3u) > 1u) {
		st = 0;
	} else if (st != 1u) {
		s_sweep_w[i / 16] &= ~(3u << (2 * (i % 16)));
	}
#endif
	s_sweep_w[i / 16] |= st << (2 * (i % 16));
	if (st == 1u) {
		s_sweep_pass |= 1ull << i;
	}
	s_sweep_last = c;
	s_sweep_done++;
	gc_result_write_tag(GC_RESULT_SWEEP, (uint8_t)MIN(s_sweep_done, 255u), s_sweep_w[0],
			    s_sweep_w[1], s_sweep_w[2]);
}

uint32_t yakogl_gpu_work_lost(void);

/* the counters record's leak fields: the first leaker's offset from first
 * (0xff none) << 8 | how many of the 48 leaked */
static uint32_t leak_fields(int first)
{
	uint32_t n = 0, at = 0xffu;

	for (int i = 0; i < GC_RESULT_SWEEP_CASES; i++) {
		int c = first + i;

		if (c >= 0 && c < 128 &&
		    (gl_test_leaked_error_cases[c / 32] & (1u << (c % 32)))) {
			if (at == 0xffu) {
				at = (uint32_t)i;
			}
			n++;
		}
	}
	return at << 8 | n;
}

/* CONFIG_GC_GL_TEST_SWEEP_LISTS entry k as case numbers inside the sweep's
 * range; 0 when there is no such entry */
static unsigned parse_list(int k, int *list, unsigned max)
{
	const char *p = CONFIG_GC_GL_TEST_SWEEP_LISTS;
	const int f = CONFIG_GC_GL_TEST_SWEEP_FIRST;
	unsigned n = 0;

	for (int i = 0; i < k && *p; p++) {
		if (*p == ';') {
			i++;
		}
	}
	while (*p && *p != ';' && n < max) {
		int a = 0, b;

		while (*p == ' ' || *p == ',') {
			p++;
		}
		if (*p < '0' || *p > '9') {
			break;
		}
		while (*p >= '0' && *p <= '9') {
			a = a * 10 + (*p++ - '0');
		}
		b = a;
		if (*p == '-') {
			p++;
			b = 0;
			while (*p >= '0' && *p <= '9') {
				b = b * 10 + (*p++ - '0');
			}
		}
		for (int c = a; c <= b && n < max; c++) {
			/* 7 is the regression set, not a case */
			if (c != 7 && c >= f && c < f + GC_RESULT_SWEEP_CASES) {
				list[n++] = c;
			}
		}
	}
	return n;
}
#endif

/*
 * Case 16's x4 probes without a console (gl_test.c, gl_test_msaa_page): the
 * selector GC_RESULT_PERF_SEL | tag, tag 0xf0..0xfd, runs case 16 alone and
 * ends with that page of its readings as a PERF record, w0's low byte = the
 * tag, instead of the case's CASE record. Without the selector the run ends
 * with its CASE record as before. The tag, or -1 when the selector is not
 * one (or the image does not run case 16).
 */
static int msaa_page_tag(void)
{
	int sel = gc_result_selector();

#ifdef CONFIG_GC_GL_TEST_SWEEP
	if (CONFIG_GC_GL_TEST_SWEEP_FIRST > 16 || CONFIG_GC_GL_TEST_SWEEP_FIRST + GC_RESULT_SWEEP_CASES <= 16) {
		return -1;
	}
#else
	if (CONFIG_GC_GL_TEST_CASE != 16) {
		return -1;
	}
#endif
	if (sel < (int)GC_RESULT_PERF_SEL + 0xf0 || sel > (int)GC_RESULT_PERF_SEL + 0xfd) {
		return -1;
	}
	return sel - (int)GC_RESULT_PERF_SEL;
}

/*
 * Case 222 dtpu's page (gl_test_dtpu.inc, gc-depth-sample.md "Reading the
 * dtpu page"): the selector GC_RESULT_PERF_SEL | 0xb0 runs case 222 alone and
 * ends with the outcome of its checks 3..8 as a PERF record. 1 when the
 * selector is that one and this image runs case 222 (alone, or in its sweep
 * range), else 0.
 */
static int dtpu_page_sel(void)
{
	if (gc_result_selector() != (int)GC_RESULT_PERF_SEL + 0xb0) {
		return 0;
	}
#ifdef CONFIG_GC_GL_TEST_SWEEP
	return CONFIG_GC_GL_TEST_SWEEP_FIRST <= 222 &&
	       222 < CONFIG_GC_GL_TEST_SWEEP_FIRST + GC_RESULT_SWEEP_CASES;
#else
	return CONFIG_GC_GL_TEST_CASE == 222;
#endif
}

/*
 * KICK_DIFF pages for cases 2 and 10 (#5, #10; gl_test.c, the block above
 * gl_test_kick_diff_page; docs/notes/gc-kick-diff.md): the
 * selector GC_RESULT_PERF_SEL | list << 8 | tag, tag 0xe0 | case (0xe2 case
 * 2, 0xea case 10), arms the instrument for that case only and ends the run
 * with its page as a PERF record, w0's low byte = the tag, instead of the
 * run's usual record. `list` 0 runs the case alone; `list` k (1..15) runs
 * entry k - 1 of CONFIG_GC_GL_TEST_SWEEP_LISTS, the run the selector
 * GC_RESULT_SWEEP_SEL_LIST + k - 1 makes without the instrument: one image,
 * the knob toggled by the selector alone, is the base arm and the KICK_DIFF
 * arm. A selector outside 0x1000..0x1fff, a tag outside 0xe0..0xef, or a
 * case this image does not run is not one (-1). *list gets `list`.
 */
static int kick_diff_tag(int *list)
{
	int sel = gc_result_selector();
	int tag = sel & 0xff, c = tag & 0xf;

	if (sel < 0 || (sel & ~0xfff) != (int)GC_RESULT_PERF_SEL || tag < 0xe0 || tag > 0xef) {
		return -1;
	}
	*list = (sel >> 8) & 0xf;
#ifdef CONFIG_GC_GL_TEST_SWEEP
	if (c < CONFIG_GC_GL_TEST_SWEEP_FIRST || c >= CONFIG_GC_GL_TEST_SWEEP_FIRST + GC_RESULT_SWEEP_CASES) {
		return -1;
	}
#else
	if (*list != 0 || CONFIG_GC_GL_TEST_CASE != c) {
		return -1;
	}
#endif
	return tag;
}

#ifdef CONFIG_GL_TEST_GC_TS_PROBE
/*
 * Cases 246 tsprobe and 247 dlayout (gl_test_tsprobe.inc,
 * docs/notes/gc-ts-probe.md): the selector GC_RESULT_PERF_SEL | tag, tag
 * 0xd0..0xdb (246, arm tag & 3) or 0xc0..0xcb (247, mode tag & 3), runs that
 * case alone and ends with that page as a PERF record, w0's low byte = the
 * tag. The tag, or -1 when the selector is not one; *the_case gets the case.
 */
static int ts_probe_tag(int *the_case)
{
	int sel = gc_result_selector();
	int tag = sel & 0xff;

	if (sel < 0 || (sel & ~0xff) != (int)GC_RESULT_PERF_SEL) {
		return -1;
	}
	if (tag >= 0xd0 && tag <= 0xdb) {
		*the_case = 246;
	} else if (tag >= 0xc0 && tag <= 0xcb) {
		*the_case = 247;
	} else {
		return -1;
	}
	return tag;
}

/* a PROGRESS record before each kick of the probe: a wedge leaves it */
static void ts_probe_progress(uint32_t where)
{
	gc_result_progress(where);
	gc_sample_service_wdog();
}

static uint32_t ts_probe_timeouts(void)
{
	uint32_t timeouts = 0;

	gc_render_counters(&timeouts, NULL, NULL);
	return timeouts;
}

/* Arm the case for the selector's tag: its arm or mode and the two hooks.
 * The case number, or -1 when the selector is not a probe page. */
static int ts_probe_arm(void)
{
	int c, tag = ts_probe_tag(&c);

	gl_test_probe_progress = ts_probe_progress;
	gl_test_probe_timeouts = ts_probe_timeouts;
	if (tag < 0) {
		return -1;
	}
	gl_test_tsprobe_arm = (unsigned int)tag & 3u;
	LOG_INF("gc_gl_test: case %d alone, %s %u, page 0x%02x", c, c == 246 ? "arm" : "mode",
		gl_test_tsprobe_arm, tag);
	return c;
}
#endif

static void report_result(int rc)
{
	int the_case = CONFIG_GC_GL_TEST_CASE;
	int page = msaa_page_tag();
	int kd_list;
	int kd_page = kick_diff_tag(&kd_list);

#ifdef CONFIG_GL_TEST_GC_TS_PROBE
	{
		int pc, ts_page = ts_probe_tag(&pc);

		if (ts_page >= 0) {
			uint32_t w[3];

			if (gl_test_tsprobe_page((unsigned int)ts_page, w) == 0) {
				LOG_INF("gc_gl_test: case %d page 0x%02x", pc, ts_page);
				gc_result_write_tag(GC_RESULT_PERF, (uint8_t)ts_page, w[0], w[1], w[2]);
				return;
			}
			/* the case's CASE record says why (a skip, a refusal) */
			LOG_ERR("gc_gl_test: no page 0x%02x (case %d did not get that far)", ts_page, pc);
#ifdef CONFIG_GC_GL_TEST_SWEEP
			return;   /* the sweep's own record stays the verdict */
#endif
			the_case = pc;
		}
	}
#endif

	if (dtpu_page_sel()) {
		uint32_t w[3];

		if (gl_test_dtpu_page(0xb0, w) == 0) {
			LOG_INF("gc_gl_test: case 222 dtpu page 0xb0");
			gc_result_write_tag(GC_RESULT_PERF, 0xb0, w[0], w[1], w[2]);
			return;
		}
		LOG_ERR("gc_gl_test: no dtpu page (case 222 did not reach its arms)");
#ifdef CONFIG_GC_GL_TEST_SWEEP
		return;   /* the sweep's own record stays the verdict */
#endif
		the_case = 222;
	}

	if (kd_page >= 0) {
		uint32_t w[3];

		if (gl_test_kick_diff_page((unsigned int)kd_page, w) == 0) {
			LOG_INF("gc_gl_test: case %d KICK_DIFF page 0x%02x", kd_page & 0xf, kd_page);
			gc_result_write_tag(GC_RESULT_PERF, (uint8_t)kd_page, w[0], w[1], w[2]);
			return;
		}
		LOG_ERR("gc_gl_test: no KICK_DIFF page 0x%02x (case %d did not run)", kd_page,
			kd_page & 0xf);
#ifdef CONFIG_GC_GL_TEST_SWEEP
		return;   /* the sweep's own record stays the verdict */
#endif
	}

	if (page >= 0) {
		uint32_t w[3];

		if (gl_test_msaa_page((unsigned int)page, w) == 0) {
			LOG_INF("gc_gl_test: case 16 probe page 0x%02x", page);
			gc_result_write_tag(GC_RESULT_PERF, (uint8_t)page, w[0], w[1], w[2]);
			return;
		}
		LOG_ERR("gc_gl_test: no case 16 probe page 0x%02x (the 4x half did not run)", page);
#ifdef CONFIG_GC_GL_TEST_SWEEP
		return;   /* the sweep's own record stays the verdict */
#endif
	}

#ifdef CONFIG_GC_GL_TEST_SWEEP
	/* The sweep's record is already there, rewritten after every case --
	 * unless a selector asked for one case alone, which ends with that
	 * case's check record, or for the leaks (gc_result.h). */
	{
		int only = gc_result_selector();
		const int f = CONFIG_GC_GL_TEST_SWEEP_FIRST;

		if (only >= (int)GC_RESULT_SWEEP_SEL_LEAKS) {
			uint32_t timeouts = 0;

			gc_render_counters(&timeouts, NULL, NULL);
			gc_result_write_tag(GC_RESULT_SWEEP, GC_RESULT_SWEEP_TAG_LEAKS,
					    MIN(yakogl_gpu_work_lost(), 0xffffu) << 16 |
						    MIN(gc_render_resets(), 0xffu) << 8 |
						    MIN(timeouts, 0xffu),
					    (uint32_t)(s_sweep_pass >> 32) << 16 | leak_fields(f),
					    (uint32_t)s_sweep_pass);
			return;
		}
		if (only < 0 || only >= GC_RESULT_SWEEP_CASES || s_sweep_last < 0) {
			return;
		}
		the_case = s_sweep_last;
	}
#endif
	if (the_case == 7) {
		/* pass or fail, one form: the counts say which (gc_result.h,
		 * CASE_SET), as rc (the walker's fails ? -1 : 0) does */
		gc_result_set(gl_test_first_fail, gl_test_second_fail, gl_test_first_skip,
			      gl_test_skipped, gl_test_passed, gl_test_total);
	} else if (rc == 0) {
		gc_result_case(the_case, -1, GC_RESULT_CASE_PASS,
			       (uint32_t)gl_test_check_no, 0);
	} else if (gl_test_first_bad_check < 0) {
		gc_result_case(the_case, -1, GC_RESULT_CASE_NO_CHECK,
			       (uint32_t)gl_test_check_no, 0);
	} else {
		gc_result_case(the_case, gl_test_first_bad_check,
			       GC_RESULT_CASE_CHECK, gl_test_first_bad_got,
			       gl_test_first_bad_want);
	}
}

#if CONFIG_GC_GL_TEST_SHOW_SECONDS > 0
/*
 * GC_GL_TEST_SHOW_SECONDS: a picture on the display after the suite, for a
 * capture of the screen. The GPU draws it (gc_draw: the resolve engine's
 * clear, then gc_triangle's three-colour triangle through the 3D pipe) into a
 * linear XRGB8888 buffer of the display's size from the carve-out, which is
 * Normal non-cacheable, so the display reads what the GPU wrote once the
 * fence is signalled. Nothing here decides the run's verdict: the record is
 * written before this, and every step only logs.
 */
static void show_picture(void)
{
	static const struct gc_vertex tri[3] = {
		{ .pos = { 0.0f, 0.8f, 0.0f, 1.0f }, .color = { 1.0f, 0.0f, 0.0f, 1.0f } },
		{ .pos = { -0.8f, -0.8f, 0.0f, 1.0f }, .color = { 0.0f, 1.0f, 0.0f, 1.0f } },
		{ .pos = { 0.8f, -0.8f, 0.0f, 1.0f }, .color = { 0.0f, 0.0f, 1.0f, 1.0f } },
	};
	uint32_t w = 0, h = 0, fence = 0;
	struct gc_bo bo;
	struct gc_target t;
	int rc;

	imx8mp_display_geometry(&w, &h);
	t.width = w;
	t.height = h;
	t.stride = ROUND_UP(w * 4u, 64u);
	rc = gc_render_alloc((size_t)t.stride * h, 64, &bo);
	if (rc) {
		LOG_ERR("gc_gl_test: show: gc_render_alloc(%ux%u): %d", w, h, rc);
		return;
	}
	t.gpu = bo.gpu;
	t.cpu = bo.cpu;
	rc = gc_draw_clear(&t, gc_rgb(0x10, 0x20, 0x40), &fence);
	if (rc == 0) {
		rc = gc_render_wait(fence, 2000);
	}
	if (rc == 0) {
		rc = gc_draw_triangle(&t, tri, &fence);
	}
	if (rc == 0) {
		rc = gc_render_wait(fence, 2000);
	}
	gc_sample_service_wdog();
	LOG_INF("gc_gl_test: show: drew %ux%u at 0x%llx: %d; centre 0x%06x, top 0x%06x, "
		"corner 0x%06x", w, h, (unsigned long long)bo.phys, rc,
		gc_target_pixel(&t, w / 2u, h / 2u), gc_target_pixel(&t, w / 2u, h / 5u),
		gc_target_pixel(&t, 4u, 4u));
	rc = imx8mp_display_on((uintptr_t)bo.phys, t.stride);
	LOG_INF("gc_gl_test: show: imx8mp_display_on = %d, running %d, health 0x%x; holding %d s",
		rc, imx8mp_display_is_running(), imx8mp_display_health(),
		CONFIG_GC_GL_TEST_SHOW_SECONDS);
	/* the supervisor feeds the watchdog meanwhile */
	k_sleep(K_SECONDS(CONFIG_GC_GL_TEST_SHOW_SECONDS));
	LOG_INF("gc_gl_test: show: done, health 0x%x", imx8mp_display_health());
}
#endif

int main(void)
{
	const struct device *gpu = DEVICE_DT_GET_ONE(vivante_gc);
	int rc;

#ifdef CONFIG_YAKOGL_DRV_DISPLAY_IMX8MP
	/* Backlight on before anything else: on the normal kexec route Linux
	 * leaves the LCDIF scanning and the backlight off, so the panel
	 * console is drawing into a picture nobody can see. Nothing else about
	 * the display is touched -- this sample never shows a rendered frame,
	 * it only reads pixels back. */
	(void)imx8mp_display_on(0, 0);
#endif
#ifdef CONFIG_GC_GL_TEST_MSAA
	{
		extern void gc_debug_set_msaa(int on);

		/* the 4x resolve and the EGL 4x config, for the measurement */
		gc_debug_set_msaa(CONFIG_GC_GL_TEST_MSAA_BITS);
		LOG_INF("gc_gl_test: gc_debug_msaa=%d (4x MSAA and its EGL config on)",
			CONFIG_GC_GL_TEST_MSAA_BITS);
	}
#endif
#if defined(CONFIG_GC_GL_TEST_MRT4)
	{
		extern int gc_debug_set_draw_targets(int n);

		/* before the first context: GL_MAX_DRAW_BUFFERS answers 4 for case 245 */
		int prev = gc_debug_set_draw_targets(4);

		LOG_INF("gc_gl_test: gc_debug_set_draw_targets(4) -> %d (CONFIG_GC_GL_TEST_MRT4=y)",
			prev);
	}
#endif
#ifdef CONFIG_GC_GL_TEST_UNIIDX_NO_CLAMP
	{
		extern void shc_debug_set_uniidx(int bits);

		/* before the first glCompileShader: the compiler reads it there */
		shc_debug_set_uniidx(1);
		LOG_INF("gc_gl_test: shc_debug_uniidx=1 (no clamp before the offset multiply)");
	}
#endif
#ifdef CONFIG_GL_TEST_GC_TILED_RT
	{
		extern void gc_debug_set_tiled_rt(int on);

		/* before the first case: the backend reads it per scene */
		gc_debug_set_tiled_rt(1);
		LOG_INF("gc_gl_test: gc_tiled_rt=1 (tiled render targets and early depth on)");
	}
#endif
	gl_test_skip = CONFIG_GC_GL_TEST_SKIP;
	LOG_INF("gc_gl_test: case %d on the GC7000UL%s%s", CONFIG_GC_GL_TEST_CASE,
		CONFIG_GC_GL_TEST_SKIP[0] ? ", skipping " : "", CONFIG_GC_GL_TEST_SKIP);
	gc_sample_service_wdog();

	if (!device_is_ready(gpu)) {
		gc_sample_verdict("gc_gl_test", false, "the GPU device did not initialise");
		gc_result_case(CONFIG_GC_GL_TEST_CASE, -1, GC_RESULT_CASE_NO_DEVICE, 0, 0);
		gc_sample_finish_recorded();
		return 0;
	}
	/* gl_test_run() brings the OSAL and the backend up itself; the render
	 * service has to exist first because the OSAL forwards to it. */
	rc = gc_render_init(gpu);
	if (rc) {
		LOG_ERR("gc_render_init: %d", rc);
		gc_sample_verdict("gc_gl_test", false, "the render service did not come up");
		gc_result_case(CONFIG_GC_GL_TEST_CASE, -1, GC_RESULT_CASE_NO_DEVICE, 1, 0);
		gc_sample_finish_recorded();
		return 0;
	}

	{
		int64_t t0 = k_uptime_get();

		s_stage = 1;
#ifdef CONFIG_GC_GL_TEST_SWEEP
		{
			static int list[GC_RESULT_SWEEP_CASES * 2];
			unsigned n = 0;

			/* A reader's selector (gc_result.h) picks one case of
			 * the sweep's range to run alone, in a fresh boot: the
			 * same image then tells a case's own failure from one a
			 * previous case left behind on the shared context. */
			int only = gc_result_selector();

			if (msaa_page_tag() >= 0) {
				/* a case 16 probe page: case 16 alone, as its own index */
				only = 16 - CONFIG_GC_GL_TEST_SWEEP_FIRST;
			}
			if (dtpu_page_sel()) {
				/* the dtpu page: case 222 alone */
				only = 222 - CONFIG_GC_GL_TEST_SWEEP_FIRST;
			}
			{
				int kd_list, kd = kick_diff_tag(&kd_list);

				if (kd >= 0) {
					/* a KICK_DIFF page: that case alone, or a list */
					gl_test_kick_diff_cases = 1u << (kd & 0xf);
					only = kd_list == 0 ? (kd & 0xf) - CONFIG_GC_GL_TEST_SWEEP_FIRST
							    : (int)GC_RESULT_SWEEP_SEL_LIST + kd_list - 1;
					LOG_INF("gc_gl_test: KICK_DIFF armed for case %d (list %d)",
						kd & 0xf, kd_list);
				}
			}
#ifdef CONFIG_GL_TEST_GC_TS_PROBE
			{
				/* a tsprobe or dlayout page: that case alone */
				int pc = ts_probe_arm();

				if (pc >= CONFIG_GC_GL_TEST_SWEEP_FIRST &&
				    pc < CONFIG_GC_GL_TEST_SWEEP_FIRST + GC_RESULT_SWEEP_CASES) {
					only = pc - CONFIG_GC_GL_TEST_SWEEP_FIRST;
				} else if (pc >= 0) {
					LOG_ERR("gc_gl_test: case %d is not in this sweep's range", pc);
				}
			}
#endif
			if (only >= (int)GC_RESULT_SWEEP_SEL_LIST) {
				/* a list of the table, in its own order */
				n = parse_list(only - (int)GC_RESULT_SWEEP_SEL_LIST, list,
					       GC_RESULT_SWEEP_CASES);
				LOG_INF("gc_gl_test: list %d, %u cases",
					only - (int)GC_RESULT_SWEEP_SEL_LIST, n);
			}
			for (int i = 0; i < GC_RESULT_SWEEP_CASES &&
					only < (int)GC_RESULT_SWEEP_SEL_LIST; i++) {
				int c = CONFIG_GC_GL_TEST_SWEEP_FIRST + i;

				if (only >= 0 && only < GC_RESULT_SWEEP_CASES && i != only) {
					continue;
				}
				if (c == 7) {
					/* the regression set, not a case */
					gl_test_case_result(c, -3);
					continue;
				}
				list[n++] = c;
			}
#ifdef CONFIG_GL_TEST_GC_TILED_RT_AB
			/* the chosen cases twice: knob off, then on */
			if (n == 0) {
				LOG_ERR("gc_gl_test: tiled_rt A/B: no case chosen (selector or list)");
			} else {
				for (unsigned i = 0; i < n; i++) {
					list[n + i] = list[i];
				}
				s_ab_half = n;
				n *= 2;
				gc_debug_set_tiled_rt(0);
				LOG_INF("gc_gl_test: gc_tiled_rt A/B: %u cases, arm off first (gc_tiled_rt=0)",
					s_ab_half);
			}
#endif
			/* int against the unsigned selector macros: a bare -1
			 * ("no selector") would convert to 0xffffffff and take
			 * the list branch, running nothing. The casts above
			 * keep the compare signed. */
			rc = gl_test_run(gl_test_set_list(list, n, NULL), 0, 0, 0, 0, 0);
			if (n == 0) {
				/* a sweep that ran no case proved nothing */
				LOG_ERR("gc_gl_test: the sweep ran 0 cases");
				rc = -1;
			}
		}
#else
		{
			int kd_list, kd = kick_diff_tag(&kd_list);

			if (kd >= 0) {
				gl_test_kick_diff_cases = 1u << (kd & 0xf);
				LOG_INF("gc_gl_test: KICK_DIFF armed for case %d", kd & 0xf);
			}
		}
		{
			int the_case = CONFIG_GC_GL_TEST_CASE;
#ifdef CONFIG_GL_TEST_GC_TS_PROBE
			/* a tsprobe or dlayout page: that case alone */
			int pc = ts_probe_arm();

			if (pc >= 0) {
				the_case = pc;
			}
#endif
			rc = gl_test_run(the_case, 0, 0, 0, 0, 0);
		}
#endif
		s_stage = 2;
		LOG_INF("gc_gl_test: the suite took %lld s",
			(long long)((k_uptime_get() - t0) / 1000));
		/* the OSAL's close record: the pending-free queue's counters */
		osal_zephyr_diag_print();
	}

	/*
	 * 0 by default: the record is the reading and nothing waits. A
	 * diagnostic whose answer is a coded hold sets it, so that the hold is
	 * the only thing that varies in the return time (Kconfig).
	 */
	while (k_uptime_get() < (int64_t)CONFIG_GC_GL_TEST_SETTLE_SECONDS * 1000) {
		k_sleep(K_MSEC(100));
	}
	s_suite_done = true;
	report_result(rc);
	if (CONFIG_GC_GL_TEST_CASE == 7) {
		LOG_INF("gc_gl_test: %u of %u cases passed; failures: first case %d, second case %d; "
			"%u skipped, the first case %d", gl_test_passed, gl_test_total,
			gl_test_first_fail, gl_test_second_fail, gl_test_skipped, gl_test_first_skip);
	}
#if CONFIG_GC_GL_TEST_SHOW_SECONDS > 0
	show_picture();
#endif

#if defined(CONFIG_YAKOGL_VIVANTE_DEPTH_GUARD)
	/*
	 * Did the pixel engine write outside its depth surface?
	 *
	 * The canary went down when the buffer was allocated, so everything
	 * the GPU has done to it since is visible. The hold is 70 s + 6 s per
	 * step, and the steps are chosen so that a clean run is unmistakable:
	 *
	 *   0        nothing changed at all -- no depth write happened, which
	 *            is itself a finding and not a pass
	 *   1        the write stayed inside the surface
	 *   2..62    it ran outside, by (code - 1) * 4 KiB, rounded up
	 *   63       no depth buffer to look at
	 */
	if (IS_ENABLED(CONFIG_GC_GL_TEST_DEPTH_VALUE)) {
		uint32_t word = 0;
		int uniform = gc_depth_modal_word(&word);
		unsigned int code;

		if (uniform < 0)
			code = 63u;   /* no depth buffer at all */
		else if (uniform == 0)
			/* Not uniform, so there is no single stored value to
			 * report and the candidate word means nothing. A
			 * distinct code, because reading "no majority" as a
			 * depth value is how the first two runs of this probe
			 * were ambiguous: both returned 0, which could equally
			 * have been a surface the clear never covered. 62 is
			 * depth 0.969..0.984, which no clear in the suite asks
			 * for. */
			code = 62u;
		else
			code = word >> 26;
		LOG_INF("gc_gl_test: the depth surface mostly holds 0x%08x "
			"(%s), depth %u of 16777215 (hold code %u)",
			word, uniform > 0 ? "a majority" : "no majority",
			word >> 8, code);
		gc_sample_hold_code(code);
	}

	if (IS_ENABLED(CONFIG_GC_GL_TEST_DEPTH_PROBE)) {
		int32_t first = 0, last = 0;
		uint32_t outside = 0;
		unsigned int code;

		int changed = gc_depth_canary_scan(&first, &last, &outside);

		if (changed < 0) {
			code = 63u;          /* no depth buffer at all */
		} else if (changed == 0) {
			code = 0u;           /* the GPU wrote none of it */
		} else if (outside == 0u) {
			code = 1u;
		} else {
			code = 1u + DIV_ROUND_UP(outside, 4096u);
			code = MIN(code, 62u);
		}
		LOG_INF("gc_gl_test: depth write %d..%d relative to the surface, "
			"%u bytes outside it (hold code %u)",
			first, last, outside, code);
		gc_sample_hold_code(code);
		gc_sample_verdict("gc_gl_test", outside == 0u,
				  outside ? "the depth write ran outside its surface" : NULL);
		gc_sample_finish_recorded();
		return 0;
	}
#endif

	/*
	 * What the run waited on, for any case and not just the set. This sat
	 * inside the CASE == 7 branch, which meant a single case could not be
	 * asked whether it hung a kick -- the one question worth asking of a
	 * case that the set slows down after.
	 */
	if (IS_ENABLED(CONFIG_GC_GL_TEST_REPORT_COUNTERS)) {
		gc_sample_hold_code(counter_code());
		gc_sample_verdict("gc_gl_test", rc == 0,
				  rc ? "at least one case failed" : NULL);
		gc_sample_finish_recorded();
		return 0;
	}


	/*
	 * One case, reported as the check inside it that failed first.
	 *
	 * The plain PASS/FAIL holds say whether a case works, which is one bit
	 * per board run, and a board run is minutes on a shared board. Case 2
	 * alone makes twenty-odd checks -- four texture sizes, a gradient,
	 * three mip levels, two texture units -- and knowing which of them
	 * gave way is the difference between a fix and a guess. So:
	 *
	 *   1       the case passed
	 *   2..62   the first failing check, as 1 + its number in the case
	 *   63      it failed, but no check said so: a GL error, a shader that
	 *           would not link, or a check numbered past 61
	 *
	 * The plain holds are left alone when this is off, so the readings
	 * already written down keep their meaning.
	 */
	if (CONFIG_GC_GL_TEST_CASE != 7 &&
	    IS_ENABLED(CONFIG_GC_GL_TEST_REPORT_CHECK)) {
		unsigned int code;

		if (rc == 0) {
			code = 1u;
		} else if (gl_test_first_bad_check < 0 || gl_test_first_bad_check > 61) {
			code = 63u;
		} else if (IS_ENABLED(CONFIG_GC_GL_TEST_REPORT_CHECK_COLOUR)) {
			/* The check number is already known by now; what it read
			 * is the next question, and one more run answers it. */
			code = colour_code(gl_test_first_bad_got);
		} else {
			code = (unsigned int)gl_test_first_bad_check + 1u;
		}
		LOG_INF("gc_gl_test: case %d made %d checks; the first bad one is %d, "
			"which read 0x%08x and wanted 0x%08x (hold code %u)",
			CONFIG_GC_GL_TEST_CASE, gl_test_check_no, gl_test_first_bad_check,
			gl_test_first_bad_got, gl_test_first_bad_want, code);
		gc_sample_hold_code(code);
	}

	gc_sample_verdict("gc_gl_test", rc == 0,
			  rc ? "at least one case failed" : NULL);
	if (rc != 0 && gc_render_ready()) {
		gc_render_stall_dump("gc_gl_test failed");
	}
	gc_sample_finish_recorded();
	return 0;
}
