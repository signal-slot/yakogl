/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/* Host stub for v3d_board_tap_mock.c: the printk character hook. */
#ifndef DEQP_STUB_ZEPHYR_SYS_PRINTK_HOOKS_H
#define DEQP_STUB_ZEPHYR_SYS_PRINTK_HOOKS_H
typedef int (*printk_hook_fn_t)(int c);
void __printk_hook_install(printk_hook_fn_t fn);
printk_hook_fn_t __printk_get_hook(void);
#endif
