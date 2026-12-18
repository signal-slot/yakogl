/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/* Host stub for v3d_board_tap_mock.c: Zephyr's atomics over the compiler's. */
#ifndef DEQP_STUB_ZEPHYR_SYS_ATOMIC_H
#define DEQP_STUB_ZEPHYR_SYS_ATOMIC_H
#include <stdbool.h>
typedef long atomic_t;
typedef long atomic_val_t;
static inline bool atomic_cas(atomic_t *target, atomic_val_t old, atomic_val_t new_value)
{
	return __atomic_compare_exchange_n(target, &old, new_value, false, __ATOMIC_SEQ_CST,
					   __ATOMIC_SEQ_CST);
}
static inline atomic_val_t atomic_get(const atomic_t *target)
{
	return __atomic_load_n(target, __ATOMIC_SEQ_CST);
}
static inline atomic_val_t atomic_set(atomic_t *target, atomic_val_t value)
{
	return __atomic_exchange_n(target, value, __ATOMIC_SEQ_CST);
}
#endif
