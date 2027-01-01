/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/*
 * The i.MX 8M Nano's GPU powered for the Vivante driver (gc_board_power_on,
 * drivers/gpu/gpu_vivante_gc_rust.c), from the GPU device's init before it
 * identifies and resets the GPU. Stage 5 of ROADMAP.md, issue #7.
 *
 * The board's vivante,gc node has only the "gpu" range on purpose
 * (driver/boards/nxp/imx8mn_evk/imx8m_nano_evk_mimx8mn6_a53.dts): with "gpc"
 * and "ccm" ranges the driver would run the i.MX 8M Plus's sequence, whose
 * GPC offsets and domains are not this SoC's (docs/notes/imx8mn-soc-vs-
 * imx8mp.md, section 1.4). Without them it calls this, which maps the
 * CCM_ANALOG, the CCM, the GPC and the SRC and runs the crate's 8M Nano
 * sequence (soc::imx8mn::gpu_power::power_on_marked through
 * yd_gc_power_on_imx8mn, driver/rust/src/ffi/vivante.rs): the GPU PLL at
 * 1200 MHz, four clock roots (core and shader 600 MHz from it, 400 MHz with
 * CONFIG_YAKOGL_IMX8MN_GC_CLOCK_400), the gates CCGR87 and
 * CCGR79, the GPUMIX domain, the SRC_GPU_RCR pulse
 * (CONFIG_YAKOGL_IMX8MN_GPU_SRC_RESET), the two ADB400 bridges, the settle.
 *
 * Every sub-step prints "gc_power: step N <name>" on the console before its
 * first register access (soc::imx8mn::gpu_power::step, 1..6) and goes to the
 * driver's gc_init_mark hook (the SNVS breadcrumb of the gc_board library),
 * so a hang shows the step it was in. The crate's own lines (the GPC's
 * warnings, the report) come out as "gc_power: <line>".
 *
 * The block bases are soc::imx8mn::regs::base (driver/rust/src/soc/imx8mn/
 * regs.rs), each with its source there, and CCM_ANALOG's is
 * soc::imx8mn::video_pll::ANATOP_BASE; the CCM's and CCM_ANALOG's are also
 * checked against the SoC's devicetree nodes.
 */
#include <zephyr/kernel.h>
#include <zephyr/devicetree.h>
#include <zephyr/sys/device_mmio.h>
#include <zephyr/sys/printk.h>

#include <stdbool.h>
#include <stdint.h>

#include <yakogl_drivers.h>
#include <yakogl_drv/yd_env.h>

/* soc::imx8mn::regs::base: CCM, SRC, GPC (64 KiB each, Linux's imx8mn.dtsi);
 * soc::imx8mn::video_pll::ANATOP_BASE: CCM_ANALOG (64 KiB). */
#define IMX8MN_ANATOP_PHYS 0x30360000UL
#define IMX8MN_CCM_PHYS  0x30380000UL
#define IMX8MN_SRC_PHYS  0x30390000UL
#define IMX8MN_GPC_PHYS  0x303a0000UL
#define IMX8MN_BLOCK_SIZE 0x10000UL

BUILD_ASSERT(DT_REG_ADDR(DT_NODELABEL(ccm)) == IMX8MN_CCM_PHYS,
	     "the SoC's ccm node is soc::imx8mn::regs::base::CCM");
BUILD_ASSERT(DT_REG_ADDR(DT_NODELABEL(ana_pll)) == IMX8MN_ANATOP_PHYS,
	     "the SoC's ana_pll node is soc::imx8mn::video_pll::ANATOP_BASE");
BUILD_ASSERT(!DT_REG_HAS_NAME(DT_INST(0, vivante_gc), gpc) &&
		     !DT_REG_HAS_NAME(DT_INST(0, vivante_gc), ccm),
	     "with gpc/ccm ranges the driver runs the i.MX 8M Plus sequence, not this one");

/* The driver's weak hook (gpu_vivante_gc_rust.c), overridden by the
 * gc_board library's SNVS breadcrumb when it is linked. */
void gc_init_mark(unsigned int step, int value);

static const char *const step_name[] = {
	[1] = "pll, roots", [2] = "gates", [3] = "gpumix", [4] = "src reset",
	[5] = "handshake", [6] = "settle",
};

static void mark(void *ctx, uint32_t step)
{
	ARG_UNUSED(ctx);
	printk("gc_power: step %u %s\n", (unsigned int)step,
	       step < ARRAY_SIZE(step_name) && step_name[step] != NULL ? step_name[step] : "?");
	gc_init_mark(step, 0);
}

static void log_line(void *ctx, uint32_t level, const uint8_t *buf, size_t len)
{
	ARG_UNUSED(ctx);
	ARG_UNUSED(level);
	printk("gc_power: %.*s\n", (int)len, (const char *)buf);
}

/* ffi/vivante.rs: the clock-gating diagnostics of the GPU hang (issue #36745),
 * for every later yd_gc_hw_init on revision 0x6203: power-on, recovery, power
 * cycle. CONFIG_YAKOGL_IMX8MN_GC_GPIPE_CG_OFF and _MODULE_CG_OFF set them;
 * both default n. */
void yd_gc_rev6203_gating(bool gpipe_cg_off, bool module_cg_off);

/* ffi/vivante.rs: NXP's galcore's register init for revision 0x6203, in every
 * later reset, init and MMU enable; a diagnostic for the same hang.
 * CONFIG_YAKOGL_IMX8MN_GC_INIT_AS_GALCORE sets it; default n. */
void yd_gc_rev6203_init_as_galcore(bool on);

/* ffi/vivante.rs: the core and shader roots of the power-up at 400 MHz, a
 * diagnostic for the same hang; returns the rate they are then set to, Hz.
 * CONFIG_YAKOGL_IMX8MN_GC_CLOCK_400 sets it; default n. */
uint32_t yd_gc_imx8mn_clock_400(bool on);

int gc_board_power_on(mm_reg_t regs);
int gc_board_power_on(mm_reg_t regs)
{
	struct yd_env env;
	mm_reg_t anatop, ccm, gpc, src = 0;
	uint32_t core_hz;
	int rc;

	yd_env_init(&env, NULL);
	env.log = log_line;
	device_map(&anatop, IMX8MN_ANATOP_PHYS, IMX8MN_BLOCK_SIZE, K_MEM_CACHE_NONE);
	device_map(&ccm, IMX8MN_CCM_PHYS, IMX8MN_BLOCK_SIZE, K_MEM_CACHE_NONE);
	device_map(&gpc, IMX8MN_GPC_PHYS, IMX8MN_BLOCK_SIZE, K_MEM_CACHE_NONE);
	if (IS_ENABLED(CONFIG_YAKOGL_IMX8MN_GPU_SRC_RESET)) {
		device_map(&src, IMX8MN_SRC_PHYS, IMX8MN_BLOCK_SIZE, K_MEM_CACHE_NONE);
	}
	printk("gc_power: imx8mn gpu at 0x%lx, ccm 0x%lx, gpc 0x%lx, src %s\n",
	       (unsigned long)regs, (unsigned long)IMX8MN_CCM_PHYS,
	       (unsigned long)IMX8MN_GPC_PHYS, src != 0 ? "pulsed" : "not touched");

	core_hz = yd_gc_imx8mn_clock_400(IS_ENABLED(CONFIG_YAKOGL_IMX8MN_GC_CLOCK_400));
	rc = yd_gc_power_on_imx8mn(anatop, ccm, gpc, src, &env, mark, NULL);
	printk("gc_power: imx8mn power-up rc=%d\n", rc);
	/* a failed power-up may have stopped before the roots (PLL lock) */
	printk("gc_power: clock diagnosis: gc-clock-400 %s, gpu_core and gpu_shader %s %u Hz\n",
	       IS_ENABLED(CONFIG_YAKOGL_IMX8MN_GC_CLOCK_400) ? "on" : "off",
	       rc == 0 ? "roots set to" : "roots wanted at", (unsigned int)core_hz);
	yd_gc_rev6203_gating(IS_ENABLED(CONFIG_YAKOGL_IMX8MN_GC_GPIPE_CG_OFF),
			     IS_ENABLED(CONFIG_YAKOGL_IMX8MN_GC_MODULE_CG_OFF));
	printk("gc_power: rev6203 gating diagnosis: gpipe-cg-off %s, module-cg-off %s\n",
	       IS_ENABLED(CONFIG_YAKOGL_IMX8MN_GC_GPIPE_CG_OFF) ? "on" : "off",
	       IS_ENABLED(CONFIG_YAKOGL_IMX8MN_GC_MODULE_CG_OFF) ? "on" : "off");
	yd_gc_rev6203_init_as_galcore(IS_ENABLED(CONFIG_YAKOGL_IMX8MN_GC_INIT_AS_GALCORE));
	printk("gc_power: rev6203 init diagnosis: init-as-galcore %s\n",
	       IS_ENABLED(CONFIG_YAKOGL_IMX8MN_GC_INIT_AS_GALCORE) ? "on" : "off");
	return rc;
}
