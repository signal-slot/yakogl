/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/*
 * opi_hello: the first image on the Orange Pi Zero 2W. Before main() the
 * board glue has armed the SoC watchdog and printed the arming
 * (orangepi_zero2w.c). This prints the build, counts OPI_HELLO_SECONDS on
 * the system timer (each second a k_sleep: it needs the arch timer's
 * interrupt through the GIC-400), and resets the board through PSCI. With
 * CONFIG_OPI_HELLO_WDT_PROOF it stops the feeding instead and never ends:
 * the watchdog's reset is the end.
 */
#include <zephyr/kernel.h>
#include <zephyr/devicetree.h>
#include <zephyr/sys/printk.h>

#include <noua.h>
#include <orangepi_zero2w.h>

#define OPI_HELLO_SECONDS 10

BUILD_ASSERT(OPI_HELLO_SECONDS + 5 < CONFIG_YAKOGL_ORANGEPI_ZERO2W_LIFETIME_S,
	     "the run ends well inside the watchdog's lifetime");

int main(void)
{
	int64_t start = k_uptime_get();

	noua_step(0);
	printk("opi_hello: build %s\n", OPI_HELLO_BUILD);
	printk("opi_hello: %s, console uart0 at %u baud, image at 0x%lx\n", CONFIG_BOARD,
	       (unsigned int)DT_PROP(DT_CHOSEN(zephyr_console), current_speed),
	       (unsigned long)CONFIG_SRAM_BASE_ADDRESS);
	printk("opi_hello: watchdog period %u ms, fed until %u ms of uptime\n",
	       orangepi_zero2w_watchdog_period_ms(), orangepi_zero2w_watchdog_deadline_ms());
#ifdef CONFIG_OPI_HELLO_WDT_PROOF
	orangepi_zero2w_watchdog_release();
	printk("opi_hello: watchdog proof: feeding released at %lld ms, no PSCI reset: the "
	       "watchdog must reset the SoC within %u ms of its last feed\n",
	       (long long)k_uptime_get(), orangepi_zero2w_watchdog_period_ms());
	for (int i = 1;; i++) {
		k_sleep(K_SECONDS(1));
		noua_step((uint8_t)i);
		printk("opi_hello: watchdog proof: %d s (uptime %lld ms)\n", i,
		       (long long)k_uptime_get());
	}
#endif
	for (int i = 1; i <= OPI_HELLO_SECONDS; i++) {
		k_sleep(K_SECONDS(1));
		noua_step((uint8_t)i);
		printk("opi_hello: %d s (uptime %lld ms)\n", i, (long long)k_uptime_get());
	}
	printk("opi_hello: PASS: counted %d s in %lld ms\n", OPI_HELLO_SECONDS,
	       (long long)(k_uptime_get() - start));
	noua_verdict(NOUA_VERDICT_PASS);
	orangepi_zero2w_reset("opi_hello done");
}
