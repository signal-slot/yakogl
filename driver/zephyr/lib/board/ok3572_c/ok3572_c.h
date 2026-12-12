/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/*
 * ok3572_c.h -- what a sample on the Forlinx OK3572-C calls (ok3572_c.c).
 *
 * WDT0 is armed before main() and fed from a timer until
 * CONFIG_YAKOGL_OK3572_C_LIFETIME_S of uptime. A sample ends with
 * ok3572_c_reset(), which resets the board back into its boot chain.
 */
#ifndef YAKOGL_OK3572_C_H
#define YAKOGL_OK3572_C_H

#include <stdint.h>
#include <zephyr/toolchain.h>

/* WDT0's period in ms (rounded down), 0 if it is not armed. */
uint32_t ok3572_c_watchdog_period_ms(void);

/* Uptime in ms after which nothing feeds WDT0. */
uint32_t ok3572_c_watchdog_deadline_ms(void);

/* The feeding stops at the feeder's next tick, as it does at the deadline:
 * WDT0 then resets the board within one period. For an image that proves
 * that reset (ok3572_hello's wdt_proof.conf). */
void ok3572_c_watchdog_release(void);

/* The end of a run: the feeding stops, `why` is printed, then PSCI
 * SYSTEM_RESET. If the firmware returns, WDT0 resets the board within one
 * period. Thread context. */
FUNC_NORETURN void ok3572_c_reset(const char *why);

#endif /* YAKOGL_OK3572_C_H */
