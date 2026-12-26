/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/*
 * The Orange Pi Zero 2W board glue (CONFIG_YAKOGL_ORANGEPI_ZERO2W): the SoC
 * watchdog armed at boot and fed for a bounded time, and the end of a run
 * through PSCI. The Verdin iMX95's glue (lib/board/verdin_imx95) is the
 * pattern: the watchdog's steps are the yakogl-drivers crate's (soc::h618,
 * ffi::h618), this file maps the block and owns the timers.
 *
 * Order:
 *   PRE_KERNEL_1 0: the watchdog mapped (device_map works at PRE_KERNEL_1,
 *     as the console's own mapping does) and armed for 16 s, the longest
 *     interval it has (yd_h618_wdt_arm: the interval, a restart, the
 *     system-reset function, the enable). From U-Boot's `go` to this hook
 *     the image is guarded only when U-Boot armed the same watchdog first,
 *     as the no-UART route's script does (tools/probes/orangepi_zero2w/noua/
 *     fixup.cmd); a `go` typed at the prompt has no guard until here.
 *   POST_KERNEL 0: the arming's line and the marker; a 1 s timer feeds the
 *     watchdog until CONFIG_YAKOGL_ORANGEPI_ZERO2W_LIFETIME_S of uptime.
 *     After that the watchdog resets the SoC within 16 s, also when the
 *     image hangs or a fatal error halts it (the timer stops with it).
 *   POST_KERNEL 99: a lifetime timer that takes the PSCI reset at the same
 *     uptime.
 *
 * Built, not run on the board yet: what the watchdog's reset does to the
 * boot chain (the BROM, the SPL from the card, U-Boot) is the first board
 * run's to read.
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
static volatile bool s_released;
static volatile uint32_t s_feeds;

/* PSCI 0.2+ SYSTEM_RESET (SMC32 function id). */
#define PSCI_SYSTEM_RESET 0x84000009u

static int64_t psci_call(uint32_t fn)
{
	register uint64_t x0 __asm__("x0") = fn;

	/* SMCCC: x0 in and out; x1-x3 may come back changed. */
	__asm__ volatile("dsb sy\n\tsmc #0" : "+r"(x0) : : "x1", "x2", "x3", "memory");
	return (int64_t)x0;
}

uint32_t orangepi_zero2w_watchdog_period_ms(void)
{
	return s_wdt != 0u ? WDT_SECONDS * MSEC_PER_SEC : 0u;
}

uint32_t orangepi_zero2w_watchdog_deadline_ms(void)
{
	return CONFIG_YAKOGL_ORANGEPI_ZERO2W_LIFETIME_S * MSEC_PER_SEC;
}

void orangepi_zero2w_watchdog_release(void)
{
	s_released = true;
}

FUNC_NORETURN void orangepi_zero2w_reset(const char *why)
{
	int64_t rc;

	printk("orangepi_zero2w: %s: PSCI SYSTEM_RESET at %lld ms\n", why, (long long)k_uptime_get());
	noua_stage(NOUA_STAGE_RESET);
	rc = psci_call(PSCI_SYSTEM_RESET);
	/* Interrupts off from here: the feeder stops, and the watchdog bites. */
	(void)arch_irq_lock();
	noua_stage(NOUA_STAGE_PSCI_BACK);
	printk("orangepi_zero2w: PSCI SYSTEM_RESET returned %lld: halted; the SoC watchdog resets "
	       "it within %u ms\n",
	       (long long)rc, orangepi_zero2w_watchdog_period_ms());
	for (;;) {
		__asm__ volatile("wfi");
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

static void feed_tick(struct k_timer *t)
{
	int64_t now = k_uptime_get();

	if (s_released || now >= (int64_t)orangepi_zero2w_watchdog_deadline_ms()) {
		k_timer_stop(t);
		noua_stage(NOUA_STAGE_UNFED);
		printk("orangepi_zero2w: watchdog feeding stopped at %lld ms after %u feeds (%s): it "
		       "resets the SoC within %u ms\n",
		       (long long)now, s_feeds, s_released ? "released" : "lifetime over",
		       orangepi_zero2w_watchdog_period_ms());
		return;
	}
	yd_h618_wdt_feed(s_wdt);
	s_feeds++;
}
static K_TIMER_DEFINE(s_feeder, feed_tick, NULL);

static int wdt_report(void)
{
	printk("orangepi_zero2w: SoC watchdog armed: MODE 0x%08x, %u s, fed until %u ms of uptime\n",
	       s_mode, WDT_SECONDS, orangepi_zero2w_watchdog_deadline_ms());
	printk("%s\n", s_marker);
	yd_h618_wdt_feed(s_wdt);
	k_timer_start(&s_feeder, K_SECONDS(1), K_SECONDS(1));
	return 0;
}
SYS_INIT(wdt_report, POST_KERNEL, 0);

static void lifetime_expired(struct k_timer *t)
{
	ARG_UNUSED(t);
	orangepi_zero2w_reset("lifetime over");
}
static K_TIMER_DEFINE(s_lifetime, lifetime_expired, NULL);

static int lifetime_start(void)
{
	k_timer_start(&s_lifetime, K_SECONDS(CONFIG_YAKOGL_ORANGEPI_ZERO2W_LIFETIME_S), K_NO_WAIT);
	return 0;
}
SYS_INIT(lifetime_start, POST_KERNEL, 99);
