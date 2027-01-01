/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/*
 * lcdif_flip -- does a buffer address written to the Armadillo-X2's LCDIFv3
 * while SHADOW_LOAD_EN is still set replace the pending one? ../README.md has
 * the build, the run and how to read the output.
 *
 * The display comes up through the existing driver (imx8mp_display_on: it
 * adopts what Linux left, or brings HDMI up). After that this file alone
 * writes the layer's address: board_show() is never called, so the board
 * layer's latch thread does not run.
 */
#include <zephyr/kernel.h>
#include <zephyr/device.h>
#include <zephyr/devicetree.h>
#include <zephyr/sys/device_mmio.h>
#include <zephyr/sys/printk.h>
#include <zephyr/sys/sys_io.h>
#include <errno.h>

#include <yakogl_board.h>
#include <yakogl_record.h>

#include <gc.h>
#include <gc_render.h>
#include <imx8mp_display.h>

#include "flip_trial.h"

#define NAME  "lcdif_flip"
#define LCDIF DT_NODELABEL(display0)

/* the APP record's code (w1 >> 8) after the four verdicts of flip_trial.h */
#define CODE_SETUP     0x10u
#define CODE_NO_FRAMES 0x11u

enum { BLUE, RED, GREEN, BUFFERS };

static const uint32_t colour[BUFFERS] = {0xff0000ffu, 0xffff0000u, 0xff00ff00u};
static const char *const colour_name[BUFFERS] = {"blue", "red", "green"};
static uint32_t fb[BUFFERS];

/* the longest late arm at 120 frames a second */
static uint32_t leads[15 * 120];

static mm_reg_t lcdif;
static unsigned int irq_key;

static uint32_t io_rd(void *ctx, uint32_t off)
{
	ARG_UNUSED(ctx);
	return sys_read32(lcdif + off);
}

static void io_wr(void *ctx, uint32_t off, uint32_t v)
{
	ARG_UNUSED(ctx);
	sys_write32(v, lcdif + off);
}

static uint64_t io_now(void *ctx)
{
	ARG_UNUSED(ctx);
	return k_cyc_to_ns_floor64(k_cycle_get_64());
}

static void io_lock(void *ctx)
{
	ARG_UNUSED(ctx);
	irq_key = irq_lock();
}

static void io_unlock(void *ctx)
{
	ARG_UNUSED(ctx);
	irq_unlock(irq_key);
}

static const struct flip_io io = {io_rd, io_wr, io_now, io_lock, io_unlock, NULL};

static int stop(uint32_t code, int rc, const char *what)
{
	printk(NAME ": %s: %d\n", what, rc);
	printk(NAME ": verdict: unknown (the probe did not run)\n");
	board_result(YK_RECORD_KIND_APP, YK_RECORD_STATUS_FAIL | code << 8, 0, 0);
	return rc != 0 ? rc : -EIO;
}

static int setup(void)
{
	const struct device *gpu = DEVICE_DT_GET_ONE(vivante_gc);
	uint32_t w, h;
	int rc;

	/* The carve-out, and the "bring-up milestone" line tools/board.sh x2
	 * needs before it calls the GPU's resets 0. */
	if (!device_is_ready(gpu)) {
		return -ENODEV;
	}
	rc = gc_render_init(gpu);
	if (rc != 0) {
		return rc;
	}
	imx8mp_display_geometry(&w, &h);
	for (unsigned int i = 0; i < BUFFERS; i++) {
		struct gc_bo bo;
		volatile uint32_t *px;

		rc = gc_render_alloc((size_t)w * 4u * h, 64, &bo);
		if (rc != 0) {
			return rc;
		}
		/* one store changes the address only below 4 GiB */
		if (bo.phys >> 32 != 0u) {
			return -ERANGE;
		}
		px = bo.cpu;
		for (size_t n = 0; n < (size_t)w * h; n++) {
			px[n] = colour[i];
		}
		fb[i] = (uint32_t)bo.phys;
		printk(NAME ": %s %ux%u at 0x%08x\n", colour_name[i], w, h, fb[i]);
	}
	barrier_dsync_fence_full();
	rc = imx8mp_display_on(fb[BLUE], w * 4u);
	if (rc != 0) {
		return rc;
	}
	imx8mp_display_backlight_on();
	device_map(&lcdif, DT_REG_ADDR(LCDIF), DT_REG_SIZE(LCDIF), K_MEM_CACHE_NONE);
	return 0;
}

static void print_result(const struct flip_result *r)
{
	printk(NAME ": frame %u us; the address register reads %s\n", r->period_ns / 1000u,
	       flip_readback_text(r->readback));
	if (r->readback == FLIP_READS_ACTIVE) {
		for (unsigned int i = 0; i < FLIP_TENTHS; i++) {
			const uint32_t *n = r->at[i];

			printk(NAME ": second write at %u-%u %% of the frame: replaced %u kept %u other %u "
			       "raced %u skipped %u\n",
			       i * 10u, i * 10u + 10u, n[FLIP_O_REPLACED], n[FLIP_O_KEPT],
			       n[FLIP_O_OTHER], n[FLIP_O_RACED], n[FLIP_O_SKIPPED]);
		}
	}
	printk(NAME ": verdict: %s (replaced %u kept %u other %u; raced %u, of them lost %u; "
	       "skipped %u; queued %u late %u)%s\n",
	       flip_verdict_text(r->verdict), r->n[FLIP_O_REPLACED], r->n[FLIP_O_KEPT],
	       r->n[FLIP_O_OTHER], r->n[FLIP_O_RACED], r->raced_lost, r->n[FLIP_O_SKIPPED],
	       r->queued, r->late,
	       r->verdict == FLIP_UNKNOWN ? ": judge the held pictures" : "");
}

/* One buffer flipped alone: the capture must show its colour. */
static int hold_control(unsigned int which)
{
	if (flip_single(&io, fb[which], NULL) != 0) {
		return -ETIMEDOUT;
	}
	printk(NAME ": hold control: %s alone, the screen must be %s\n", colour_name[which],
	       colour_name[which]);
	k_sleep(K_SECONDS(CONFIG_LCDIF_FLIP_HOLD_S));
	return 0;
}

/* One pair, and what it left on the screen. */
static int hold_pair(struct flip_result *r, unsigned int first_pos, unsigned int second_pos)
{
	enum flip_outcome o = FLIP_O_SKIPPED;
	unsigned int tenth = 0;

	for (unsigned int i = 0; i < 10u && (o == FLIP_O_SKIPPED || o == FLIP_O_RACED); i++) {
		if (flip_pair(&io, r, fb[BLUE], fb[RED], fb[GREEN], first_pos, second_pos, &o,
			      &tenth) != 0) {
			return -ETIMEDOUT;
		}
	}
	if (o == FLIP_O_SKIPPED || o == FLIP_O_RACED) {
		printk(NAME ": hold pair: no clean pair in 10 tries, ignore this picture\n");
	} else {
		printk(NAME ": hold pair: red pending, green written at %u-%u %% of the frame: the "
		       "screen is green = replaces, red = keeps the first, blue = neither\n",
		       tenth * 10u, tenth * 10u + 10u);
	}
	k_sleep(K_SECONDS(CONFIG_LCDIF_FLIP_HOLD_S));
	return 0;
}

/* A time in ns as microseconds with one decimal. */
#define US_ARGS(ns) (ns) / 1000u, (ns) % 1000u / 100u

/* The late arms: in every frame red is pending and green replaces it just
 * before the VSYNC. Red on the screen is a load that took the older address. */
static int late_arms(const struct flip_result *r)
{
	const uint32_t pairs = late_pairs(CONFIG_LCDIF_FLIP_LATE_S, r->period_ns, ARRAY_SIZE(leads));
	struct flip_phase p;

	if (flip_phase(&io, fb[GREEN], r->period_ns, &p) != 0) {
		return -ETIMEDOUT;
	}
	if (p.seen) {
		printk(NAME ": late: frame %u ns; the VSYNC flag rises %d to %d ns after "
		       "SHADOW_LOAD_EN clears\n", r->period_ns, p.smallest_ns, p.largest_ns);
	} else {
		printk(NAME ": late: frame %u ns; no VSYNC flag near the clear of SHADOW_LOAD_EN\n",
		       r->period_ns);
	}
	for (unsigned int i = 0; i < FLIP_LATE_ARMS; i++) {
		const uint32_t us = flip_late_arm_us[i];
		struct flip_late l;

		printk(NAME ": late %u us: begin, %u pairs, one a frame: red pending, green written "
		       "%u us before the VSYNC\n", us, pairs, us);
		printk(NAME ": hold late %u us: for about %d s the screen must be green, red = the "
		       "older address was loaded\n", us, CONFIG_LCDIF_FLIP_LATE_S);
		if (flip_late(&io, r->period_ns, r->readback, fb[RED], fb[GREEN], us * 1000u, pairs,
			      leads, &l) != 0) {
			return -ETIMEDOUT;
		}
		printk(NAME ": late %u us: result: written %u.%u / %u.%u / %u.%u us before the VSYNC "
		       "(smallest / middle / largest of %u); split %u raced %u skipped %u\n",
		       us, US_ARGS(l.lead.smallest), US_ARGS(l.lead.middle), US_ARGS(l.lead.largest),
		       l.timed, l.split, l.raced, l.skipped);
		if (r->readback == FLIP_READS_ACTIVE) {
			printk(NAME ": late %u us: the older address was scanned after %u of %u\n", us,
			       l.first_scanned, l.timed);
		} else {
			printk(NAME ": late %u us: the registers do not tell the loaded address, the "
			       "picture decides\n", us);
		}
	}
	return 0;
}

static int pictures(struct flip_result *r)
{
	static const uint8_t pos[][2] = {{0, 0}, {0, 1}, {4, 0}, {4, 1}, {0, 3}};
	uint32_t pairs = 0;
	int64_t end;
	int rc;

	for (unsigned int i = 0; i < BUFFERS; i++) {
		rc = hold_control(i);
		if (rc != 0) {
			return rc;
		}
	}
	for (unsigned int i = 0; i < ARRAY_SIZE(pos); i++) {
		rc = hold_pair(r, pos[i][0], pos[i][1]);
		if (rc != 0) {
			return rc;
		}
	}
	printk(NAME ": stream: from green, red pending then green again, for %d s: the screen stays "
	       "green = replaces, any red = keeps the first\n", CONFIG_LCDIF_FLIP_STREAM_S);
	end = k_uptime_get() + CONFIG_LCDIF_FLIP_STREAM_S * MSEC_PER_SEC;
	while (k_uptime_get() < end) {
		enum flip_outcome o;
		unsigned int tenth;

		/* never the positions a race can reach: red would be right there */
		if (flip_pair(&io, r, fb[GREEN], fb[RED], fb[GREEN], pairs % FLIP_FIRST_POSITIONS,
			      pairs % 2u, &o, &tenth) != 0) {
			return -ETIMEDOUT;
		}
		pairs++;
	}
	printk(NAME ": stream: end, %u pairs\n", pairs);
	return late_arms(r);
}

static int run(void)
{
	struct flip_result r;
	uint32_t w2;
	int rc;

	printk(NAME ": %u rounds of %u positions, holds %d s\n", CONFIG_LCDIF_FLIP_REPEATS,
	       FLIP_FIRST_POSITIONS * FLIP_SECOND_POSITIONS, CONFIG_LCDIF_FLIP_HOLD_S);
	board_progress(YK_RECORD_WHERE_STAGE | 1u);
	rc = setup();
	if (rc != 0) {
		return stop(CODE_SETUP, rc, "setup");
	}
	board_progress(YK_RECORD_WHERE_STAGE | 2u);
	if (flip_run(&io, fb[BLUE], fb[RED], fb[GREEN], CONFIG_LCDIF_FLIP_REPEATS, &r) != 0) {
		return stop(CODE_NO_FRAMES, -ETIMEDOUT, "SHADOW_LOAD_EN did not clear in 200 ms");
	}
	print_result(&r);

	/* 24 rounds of 56 are 1344 pairs: the counts fit 12 bits */
	w2 = r.n[FLIP_O_REPLACED] | r.n[FLIP_O_KEPT] << 12 | MIN(r.n[FLIP_O_OTHER], 0xffu) << 24;
	rc = r.verdict == FLIP_UNKNOWN ? -ENODATA : 0;
	board_result(YK_RECORD_KIND_APP,
		     (rc == 0 ? YK_RECORD_STATUS_PASS : YK_RECORD_STATUS_FAIL) |
			     (uint32_t)r.verdict << 8,
		     w2, r.n[FLIP_O_RACED]);
	if (pictures(&r) != 0) {
		printk(NAME ": the held pictures stopped: SHADOW_LOAD_EN did not clear in 200 ms\n");
	}
	return rc;
}

int main(void)
{
	board_finish(NAME, run());
}
