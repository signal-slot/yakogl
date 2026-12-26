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

/* The end of a run, any context, interrupts off for good: `why` is printed,
 * the hooks run once each, and the core halts until the SoC watchdog, armed since
 * boot and no longer touched, resets the SoC (at most 16 s; why it is not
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
