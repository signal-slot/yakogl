/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/* Host stub for v3d_board_tap_mock.c: the exception frame
 * k_sys_fatal_error_handler reads. */
#ifndef DEQP_STUB_ZEPHYR_FATAL_H
#define DEQP_STUB_ZEPHYR_FATAL_H
#include <stdint.h>
struct arch_esf {
	uint64_t elr, lr;
};
void k_sys_fatal_error_handler(unsigned int reason, const struct arch_esf *esf);
#endif
