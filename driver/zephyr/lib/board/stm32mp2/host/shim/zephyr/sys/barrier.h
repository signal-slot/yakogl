/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/* zephyr/sys/barrier.h, for board_stm32mp2.c on the host: the program that
 * compiles it defines the barrier (../../../show_model.c; the glmark2 host
 * harness's dk_board.c). */
#ifndef MP2_SHOW_MODEL_ZEPHYR_BARRIER_H
#define MP2_SHOW_MODEL_ZEPHYR_BARRIER_H

void barrier_dsync_fence_full(void);

#endif
