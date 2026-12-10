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
 * A reader's selector (board_selector(), the i.MX8MP's SNVS index; -1 on
 * the DK today) from 1 to 999 except 7 runs that one case alone instead.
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
 * CONFIG_GL_TEST_MP2_LANE_Z_AB (off by default) runs what is selected three
 * times, under each lane-z literal placement of the test knob
 * gc_debug_set_lane_z_literals (immediate, constant file, then the
 * profile's, whose result the tally and the record carry); gl_test.c,
 * "LANE-Z A/B".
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

#include <yakogl_board.h>
#include <yakogl_record.h>

#include <gc.h>
#include <gc_render.h>

#include "osal_internal.h" /* osal_zephyr_diag_print */
#include "stm32mp2.h"      /* mp2_lifetime_ms */

#define NAME "gl_test"

int gl_test_run(int gl_case, int pretransform, unsigned int ppp_ctrl, int debug, int no_coalesce, int panel);
int gl_test_set_list(const int *cases, unsigned n, unsigned *stored);
unsigned gl_test_set_cases(const int **cases);
void gl_test_shc_stats(unsigned *hits, unsigned *runs);

extern const char *gl_test_skip;
extern unsigned int gl_test_lane_z_ab;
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
	/* the lane-z A/B: every case under each literal placement (gl_test.c) */
	gl_test_lane_z_ab = 1;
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

	{
		int64_t t0 = k_uptime_get();

		rc = gl_test_run(gl_case, 0, 0, 0, 0, 0);
		printk(NAME ": the suite took %lld ms\n", (long long)(k_uptime_get() - t0));
	}
	/* the OSAL's close record: the pending-free queue's counters */
	osal_zephyr_diag_print();
	if (one) {
		one_case_tally(gl_case, rc);
	}
	report(gl_case, one, rc);
	if (rc != 0 && gc_render_ready()) {
		gc_render_stall_dump(NAME " failed");
	}
	return rc;
}

int main(void)
{
	board_finish(NAME, run());
}
