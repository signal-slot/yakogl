/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/*
 * dEQP on the Orange Pi Zero 2W (Mali-G31): the board's part of the image. No
 * UART: the record is the console's copy in RAM, which Linux reads after the
 * reset (tools/probes/orangepi_zero2w/deqp has the driver of a whole tree,
 * deqp_log.c the records, DEQP_ROW_RECORD).
 *
 * The watchdog is fed by a thread of its own, unlike in the board's other
 * images (orangepi_zero2w.h): dEQP compares its pictures on the CPU for longer
 * than the watchdog's 16 s in one call. What it must not hide, a case that does
 * not end, the thread bounds itself: a case has CONFIG_DEQP_ZERO2W_CASE_S,
 * then the run is ended with that case on record. A hang with the interrupts
 * off, or a bus that stops, stops the thread, too.
 *
 * A GPU that no restart brought back ends the row at the end of the case: every
 * case after it would fail for nothing.
 */
#include <zephyr/init.h>
#include <zephyr/kernel.h>
#include <zephyr/sys/printk.h>

#include <yakogl_drivers.h>

#include "noua.h"
#include "orangepi_zero2w.h"
#include "osal_internal.h"     /* osal_mali_diag_print */
#include "sample_glue.h"       /* pvr_sample_finish */
#include "zephyr_mali_board.h" /* osal_zephyr_mali_board_feed */

#ifndef ZERO2W_DEQP_BUILD
#define ZERO2W_DEQP_BUILD "unknown"
#endif

static atomic_t s_since_s; /* the uptime of the last case's start or end */

/* deqp_log.c: a case begins or has ended */
void osal_zephyr_mali_board_feed(void)
{
	static uint64_t lost;
	struct yd_h618_osal_counts c = {0};
	unsigned int key = irq_lock();

	(void)yd_h618_osal_counts(&c);
	irq_unlock(key);
	if (c.lost != lost) {
		printk("deqp: %u of the GPU's kicks lost up to here\n", (uint32_t)c.lost);
		lost = c.lost;
	}
	if (c.dead != 0u) {
		orangepi_zero2w_end("the GPU is dead, the row is over");
	}
	atomic_set(&s_since_s, (atomic_val_t)(k_uptime_get() / MSEC_PER_SEC));
}

static void watch(void *a, void *b, void *c)
{
	ARG_UNUSED(a);
	ARG_UNUSED(b);
	ARG_UNUSED(c);
	for (;;) {
		const int64_t s = k_uptime_get() / MSEC_PER_SEC - atomic_get(&s_since_s);

		if (s > CONFIG_DEQP_ZERO2W_CASE_S) {
			printk("\ndeqp: the case took more than %d s\n", CONFIG_DEQP_ZERO2W_CASE_S);
			orangepi_zero2w_end("a case that does not end");
		}
		orangepi_zero2w_alive();
		k_sleep(K_SECONDS(1));
	}
}
/* above the main thread */
K_THREAD_DEFINE(deqp_watch, 4096, watch, NULL, NULL, NULL, K_PRIO_COOP(2), 0, 0);

static int zero2w_deqp_report(void)
{
	printk("zero2w_deqp: build %s\n", ZERO2W_DEQP_BUILD);
	return 0;
}
SYS_INIT(zero2w_deqp_report, APPLICATION, 1);

int pvr_sample_finish(int rc)
{
	osal_mali_diag_print();
	printk("deqp: %s (rc=%d)\n", rc ? "FAILED" : "OK", rc);
	noua_verdict(rc != 0 ? NOUA_VERDICT_FAIL : NOUA_VERDICT_PASS);
	orangepi_zero2w_end("the row is over");
}
