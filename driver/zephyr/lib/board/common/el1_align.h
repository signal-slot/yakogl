/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/*
 * Unaligned loads and stores of Normal memory must not fault at EL1:
 * SCTLR_EL1.A clear (docs/notes/zephyr-memory-access.md, "SCTLR_EL1.A per
 * boot route"). GCC's code relies on it, and so does Rust code built with
 * CONFIG_YAKOGL_RUST_UNALIGNED.
 *
 * Zephyr's reset code clears the bit of the level it is entered at. Entered
 * at EL2 it leaves SCTLR_EL1.A as the previous stage had it: at EL1 it only
 * sets bits.
 */
#ifndef YAKOGL_BOARD_EL1_ALIGN_H
#define YAKOGL_BOARD_EL1_ALIGN_H

#include <zephyr/arch/cpu.h>
#include <zephyr/arch/arm64/lib_helpers.h>
#include <zephyr/sys/barrier.h>
#include <zephyr/toolchain.h>

/* For z_arm64_el1_plat_init, which runs on every core at the end of Zephyr's
 * z_arm64_el1_init with the MMU off: inline, two register accesses and an
 * isb, no memory access and no call. A board that defines that function
 * itself calls this in it and selects YAKOGL_BOARD_OWN_EL1_PLAT_INIT; the
 * others get common/el1_align.c. */
static ALWAYS_INLINE void board_el1_allow_unaligned(void)
{
	write_sctlr_el1(read_sctlr_el1() & ~SCTLR_A_BIT);
	barrier_isync_fence_full();
}

#endif /* YAKOGL_BOARD_EL1_ALIGN_H */
