/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/*
 * The body of the opi_disp_* images (disp_run.h). One run: the display from
 * cold, the picture held for HOLD_MS, everything off, the watchdog's reset.
 *
 * A stage's number is recorded and its line printed before it runs, and every
 * register access is recorded before it is made (noua_trace), so a run that
 * hangs names the access. However a run ends, a fatal error included, the
 * display is turned off before the reset (orangepi_zero2w_disp_guard).
 */
#include <errno.h>
#include <zephyr/arch/arm64/arm_mem.h>
#include <zephyr/cache.h>
#include <zephyr/devicetree.h>
#include <zephyr/kernel.h>
#include <zephyr/sys/device_mmio.h>
#include <zephyr/sys/printk.h>
#include <zephyr/sys/util.h>

#include <yakogl_drivers.h>
#include <noua.h>
#include <orangepi_zero2w.h>

#include "disp_run.h"

/*
 * The framebuffer, mapped Normal non-cacheable: the display engine reads the
 * DRAM and not the CPU's caches. Above zephyr,sram, the kernel's virtual space
 * and below the console's copy. The GPU images' arena, which these images do
 * not have, would overlap it.
 */
#define FB_PHYS 0x63000000u
BUILD_ASSERT(FB_PHYS >= DT_REG_ADDR(DT_CHOSEN(zephyr_sram)) + DT_REG_SIZE(DT_CHOSEN(zephyr_sram)));
BUILD_ASSERT(FB_PHYS >= CONFIG_KERNEL_VM_BASE + CONFIG_KERNEL_VM_SIZE);
BUILD_ASSERT(FB_PHYS + YD_H618_DISP_FB_BYTES_1080P <= DT_REG_ADDR(DT_NODELABEL(noua_log)));

/* The picture's time, and the uptime it ends at in any case: the watchdog
 * resets the SoC 16 s after the boot, and the display is to be off by then. */
#define HOLD_MS     8000
#define HOLD_END_MS 12000

static const char *s_name;
static uint8_t s_step0;

void disp_step(uint8_t n)
{
	noua_step((uint8_t)(s_step0 + n));
}

static void stage(uint32_t n)
{
	disp_step((uint8_t)(STEP_CHAIN + n));
}

static void line(const char *text)
{
	printk("%s: %s\n", s_name, text);
}

static void delay_us(uint32_t us)
{
	k_busy_wait(us);
}

FUNC_NORETURN void disp_end(bool pass, const char *why)
{
	printk("%s: %s\n", s_name, pass ? "PASS" : "FAIL");
	noua_verdict(pass ? NOUA_VERDICT_PASS : NOUA_VERDICT_FAIL);
	orangepi_zero2w_end(why);
}

void disp_map(uintptr_t phys, size_t len, uint32_t attr)
{
	mm_reg_t v;

	device_map(&v, phys, len, attr);
	if (v != phys) {
		printk("%s: 0x%lx is mapped at 0x%lx\n", s_name, (unsigned long)phys,
		       (unsigned long)v);
		disp_end(false, "a block or a buffer is not mapped 1:1");
	}
}

void disp_map_buffer(uintptr_t phys, size_t len)
{
	disp_map(phys, len, K_MEM_ARM_NORMAL_NC);
	/* no line an earlier cacheable mapping (U-Boot's) left is written back
	 * over the memory later
	 */
	sys_cache_data_flush_and_invd_range((void *)phys, len);
}

void disp_open(const char *name, const char *build, uint8_t step0)
{
	static const struct {
		uintptr_t phys;
		size_t len;
	} pages[] = {YD_H618_DISP_PAGES};

	s_name = name;
	s_step0 = step0;
	printk("%s: build %s\n", name, build);
	for (size_t i = 0; i < ARRAY_SIZE(pages); i++) {
		disp_map(pages[i].phys, pages[i].len, K_MEM_CACHE_NONE);
	}
	disp_step(STEP_MAPPED);
}

struct yd_h618_disp disp_config(uint32_t show)
{
	return (struct yd_h618_disp){
		.mode = IS_ENABLED(CONFIG_OPI_DISP_1080P) ? YD_H618_DISP_1080P : YD_H618_DISP_720P,
		.show = show,
#ifdef CONFIG_OPI_DISP_STOP_AFTER
		.stop_after = CONFIG_OPI_DISP_STOP_AFTER,
#endif
		.stage = stage,
		.line = line,
		.delay_us = delay_us,
		.trace = noua_trace(),
	};
}

void disp_up(const struct yd_h618_disp *d)
{
	struct yd_h618_disp_report r = {0};
	int rc;

	orangepi_zero2w_disp_guard(d);
	rc = yd_h618_disp_up(d, &r);
	if (rc == -ECANCELED) {
		printk("%s: stopped after stage %u, as built\n", s_name, r.failed_stage);
		disp_end(true, "the last stage asked for is done");
	}
	if (rc != 0) {
		printk("%s: stage %u failed, rc %d\n", s_name, r.failed_stage, rc);
		/* the registers as the failure left them, open blocks only;
		 * the step stays the failed stage's
		 */
		(void)yd_h618_disp_census(d);
		disp_end(false, "the display did not come up");
	}
	printk("%s: UP at %lld ms: %s, PHY lock %u, HPD %u, RX_SENSE 0x%x\n", s_name,
	       (long long)k_uptime_get(),
	       d->mode == YD_H618_DISP_1080P ? "1920x1080" : "1280x720", r.phy_lock, r.hpd,
	       r.rx_sense);
}

bool disp_hold(const struct yd_h618_disp *d, int64_t end_ms)
{
	struct yd_h618_disp_report r = {0};
	const int64_t until = MIN(k_uptime_get() + HOLD_MS, end_ms);
	bool good = true;
	int64_t left;

	disp_step(STEP_DUMP);
	(void)yd_h618_disp_census(d);
	disp_step(STEP_HOLD);
	while ((left = until - k_uptime_get()) > 0) {
		k_msleep((int32_t)MIN(left, 1000));
		/* 20 ms: more than one frame */
		good = yd_h618_disp_watch(d, 200, &r) == 0 && good;
	}
	printk("%s: held until %lld ms, %s\n", s_name, (long long)k_uptime_get(),
	       good ? "scanning and locked at every look" : "NOT scanning or locked at a look");
	return good;
}

FUNC_NORETURN void disp_census_run(const char *name, const char *build)
{
	struct yd_h618_disp d;
	int rc;

	disp_open(name, build, 0);
	d = disp_config(YD_H618_DISP_LINK);
	disp_step(STEP_CHAIN + 1);
	rc = yd_h618_disp_census(&d);
	printk("%s: the display is %s\n", name, rc == 0 ? "cold" : rc == 1 ? "HOT" : "unread");
	disp_end(rc >= 0, "the census is done");
}

FUNC_NORETURN void disp_run(const char *name, const char *build, uint32_t show, uint32_t pattern)
{
	uint32_t *fb = (uint32_t *)(uintptr_t)FB_PHYS;
	struct yd_h618_disp d;
	uint32_t wrong;
	bool good;

	disp_open(name, build, 0);
	d = disp_config(show);
	d.pattern = pattern;
	d.fb_pa = FB_PHYS;
	if (show == YD_H618_DISP_LAYER) {
		disp_step(STEP_FILL);
		disp_map_buffer(FB_PHYS, DISP_FB_BYTES);
		wrong = yd_h618_disp_bars(d.mode, fb, 1);
		printk("%s: bars at 0x%x, %u bytes, %u pixels wrong, at %lld ms\n", name, FB_PHYS,
		       DISP_FB_BYTES, wrong, (long long)k_uptime_get());
		if (wrong != 0u) {
			disp_end(false, "the framebuffer does not hold the picture");
		}
	}

	disp_up(&d);
	good = disp_hold(&d, HOLD_END_MS);
	if (show == YD_H618_DISP_LAYER) {
		disp_step(STEP_REREAD);
		wrong = yd_h618_disp_bars(d.mode, fb, 0);
		printk("%s: the framebuffer again: %u pixels wrong\n", name, wrong);
		good = good && wrong == 0u;
	}
	disp_end(good, "the picture was held");
}
