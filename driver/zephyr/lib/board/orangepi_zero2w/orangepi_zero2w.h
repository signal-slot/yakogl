/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/*
 * orangepi_zero2w.h -- the Orange Pi Zero 2W board glue (orangepi_zero2w.c),
 * in every image built for the board (CONFIG_YAKOGL_ORANGEPI_ZERO2W).
 */
#ifndef YAKOGL_ORANGEPI_ZERO2W_H
#define YAKOGL_ORANGEPI_ZERO2W_H

#include <stdbool.h>
#include <stdint.h>
#include <zephyr/toolchain.h>

/* The application's main loop is alive: with
 * CONFIG_YAKOGL_ORANGEPI_ZERO2W_LIFETIME_S above 0 the watchdog's count is
 * restarted, and at that uptime this call ends the run instead of returning
 * (orangepi_zero2w_end). Call it from the main loop, once a turn, more often
 * than every 16 s: from an interrupt or a timer's handler it does nothing, and
 * a thread or a work item of its own would hide a main loop that hangs. With
 * the lifetime 0 it does nothing. */
void orangepi_zero2w_alive(void);

/* The end of a run, any context, interrupts off for good: `why` is printed,
 * the hooks run once each, and the core halts until the SoC watchdog, which runs
 * since boot and is no longer touched, resets the SoC (at most 16 s; why it is not
 * PSCI SYSTEM_RESET is in orangepi_zero2w.c). A fatal error ends here too. */
FUNC_NORETURN void orangepi_zero2w_end(const char *why);

/* What the end does before it halts: hardware that must not run on into the
 * reset. At most two hooks, run in the order given (the guards below take one
 * each); a third ends the run. Called with interrupts off, also after a fatal
 * error, at most once; a hook must be bounded and must not sleep. */
typedef void (*orangepi_zero2w_end_hook_t)(void);
void orangepi_zero2w_at_end(orangepi_zero2w_end_hook_t fn);

#ifdef CONFIG_YAKOGL_ORANGEPI_ZERO2W_GPU_PROBE
#include <yakogl_drivers.h>
/* From here on the run's end stops the GPU mapped at `gpu` and powers it off
 * first (yd_h618_gpu_off), and prints what it saw. Call it once
 * yd_h618_gpu_up has returned 0. */
void orangepi_zero2w_gpu_guard(const struct yd_h618_bases *b, uintptr_t gpu);
#endif

#ifdef CONFIG_YAKOGL_GPU_MALI
/* The GPU's supply, read from the PMIC and told on the console: is it high
 * enough for the full rate? One that cannot be read is not. From one thread. */
bool orangepi_zero2w_gpu_rail(void);
#endif

#ifdef CONFIG_YAKOGL_ORANGEPI_ZERO2W_DISPLAY_PROBE
struct yd_h618_disp;
/* From here on the run's end turns the display off first (yd_h618_disp_off),
 * whatever state it is in. Call it before yd_h618_disp_up, with the pages
 * mapped, and before orangepi_zero2w_gpu_guard in an image that has both: the
 * display then stops reading memory first. `d` is copied. */
void orangepi_zero2w_disp_guard(const struct yd_h618_disp *d);
#endif

/* Where the SoC watchdog is mapped (the probe opi_wdt). */
uintptr_t orangepi_zero2w_watchdog_base(void);

#endif /* YAKOGL_ORANGEPI_ZERO2W_H */
