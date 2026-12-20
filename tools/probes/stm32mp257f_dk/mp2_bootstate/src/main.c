/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/*
 * mp2_bootstate: what sets the STM32MP257F-DK's lane-z level, read in one
 * boot (issues #7 and #1281). On the DK, gl_test case 189's check 2
 * (M * vec3(0.5), want 0xff303050) reads blue 0x3f (x1.3125) on some boots
 * and 0x5a (x1.875) on others, check 3 (want 0xff402040) 0x54 or 0x78, and
 * dEQP's texture.* follow from the same fault (u_colorScale.z = 1.0 read
 * 1.3125 or 1.875). The candidates: the operating point and VDDGPU the
 * firmware leaves (H1), a real GPU clock other than the SCMI level (H2), GPU
 * state a warm reset does not clear (H3), leftover shader-core SRAM (H4).
 *
 * Before main() the board layer (CONFIG_YAKOGL_STM32MP2_BOOTSTATE,
 * driver/zephyr/lib/board/stm32mp2/bootstate_mp2.c) has printed:
 *   (1) the firmware's GPU state before the power-on ("bootstate: fw ...");
 *   (2) the GPU's register window after the RCC reset's release and after
 *       yd_gc_reset ("bootstate: regs rcc-release|reset ...").
 * This file then:
 *   (2) brings the render service up (gc_render_init), whose yd_gc_hw_init
 *       makes the third reading ("bootstate: regs hw-init ...");
 *   (3) measures the GPU clock: CONFIG_MP2_BOOTSTATE_CLOCK_WAITS front-end
 *       WAITs of 0xffff cycles and a fence, against one NOP and a fence,
 *       each timed with CNTPCT, the shorter of three runs ("bootstate:
 *       gpu-clock <MHz> ...");
 *   (4) reads the level with its own GL code: case 189's checks 2 and 3
 *       (gl_test.c's shaders, u_x = 0.25, u_q = 0.125, u_a = 0.25,
 *       u_b = 0.25) over the whole 64x64 frame, a blue histogram per row
 *       (exact / x1.3125 / x1.875 / other) and by 2-pixel column pairs, even
 *       and odd; then the texel pair, a 2x2 RGBA8 texture of 128s drawn as
 *       texture2D(s, uv) * u_colorScale + u_colorBias (scale 1, bias 0) and
 *       as texture2D alone: blue 128 / 168 / 240 is itself the level;
 *   (5) prints "bootstate: verdict level=<none|low|high|other> found=<kHz>
 *       set=<kHz> clk=<MHz> vgpu=<mV|n/a> pd_before=<on|off|n/a>
 *       regs=<hw-init hash>", then "mp2_bootstate: PASS: ..." when every
 *       reading was taken (FAIL: <step> <err> otherwise), and ends through
 *       mp2_reset_to_linux, whose "mp2: ...: PSCI SYSTEM_RESET at <n> ms"
 *       is tools/board-stm32mp2.sh's end line.
 * Beside those, by name rather than as a raw window:
 *   - the RCC's GPU clock (CONFIG_MP2_BOOTSTATE_RCC): RCC_GPUCFGR (the gate
 *     and the reset), RCC_MUXSELCFGR and PLL3's seven configuration words,
 *     with PLL3's output worked out for the 40 MHz HSE and the 64 MHz HSI
 *     ("bootstate: rcc ...");
 *   - the GC's identity and feature words and its clock and power control
 *     registers ("bootstate: id ...", "bootstate: ctl ...");
 *   - the GPU clock a second way: the GC's own cycle counter
 *     (HI_PROFILE_TOTAL_CYCLES) over one WAIT run, against CNTPCT
 *     ("bootstate: gpu-counter ...").
 * verdicts.py (beside this directory's README) reads all of it back from a
 * console log into one line.
 */
#include <zephyr/kernel.h>
#include <zephyr/device.h>
#include <zephyr/devicetree.h>
#include <zephyr/kernel/internal/mm.h>
#include <zephyr/sys/device_mmio.h>
#include <zephyr/sys/printk.h>
#include <zephyr/sys/sys_io.h>
#include <zephyr/sys/util.h>
#include <errno.h>
#include <stdbool.h>
#include <stdint.h>
#include <string.h>

#include <gc.h>
#include <gc_render.h>

#include "gl_internal.h" /* GL, gl_context_create, gl_default_surface, the backend */

#include "bootstate_mp2.h"
#include "stm32mp2.h"

#define NAME "mp2_bootstate"
#define TW   64u
#define TH   64u

/* gpu::vivante's front-end opcodes (regs.rs) */
#define FE_NOP  0x18000000u
#define FE_WAIT 0x38000000u
#define WAIT_CYCLES 0xffffu

static const char vs_src[] = "#version 100\n"
			     "attribute vec4 a_pos;\n"
			     "void main() { gl_Position = a_pos; }\n";

/* gl_test.c case 189 (mulone): gl_test_mulone_half_fs_src, check 2 */
static const char half_fs_src[] =
	"#version 100\n"
	"precision highp float;\n"
	"uniform float u_x, u_q, u_a, u_b;\n"
	"void main() { gl_FragColor = vec4(mat3(vec3(u_q, u_a, 0.0), vec3(u_a, u_a, u_q), "
	"vec3(u_b, -u_q, u_x)) * vec3(0.5), 1.0); }\n";

/* gl_test_mulone_mods_fs_src, check 3 */
static const char mods_fs_src[] = "#version 100\n"
				  "precision highp float;\n"
				  "uniform float u_x, u_q, u_a, u_b;\n"
				  "void main() {\n"
				  "  gl_FragColor = vec4(abs(u_x - 2.0 * u_a) * 1.0, 1.0 * -(u_q - u_a),\n"
				  "                      (u_b * 1.0) * u_q * 8.0, 1.0);\n"
				  "}\n";

/* The texel pair: dEQP's TextureRenderer form, and the bare sample. */
static const char tex_vs_src[] = "#version 100\n"
				 "attribute vec4 a_pos;\n"
				 "varying vec2 v_uv;\n"
				 "void main() { gl_Position = a_pos; v_uv = a_pos.xy * 0.5 + 0.5; }\n";

static const char tex_scaled_fs_src[] =
	"#version 100\n"
	"precision mediump float;\n"
	"uniform sampler2D s;\n"
	"uniform vec4 u_colorScale;\n"
	"uniform vec4 u_colorBias;\n"
	"varying vec2 v_uv;\n"
	"void main() { gl_FragColor = texture2D(s, v_uv) * u_colorScale + u_colorBias; }\n";

static const char tex_bare_fs_src[] = "#version 100\n"
				      "precision mediump float;\n"
				      "uniform sampler2D s;\n"
				      "varying vec2 v_uv;\n"
				      "void main() { gl_FragColor = texture2D(s, v_uv); }\n";

/* The level's classes of one blue value. */
enum cls { CLS_EXACT, CLS_LOW, CLS_HIGH, CLS_OTHER, CLS_N };

/* What the frames showed, over every draw: a class seen at all. */
static bool s_seen[CLS_N];

static uint32_t s_px[TW * TH];

static uint64_t cntpct(void)
{
	uint64_t v;

	__asm__ volatile("isb; mrs %0, cntpct_el0" : "=r"(v));
	return v;
}

static uint64_t cntfrq(void)
{
	uint64_t v;

	__asm__ volatile("mrs %0, cntfrq_el0" : "=r"(v));
	return v;
}

/* ---- (1) the RCC's GPU clock, (3) identity, (4) control registers ----------- */

/* The GPU's register window: the board layer's &gpu (stm32mp255.dtsi's
 * vivante,gc node, 0x800 bytes; tools/probes/stm32mp257f_dk/mp2_gpu). */
#define GPU_NODE DT_NODELABEL(gpu)
#define GPU_PHYS DT_REG_ADDR(GPU_NODE)
#define GPU_SIZE DT_REG_SIZE(GPU_NODE)

/* Offsets of driver/src/vivante/hw/state_hi.xml.h (Mesa etnaviv's
 * rules-ng-ng state_hi.xml). 0x010 (INTR_ACKNOWLEDGE) clears on read and is
 * never read here. */
#define HI_CLOCK_CONTROL      0x000u /* bits 2..8 FSCALE_VAL, 9 FSCALE_CMD_LOAD */
#define HI_IDLE_STATE         0x004u
#define HI_AXI_CONFIG         0x008u
#define HI_AXI_STATUS         0x00cu
#define HI_CHIP_IDENTITY      0x018u
#define HI_CHIP_FEATURE       0x01cu
#define HI_CHIP_MODEL         0x020u
#define HI_CHIP_REV           0x024u
#define HI_CHIP_DATE          0x028u
#define HI_CHIP_TIME          0x02cu
#define HI_CHIP_CUSTOMER_ID   0x030u
#define HI_CHIP_MINOR_FEAT_0  0x034u
#define HI_CHIP_SPECS         0x048u
#define HI_AXI_CONTROL        0x070u
#define HI_CHIP_MINOR_FEAT_1  0x074u
#define HI_PROFILE_TOTAL_CYC  0x078u
#define HI_PROFILE_IDLE_CYC   0x07cu
#define HI_CHIP_SPECS_2       0x080u
#define HI_CHIP_MINOR_FEAT_2  0x084u
#define HI_CHIP_MINOR_FEAT_3  0x088u
#define HI_CHIP_SPECS_3       0x08cu
#define HI_CHIP_MINOR_FEAT_4  0x094u
#define HI_CHIP_SPECS_4       0x09cu
#define HI_CHIP_MINOR_FEAT_5  0x0a0u
#define HI_CHIP_PRODUCT_ID    0x0a8u
#define HI_CHIP_ECO_ID        0x0e8u
#define PM_POWER_CONTROLS     0x100u
#define PM_MODULE_CONTROLS    0x104u
#define PM_MODULE_STATUS      0x108u
#define PM_PULSE_EATER        0x10cu /* bits 8..15 DVFS_PERIOD, 18 INTERNAL_DFS */

/* RM0457 "RCC", base 0x44200000 (the pre-study note, section 4). Offsets of
 * ST's stm32mp25_rcc.h as tools/probes/stm32mp257f_dk/mp2_display_state
 * names them: RCC_GPUCFGR 0x83C (driver/rust/src/soc/stm32mp2/rcc.rs; bit 0
 * the reset, bit 1 the clock gate, bit 2 the gate in sleep), RCC_MUXSELCFGR
 * 0x1000 (the PLLs' reference muxes, 2 bits each), PLL4CFGR1 0x1360 and
 * PLL8CFGR1 0x1400 (one PLL per 0x28: PLL3CFGR1 is 0x1338, the stride
 * from PLL4CFGR1 one PLL down; both anchors are ST stm32mp25_rcc.h's as
 * mp2_display_state cites them. No copy of that header, of the DT bindings
 * or of hal_stm32's STM32MP25 files is in this tree or in the Zephyr
 * workspace, so 0x1338 is derived, not read from a header: the printed
 * "rcc pll3cfgr" words are the check, PLL3 on at the GPU's clock means the
 * offset is right). CFGR1..5 at +0,
 * 4, 8, 0xC, 0x10, CFGR6 and 7 at 0x18 and 0x1C. The GPU kernel clock
 * ck_ker_gpu is a gate on RCC_GPUCFGR whose parent is ck_pll3, with no
 * flexgen channel between (OP-TEE 4.0.0-stm32mp-r3.1
 * core/drivers/clk/clk-stm32mp25.c:652 and :4165; the pre-study note,
 * Q3). The field layout is ST TF-A's stm32mp25_rcc.h (RCC_PLLxCFGR1 PLLEN
 * bit 8, PLLRDY bit 24; CFGR2 FREFDIV 5:0, FBDIV 27:16; CFGR3 FRACIN 23:0;
 * CFGR4 DSMEN bit 8, FOUTPOSTDIVEN bit 9, BYPASS bit 10; CFGR6 POSTDIV1
 * 2:0; CFGR7 POSTDIV2 2:0). Which MUXSEL field is PLL3's is not decoded:
 * the rate is printed for both references the DK has, and the measured
 * clocks below say which one holds. */
#define RCC_PHYS        0x44200000UL
#define RCC_SPAN        0x2000u
#define RCC_GPUCFGR     0x83Cu
#define RCC_MUXSELCFGR  0x1000u
#define RCC_PLL3CFGR1   0x1338u
#define HSE_KHZ         40000u /* the DK's 40 MHz crystal */
#define HSI_KHZ         64000u

static mm_reg_t s_gpu;

static mm_reg_t gpu_regs(void)
{
	if (s_gpu == 0) {
		device_map(&s_gpu, GPU_PHYS, GPU_SIZE, K_MEM_CACHE_NONE);
	}
	return s_gpu;
}

static uint32_t gpu_rd(uint32_t off)
{
	return sys_read32(gpu_regs() + off);
}

/* PLL3's output for a reference of ref_khz, in kHz; 0 when the PLL is off
 * or a divider reads 0. */
static uint32_t pll_khz(const uint32_t c[7], uint32_t ref_khz)
{
	uint32_t frefdiv = c[1] & 0x3fu, fbdiv = (c[1] >> 16) & 0xfffu;
	uint32_t frac = c[2] & 0xffffffu, p1 = c[5] & 7u, p2 = c[6] & 7u;
	uint64_t vco_hz_x;

	if (!(c[0] & BIT(8)) || frefdiv == 0u) {
		return 0;
	}
	if (c[3] & BIT(10)) { /* bypass: the reference itself */
		return ref_khz / frefdiv;
	}
	/* ref / frefdiv * (fbdiv + frac / 2^24), in kHz * 2^24 */
	vco_hz_x = (uint64_t)ref_khz * (((uint64_t)fbdiv << 24) +
					((c[3] & BIT(8)) ? frac : 0u)) / frefdiv;
	if (c[3] & BIT(9)) {
		if (p1 == 0u || p2 == 0u) {
			return 0;
		}
		vco_hz_x /= (uint64_t)p1 * p2;
	}
	return (uint32_t)(vco_hz_x >> 24);
}

static void read_rcc(void)
{
	mm_reg_t rcc;
	uint32_t gpucfgr, mux, c[7];
	static const uint16_t cfgr_off[7] = { 0x0, 0x4, 0x8, 0xc, 0x10, 0x18, 0x1c };

	device_map(&rcc, RCC_PHYS, RCC_SPAN, K_MEM_CACHE_NONE);
	gpucfgr = sys_read32(rcc + RCC_GPUCFGR);
	mux = sys_read32(rcc + RCC_MUXSELCFGR);
	for (int i = 0; i < 7; i++) {
		c[i] = sys_read32(rcc + RCC_PLL3CFGR1 + cfgr_off[i]);
	}
	printk("bootstate: rcc gpucfgr 0x%08x (reset %s, gate %s, sleep gate %s)\n", gpucfgr,
	       (gpucfgr & BIT(0)) ? "held" : "released", (gpucfgr & BIT(1)) ? "on" : "off",
	       (gpucfgr & BIT(2)) ? "on" : "off");
	printk("bootstate: rcc muxselcfgr 0x%08x\n", mux);
	printk("bootstate: rcc pll3cfgr 0x%08x 0x%08x 0x%08x 0x%08x 0x%08x 0x%08x 0x%08x\n", c[0],
	       c[1], c[2], c[3], c[4], c[5], c[6]);
	printk("bootstate: rcc pll3 en %u rdy %u frefdiv %u fbdiv %u frac 0x%06x dsm %u postdiv %u %u "
	       "(%s) bypass %u\n",
	       (unsigned int)((c[0] >> 8) & 1u), (unsigned int)((c[0] >> 24) & 1u),
	       (unsigned int)(c[1] & 0x3fu), (unsigned int)((c[1] >> 16) & 0xfffu),
	       (unsigned int)(c[2] & 0xffffffu), (unsigned int)((c[3] >> 8) & 1u),
	       (unsigned int)(c[5] & 7u), (unsigned int)(c[6] & 7u),
	       (c[3] & BIT(9)) ? "on" : "off", (unsigned int)((c[3] >> 10) & 1u));
	printk("bootstate: rcc pll3-khz hse %u hsi %u\n", pll_khz(c, HSE_KHZ), pll_khz(c, HSI_KHZ));
}

static void read_identity(void)
{
	static const struct {
		const char *name;
		uint16_t off;
	} feat[] = {
		{ "feature", HI_CHIP_FEATURE },	      { "minor0", HI_CHIP_MINOR_FEAT_0 },
		{ "minor1", HI_CHIP_MINOR_FEAT_1 },   { "minor2", HI_CHIP_MINOR_FEAT_2 },
		{ "minor3", HI_CHIP_MINOR_FEAT_3 },   { "minor4", HI_CHIP_MINOR_FEAT_4 },
		{ "minor5", HI_CHIP_MINOR_FEAT_5 },   { "specs", HI_CHIP_SPECS },
		{ "specs2", HI_CHIP_SPECS_2 },	      { "specs3", HI_CHIP_SPECS_3 },
		{ "specs4", HI_CHIP_SPECS_4 },
	};

	printk("bootstate: id model 0x%04x rev 0x%04x customer 0x%x product 0x%x eco 0x%x "
	       "identity 0x%08x date 0x%08x time 0x%08x\n",
	       gpu_rd(HI_CHIP_MODEL), gpu_rd(HI_CHIP_REV), gpu_rd(HI_CHIP_CUSTOMER_ID),
	       gpu_rd(HI_CHIP_PRODUCT_ID), gpu_rd(HI_CHIP_ECO_ID), gpu_rd(HI_CHIP_IDENTITY),
	       gpu_rd(HI_CHIP_DATE), gpu_rd(HI_CHIP_TIME));
	for (size_t i = 0; i < ARRAY_SIZE(feat); i++) {
		printk("bootstate: id %s 0x%08x\n", feat[i].name, gpu_rd(feat[i].off));
	}
}

/* The clock and power controls the driver's yd_gc_hw_init left: the
 * frequency scaler (FSCALE), module clock gating and the pulse eater, which
 * all set how many of the core clock's edges the shader sees. */
static void read_controls(void)
{
	static const struct {
		const char *name;
		uint16_t off;
	} ctl[] = {
		{ "clock_control", HI_CLOCK_CONTROL },
		{ "idle_state", HI_IDLE_STATE },
		{ "axi_config", HI_AXI_CONFIG },
		{ "axi_status", HI_AXI_STATUS },
		{ "axi_control", HI_AXI_CONTROL },
		{ "power_controls", PM_POWER_CONTROLS },
		{ "module_controls", PM_MODULE_CONTROLS },
		{ "module_status", PM_MODULE_STATUS },
		{ "pulse_eater", PM_PULSE_EATER },
	};
	uint32_t cc = gpu_rd(HI_CLOCK_CONTROL), pe = gpu_rd(PM_PULSE_EATER);

	for (size_t i = 0; i < ARRAY_SIZE(ctl); i++) {
		printk("bootstate: ctl %s 0x%08x\n", ctl[i].name, gpu_rd(ctl[i].off));
	}
	printk("bootstate: ctl fscale %u/64 dvfs-period %u internal-dfs %u\n",
	       (unsigned int)((cc >> 2) & 0x7fu), (unsigned int)((pe >> 8) & 0xffu),
	       (unsigned int)((pe >> 18) & 1u));
}

/* ---- (3) the GPU clock ---------------------------------------------------- */

/* One submit of `waits` WAITs (one NOP when 0) and its fence; the CNTPCT
 * ticks from the submit to the fence's return. */
static int clock_run(const struct gc_bo *bo, uint32_t waits, uint64_t *ticks)
{
	uint32_t *w = bo->cpu;
	uint32_t n = 0, fence = 0;
	uint64_t t0;
	int rc;

	if (waits == 0u) {
		w[n++] = FE_NOP;
		w[n++] = 0;
	}
	for (uint32_t i = 0; i < waits; i++) {
		w[n++] = FE_WAIT | WAIT_CYCLES;
		w[n++] = 0;
	}
	struct gc_submit s = {
		.cmd_gpu = bo->gpu,
		.cmd_bytes = n * 4u,
		.flags = GC_SUBMIT_FLUSH_ALL,
	};
	t0 = cntpct();
	rc = gc_render_submit(&s, &fence);
	if (rc == 0) {
		rc = gc_render_wait(fence, CONFIG_MP2_BOOTSTATE_WAIT_MS);
	}
	*ticks = cntpct() - t0;
	return rc;
}

/* The clock in kHz, or a negative errno. */
static int measure_clock(uint32_t *khz)
{
	const uint32_t waits = CONFIG_MP2_BOOTSTATE_CLOCK_WAITS;
	const uint64_t frq = cntfrq();
	uint64_t empty = UINT64_MAX, full = UINT64_MAX, t;
	struct gc_bo bo;
	int rc;

	rc = gc_render_alloc((size_t)(waits + 1u) * 8u + GC_CMDBUF_TAIL, GC_ALIGN_CMDBUF, &bo);
	if (rc) {
		return rc;
	}
	for (int i = 0; i < 3 && rc == 0; i++) {
		rc = clock_run(&bo, 0, &t);
		empty = MIN(empty, t);
		if (rc == 0) {
			rc = clock_run(&bo, waits, &t);
			full = MIN(full, t);
		}
	}
	gc_render_free(&bo);
	if (rc) {
		return rc;
	}
	if (full <= empty || frq == 0u) {
		printk("bootstate: gpu-clock n/a (waits %u: %llu ticks, empty %llu, cntfrq %llu)\n",
		       waits, (unsigned long long)full, (unsigned long long)empty,
		       (unsigned long long)frq);
		return -ERANGE;
	}
	/* cycles * frq / ticks: at most 4000 * 65535 * 2^32-ish, no overflow */
	*khz = (uint32_t)((uint64_t)waits * WAIT_CYCLES * frq / (full - empty) / 1000u);
	printk("bootstate: gpu-clock %u (MHz; %u.%03u MHz from %u WAITs x %u cycles in %llu ticks, "
	       "empty %llu ticks, cntfrq %llu Hz)\n",
	       *khz / 1000u, *khz / 1000u, *khz % 1000u, waits, WAIT_CYCLES,
	       (unsigned long long)(full - empty), (unsigned long long)empty,
	       (unsigned long long)frq);
	return 0;
}

/* The clock from the GC's own cycle counter: HI_PROFILE_TOTAL_CYCLES (and
 * HI_PROFILE_IDLE_CYCLES) read before and after one run of `waits` WAITs,
 * against CNTPCT over the same span. Mesa etnaviv / Linux etnaviv_perfmon.c
 * read the same register as the core's cycle count; it is 32 bits, so the
 * run (about 82 ms at 800 MHz) does not wrap. A counter that does not move
 * (debug registers off, HI_CLOCK_CONTROL bit 11) is "n/a", not a clock. */
static int counter_clock(uint32_t *khz)
{
	const uint32_t waits = CONFIG_MP2_BOOTSTATE_CLOCK_WAITS;
	uint32_t tot0, idle0, tot1, idle1, fence = 0;
	uint64_t t0, t1;
	struct gc_bo bo;
	uint32_t *w, n = 0;
	int rc;

	rc = gc_render_alloc((size_t)waits * 8u + GC_CMDBUF_TAIL, GC_ALIGN_CMDBUF, &bo);
	if (rc) {
		return rc;
	}
	w = bo.cpu;
	for (uint32_t i = 0; i < waits; i++) {
		w[n++] = FE_WAIT | WAIT_CYCLES;
		w[n++] = 0;
	}
	struct gc_submit s = {
		.cmd_gpu = bo.gpu,
		.cmd_bytes = n * 4u,
		.flags = GC_SUBMIT_FLUSH_ALL,
	};
	t0 = cntpct();
	tot0 = gpu_rd(HI_PROFILE_TOTAL_CYC);
	idle0 = gpu_rd(HI_PROFILE_IDLE_CYC);
	rc = gc_render_submit(&s, &fence);
	if (rc == 0) {
		rc = gc_render_wait(fence, CONFIG_MP2_BOOTSTATE_WAIT_MS);
	}
	tot1 = gpu_rd(HI_PROFILE_TOTAL_CYC);
	idle1 = gpu_rd(HI_PROFILE_IDLE_CYC);
	t1 = cntpct();
	gc_render_free(&bo);
	if (rc) {
		return rc;
	}
	if (tot1 == tot0 || t1 <= t0 || cntfrq() == 0u) {
		printk("bootstate: gpu-counter n/a (total 0x%08x..0x%08x idle 0x%08x..0x%08x, %llu ticks)\n",
		       tot0, tot1, idle0, idle1, (unsigned long long)(t1 - t0));
		return -ERANGE;
	}
	*khz = (uint32_t)((uint64_t)(tot1 - tot0) * cntfrq() / (t1 - t0) / 1000u);
	printk("bootstate: gpu-counter %u (MHz; %u.%03u MHz: total %u cycles, idle %u, in %llu ticks)\n",
	       *khz / 1000u, *khz / 1000u, *khz % 1000u, tot1 - tot0, idle1 - idle0,
	       (unsigned long long)(t1 - t0));
	return 0;
}

/* ---- (4) the level ---------------------------------------------------------- */

static GLuint compile(GLenum type, const char *src)
{
	GLuint s = glCreateShader(type);
	GLint ok = 0;
	char log[160];

	glShaderSource(s, 1, &src, NULL);
	glCompileShader(s);
	glGetShaderiv(s, GL_COMPILE_STATUS, &ok);
	if (!ok) {
		log[0] = 0;
		glGetShaderInfoLog(s, sizeof(log), NULL, log);
		printk("bootstate: shader compile failed: %s\n", log);
		return 0;
	}
	return s;
}

static GLuint program(const char *vs, const char *fs)
{
	GLuint v = compile(GL_VERTEX_SHADER, vs), f = compile(GL_FRAGMENT_SHADER, fs), p;
	GLint ok = 0;

	if (!v || !f) {
		return 0;
	}
	p = glCreateProgram();
	glAttachShader(p, v);
	glAttachShader(p, f);
	glLinkProgram(p);
	glGetProgramiv(p, GL_LINK_STATUS, &ok);
	if (!ok) {
		printk("bootstate: program link failed\n");
		return 0;
	}
	return p;
}

/* The whole frame drawn with `p`: case 189's uniforms set where the program
 * has them; then read back top-down into s_px. */
static bool draw_full(GLuint p)
{
	static const float quad[12] = { -1, -1, 1, -1, -1, 1, -1, 1, 1, -1, 1, 1 };
	static const char *const names[4] = { "u_x", "u_q", "u_a", "u_b" };
	static const float vals[4] = { 0.25f, 0.125f, 0.25f, 0.25f };
	static uint32_t rows[TW * TH];
	GLint pos = glGetAttribLocation(p, "a_pos");

	if (pos < 0) {
		return false;
	}
	glViewport(0, 0, TW, TH);
	glDisable(GL_BLEND);
	glDisable(GL_DEPTH_TEST);
	glClearColor(0.0f, 0.0f, 0.0f, 1.0f);
	glClear(GL_COLOR_BUFFER_BIT);
	glUseProgram(p);
	for (int i = 0; i < 4; i++) {
		glUniform1f(glGetUniformLocation(p, names[i]), vals[i]);
	}
	glVertexAttribPointer((GLuint)pos, 2, GL_FLOAT, GL_FALSE, 0, quad);
	glEnableVertexAttribArray((GLuint)pos);
	glDrawArrays(GL_TRIANGLES, 0, 6);
	glDisableVertexAttribArray((GLuint)pos);
	glReadPixels(0, 0, TW, TH, GL_RGBA, GL_UNSIGNED_BYTE, rows);
	for (uint32_t y = 0; y < TH; y++) {
		memcpy(&s_px[y * TW], &rows[(TH - 1u - y) * TW], TW * 4u);
	}
	return glGetError() == GL_NO_ERROR;
}

/* The want, x1.3125 and x1.875 of a blue value, and the tolerance. */
struct level_ref {
	const char *name;
	uint32_t want; /* the whole pixel, R in the low byte */
	uint8_t b[3];  /* exact, low, high */
	uint8_t tol;
};

static enum cls classify(const struct level_ref *r, uint32_t px)
{
	int b = (int)((px >> 16) & 0xffu);

	for (int c = 0; c < 3; c++) {
		int d = b - (int)r->b[c];

		if (d >= -(int)r->tol && d <= (int)r->tol) {
			return (enum cls)c;
		}
	}
	return CLS_OTHER;
}

/* The alpha byte of the scaled texel frame's centre pixel against the want's:
 * "none" within the blue classes' tolerance, "excess" above it, "short" below.
 * The alpha excess changes between boots like the blue level (docs/notes/
 * stm32mp257f-dk-lane-z.md section 6.2); it is read beside it, not folded in. */
static const char *alpha_word(const struct level_ref *r, uint32_t px)
{
	int d = (int)(px >> 24) - (int)(r->want >> 24);

	if (d >= -(int)r->tol && d <= (int)r->tol) {
		return "none";
	}
	return d > 0 ? "excess" : "short";
}

/* The frame in s_px against `r`: per row and by 2-pixel column pairs. */
static void histogram(const struct level_ref *r, bool rows)
{
	uint32_t total[CLS_N] = { 0 }, cols[2][CLS_N] = { { 0 } };

	for (uint32_t y = 0; y < TH; y++) {
		uint32_t row[CLS_N] = { 0 };

		for (uint32_t x = 0; x < TW; x++) {
			enum cls c = classify(r, s_px[y * TW + x]);

			row[c]++;
			total[c]++;
			cols[(x / 2u) & 1u][c]++;
		}
		if (rows) {
			printk("bootstate: %s row %02u %02x:%u %02x:%u %02x:%u other:%u\n", r->name, y,
			       r->b[0], row[0], r->b[1], row[1], r->b[2], row[2], row[3]);
		}
	}
	for (int k = 0; k < 2; k++) {
		printk("bootstate: %s cols %s %02x:%u %02x:%u %02x:%u other:%u\n", r->name,
		       k ? "odd" : "even", r->b[0], cols[k][0], r->b[1], cols[k][1], r->b[2],
		       cols[k][2], cols[k][3]);
	}
	printk("bootstate: %s pixel (%u,%u) 0x%08x want 0x%08x; frame exact %u low %u high %u "
	       "other %u\n",
	       r->name, TW / 2u, TH / 2u, s_px[(TH / 2u) * TW + TW / 2u], r->want, total[0],
	       total[1], total[2], total[3]);
	for (int c = 0; c < CLS_N; c++) {
		if (total[c] != 0u) {
			s_seen[c] = true;
		}
	}
}

static int read_level(const char **step)
{
	static const struct level_ref half = { "half", 0xff303050u, { 0x30, 0x3f, 0x5a }, 1 };
	static const struct level_ref mods = { "mods", 0xff402040u, { 0x40, 0x54, 0x78 }, 1 };
	static const struct level_ref scaled = { "texel-scaled", 0x80808080u, { 128, 168, 240 }, 2 };
	static const struct level_ref bare = { "texel-bare", 0x80808080u, { 128, 168, 240 }, 2 };
	static const uint8_t texels[2 * 2 * 4] = { 128, 128, 128, 128, 128, 128, 128, 128,
						   128, 128, 128, 128, 128, 128, 128, 128 };
	struct gl_context *ctx;
	GLuint p_half, p_mods, p_scaled, p_bare, tex;
	uint32_t px_scaled, px_bare;
	int rc;

	*step = "osal-init";
	rc = g_osal->init(NULL);
	if (rc) {
		return rc;
	}
	*step = "backend-init";
	rc = yakogl_backend_init();
	if (rc) {
		return rc;
	}
	*step = "context";
	ctx = gl_context_create(TW, TH);
	if (!ctx || !gl_default_surface()) {
		return -ENOMEM;
	}
	*step = "compile";
	p_half = program(vs_src, half_fs_src);
	p_mods = program(vs_src, mods_fs_src);
	p_scaled = program(tex_vs_src, tex_scaled_fs_src);
	p_bare = program(tex_vs_src, tex_bare_fs_src);
	if (!p_half || !p_mods || !p_scaled || !p_bare) {
		return -EINVAL;
	}

	*step = "draw-half";
	if (!draw_full(p_half)) {
		return -EIO;
	}
	histogram(&half, true);
	*step = "draw-mods";
	if (!draw_full(p_mods)) {
		return -EIO;
	}
	histogram(&mods, true);

	*step = "texture";
	glGenTextures(1, &tex);
	glActiveTexture(GL_TEXTURE0);
	glBindTexture(GL_TEXTURE_2D, tex);
	glPixelStorei(GL_UNPACK_ALIGNMENT, 1);
	glTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA, 2, 2, 0, GL_RGBA, GL_UNSIGNED_BYTE, texels);
	glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_NEAREST);
	glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_NEAREST);
	glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_S, GL_CLAMP_TO_EDGE);
	glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_T, GL_CLAMP_TO_EDGE);
	if (glGetError() != GL_NO_ERROR) {
		return -EIO;
	}
	glUseProgram(p_scaled);
	glUniform1i(glGetUniformLocation(p_scaled, "s"), 0);
	glUniform4f(glGetUniformLocation(p_scaled, "u_colorScale"), 1.0f, 1.0f, 1.0f, 1.0f);
	glUniform4f(glGetUniformLocation(p_scaled, "u_colorBias"), 0.0f, 0.0f, 0.0f, 0.0f);
	*step = "draw-texel-scaled";
	if (!draw_full(p_scaled)) {
		return -EIO;
	}
	histogram(&scaled, false);
	px_scaled = s_px[(TH / 2u) * TW + TW / 2u];
	glUseProgram(p_bare);
	glUniform1i(glGetUniformLocation(p_bare, "s"), 0);
	*step = "draw-texel-bare";
	if (!draw_full(p_bare)) {
		return -EIO;
	}
	histogram(&bare, false);
	px_bare = s_px[(TH / 2u) * TW + TW / 2u];
	printk("bootstate: texel pair scaled 0x%08x bare 0x%08x (blue 128 none, 168 low, 240 high)\n",
	       px_scaled, px_bare);
	printk("bootstate: texel alpha scaled 0x%02x want 0x%02x level=%s\n", px_scaled >> 24,
	       scaled.want >> 24, alpha_word(&scaled, px_scaled));
	return 0;
}

/* ---- (5) the verdict -------------------------------------------------------- */

static const char *level_word(bool drawn)
{
	if (!drawn || s_seen[CLS_OTHER] || (s_seen[CLS_LOW] && s_seen[CLS_HIGH])) {
		return "other";
	}
	if (s_seen[CLS_LOW]) {
		return "low";
	}
	if (s_seen[CLS_HIGH]) {
		return "high";
	}
	return "none";
}

static void verdict(bool drawn, int clock_rc, uint32_t khz)
{
	const struct mp2_bootstate *bs = mp2_bootstate_get();
	const struct mp2_bootstate_point *hw = &bs->point[MP2_BOOTSTATE_HW_INIT];
	char found[12] = "n/a", set[12] = "n/a", clk[12] = "n/a", vgpu[12] = "n/a", regs[12] = "n/a";
	const char *pd = "n/a";

	if (bs->powered) {
		snprintk(found, sizeof(found), "%u", (unsigned int)bs->level_found);
		snprintk(set, sizeof(set), "%u", (unsigned int)bs->level_set);
	}
	if (clock_rc == 0) {
		snprintk(clk, sizeof(clk), "%u", khz / 1000u);
	}
	if (bs->fw_read && (bs->fw.have & YD_MP2_GPU_FW_VGPU)) {
		snprintk(vgpu, sizeof(vgpu), "%d", (int)(bs->fw.vgpu_uv / 1000));
	}
	if (bs->fw_read && (bs->fw.have & YD_MP2_GPU_FW_PD)) {
		pd = bs->fw.pd_state == 0u ? "on" : bs->fw.pd_state == 0x40000000u ? "off" : "other";
	}
	if (hw->read) {
		snprintk(regs, sizeof(regs), "%08x", (unsigned int)hw->hash);
	}
	printk("bootstate: verdict level=%s found=%s set=%s clk=%s vgpu=%s pd_before=%s regs=%s\n",
	       level_word(drawn), found, set, clk, vgpu, pd, regs);
}

#ifdef CONFIG_YAKOGL_STM32MP2_BOOTSTATE_SWEEP
/* ---- (6) the level sweep (CONFIG_YAKOGL_STM32MP2_BOOTSTATE_SWEEP) ----------- */

/*
 * After the boot's own verdict: every performance level DESCRIBE_LEVELS lists
 * for the GPU's domain, then the level the boot's power-on set, each set
 * through the driver's re-init entry (gc_reinit, gpu_vivante_gc_rust.c: the
 * GPU idle, reset, powered off, the level set, powered on, reset, registers,
 * MMU and ring again). At each level the GPU clock is measured again and
 * case 189's checks 2 and 3 and the texel pair are drawn again, with the
 * same programs, uniforms and texture; their lines carry the prefix "sweep-"
 * (sweep-half, sweep-mods, sweep-texel-scaled, sweep-texel-bare: no row
 * lines), so a reader of the boot's own lines (verdicts.py) does not take
 * them for the boot's. One line per level sums it up:
 *   bootstate: sweep level <kHz> found <kHz> set <kHz> clk <MHz|n/a>
 *     texel scaled 0x........ bare 0x........ level=<none|low|high|other>
 *     alpha=0x<got>/0x<want>/<none|excess|short>
 * and the last is "bootstate: sweep done <n> levels" or "bootstate: sweep
 * FAIL: <step> <err>". The level the boot set comes last, so the board ends
 * where it started and a lane-z change that only follows the power cycle,
 * not the level, shows as a difference from the boot's own verdict.
 */
#include <zephyr/kernel/internal/mm.h>
#include <zephyr/sys/device_mmio.h>

#define SWEEP_MAX_LEVELS 16u
/* The RCC (RCC_GPUCFGR at +0x83c), as gc_power_mp2.c maps it. */
#define SWEEP_RCC_PHYS 0x44200000UL
#define SWEEP_RCC_SIZE 0x1000UL

/* gpu_vivante_gc_rust.c (CONFIG_YAKOGL_STM32MP2_BOOTSTATE_SWEEP) */
int gc_reinit(const struct device *dev, uint32_t timeout_ms,
	      int (*cycle)(mm_reg_t regs, void *ctx), void *ctx);

static uint8_t s_sweep_shm[YD_MP2_GPU_SHM_SIZE] __aligned(YD_MP2_GPU_SHM_ALIGN);
static mm_reg_t s_sweep_rcc;

static void sweep_log(void *ctx, const char *line, size_t len)
{
	ARG_UNUSED(ctx);
	printk("bootstate: sweep %.*s\n", (int)len, line);
}

static struct yd_mp2_gpu sweep_gpu(mm_reg_t regs)
{
	if (s_sweep_rcc == 0) {
		device_map(&s_sweep_rcc, SWEEP_RCC_PHYS, SWEEP_RCC_SIZE, K_MEM_CACHE_NONE);
	}
	return (struct yd_mp2_gpu){
		.rcc_base = s_sweep_rcc,
		.gpu_base = regs,
		.shm = s_sweep_shm,
		.shm_pa = k_mem_phys_addr(s_sweep_shm),
		.log = sweep_log,
		.log_ctx = NULL,
		.idle_reads = 1000u,
		.channel = 0,
	};
}

struct sweep_step {
	uint32_t khz;
	struct yd_mp2_gpu_up up;
};

/* gc_reinit's power cycle: off, then on at s->khz. */
static int sweep_cycle(mm_reg_t regs, void *ctx)
{
	struct sweep_step *s = ctx;
	struct yd_mp2_gpu g = sweep_gpu(regs);
	struct yd_mp2_gpu_err err = { 0 };
	int rc;

	rc = yd_mp2_gpu_power_off(&g, &err);
	if (rc != 0) {
		printk("bootstate: sweep power-off rc %d err kind %u step %u a 0x%x b 0x%x\n", rc,
		       (unsigned int)err.kind, (unsigned int)err.step, (unsigned int)err.a,
		       (unsigned int)err.b);
		return rc;
	}
	rc = yd_mp2_gpu_power_on_level(&g, s->khz, &s->up);
	if (rc != 0) {
		printk("bootstate: sweep power-on %u rc %d err kind %u step %u a 0x%x b 0x%x\n",
		       (unsigned int)s->khz, rc, (unsigned int)s->up.err.kind,
		       (unsigned int)s->up.err.step, (unsigned int)s->up.err.a,
		       (unsigned int)s->up.err.b);
	}
	return rc;
}

struct sweep_gl {
	GLuint half, mods, scaled, bare, tex;
};

/* The programs and the texel pair's texture, as read_level made them. */
static int sweep_gl_init(struct sweep_gl *p)
{
	static const uint8_t texels[2 * 2 * 4] = { 128, 128, 128, 128, 128, 128, 128, 128,
						   128, 128, 128, 128, 128, 128, 128, 128 };

	p->half = program(vs_src, half_fs_src);
	p->mods = program(vs_src, mods_fs_src);
	p->scaled = program(tex_vs_src, tex_scaled_fs_src);
	p->bare = program(tex_vs_src, tex_bare_fs_src);
	if (!p->half || !p->mods || !p->scaled || !p->bare) {
		return -EINVAL;
	}
	glGenTextures(1, &p->tex);
	glActiveTexture(GL_TEXTURE0);
	glBindTexture(GL_TEXTURE_2D, p->tex);
	glPixelStorei(GL_UNPACK_ALIGNMENT, 1);
	glTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA, 2, 2, 0, GL_RGBA, GL_UNSIGNED_BYTE, texels);
	glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_NEAREST);
	glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_NEAREST);
	glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_S, GL_CLAMP_TO_EDGE);
	glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_T, GL_CLAMP_TO_EDGE);
	glUseProgram(p->scaled);
	glUniform1i(glGetUniformLocation(p->scaled, "s"), 0);
	glUniform4f(glGetUniformLocation(p->scaled, "u_colorScale"), 1.0f, 1.0f, 1.0f, 1.0f);
	glUniform4f(glGetUniformLocation(p->scaled, "u_colorBias"), 0.0f, 0.0f, 0.0f, 0.0f);
	glUseProgram(p->bare);
	glUniform1i(glGetUniformLocation(p->bare, "s"), 0);
	return glGetError() == GL_NO_ERROR ? 0 : -EIO;
}

/* One level: re-init at `khz`, the clock, the four draws, the level's line.
 * The boot's own s_seen is kept as it was. */
static int sweep_level(const struct device *gpu, const struct sweep_gl *p, uint32_t khz,
		       const char **step)
{
	static const struct level_ref half = { "sweep-half", 0xff303050u, { 0x30, 0x3f, 0x5a }, 1 };
	static const struct level_ref mods = { "sweep-mods", 0xff402040u, { 0x40, 0x54, 0x78 }, 1 };
	static const struct level_ref scaled = { "sweep-texel-scaled", 0x80808080u,
						 { 128, 168, 240 }, 2 };
	static const struct level_ref bare = { "sweep-texel-bare", 0x80808080u, { 128, 168, 240 }, 2 };
	struct sweep_step s = { .khz = khz };
	bool boot_seen[CLS_N];
	uint32_t clk_khz = 0, px_scaled, px_bare;
	char clk[12] = "n/a";
	int rc;

	printk("bootstate: sweep level %u: re-init\n", (unsigned int)khz);
	*step = "sweep-reinit";
	rc = gc_reinit(gpu, CONFIG_MP2_BOOTSTATE_WAIT_MS, sweep_cycle, &s);
	if (rc) {
		return rc;
	}
	/* the clock is a reading, not a step: n/a goes on */
	if (measure_clock(&clk_khz) == 0) {
		snprintk(clk, sizeof(clk), "%u", clk_khz / 1000u);
	}
	memcpy(boot_seen, s_seen, sizeof(boot_seen));
	memset(s_seen, 0, sizeof(s_seen));
	*step = "sweep-draw-half";
	if (!draw_full(p->half)) {
		rc = -EIO;
		goto out;
	}
	histogram(&half, false);
	*step = "sweep-draw-mods";
	if (!draw_full(p->mods)) {
		rc = -EIO;
		goto out;
	}
	histogram(&mods, false);
	glBindTexture(GL_TEXTURE_2D, p->tex);
	*step = "sweep-draw-texel-scaled";
	if (!draw_full(p->scaled)) {
		rc = -EIO;
		goto out;
	}
	histogram(&scaled, false);
	px_scaled = s_px[(TH / 2u) * TW + TW / 2u];
	*step = "sweep-draw-texel-bare";
	if (!draw_full(p->bare)) {
		rc = -EIO;
		goto out;
	}
	histogram(&bare, false);
	px_bare = s_px[(TH / 2u) * TW + TW / 2u];
	printk("bootstate: sweep level %u found %u set %u clk %s texel scaled 0x%08x bare 0x%08x "
	       "level=%s alpha=0x%02x/0x%02x/%s\n",
	       (unsigned int)khz, (unsigned int)s.up.level_before, (unsigned int)s.up.level, clk,
	       px_scaled, px_bare, level_word(true), px_scaled >> 24, scaled.want >> 24,
	       alpha_word(&scaled, px_scaled));
out:
	memcpy(s_seen, boot_seen, sizeof(boot_seen));
	return rc;
}

/* The sweep, after the boot's verdict. 0 or the failure's errno; the
 * "sweep done" or "sweep FAIL" line either way. */
static int sweep(const struct device *gpu)
{
	const struct mp2_bootstate *bs = mp2_bootstate_get();
	struct yd_mp2_gpu g = sweep_gpu(0);
	struct yd_mp2_gpu_err err = { 0 };
	uint32_t levels[SWEEP_MAX_LEVELS + 1u], n = 0;
	const char *step = "sweep-levels";
	struct sweep_gl p;
	int rc;

	rc = yd_mp2_gpu_levels(&g, levels, SWEEP_MAX_LEVELS, &n, &err);
	if (rc == 0 && (n == 0u || !bs->powered)) {
		rc = -ENODATA; /* no level listed, or no level the boot set */
	}
	if (rc == 0) {
		levels[n++] = bs->level_set; /* back to the boot's level */
		printk("bootstate: sweep %u levels, the boot's %u last\n", (unsigned int)n,
		       (unsigned int)bs->level_set);
		step = "sweep-gl";
		rc = sweep_gl_init(&p);
	}
	for (uint32_t i = 0; rc == 0 && i < n; i++) {
		rc = sweep_level(gpu, &p, levels[i], &step);
	}
	if (rc == 0) {
		printk("bootstate: sweep done %u levels\n", (unsigned int)n);
	} else {
		printk("bootstate: sweep FAIL: %s %d (err kind %u step %u a 0x%x b 0x%x)\n", step, rc,
		       (unsigned int)err.kind, (unsigned int)err.step, (unsigned int)err.a,
		       (unsigned int)err.b);
	}
	return rc;
}
#endif /* CONFIG_YAKOGL_STM32MP2_BOOTSTATE_SWEEP */

static int run(void)
{
	const struct device *gpu = DEVICE_DT_GET_ONE(vivante_gc);
	const char *step = "gpu-device";
	uint32_t khz = 0, counter_khz = 0;
	int clock_rc = -ENODEV, rc;
	bool drawn = false;

	printk(NAME ": build %s, %u WAITs, lifetime %u ms\n", MP2_BOOTSTATE_BUILD,
	       (unsigned int)CONFIG_MP2_BOOTSTATE_CLOCK_WAITS, mp2_lifetime_ms());
	if (IS_ENABLED(CONFIG_MP2_BOOTSTATE_RCC)) {
		read_rcc();
	}
	if (!device_is_ready(gpu) || !gc_alive(gpu)) {
		rc = -ENODEV;
		goto out;
	}
	read_identity();
	step = "gpu-render-init";
	rc = gc_render_init(gpu); /* yd_gc_hw_init: the "hw-init" registers */
	if (rc) {
		goto out;
	}
	read_controls();
	step = "gpu-clock";
	rc = clock_rc = measure_clock(&khz);
	if (rc) {
		goto out;
	}
	/* The counter's clock is a second reading, not a step: n/a goes on. */
	(void)counter_clock(&counter_khz);
	rc = read_level(&step);
	drawn = rc == 0;
out:
	verdict(drawn, clock_rc, khz);
#ifdef CONFIG_YAKOGL_STM32MP2_BOOTSTATE_SWEEP
	if (drawn) {
		/* its own done/FAIL line; the boot's PASS/FAIL stays the readings' */
		(void)sweep(gpu);
	}
#endif
	if (rc == 0) {
		printk(NAME ": PASS: readings complete\n");
	} else {
		printk(NAME ": FAIL: %s %d\n", step, rc);
	}
	return rc;
}

int main(void)
{
	(void)run();
	mp2_reset_to_linux(NAME " done");
}
