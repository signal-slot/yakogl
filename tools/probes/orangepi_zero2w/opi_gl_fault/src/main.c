/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/*
 * opi_gl_fault: every way a GPU job can fail, on purpose, and the frame after
 * it (issue #33058). Each case submits one frame that fails, by a descriptor
 * pointer changed at its submit (yd_h618_osal_inject) or by a shader that does
 * not end, some with an ordinary frame submitted behind it while it runs; then
 *
 *   - exactly one kick is lost, on the slot and for the reason expected, and
 *     the GPU was restarted once;
 *   - the frame that waited behind it, and an ordinary frame drawn afterwards,
 *     read back right;
 *   - that frame is shown for a second: opi_gl_spin's frame 0.
 *
 * The library sees what an application would: the glFinish() after the loss
 * counts it (yakogl_gpu_work_lost), the first glReadPixels() after it writes
 * nothing (src/gl/framebuffer.rs, read_pixels_sync), and the next frame is
 * drawn. That read is made here, apart from the frames' own.
 *
 *   step 121-134  the display on, black
 *   step 1        EGL, the GPU, the programs; an ordinary frame
 *   step 10*n+1   case n: the frame that fails, submitted and waited for
 *   step 10*n+2   case n: the frame behind it, read back
 *   step 10*n+3   case n: an ordinary frame, read back and shown
 *   step 101      frames that fail, one after each ordinary one: more than the
 *                 OSAL allows in a row, which is no limit on their number
 *   step 102      as many in a row as it allows, less one; an ordinary frame
 */
#include <string.h>

#include <zephyr/kernel.h>
#include <zephyr/sys/printk.h>

#include <GLES2/gl2.h>
#include <gles_osal.h>
#include <yakogl_board.h>
#include <yakogl_drivers.h>
#include <yakogl_record.h>

#include "fault_scene.h"
#include "spin_scene.h"

uint32_t yakogl_gpu_work_lost(void); /* src/core/backend.rs */

#define NAME "opi_gl_fault"

#define FRAGMENT 0u /* the slots */
#define VERTEX   1u

#define SLOW_US 60000u

/* board::orangepi_zero2w_osal::MAX_RESTARTS is 16 */
#define ALTERNATE 24u
#define IN_A_ROW  15u

/* How the loss must have been reported. */
enum how {
	MMU,     /* a translation fault, inside the 500 ms */
	ANY,     /* a fault, or stopped at the 500 ms: which one is not documented */
	TIMEOUT, /* stopped at the 500 ms */
};

static const struct {
	const char *name;
	enum fault_frame frame;
	uint32_t inject;
	bool behind; /* an ordinary frame submitted while it runs */
	uint32_t slot;
	enum how how;
} cases[] = {
	{"a fragment job without its framebuffer", FAULT_ORDINARY, YD_H618_INJECT_FRAGMENT, false,
	 FRAGMENT, MMU},
	{"a tiler job without its context", FAULT_ORDINARY, YD_H618_INJECT_TILER, false, VERTEX, MMU},
	{"a vertex job without its attributes", FAULT_ORDINARY, YD_H618_INJECT_VERTEX, false, VERTEX,
	 MMU},
	{"a tiler heap of one page", FAULT_MANY, YD_H618_INJECT_HEAP, false, VERTEX, ANY},
	{"a fragment shader that does not end", FAULT_FRAGMENT_HANGS, 0, false, FRAGMENT, TIMEOUT},
	{"a vertex shader that does not end", FAULT_VERTEX_HANGS, 0, false, VERTEX, TIMEOUT},
	{"a fragment fault with a kick behind it", FAULT_VERTEX_SLOW, YD_H618_INJECT_FRAGMENT, true,
	 FRAGMENT, MMU},
	{"a hang with a kick behind it", FAULT_VERTEX_HANGS, 0, true, VERTEX, TIMEOUT},
};

static void line(const char *text)
{
	printk(NAME ": %s\n", text);
}

static void osal_state(struct yd_h618_osal_counts *c, struct yd_h618_osal_fault *f)
{
	unsigned int key = irq_lock();

	(void)yd_h618_osal_counts(c);
	(void)yd_h618_osal_fault(f);
	irq_unlock(key);
}

/* The frame's points that are wrong. If any is, all are read again: a point
 * that is right then was a read that failed, not a pixel. */
static uint32_t points_wrong(void)
{
	const uint32_t wrong = spin_scene_check();

	if (wrong != 0u) {
		printk(NAME ":   the same frame read again: %u points wrong\n", spin_scene_check());
	}
	return wrong;
}

/* The first read after a loss: does it leave the memory as it was? */
static bool read_withheld(void)
{
	static const GLubyte mark[4] = {0xa5, 0x5a, 0xc3, 0x3c};
	GLubyte p[4];

	memcpy(p, mark, sizeof(p));
	glReadPixels(0, 0, 1, 1, GL_RGBA, GL_UNSIGNED_BYTE, p);
	return memcmp(p, mark, sizeof(p)) == 0;
}

/* An ordinary frame, read back, and shown for a second. The points wrong, or
 * -1: a swap failed. */
static int ordinary(void)
{
	uint32_t wrong;

	spin_scene_draw(0);
	wrong = points_wrong();
	/* a swap shows the frame before it: the second one shows this frame */
	if (spin_scene_swap() != 0) {
		return -1;
	}
	spin_scene_draw(0);
	if (spin_scene_swap() != 0) {
		return -1;
	}
	board_watchdog_feed();
	k_sleep(K_SECONDS(1));
	return (int)wrong;
}

/* The slow frame's rounds set so that it takes about SLOW_US: long beside the
 * recording of the frame behind it, short beside the 500 ms a chain may take. */
static int slow_measured(void)
{
	struct yd_h618_osal_counts c;
	struct yd_h618_osal_fault f;
	uint64_t rounds;
	uint32_t us;

	fault_scene_draw(FAULT_VERTEX_SLOW);
	glFinish();
	osal_state(&c, &f);
	us = MAX(c.last_us[VERTEX], 1u);
	rounds = CLAMP((uint64_t)FAULT_SLOW_FIRST * SLOW_US / us, 1000u, 100000000u);
	printk(NAME ": the slow frame: %d rounds in %u us, now %u rounds\n", FAULT_SLOW_FIRST, us,
	       (uint32_t)rounds);
	fault_scene_slow((int32_t)rounds);
	return c.lost == 0u ? 0 : -1;
}

static bool as_expected(uint32_t n, uint64_t kick, const struct yd_h618_osal_counts *was,
			const struct yd_h618_osal_counts *c, const struct yd_h618_osal_fault *f)
{
	const uint32_t as_code = f->mmu_status & 0xffu;
	bool ok = true;

	if (c->lost != was->lost + 1u || c->restarts != was->restarts + 1u || c->dead != 0u) {
		printk(NAME ": case %u: %llu lost and %u restarts, expected 1 and 1%s\n", n,
		       (unsigned long long)(c->lost - was->lost), c->restarts - was->restarts,
		       c->dead != 0u ? "; the GPU is DEAD" : "");
		return false;
	}
	if (f->kick != kick || f->slot != cases[n].slot) {
		printk(NAME ": case %u: kick %llu lost on slot %u, expected kick %llu on slot %u\n", n,
		       (unsigned long long)f->kick, f->slot, (unsigned long long)kick, cases[n].slot);
		ok = false;
	}
	if (cases[n].how != ANY && (f->timed_out != 0u) != (cases[n].how == TIMEOUT)) {
		printk(NAME ": case %u: %s\n", n,
		       f->timed_out != 0u ? "the job hung, a fault was expected"
					  : "the job faulted, a hang was expected");
		ok = false;
	}
	/* the levels of a translation fault: 0xc0 to 0xc7 */
	if (cases[n].how == MMU && (f->mmu_raw == 0u || (as_code & ~7u) != 0xc0u)) {
		printk(NAME ": case %u: not a translation fault\n", n);
		ok = false;
	}
	if (cases[n].behind && c->overlapped != was->overlapped + 1u) {
		printk(NAME ": case %u: the second kick was submitted after the first had ended\n", n);
		ok = false;
	}
	return ok;
}

static bool run_case(uint32_t n)
{
	struct yd_h618_osal_counts was, c;
	struct yd_h618_osal_fault f;
	int behind = 0, after;
	uint32_t told;
	bool ok;

	printk(NAME ": case %u: %s\n", n, cases[n].name);
	board_progress(YK_RECORD_WHERE_STAGE | (10u * (n + 1u) + 1u));
	glFinish();
	osal_state(&was, &f);
	told = yakogl_gpu_work_lost();
	if (cases[n].inject != 0u) {
		unsigned int key = irq_lock();

		(void)yd_h618_osal_inject(cases[n].inject);
		irq_unlock(key);
	}
	fault_scene_draw(cases[n].frame);
	glFlush();
	if (cases[n].behind) {
		spin_scene_draw(0);
		glFlush();
	}
	glFinish();
	osal_state(&c, &f);
	ok = as_expected(n, was.kicks + 1u, &was, &c, &f);
	if (yakogl_gpu_work_lost() == told) {
		printk(NAME ": case %u: the GL library was not told of the loss\n", n);
		ok = false;
	}
	if (!read_withheld()) {
		printk(NAME ": case %u: the first read after the loss gave out a pixel\n", n);
		ok = false;
	}

	board_progress(YK_RECORD_WHERE_STAGE | (10u * (n + 1u) + 2u));
	if (cases[n].behind) {
		behind = (int)points_wrong();
	}
	board_progress(YK_RECORD_WHERE_STAGE | (10u * (n + 1u) + 3u));
	after = ordinary();
	osal_state(&c, &f);
	if (c.lost != was.lost + 1u) {
		printk(NAME ": case %u: a kick after it was lost, too\n", n);
		ok = false;
	}
	ok = ok && behind == 0 && after == 0;
	printk(NAME ": case %u: %s: slot %u, JS_STATUS 0x%x, AS_FAULTSTATUS 0x%x at 0x%llx, %u us%s; ", n,
	       ok ? "PASS" : "FAIL", f.slot, f.js_status, f.mmu_status,
	       (unsigned long long)f.mmu_address, f.waited_us, f.timed_out != 0u ? ", stopped" : "");
	if (cases[n].behind) {
		printk("the frame behind it: %d points wrong; ", behind);
	}
	printk("the next frame: %d points wrong\n", after);
	return ok;
}

/* One frame that fails, waited for. */
static void lose_one(void)
{
	unsigned int key = irq_lock();

	(void)yd_h618_osal_inject(YD_H618_INJECT_FRAGMENT);
	irq_unlock(key);
	fault_scene_draw(FAULT_ORDINARY);
	glFinish();
	board_watchdog_feed();
}

/* `rounds` times: `losses` frames that fail, then an ordinary one, read back.
 * Every failure must be one kick lost and one restart. */
static bool repeated(uint32_t rounds, uint32_t losses)
{
	struct yd_h618_osal_counts was, c;
	struct yd_h618_osal_fault f;
	uint32_t wrong = 0;
	bool ok;

	osal_state(&was, &f);
	for (uint32_t i = 0; i < rounds; i++) {
		for (uint32_t k = 0; k < losses; k++) {
			lose_one();
		}
		(void)read_withheld();
		spin_scene_draw(0);
		wrong += points_wrong();
	}
	osal_state(&c, &f);
	ok = wrong == 0u && c.dead == 0u && c.lost - was.lost == rounds * losses &&
	     c.restarts - was.restarts == rounds * losses;
	printk(NAME ": %u times %u failures and an ordinary frame: %s: %u lost, %u restarts, "
	       "%u points wrong%s\n", rounds, losses, ok ? "PASS" : "FAIL",
	       (uint32_t)(c.lost - was.lost), c.restarts - was.restarts, wrong,
	       c.dead != 0u ? "; the GPU is DEAD" : "");
	return ok;
}

static int run(void)
{
	struct gles_native_window win;
	struct board_window w;
	uint32_t failed = 0;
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
	if (rc == 0) {
		rc = fault_scene_open(line, board_watchdog_feed);
	}
	if (rc != 0) {
		return rc;
	}
	rc = slow_measured();
	rc = rc != 0 ? rc : ordinary();
	if (rc != 0) {
		printk(NAME ": the first ordinary frame: %d\n", rc);
		return rc;
	}
	printk(NAME ": an ordinary frame before any failure: 0 points wrong\n");
	for (uint32_t n = 0; n < ARRAY_SIZE(cases); n++) {
		failed += run_case(n) ? 0u : 1u;
	}
	printk(NAME ": %u of %u cases failed\n", failed, (uint32_t)ARRAY_SIZE(cases));
	board_progress(YK_RECORD_WHERE_STAGE | 101u);
	failed += repeated(ALTERNATE, 1) ? 0u : 1u;
	board_progress(YK_RECORD_WHERE_STAGE | 102u);
	failed += repeated(1, IN_A_ROW) ? 0u : 1u;
	if (ordinary() != 0) {
		failed++;
	}
	return (int)failed;
}

int main(void)
{
	printk(NAME ": build %s\n", OPI_GL_FAULT_BUILD);
	board_expect_gpu_resets(ARRAY_SIZE(cases) + ALTERNATE + IN_A_ROW);
	board_finish(NAME, run());
}
