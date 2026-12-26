/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/*
 * disp_run.h -- what the images with a picture share (disp_run.c): the display's
 * pages mapped, the chain run, the picture held, the display off, the end.
 *
 * The status word's step: 1 the pages mapped, 2 the framebuffer filled,
 * 21-34 the chain's stage 1-14 about to run, 40 the registers printed,
 * 41 the picture held, 42 the framebuffer read again; opi_gpu_tri_hdmi, whose
 * steps up to 54 are the GPU's, has these from 101 on.
 */
#ifndef OPI_DISP_RUN_H
#define OPI_DISP_RUN_H

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <zephyr/sys/util_macro.h>
#include <zephyr/toolchain.h>

#include <yakogl_drivers.h>

#define STEP_MAPPED 1
#define STEP_FILL   2
#define STEP_CHAIN  20
#define STEP_DUMP   40
#define STEP_HOLD   41
#define STEP_REREAD 42

/* The bytes of a framebuffer of the built mode's size. */
#define DISP_FB_BYTES                                                                             \
	(IS_ENABLED(CONFIG_OPI_DISP_1080P) ? YD_H618_DISP_FB_BYTES_1080P                          \
					   : YD_H618_DISP_FB_BYTES_720P)

/* The pages mapped and the census taken, read only; then the end. */
FUNC_NORETURN void disp_census_run(const char *name, const char *build);

/* YD_H618_DISP_LINK, _PATTERN (with the TCON's `pattern`) or _LAYER. */
FUNC_NORETURN void disp_run(const char *name, const char *build, uint32_t show, uint32_t pattern);

/* The same in pieces, for an image that does more. Each ends the run when it
 * fails. */

/* First: the build printed, the display's pages (YD_H618_DISP_PAGES, the CCU's
 * among them) mapped. The status word's steps count from `step0`. */
void disp_open(const char *name, const char *build, uint8_t step0);
/* One of the steps above recorded. */
void disp_step(uint8_t n);
/* Pages at their physical address; a buffer Normal non-cacheable, with no
 * cache line of it left. */
void disp_map(uintptr_t phys, size_t len, uint32_t attr);
void disp_map_buffer(uintptr_t phys, size_t len);
/* The built mode and the callbacks; the memory is the caller's to add. */
struct yd_h618_disp disp_config(uint32_t show);
/* The display on; the run's end turns it off (orangepi_zero2w_disp_guard). */
void disp_up(const struct yd_h618_disp *d);
/* The registers printed, then the picture held for 8 s, at most to the uptime
 * `end_ms`, a look at the scan every second. Whether every look was good. */
bool disp_hold(const struct yd_h618_disp *d, int64_t end_ms);
FUNC_NORETURN void disp_end(bool pass, const char *why);

#endif /* OPI_DISP_RUN_H */
