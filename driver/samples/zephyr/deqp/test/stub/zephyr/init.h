/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/* Host stub for v3d_board_tap_mock.c: SYS_INIT keeps the function referenced;
 * the test calls it. */
#ifndef DEQP_STUB_ZEPHYR_INIT_H
#define DEQP_STUB_ZEPHYR_INIT_H
#define SYS_INIT(fn, level, prio) \
	__attribute__((used)) static int (*const sys_init_##fn)(void) = fn
#endif
