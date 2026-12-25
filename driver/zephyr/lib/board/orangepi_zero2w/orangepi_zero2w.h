/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/*
 * orangepi_zero2w.h -- the Orange Pi Zero 2W board glue (orangepi_zero2w.c),
 * in every image built for the board (CONFIG_YAKOGL_ORANGEPI_ZERO2W).
 */
#ifndef YAKOGL_ORANGEPI_ZERO2W_H
#define YAKOGL_ORANGEPI_ZERO2W_H

#include <stdint.h>
#include <zephyr/toolchain.h>

/* The end of a run: `why` is printed, then PSCI SYSTEM_RESET (TF-A's BL31,
 * which resets through its own watchdog, plat/allwinner/common/
 * sunxi_native_pm.c). If it returns, the error is printed and the core
 * halts with interrupts off, so nothing feeds the SoC watchdog and it
 * resets the SoC. Any context. */
FUNC_NORETURN void orangepi_zero2w_reset(const char *why);

/* The SoC watchdog's period as armed (16000 ms), 0 before the arming. */
uint32_t orangepi_zero2w_watchdog_period_ms(void);

/* The uptime up to which the watchdog is fed, in ms. */
uint32_t orangepi_zero2w_watchdog_deadline_ms(void);

/* Stop feeding the watchdog now (the watchdog proof): the SoC resets within
 * one period. */
void orangepi_zero2w_watchdog_release(void);

#endif /* YAKOGL_ORANGEPI_ZERO2W_H */
