/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/*
 * zephyr_mali_jm_board.h - the board's half of the Zephyr OSAL of a
 * job-manager Mali (src/osal/zephyr_mali_jm.c), and the window memory that
 * OSAL lends the board's display:
 *
 *   Orange Pi Zero 2W (H618)  driver/zephyr/lib/board/orangepi_zero2w/orangepi_zero2w_mali.c
 */
#ifndef YAKOGL_ZEPHYR_MALI_JM_BOARD_H
#define YAKOGL_ZEPHYR_MALI_JM_BOARD_H

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

/* Called by every init of the OSAL: the GPU's blocks mapped, the GPU powered,
 * clocked and out of reset, once; and whatever stops it when the run ends.
 * `*gpu`: where its registers are mapped; `*trace`: four uncached words each
 * register access is recorded in before it is made, or NULL. 0, or a negative
 * errno after a line that says why. */
int osal_zephyr_mali_jm_board_up(uintptr_t *gpu, uint32_t **trace);

/* The GPU's job interrupt's line at the interrupt controller, on; its handler
 * calls osal_zephyr_mali_jm_isr() and turns the line off for good when that
 * returns false. */
void osal_zephyr_mali_jm_board_irq_on(void);
bool osal_zephyr_mali_jm_isr(void);

/* The carve-out's last CONFIG_YAKOGL_MALI_WINDOW_BYTES: zeroed once,
 * uncached, physically contiguous, never allocated; the GPU reaches them
 * through map_phys. Before or after eglInitialize. -ENOTSUP when the option
 * is 0. */
int osal_zephyr_mali_window_mem(uintptr_t *phys, void **cpu, size_t *bytes);

/* The end of what the GPU has written of the tiler heap
 * (CONFIG_YAKOGL_MALI_JM_HEAP_BYTES), in bytes from its start: the most a
 * frame has needed. The GPU does not report it; the heap was zeroed once, so
 * this looks for the last word that is not 0. Uncached: some tenths of a
 * second. */
size_t osal_zephyr_mali_jm_heap_high(void);

#endif /* YAKOGL_ZEPHYR_MALI_JM_BOARD_H */
