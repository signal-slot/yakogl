/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/*
 * The i.MX8MP's GPU diagnostics: the driver's gc_board_gpu_powered
 * (drivers/gpu/gpu_vivante_gc_rust.c), called once its power-up succeeded.
 */
#include <zephyr/kernel.h>
#include <zephyr/sys/printk.h>

#include <stdbool.h>

/* ffi/vivante.rs: the GPIPE clock-gating diagnostic of the GPU hang (issue
 * #36745), for every later yd_gc_hw_init on revision 0x6204: power-on,
 * recovery, power cycle. CONFIG_YAKOGL_IMX8MP_GC_GPIPE_CG_OFF sets it;
 * default n. */
void yd_gc_rev6204_gpipe_cg_off(bool on);

void gc_board_gpu_powered(void);
void gc_board_gpu_powered(void)
{
	yd_gc_rev6204_gpipe_cg_off(IS_ENABLED(CONFIG_YAKOGL_IMX8MP_GC_GPIPE_CG_OFF));
	printk("gc_power: rev6204 gating diagnosis: gpipe-cg-off %s\n",
	       IS_ENABLED(CONFIG_YAKOGL_IMX8MP_GC_GPIPE_CG_OFF) ? "on" : "off");
}
