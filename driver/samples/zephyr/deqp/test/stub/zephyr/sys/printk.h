/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/* Host stub for v3d_board_tap_mock.c: printk sends its characters through
 * the installed hook, one at a time, as Zephyr's does. */
#ifndef DEQP_STUB_ZEPHYR_SYS_PRINTK_H
#define DEQP_STUB_ZEPHYR_SYS_PRINTK_H
void printk(const char *fmt, ...) __attribute__((format(printf, 1, 2)));
#endif
