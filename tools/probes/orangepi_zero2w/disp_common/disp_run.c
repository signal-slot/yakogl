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
 * and the GPU images' arena (0x62000000), below the console's copy.
 */
#define FB_PHYS 0x63000000u
BUILD_ASSERT(FB_PHYS >= DT_REG_ADDR(DT_CHOSEN(zephyr_sram)) + DT_REG_SIZE(DT_CHOSEN(zephyr_sram)));
BUILD_ASSERT(FB_PHYS >= CONFIG_KERNEL_VM_BASE + CONFIG_KERNEL_VM_SIZE);
BUILD_ASSERT(FB_PHYS + YD_H618_DISP_FB_BYTES_1080P <= DT_REG_ADDR(DT_NODELABEL(noua_log)));

/* The picture's time, and the uptime it ends at in any case: the watchdog
 * resets the SoC 16 s after the boot, and the display is to be off by then. */
#define HOLD_MS     8000
#define HOLD_END_MS 12000

#define STEP_MAPPED 1
#define STEP_FILL   2
#define STEP_CHAIN  20
#define STEP_DUMP   40
#define STEP_HOLD   41
#define STEP_REREAD 42

static const char *s_name;

static void stage(uint32_t n)
{
	noua_step((uint8_t)(STEP_CHAIN + n));
}

static void line(const char *text)
{
	printk("%s: %s\n", s_name, text);
}

static void delay_us(uint32_t us)
{
	k_busy_wait(us);
}

static FUNC_NORETURN void end(bool pass, const char *why)
{
	printk("%s: %s\n", s_name, pass ? "PASS" : "FAIL");
	noua_verdict(pass ? NOUA_VERDICT_PASS : NOUA_VERDICT_FAIL);
	orangepi_zero2w_end(why);
}

static void map(uintptr_t phys, size_t len, uint32_t attr)
{
	mm_reg_t v;

	device_map(&v, phys, len, attr);
	if (v != phys) {
		printk("%s: 0x%lx is mapped at 0x%lx\n", s_name, (unsigned long)phys,
		       (unsigned long)v);
		end(false, "the display's pages are not mapped 1:1");
	}
}

static void open_display(const char *name, const char *build)
{
	static const struct {
		uintptr_t phys;
		size_t len;
	} pages[] = {YD_H618_DISP_PAGES};

	s_name = name;
	printk("%s: build %s\n", name, build);
	for (size_t i = 0; i < ARRAY_SIZE(pages); i++) {
		map(pages[i].phys, pages[i].len, K_MEM_CACHE_NONE);
	}
	noua_step(STEP_MAPPED);
}

static struct yd_h618_disp config(uint32_t show, uint32_t pattern)
{
	return (struct yd_h618_disp){
		.mode = IS_ENABLED(CONFIG_OPI_DISP_1080P) ? YD_H618_DISP_1080P : YD_H618_DISP_720P,
		.show = show,
		.pattern = pattern,
		.fb_pa = FB_PHYS,
#ifdef CONFIG_OPI_DISP_STOP_AFTER
		.stop_after = CONFIG_OPI_DISP_STOP_AFTER,
#endif
		.stage = stage,
		.line = line,
		.delay_us = delay_us,
		.trace = noua_trace(),
	};
}

FUNC_NORETURN void disp_census_run(const char *name, const char *build)
{
	struct yd_h618_disp d;
	int rc;

	open_display(name, build);
	d = config(YD_H618_DISP_LINK, 0);
	noua_step(STEP_CHAIN + 1);
	rc = yd_h618_disp_census(&d);
	printk("%s: the display is %s\n", name, rc == 0 ? "cold" : rc == 1 ? "HOT" : "unread");
	end(rc >= 0, "the census is done");
}

FUNC_NORETURN void disp_run(const char *name, const char *build, uint32_t show, uint32_t pattern)
{
	const size_t fb_bytes = IS_ENABLED(CONFIG_OPI_DISP_1080P) ? YD_H618_DISP_FB_BYTES_1080P
								  : YD_H618_DISP_FB_BYTES_720P;
	uint32_t *fb = (uint32_t *)(uintptr_t)FB_PHYS;
	struct yd_h618_disp_report r = {0};
	struct yd_h618_disp d;
	bool good = true;
	int64_t until;
	int rc;

	open_display(name, build);
	d = config(show, pattern);
	if (show == YD_H618_DISP_LAYER) {
		uint32_t wrong;

		noua_step(STEP_FILL);
		map(FB_PHYS, fb_bytes, K_MEM_ARM_NORMAL_NC);
		/* no line an earlier cacheable mapping (U-Boot's) left is
		 * written back over the picture later
		 */
		sys_cache_data_flush_and_invd_range(fb, fb_bytes);
		wrong = yd_h618_disp_bars(d.mode, fb, 1);
		printk("%s: bars at 0x%x, %zu bytes, %u pixels wrong, at %lld ms\n", name, FB_PHYS,
		       fb_bytes, wrong, (long long)k_uptime_get());
		if (wrong != 0u) {
			end(false, "the framebuffer does not hold the picture");
		}
	}

	orangepi_zero2w_disp_guard(&d);
	rc = yd_h618_disp_up(&d, &r);
	if (rc == -ECANCELED) {
		printk("%s: stopped after stage %u, as built\n", name, r.failed_stage);
		end(true, "the last stage asked for is done");
	}
	if (rc != 0) {
		printk("%s: stage %u failed, rc %d\n", name, r.failed_stage, rc);
		/* the registers as the failure left them, open blocks only;
		 * the step stays the failed stage's
		 */
		(void)yd_h618_disp_census(&d);
		end(false, "the display did not come up");
	}
	printk("%s: UP at %lld ms: %s, PHY lock %u, HPD %u, RX_SENSE 0x%x\n", name,
	       (long long)k_uptime_get(),
	       d.mode == YD_H618_DISP_1080P ? "1920x1080" : "1280x720", r.phy_lock, r.hpd,
	       r.rx_sense);

	noua_step(STEP_HOLD);
	until = MIN(k_uptime_get() + HOLD_MS, HOLD_END_MS);
	noua_step(STEP_DUMP);
	(void)yd_h618_disp_census(&d);
	noua_step(STEP_HOLD);
	while (k_uptime_get() < until) {
		k_msleep(1000);
		/* 20 ms: more than one frame */
		good = yd_h618_disp_watch(&d, 200, &r) == 0 && good;
	}
	printk("%s: held until %lld ms, %s\n", name, (long long)k_uptime_get(),
	       good ? "scanning and locked at every look" : "NOT scanning or locked at a look");
	if (show == YD_H618_DISP_LAYER) {
		uint32_t wrong;

		noua_step(STEP_REREAD);
		wrong = yd_h618_disp_bars(d.mode, fb, 0);
		printk("%s: the framebuffer again: %u pixels wrong\n", name, wrong);
		good = good && wrong == 0u;
	}
	end(good, "the picture was held");
}
