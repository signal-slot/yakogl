/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/*
 * opi_wdt: does BL31's PSCI SYSTEM_RESET work while the watchdog runs? BL31
 * writes CFG 1 and MODE 1 (0.5 s, enabled) and does not restart the count
 * (TF-A lts-v2.14.11 plat/allwinner/common/sunxi_native_pm.c:53-66). This
 * makes the same two writes from EL1, OPI_WDT_AGE_MS after the count's last
 * restart, and watches. Unlike BL31 it can then repair what it did.
 *
 *   step 1: the count restarted, and OPI_WDT_AGE_MS waited;
 *   step 2: the two writes, then a line every 50 ms for 3 s. A reset here is
 *           BL31's working: the last line says how long it took;
 *   step 3: no reset came. MODE back to 16 s, then a restart: the run ends
 *           within 16 s as every other does.
 */
#include <zephyr/kernel.h>
#include <zephyr/sys/printk.h>
#include <zephyr/sys/sys_io.h>

#include <noua.h>
#include <orangepi_zero2w.h>

/* soc::h618's WDT_CTRL, WDT_CFG, WDT_MODE and the restart word */
#define WDT_CTRL   0x10u
#define WDT_CFG    0x14u
#define WDT_MODE   0x18u
#define WDT_RELOAD 0x14afu
#define MODE_BL31  0x01u
#define MODE_16S   0xb1u

/* past the 0.5 s of MODE_BL31 */
#define OPI_WDT_AGE_MS 800
#define OPI_WDT_WATCH_MS 3000

int main(void)
{
	uintptr_t w = orangepi_zero2w_watchdog_base();
	int64_t t;

	printk("opi_wdt: build %s\n", OPI_WDT_BUILD);
	noua_step(1);
	printk("opi_wdt: 1 CFG 0x%x MODE 0x%x: restarted, then %d ms\n", sys_read32(w + WDT_CFG),
	       sys_read32(w + WDT_MODE), OPI_WDT_AGE_MS);
	sys_write32(WDT_RELOAD, w + WDT_CTRL);
	k_msleep(OPI_WDT_AGE_MS);

	noua_step(2);
	printk("opi_wdt: 2 CFG 1, MODE 1, no restart, as BL31\n");
	sys_write32(1u, w + WDT_CFG);
	sys_write32(MODE_BL31, w + WDT_MODE);
	t = k_uptime_get();
	while (k_uptime_get() - t < OPI_WDT_WATCH_MS) {
		printk("opi_wdt: 2 +%lld ms\n", (long long)(k_uptime_get() - t));
		k_msleep(50);
	}

	noua_step(3);
	sys_write32(MODE_16S, w + WDT_MODE);
	sys_write32(WDT_RELOAD, w + WDT_CTRL);
	printk("opi_wdt: 3 NO RESET in %d ms: BL31's reset misses a count past 0.5 s; MODE 0x%x "
	       "again, restarted\n",
	       OPI_WDT_WATCH_MS, sys_read32(w + WDT_MODE));
	noua_verdict(NOUA_VERDICT_PASS);
	orangepi_zero2w_end("opi_wdt done");
}
