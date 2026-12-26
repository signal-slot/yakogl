/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/*
 * opi_hello: the first image on the Orange Pi Zero 2W. Before main() the
 * board glue has armed the SoC watchdog and printed the arming
 * (orangepi_zero2w.c). This prints the build, counts OPI_HELLO_SECONDS on
 * the system timer (each second a k_sleep: it needs the arch timer's
 * interrupt through the GIC-400), and ends the run: the watchdog resets the
 * board 16 s after its arming.
 */
#include <zephyr/kernel.h>
#include <zephyr/devicetree.h>
#include <zephyr/sys/printk.h>

#include <noua.h>
#include <orangepi_zero2w.h>

#define OPI_HELLO_SECONDS 10

int main(void)
{
	int64_t start = k_uptime_get();

	noua_step(0);
	printk("opi_hello: build %s\n", OPI_HELLO_BUILD);
	printk("opi_hello: %s, console uart0 at %u baud, image at 0x%lx\n", CONFIG_BOARD,
	       (unsigned int)DT_PROP(DT_CHOSEN(zephyr_console), current_speed),
	       (unsigned long)CONFIG_SRAM_BASE_ADDRESS);
	for (int i = 1; i <= OPI_HELLO_SECONDS; i++) {
		k_sleep(K_SECONDS(1));
		noua_step((uint8_t)i);
		printk("opi_hello: %d s (uptime %lld ms)\n", i, (long long)k_uptime_get());
	}
	printk("opi_hello: PASS: counted %d s in %lld ms\n", OPI_HELLO_SECONDS,
	       (long long)(k_uptime_get() - start));
	noua_verdict(NOUA_VERDICT_PASS);
	orangepi_zero2w_end("opi_hello done");
}
