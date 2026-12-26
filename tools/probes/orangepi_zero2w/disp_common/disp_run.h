/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/*
 * disp_run.h -- what the opi_disp_* images share (disp_run.c): the display's
 * pages mapped, the chain run, the picture held, the display off, the end.
 *
 * The status word's step: 1 the pages mapped, 2 the framebuffer filled,
 * 21-34 the chain's stage 1-14 about to run, 40 the registers printed,
 * 41 the picture held, 42 the framebuffer read again.
 */
#ifndef OPI_DISP_RUN_H
#define OPI_DISP_RUN_H

#include <stdint.h>
#include <zephyr/toolchain.h>

/* The pages mapped and the census taken, read only; then the end. */
FUNC_NORETURN void disp_census_run(const char *name, const char *build);

/* YD_H618_DISP_LINK, _PATTERN (with the TCON's `pattern`) or _LAYER. */
FUNC_NORETURN void disp_run(const char *name, const char *build, uint32_t show, uint32_t pattern);

#endif /* OPI_DISP_RUN_H */
