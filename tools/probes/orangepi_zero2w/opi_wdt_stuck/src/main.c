/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/*
 * opi_wdt_stuck: a main loop that hangs is back in Linux within 16 s. It feeds
 * for FEED_S seconds, then spins without orangepi_zero2w_alive(), interrupts
 * on, so the kernel's timers go on: were the watchdog fed by one of them, the
 * reset would not come. Nothing is quiesced and no end is reached; the GPU
 * and the display were never touched.
 *
 *   step 1: fed, a line a second;
 *   step 2: the spin, a line every 250 ms with the time since the last feed.
 *           The verdict PASS is written at its start, since the reset itself
 *           ends the run; the last line says when it came;
 *   step 3: no reset in LATE_MS: the verdict FAIL, and the run's normal end.
 */
#include <zephyr/kernel.h>
#include <zephyr/sys/printk.h>

#include <noua.h>
#include <orangepi_zero2w.h>

#define FEED_S  20
#define LATE_MS 18000

BUILD_ASSERT(CONFIG_YAKOGL_ORANGEPI_ZERO2W_LIFETIME_S > FEED_S + LATE_MS / 1000,
	     "the lifetime must not be what ends the feeding");

int main(void)
{
	int64_t fed = 0, line = 0;
	int second = 0;

	printk("opi_wdt_stuck: build %s\n", OPI_WDT_BUILD);
	noua_step(1);
	while (k_uptime_get() < FEED_S * MSEC_PER_SEC) {
		int now;

		orangepi_zero2w_alive();
		fed = k_uptime_get();
		now = (int)(fed / MSEC_PER_SEC);
		if (now != second) {
			second = now;
			printk("opi_wdt_stuck: 1 fed, %d s\n", now);
		}
		k_msleep(100);
	}

	noua_step(2);
	printk("opi_wdt_stuck: 2 the main loop hangs at %lld ms; a reset within 16000 ms of the "
	       "last feed is the PASS\n",
	       (long long)k_uptime_get());
	noua_verdict(NOUA_VERDICT_PASS);
	noua_stage(NOUA_STAGE_UNFED);
	while (k_uptime_get() - fed < LATE_MS) {
		if (k_uptime_get() - line >= 250) {
			line = k_uptime_get();
			printk("opi_wdt_stuck: 2 +%lld ms\n", (long long)(line - fed));
		}
	}

	noua_verdict(NOUA_VERDICT_FAIL);
	noua_step(3);
	printk("opi_wdt_stuck: 3 FAIL: no reset %d ms after the last feed\n", LATE_MS);
	orangepi_zero2w_end("opi_wdt_stuck: no reset came");
}
