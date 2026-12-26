/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/*
 * The Orange Pi Zero 2W board glue (CONFIG_YAKOGL_ORANGEPI_ZERO2W): the SoC
 * watchdog armed at boot, and the end of a run, which is that watchdog. The
 * watchdog's steps are the yakogl-drivers crate's (soc::h618, ffi::h618),
 * this file maps the block.
 *
 * Order:
 *   PRE_KERNEL_1 0: the watchdog mapped (device_map works at PRE_KERNEL_1,
 *     as the console's own mapping does) and armed for 16 s, the longest
 *     interval it has; one U-Boot's script armed is only restarted. From
 *     `go` to this hook the image is guarded only by that script's arming
 *     (tools/probes/orangepi_zero2w/noua/fixup.cmd); a `go` typed at the
 *     prompt has no guard until here.
 *   POST_KERNEL 0: the arming's line and the marker. With
 *     CONFIG_YAKOGL_ORANGEPI_ZERO2W_LIFETIME_S 0, the default, nothing
 *     touches the watchdog again: the SoC resets 16 s after the arming
 *     whatever the image does. Otherwise a 1 s timer restarts it up to that
 *     uptime; the bound is in the timer's own handler.
 *
 * The end is not PSCI SYSTEM_RESET. BL31 implements that with this same
 * watchdog: it writes the shortest interval into MODE and does not restart
 * the count (TF-A lts-v2.14.11 plat/allwinner/common/sunxi_native_pm.c:53-66),
 * then stays in EL3. So PSCI has no watchdog behind it, and what it does to a
 * count already past 0.5 s is not documented. An end that changes nothing in
 * the watchdog is the one the board has shown to work (README.md beside
 * fixup.cmd, "The end of a run").
 */
#include <zephyr/devicetree.h>
#include <zephyr/init.h>
#include <zephyr/kernel.h>
#include <zephyr/sys/device_mmio.h>
#include <zephyr/sys/printk.h>
#include <zephyr/sys/util.h>
#include <stdint.h>

#include <yakogl_drivers.h>

#include "noua.h"
#include "orangepi_zero2w.h"

#define WDT_NODE  DT_NODELABEL(wdt)
#define WDT_PAGE  0x03009000u
#define WDT_SECONDS 16u

BUILD_ASSERT(DT_REG_ADDR(WDT_NODE) == YD_H618_WDT_PHYS, "the SoC watchdog is at 0x030090a0");
BUILD_ASSERT(CONFIG_MP_MAX_NUM_CPUS == 1, "the image runs on CPU 0 only");
/* zephyr,sram is mapped inside the kernel's virtual space; what is left above
 * it is k_mem_map's free range. device_map takes none of it: it maps at the
 * physical address (CONFIG_KERNEL_DIRECT_MAP). */
BUILD_ASSERT(CONFIG_KERNEL_VM_BASE == CONFIG_SRAM_BASE_ADDRESS &&
		     (uint64_t)CONFIG_SRAM_SIZE * 1024u < (uint64_t)CONFIG_KERNEL_VM_SIZE,
	     "CONFIG_KERNEL_VM_SIZE must cover zephyr,sram and leave room for k_mem_map");

/* The build-time marker: one line, the same in the image and on the UART. */
static const char s_marker[] =
	"yakogl-wdt: orangepi_zero2w SoC watchdog armed at PRE_KERNEL_1; 16 s; lifetime_s " STRINGIFY(
		CONFIG_YAKOGL_ORANGEPI_ZERO2W_LIFETIME_S) "; load " STRINGIFY(CONFIG_SRAM_BASE_ADDRESS);

static mm_reg_t s_wdt_page;
static uintptr_t s_wdt;
static uint32_t s_mode;
/* the display's and the GPU's, in the order given */
static orangepi_zero2w_end_hook_t s_at_end[2];

uintptr_t orangepi_zero2w_watchdog_base(void)
{
	return s_wdt;
}

void orangepi_zero2w_at_end(orangepi_zero2w_end_hook_t fn)
{
	for (size_t i = 0; i < ARRAY_SIZE(s_at_end); i++) {
		if (s_at_end[i] == NULL) {
			s_at_end[i] = fn;
			return;
		}
	}
	orangepi_zero2w_end("no room for another end hook");
}

FUNC_NORETURN void orangepi_zero2w_end(const char *why)
{
	/* for good: nothing restarts the watchdog from here on */
	(void)arch_irq_lock();
	printk("orangepi_zero2w: %s, at %lld ms\n", why, (long long)k_uptime_get());
	for (size_t i = 0; i < ARRAY_SIZE(s_at_end); i++) {
		orangepi_zero2w_end_hook_t fn = s_at_end[i];

		if (fn != NULL) {
			/* a fault inside a hook comes back here and goes on
			 * with the next
			 */
			s_at_end[i] = NULL;
			noua_stage(NOUA_STAGE_QUIESCE);
			fn();
		}
	}
	noua_stage(NOUA_STAGE_END);
	printk("orangepi_zero2w: halted at %lld ms: the SoC watchdog ends the run within %u ms\n",
	       (long long)k_uptime_get(), WDT_SECONDS * MSEC_PER_SEC);
	for (;;) {
		/* no wfi: the core waits as U-Boot's `sleep` did in the
		 * watchdog trial
		 */
		__asm__ volatile("yield");
	}
}

static int wdt_arm(void)
{
	device_map(&s_wdt_page, WDT_PAGE, 0x1000, K_MEM_CACHE_NONE);
	s_wdt = (uintptr_t)s_wdt_page + (YD_H618_WDT_PHYS - WDT_PAGE);
	s_mode = yd_h618_wdt_arm(s_wdt, WDT_SECONDS);
	return 0;
}
SYS_INIT(wdt_arm, PRE_KERNEL_1, 0);

#if CONFIG_YAKOGL_ORANGEPI_ZERO2W_LIFETIME_S > 0
static void feed_tick(struct k_timer *t)
{
	if (k_uptime_get() >= (int64_t)CONFIG_YAKOGL_ORANGEPI_ZERO2W_LIFETIME_S * MSEC_PER_SEC) {
		k_timer_stop(t);
		noua_stage(NOUA_STAGE_UNFED);
		printk("orangepi_zero2w: lifetime over: the watchdog resets the SoC within %u ms\n",
		       WDT_SECONDS * MSEC_PER_SEC);
		return;
	}
	yd_h618_wdt_feed(s_wdt);
}
static K_TIMER_DEFINE(s_feeder, feed_tick, NULL);
#endif

static int wdt_report(void)
{
	printk("orangepi_zero2w: SoC watchdog armed: MODE 0x%08x\n%s\n", s_mode, s_marker);
#if CONFIG_YAKOGL_ORANGEPI_ZERO2W_LIFETIME_S > 0
	k_timer_start(&s_feeder, K_SECONDS(1), K_SECONDS(1));
#endif
	return 0;
}
SYS_INIT(wdt_report, POST_KERNEL, 0);

#ifdef CONFIG_YAKOGL_ORANGEPI_ZERO2W_GPU_PROBE
static struct yd_h618_bases s_gpu_bases;
static uintptr_t s_gpu;

static void gpu_delay_us(uint32_t us)
{
	k_busy_wait(us);
}

static void gpu_at_end(void)
{
	struct yd_h618_quiet q = {0};
	int rc = yd_h618_gpu_off(&s_gpu_bases, s_gpu, gpu_delay_us, noua_trace(), &q);

	printk("orangepi_zero2w: GPU off rc %d: JS_STATE 0x%x -> 0x%x, AS_STATUS 0x%x, reset 0x%x "
	       "(ffffffff: done)\n",
	       rc, q.js_before, q.js_after, q.as_status, q.reset_raw);
}

void orangepi_zero2w_gpu_guard(const struct yd_h618_bases *b, uintptr_t gpu)
{
	s_gpu_bases = *b;
	s_gpu = gpu;
	orangepi_zero2w_at_end(gpu_at_end);
}
#endif

#ifdef CONFIG_YAKOGL_ORANGEPI_ZERO2W_DISPLAY_PROBE
static struct yd_h618_disp s_disp;

static void disp_at_end(void)
{
	int rc = yd_h618_disp_off(&s_disp);

	printk("orangepi_zero2w: display off rc %d\n", rc);
}

void orangepi_zero2w_disp_guard(const struct yd_h618_disp *d)
{
	s_disp = *d;
	orangepi_zero2w_at_end(disp_at_end);
}
#endif
