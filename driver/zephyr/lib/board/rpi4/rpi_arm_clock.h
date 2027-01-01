/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/*
 * The Raspberry Pi 4 family's ARM clock: asked for at its maximum once at
 * boot, and its measured rate printed at boot and at the end of a run, so
 * that a console says which clock its CPU numbers were taken at. For the two
 * callers that share no other code: the board layer (board_rpi4.c) and
 * gl_test (main_rpi4.c), which runs without it. Call from the thread that
 * owns the mailbox (rpi_mbox.c: one request at a time), never inside a timed
 * frame.
 *
 * Why ask, when the cores already measure their maximum at boot: that is the
 * firmware's turbo, and it ends. config.txt's initial_turbo "enables turbo
 * mode from boot for the given value in seconds, or until cpufreq sets a
 * frequency"; the maximum is 60, and since the November 2024 firmware so is
 * the default (raspberrypi/documentation, config_txt/overclocking.adoc). Linux
 * has a cpufreq driver that then asks for a rate; a Zephyr image has none, so
 * the firmware may fall back to the last requested one. That one is 600 MHz
 * (arm_freq_min): GET_CLOCK_RATE answered it on the Pi 4 of 2026-12-16 while
 * the measured rate was 1.5 GHz (issue #29110). The request cannot show in the
 * rate measured at boot; the line at the end of a run longer than a minute is
 * the one that tells.
 *
 * The maximum is the firmware's own limit for the board and its config.txt
 * (1.5 GHz, 1.8 GHz with arm_boost=1): no overclock, no voltage request. The
 * firmware still lowers the clock when the SoC is too hot or its supply too
 * low, and the measured rate shows that too.
 */
#ifndef RPI_ARM_CLOCK_H
#define RPI_ARM_CLOCK_H

#include <errno.h>
#include <stdint.h>
#include <zephyr/kernel.h>
#include <zephyr/sys/printk.h>

#include "rpi_mbox.h"

/* GET_CLOCK_RATE_MEASURED on the console; `when` names the moment. */
static inline void rpi_arm_clock_print(const char *when)
{
	const long long ms = (long long)k_uptime_get();
	uint32_t hz = 0;
	const int rc = rpi_clock_measured_rate(RPI_FW_CLK_ARM, &hz);

	if (rc == 0) {
		printk("board: ARM clock measured %u Hz %s (%lld ms after boot)\n", hz, when, ms);
	} else {
		printk("board: ARM clock not measured %s (%d)\n", when, rc);
	}
}

/* Ask for the maximum rate and print what was asked for and what is measured.
 * A refusal is printed and the boot goes on. */
static inline void rpi_arm_clock_request_max(void)
{
	uint32_t max_hz = 0;
	int rc = rpi_clock_max_rate(RPI_FW_CLK_ARM, &max_hz);

	if (rc == 0 && max_hz == 0u) {
		rc = -ENODEV; /* the firmware's answer for a clock it does not have */
	}
	if (rc != 0) {
		printk("board: ARM clock maximum not answered (%d): no rate requested\n", rc);
	} else {
		rc = rpi_clock_set_rate(RPI_FW_CLK_ARM, max_hz);
		if (rc != 0) {
			printk("board: ARM clock request for %u Hz refused (%d)\n", max_hz, rc);
		} else {
			printk("board: ARM clock requested %u Hz\n", max_hz);
		}
	}
	rpi_arm_clock_print("at boot");
}

#endif
