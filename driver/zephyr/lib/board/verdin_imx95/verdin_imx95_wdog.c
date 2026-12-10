/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/*
 * WDOG3, the Verdin iMX95 A55's watchdog, armed by every image for the board
 * and fed for a bounded time (CONFIG_YAKOGL_VERDIN_IMX95; why this one and
 * what its timeout does: docs/notes/pre-study-imx95.md, "The watchdog").
 *
 * WDOG3 is the A55 non-secure agent's (Toradex's System Manager
 * configuration, imx-sm-toradex configs/verdin-imx95.cfg: "WDOG3 OWNER" in
 * the "A55 non-secure EENV" section), the one the module's Linux runs
 * (imx95-verdin.dtsi: &wdog3 with fsl,ext-reset-output), and its timeout is
 * the System Manager's FAULT_WDOG3 with reaction=sys_reset: the whole board
 * is reset through the PMIC (WDOG_ANY) and boots as from power-on, into
 * Linux. Arming it here does not depend on U-Boot's watchdog still running
 * after "go".
 *
 * The register logic (the unlock in whichever command width it is found in,
 * Linux's CS value with INT, TOVAL, the waits and the read-back) is
 * driver/rust ip::wdog32 behind yd_wdog32_start(), yd_wdog32_reconfigured()
 * and yd_wdog32_confirm(); this file is the Zephyr side. Not Zephyr's
 * wdt_mcux_wdog32 at &wdog3: it arms at POST_KERNEL only (its setup sleeps),
 * and it sets CS.INT only with a callback whose ISR on the A55 clears the
 * flag that the System Manager's WDOG3 interrupt is (imx-sm
 * devices/MIMX95/sm/dev_sm_handlers.c, WDOG3_IRQHandler). So the node stays
 * disabled and the driver out of the image (asserted below).
 *
 * The configuration is written at PRE_KERNEL_1 and checked later. With the
 * prescaled LPO, WDOG3 takes a new configuration (CS.RCS) on its 125 Hz
 * clock, tens of milliseconds after the write, and it takes it whether or
 * not the CPU reads RCS: a spin at PRE_KERNEL_1 would only hold the boot
 * until the look. So main() may start before the check, and a refusal then
 * resets the board from the look's timer instead of before main().
 *
 * Order:
 *   PRE_KERNEL_1 0: map WDOG3, interrupts off, yd_wdog32_start(60 s, INT
 *     on): unlock, TOVAL and CS written. Nothing printed yet.
 *   POST_KERNEL 0: a start that refused: what refused and the PSCI reset at
 *     once. Else one look at RCS (yd_wdog32_reconfigured); if it is not set
 *     yet, a timer looks again after WDOG3_FIRST_LOOK_MS and then every
 *     WDOG3_LOOK_MS, up to WDOG3_CONFIRM_MS after the write.
 *   At the look that sees RCS (or at the bound, which is the refusal "RCS
 *     not seen"): yd_wdog32_confirm (refresh, read-back), then the line that
 *     says what the arming found and left and how long after the write RCS
 *     was seen, and "board: watchdog armed" (tools/board.sh requires it), or,
 *     if the confirmation refused, what refused and the PSCI reset at once:
 *     an image that could not arm its watchdog must not run. Then a 1 s timer
 *     refreshes WDOG3 while the uptime is under
 *     CONFIG_YAKOGL_VERDIN_IMX95_LIFETIME_S and the board layer's alive
 *     window holds (board_wdog_alive: the samples' and the Mali OSAL's
 *     board_watchdog_feed()); after that WDOG3 resets the board within 60 s.
 *     A hang with interrupts locked stops the timer too.
 *   verdin_imx95_wdog_timeout_ms() and verdin_imx95_wdog_arm() called from a
 *     thread before that look wait for it.
 * Built, not run on a board yet.
 */
#include <zephyr/devicetree.h>
#include <zephyr/init.h>
#include <zephyr/kernel.h>
#include <zephyr/sys/device_mmio.h>
#include <zephyr/sys/printk.h>
#include <zephyr/sys/util.h>
#include <errno.h>
#include <stdbool.h>
#include <stdint.h>

#include <yakogl_drivers.h>

#include "board_internal.h"
#include "verdin_imx95.h"

#define WDOG3_PHYS 0x42490000u /* imx95.dtsi wdog3, the SoC dtsi's &wdog3 */
#define WDOG3_TIMEOUT_MS 60000u /* the Verdins' period (YAKOGL_BOARD_LIFETIME_S) */
#define WDOG3_INT 1u /* CS.INT: Linux's fsl,ext-reset-output; FAULT_WDOG3 is WDOG3's interrupt */
/* Reads of CS for the ULK wait (ULK shows at once on the board): a device
 * read is well over 10 ns, so 10^8 reads are more than a second. */
#define WDOG3_POLLS 100000000u
/* The looks at RCS after POST_KERNEL: the first, then every few ms. RCS
 * comes on the 8 ms grid of the 125 Hz counter clock, 25-31 ms after the
 * write on the board (a spin at PRE_KERNEL_1 saw it there). */
#define WDOG3_FIRST_LOOK_MS 10
#define WDOG3_LOOK_MS 2
/* RCS not seen this long after the write is the refusal: about ten counter
 * periods. */
#define WDOG3_CONFIRM_MS 250u

BUILD_ASSERT(DT_REG_ADDR(DT_NODELABEL(wdog3)) == WDOG3_PHYS, "WDOG3 is at 0x42490000");
BUILD_ASSERT(!DT_NODE_HAS_STATUS(DT_NODELABEL(wdog3), okay),
	     "WDOG3 belongs to verdin_imx95_wdog.c, not to Zephyr's wdt_mcux_wdog32");

static mm_reg_t s_wdog;
static struct yd_wdog32_arm s_arm;
static int s_start_rc = -EAGAIN;
/* The arming's result: -EAGAIN until the look that confirms or refuses. */
static volatile int s_arm_rc = -EAGAIN;
static uint64_t s_t_start, s_t_written, s_t_seen, s_cntfrq;
static uint32_t s_looks;
static volatile uint32_t s_feeds;
static K_SEM_DEFINE(s_confirmed, 0, 1);

static inline uint64_t cntpct(void)
{
	uint64_t t;

	__asm__ volatile("isb; mrs %0, cntpct_el0" : "=r"(t));
	return t;
}

static uint32_t ticks_us(uint64_t ticks)
{
	return s_cntfrq >= 1000000u ? (uint32_t)(ticks / (s_cntfrq / 1000000u)) : 0u;
}

/* A thread with interrupts on waits for the confirmation; an ISR, the boot
 * before the kernel and a caller with interrupts locked read what is there. */
static void wait_confirmed(void)
{
	unsigned int key;

	if (s_arm_rc != -EAGAIN || k_is_in_isr() || k_is_pre_kernel()) {
		return;
	}
	key = arch_irq_lock();
	arch_irq_unlock(key);
	if (!arch_irq_unlocked(key)) {
		return;
	}
	(void)k_sem_take(&s_confirmed, K_FOREVER);
	k_sem_give(&s_confirmed);
}

uint32_t verdin_imx95_wdog_timeout_ms(void)
{
	wait_confirmed();
	return s_arm_rc == 0 ? s_arm.timeout_ms : 0u;
}

const struct yd_wdog32_arm *verdin_imx95_wdog_arm(int *rc)
{
	wait_confirmed();
	if (rc != NULL) {
		*rc = s_arm_rc;
	}
	return &s_arm;
}

static int wdog_arm(void)
{
	unsigned int key;

	device_map(&s_wdog, WDOG3_PHYS, 0x1000, K_MEM_CACHE_NONE);
	key = arch_irq_lock();
	s_t_start = cntpct();
	s_start_rc = yd_wdog32_start(s_wdog, WDOG3_TIMEOUT_MS, WDOG3_INT, WDOG3_POLLS, &s_arm);
	s_t_written = cntpct();
	arch_irq_unlock(key);
	__asm__ volatile("mrs %0, cntfrq_el0" : "=r"(s_cntfrq));
	return 0;
}
SYS_INIT(wdog_arm, PRE_KERNEL_1, 0);

static void feed_tick(struct k_timer *t)
{
	int64_t now = k_uptime_get();

	if (now >= (int64_t)CONFIG_YAKOGL_VERDIN_IMX95_LIFETIME_S * MSEC_PER_SEC ||
	    !board_wdog_alive()) {
		k_timer_stop(t);
		printk("verdin_imx95: WDOG3 feeding stopped at %lld ms after %u feeds (%s): "
		       "it resets the board within %u ms\n",
		       (long long)now, s_feeds, board_wdog_alive() ? "lifetime over" : "no progress",
		       s_arm.timeout_ms);
		return;
	}
	yd_wdog32_refresh(s_wdog);
	s_feeds++;
}
static K_TIMER_DEFINE(s_feeder, feed_tick, NULL);

/* What the arming found and left, from the look that ended it; a refusal
 * resets the board. */
static void wdog_report(int rc)
{
	uint32_t start_us = ticks_us(s_t_written - s_t_start);
	uint32_t seen_us = s_t_seen != 0u ? ticks_us(s_t_seen - s_t_written) : 0u;

	s_arm_rc = rc;
	if (rc != 0) {
		printk("verdin_imx95: WDOG3 arming FAILED (rc %d, refusal %u): CS 0x%08x -> 0x%08x, "
		       "TOVAL 0x%x -> 0x%x, written in %u us, ulk polls %u, last look %u us after "
		       "the write (look %u)\n",
		       rc, s_arm.refusal, s_arm.cs_found, s_arm.cs_now, s_arm.toval_found,
		       s_arm.toval_now, start_us, s_arm.ulk_polls, seen_us, s_looks);
		verdin_imx95_reset("watchdog refused");
	}
	printk("verdin_imx95: WDOG3 armed: CS 0x%08x -> 0x%08x (%s), TOVAL 0x%x -> 0x%x, "
	       "timeout %u ms, written in %u us, ulk polls %u, RCS seen %u us after the write "
	       "(look %u); fed until %u s of uptime\n",
	       s_arm.cs_found, s_arm.cs_now,
	       (s_arm.flags & YD_WDOG32_WAS_RUNNING) ? "was running" : "was stopped",
	       s_arm.toval_found, s_arm.toval_now, s_arm.timeout_ms, start_us, s_arm.ulk_polls,
	       seen_us, s_looks,
	       IS_ENABLED(CONFIG_YAKOGL_VERDIN_IMX95_WDOG_FEED)
		       ? CONFIG_YAKOGL_VERDIN_IMX95_LIFETIME_S
		       : 0);
	printk(BOARD_WDOG_ARMED_LINE);
	k_sem_give(&s_confirmed);
	if (IS_ENABLED(CONFIG_YAKOGL_VERDIN_IMX95_WDOG_FEED)) {
		k_timer_start(&s_feeder, K_SECONDS(1), K_SECONDS(1));
	} else {
		printk("verdin_imx95: WDOG3 is not fed (CONFIG_YAKOGL_VERDIN_IMX95_WDOG_FEED=n): it "
		       "resets the board %u ms after the arming\n",
		       s_arm.timeout_ms);
	}
}

/* One look at RCS. Seen, or the bound after the write passed: confirm (one
 * read of CS, so past the bound the refusal is "RCS not seen") and report;
 * true. Else false: look again later. */
static bool wdog_look(void)
{
	bool seen;
	uint64_t now;

	s_looks++;
	seen = yd_wdog32_reconfigured(s_wdog) != 0;
	now = cntpct();
	if (!seen && now - s_t_written < s_cntfrq * WDOG3_CONFIRM_MS / 1000u) {
		return false;
	}
	s_t_seen = now;
	wdog_report(yd_wdog32_confirm(s_wdog, WDOG3_TIMEOUT_MS, WDOG3_INT, 1u, &s_arm));
	return true;
}

static void look_tick(struct k_timer *t)
{
	if (wdog_look()) {
		k_timer_stop(t);
	}
}
static K_TIMER_DEFINE(s_looker, look_tick, NULL);

static int wdog_confirm(void)
{
	if (s_start_rc != 0) {
		wdog_report(s_start_rc);
	} else if (!wdog_look()) {
		k_timer_start(&s_looker, K_MSEC(WDOG3_FIRST_LOOK_MS), K_MSEC(WDOG3_LOOK_MS));
	}
	return 0;
}
SYS_INIT(wdog_confirm, POST_KERNEL, 0);
