/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/*
 * opi_wdt_life: a run past the watchdog's 16 s that comes back by itself.
 * main()'s loop calls orangepi_zero2w_alive() every 100 ms and prints a line
 * a second. The image has no end of its own: at
 * CONFIG_YAKOGL_ORANGEPI_ZERO2W_LIFETIME_S the call ends the run, and the hook
 * below judges it from the seconds counted. Linux is back at most 16 s after
 * the `halted` line.
 */
#include <zephyr/kernel.h>
#include <zephyr/sys/printk.h>

#include <noua.h>
#include <orangepi_zero2w.h>

#define LIFETIME_S CONFIG_YAKOGL_ORANGEPI_ZERO2W_LIFETIME_S

BUILD_ASSERT(LIFETIME_S > 16, "the proof is a run longer than the watchdog's interval");

static int s_second;

static void judge(void)
{
	/* The last line is a turn of the loop or a second before the end. */
	bool pass = s_second >= LIFETIME_S - 1 && s_second <= LIFETIME_S;

	printk("opi_wdt_life: %s: counted to %d s of %d\n", pass ? "PASS" : "FAIL", s_second,
	       LIFETIME_S);
	noua_verdict(pass ? NOUA_VERDICT_PASS : NOUA_VERDICT_FAIL);
}

int main(void)
{
	printk("opi_wdt_life: build %s\n", OPI_WDT_BUILD);
	noua_step(1);
	orangepi_zero2w_at_end(judge);
	for (;;) {
		int now;

		orangepi_zero2w_alive();
		now = (int)(k_uptime_get() / MSEC_PER_SEC);
		if (now != s_second) {
			s_second = now;
			printk("opi_wdt_life: %d s\n", now);
		}
		k_msleep(100);
	}
}
