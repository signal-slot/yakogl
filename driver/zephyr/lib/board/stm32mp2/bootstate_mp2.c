/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/*
 * The DK's boot state, read in one boot (CONFIG_YAKOGL_STM32MP2_BOOTSTATE;
 * the mp2_bootstate probe, tools/probes/stm32mp257f_dk/mp2_bootstate). The
 * lane-z level (gl_test case 189's blue read x1.3125 on some boots and
 * x1.875 on others, issue #1281) changes between boots; these readings are
 * what may differ with it:
 *
 *  - the firmware's GPU state before the power-on (gc_power_mp2.c calls
 *    mp2_bootstate_fw): the power domain's state, the performance domain's
 *    attributes, levels, limits and level, every voltage domain and the
 *    clocks named like the GPU or PLL3, all read-only SCMI through OP-TEE
 *    (yd_mp2_gpu_fw_state, soc::stm32mp2::power::fw_state);
 *  - the GPU's documented registers (the `documented` table below) at three points of the
 *    driver's bring-up: after the RCC reset's release (gc_init_mark's
 *    IDENTIFY step, right after gc_board_power_on), after yd_gc_reset
 *    (gc_init_mark's DONE step) and after yd_gc_hw_init (gc_render_mark's
 *    HW step in gc_render_init). Both hooks are weak no-ops in the driver;
 *    no other DK file defines them.
 *
 * The window is read twice in a row at each point: a register the two reads
 * disagree on (a counter, an idle bit) is marked '~' and left out of the
 * point's hash, so that the hash compares what a boot leaves behind, not
 * when it was read. 0x010 (INTR_ACKNOWLEDGE) clears on read and is not in
 * the list; a value 0xdeadde.. (the interconnect's answer for no register) is
 * neither printed nor hashed.
 */
#include <zephyr/kernel.h>
#include <zephyr/sys/printk.h>
#include <zephyr/sys/sys_io.h>
#include <zephyr/sys/util.h>

#include <gc_render.h>

#include "bootstate_mp2.h"

/* The registers read, and only these: no blind sweep of the 0x800 window.
 * Each is named in driver/src/vivante/hw/state_hi.xml.h (Mesa etnaviv's
 * rules-ng-ng state_hi.xml, the vendored copy src/vivante's regs.rs uses):
 * VIVS_HI_* 0x000..0x0e8 (clock control, idle state, AXI, chip identity,
 * specs and minor features, VIVS_HI_PROFILE_TOTAL_CYCLES 0x078 and
 * VIVS_HI_PROFILE_IDLE_CYCLES 0x07c, the cycle counters), VIVS_PM_* 0x100..
 * 0x10c (power controls, module controls and status, pulse eater) and
 * VIVS_MMUv2_AHB_CONTROL 0x3a8. 0x010 (VIVS_HI_INTR_ACKNOWLEDGE) clears on
 * read and is not in the list. */
static const uint16_t documented[] = {
	0x000, 0x004, 0x008, 0x00c, 0x018, 0x01c, 0x020, 0x024, 0x028, 0x02c,
	0x030, 0x034, 0x048, 0x070, 0x074, 0x078, 0x07c, 0x080, 0x084, 0x088,
	0x08c, 0x094, 0x09c, 0x0a0, 0x0a8, 0x0e8, 0x100, 0x104, 0x108, 0x10c,
	0x3a8,
};
#define WINDOW_WORDS ARRAY_SIZE(documented)
#define ABSENT_MASK      0xffffff00u
#define ABSENT           0xdeadde00u
#define PER_LINE         6u

/* gpu_vivante_gc_rust.c's steps of gc_init_mark */
#define GC_INIT_MARK_IDENTIFY 8u
#define GC_INIT_MARK_DONE     10u

static const char *const point_name[MP2_BOOTSTATE_POINTS] = {
	"rcc-release",
	"reset",
	"hw-init",
};

static struct mp2_bootstate s_bs;
static mm_reg_t s_regs;
static uint32_t s_first[WINDOW_WORDS];

const struct mp2_bootstate *mp2_bootstate_get(void)
{
	return &s_bs;
}

static void log_line(void *ctx, const char *line, size_t len)
{
	ARG_UNUSED(ctx);
	printk("bootstate: %.*s\n", (int)len, line);
}

void mp2_bootstate_fw(const struct yd_mp2_gpu *g)
{
	struct yd_mp2_gpu fw_g = *g;

	fw_g.log = log_line;
	fw_g.log_ctx = NULL;
	printk("bootstate: firmware state before the power-on\n");
	s_bs.fw_rc = yd_mp2_gpu_fw_state(&fw_g, &s_bs.fw);
	s_bs.fw_read = true;
	printk("bootstate: fw rc %d have 0x%x err kind %u step %u a 0x%x b 0x%x\n", (int)s_bs.fw_rc,
	       (unsigned int)s_bs.fw.have, (unsigned int)s_bs.fw.err.kind,
	       (unsigned int)s_bs.fw.err.step, (unsigned int)s_bs.fw.err.a,
	       (unsigned int)s_bs.fw.err.b);
}

void mp2_bootstate_powered(mm_reg_t regs, const struct yd_mp2_gpu_up *up)
{
	s_regs = regs;
	s_bs.powered = true;
	s_bs.level_found = up->level_before;
	s_bs.level_set = up->level;
	printk("bootstate: power-on level found %u set %u (asked %u, 0 = the level found)\n",
	       (unsigned int)up->level_before, (unsigned int)up->level,
	       (unsigned int)CONFIG_YAKOGL_STM32MP2_GPU_LEVEL_KHZ);
}

static uint32_t fnv1a(uint32_t h, uint32_t word)
{
	for (unsigned int i = 0; i < 4u; i++) {
		h ^= (word >> (8u * i)) & 0xffu;
		h *= 16777619u;
	}
	return h;
}

void mp2_bootstate_regs(unsigned int point)
{
	struct mp2_bootstate_point *p;
	char line[PER_LINE * 15u + 1u];
	size_t n = 0;
	unsigned int on_line = 0;
	uint32_t h = 2166136261u;

	if (point >= MP2_BOOTSTATE_POINTS) {
		return;
	}
	p = &s_bs.point[point];
	if (s_regs == 0) {
		printk("bootstate: regs %s: no register block (the power-on did not report)\n",
		       point_name[point]);
		return;
	}
	for (uint32_t i = 0; i < WINDOW_WORDS; i++) {
		s_first[i] = sys_read32(s_regs + documented[i]);
	}
	*p = (struct mp2_bootstate_point){ .read = true };
	for (uint32_t i = 0; i < WINDOW_WORDS; i++) {
		uint32_t off = documented[i], v;
		bool changing;
		int w;

		v = sys_read32(s_regs + off);
		if ((v & ABSENT_MASK) == ABSENT && (s_first[i] & ABSENT_MASK) == ABSENT) {
			continue;
		}
		changing = v != s_first[i];
		p->shown++;
		if (changing) {
			p->changing++;
		} else {
			h = fnv1a(fnv1a(h, off), v);
		}
		w = snprintk(&line[n], sizeof(line) - n, " %03x=%08x%s", (unsigned int)off,
			     (unsigned int)v, changing ? "~" : "");
		n += w > 0 ? (size_t)w : 0u;
		if (++on_line == PER_LINE) {
			printk("bootstate: regs %s%s\n", point_name[point], line);
			n = 0;
			on_line = 0;
		}
	}
	if (on_line != 0u) {
		printk("bootstate: regs %s%s\n", point_name[point], line);
	}
	p->hash = h;
	printk("bootstate: regs %s hash 0x%08x shown %u changing %u\n", point_name[point],
	       (unsigned int)h, (unsigned int)p->shown, (unsigned int)p->changing);
}

/* The driver's weak hooks (gpu_vivante_gc_rust.c, gc_render.c). */
void gc_init_mark(unsigned int step, int value);
void gc_init_mark(unsigned int step, int value)
{
	if (step == GC_INIT_MARK_IDENTIFY) {
		mp2_bootstate_regs(MP2_BOOTSTATE_RCC_RELEASE);
	} else if (step == GC_INIT_MARK_DONE && value == 0) {
		mp2_bootstate_regs(MP2_BOOTSTATE_RESET);
	}
}

void gc_render_mark(unsigned int step);
void gc_render_mark(unsigned int step)
{
	if (step == GC_RENDER_STEP_HW) {
		mp2_bootstate_regs(MP2_BOOTSTATE_HW_INIT);
	}
}
