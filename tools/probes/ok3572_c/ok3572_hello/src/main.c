/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/*
 * ok3572_hello: the first image on the Forlinx OK3572-C. Before main() the
 * board glue has armed WDT0 and printed the arming (ok3572_c.c). This prints
 * the build, counts OK3572_HELLO_SECONDS on the system timer (each second a
 * k_sleep: it needs the arch timer's interrupt through the GIC-400), and
 * resets the board through PSCI. With CONFIG_OK3572_HELLO_WDT_PROOF it
 * stops the feeding instead and never ends: WDT0's reset is the end.
 */
#include <zephyr/kernel.h>
#include <zephyr/devicetree.h>
#include <zephyr/sys/printk.h>

#include <ok3572_c.h>

#define OK3572_HELLO_SECONDS 10

BUILD_ASSERT(OK3572_HELLO_SECONDS + 5 < CONFIG_YAKOGL_OK3572_C_LIFETIME_S,
	     "the run ends well inside the watchdog's lifetime");

int main(void)
{
	int64_t start = k_uptime_get();

	printk("ok3572_hello: build %s\n", OK3572_HELLO_BUILD);
	printk("ok3572_hello: %s, console uart0 at %u baud, image at 0x%lx\n", CONFIG_BOARD,
	       (unsigned int)DT_PROP(DT_CHOSEN(zephyr_console), current_speed),
	       (unsigned long)CONFIG_SRAM_BASE_ADDRESS);
	printk("ok3572_hello: WDT0 period %u ms, fed until %u ms of uptime\n",
	       ok3572_c_watchdog_period_ms(), ok3572_c_watchdog_deadline_ms());
#ifdef CONFIG_OK3572_HELLO_WDT_PROOF
	ok3572_c_watchdog_release();
	printk("ok3572_hello: watchdog proof: feeding released at %lld ms, no PSCI reset: WDT0 must "
	       "reset the SoC within %u ms of its last feed\n",
	       (long long)k_uptime_get(), ok3572_c_watchdog_period_ms());
	for (int i = 1;; i++) {
		k_sleep(K_SECONDS(1));
		printk("ok3572_hello: watchdog proof: %d s without a feed (uptime %lld ms)\n", i,
		       (long long)k_uptime_get());
	}
#endif
	for (int i = 1; i <= OK3572_HELLO_SECONDS; i++) {
		k_sleep(K_SECONDS(1));
		printk("ok3572_hello: %d s (uptime %lld ms)\n", i, (long long)k_uptime_get());
	}
	printk("ok3572_hello: PASS: counted %d s in %lld ms\n", OK3572_HELLO_SECONDS,
	       (long long)(k_uptime_get() - start));
	ok3572_c_reset("ok3572_hello done");
}
