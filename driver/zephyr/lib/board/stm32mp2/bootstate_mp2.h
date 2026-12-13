/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/*
 * bootstate_mp2.h -- what the board layer's boot-state readings
 * (CONFIG_YAKOGL_STM32MP2_BOOTSTATE, bootstate_mp2.c) kept for the
 * mp2_bootstate probe (tools/probes/stm32mp257f_dk/mp2_bootstate).
 *
 * Every reading is also on the console as it is taken, as "bootstate: ..."
 * lines: the firmware's GPU state before the power-on (gc_power_mp2.c), and
 * the GPU's documented registers at three points of the driver's bring-up.
 */
#ifndef YAKOGL_STM32MP2_BOOTSTATE_H
#define YAKOGL_STM32MP2_BOOTSTATE_H

#include <stdbool.h>
#include <stdint.h>
#include <zephyr/sys/device_mmio.h>

#include "stm32mp2_gpu.h"

/* The register window's reading points. */
#define MP2_BOOTSTATE_RCC_RELEASE 0u /* after gc_board_power_on (the RCC reset released) */
#define MP2_BOOTSTATE_RESET       1u /* after yd_gc_reset (the driver's init done) */
#define MP2_BOOTSTATE_HW_INIT     2u /* after yd_gc_hw_init (gc_render_init) */
#define MP2_BOOTSTATE_POINTS      3u

struct mp2_bootstate_point {
	bool read;
	uint32_t hash;     /* FNV-1a over (offset, value) of the stable registers */
	uint32_t shown;    /* registers printed (not 0xdeadde..) */
	uint32_t changing; /* of those, the ones two reads in a row disagree on */
};

struct mp2_bootstate {
	/* yd_mp2_gpu_fw_state before the power-on: its return value and
	 * what it read (fw.have says which fields are valid). */
	bool fw_read;
	int32_t fw_rc;
	struct yd_mp2_gpu_fw fw;
	/* the power-on: the level found and the level set and read back */
	bool powered;
	uint32_t level_found;
	uint32_t level_set;
	struct mp2_bootstate_point point[MP2_BOOTSTATE_POINTS];
};

/* The readings so far. */
const struct mp2_bootstate *mp2_bootstate_get(void);

/* gc_power_mp2.c, before yd_mp2_gpu_power_on: the firmware's state. */
void mp2_bootstate_fw(const struct yd_mp2_gpu *g);

/* gc_power_mp2.c, after it: the register block and what the power-on found. */
void mp2_bootstate_powered(mm_reg_t regs, const struct yd_mp2_gpu_up *up);

/* Read and print the documented GPU registers (bootstate_mp2.c's list, not
 * the whole window; never 0x010, INTR_ACKNOWLEDGE, which clears on read) as point `point`. The hooks call
 * it at the three points; a later call reads that point again. */
void mp2_bootstate_regs(unsigned int point);

#endif /* YAKOGL_STM32MP2_BOOTSTATE_H */
