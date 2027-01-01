/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/*
 * rpi5_tiled_target: does a V3D 7.1 job of ours store a colour target in each
 * tiled layout, and load it again (issue #34069)? The board's side: power-on,
 * page table, one job of v3d_job71.c from a struct tiled_job, its wait. The
 * cases, the comparison and the verdict lines are tiled_core.c's. README.md
 * says what each case answers.
 *
 *   M1, M2           as rpi5_clear: clock, power-on, identity; page table, MMU
 *   rpi5_tiled: <case> store|load PASS|FAIL (...)     two lines a case
 *   rpi5_tiled_target: PASS|FAIL (...)
 *   yk-record: ...   the last line: tools/board.sh pi5 ends the run on it
 *
 * Nothing runs afterwards: the board layer's PM watchdog (armed in the first
 * PRE_KERNEL_1 hook) resets the SoC and tryboot brings Linux back.
 *
 * Every buffer the GPU reads or writes is a static, cleaned and dropped from
 * the CPU's cache before a job; the image is dropped again before it is read.
 */
#include <zephyr/kernel.h>
#include <zephyr/cache.h>
#include <zephyr/kernel/internal/mm.h>
#include <zephyr/sys/device_mmio.h>
#include <zephyr/sys/printk.h>

#include <errno.h>
#include <string.h>

#include "v3d.h"
#include "v3d_regs.h"
#include "v3d_frame.h"
#include "v3d_job71.h"
#include "rpi_mbox.h"
#include "yakogl_record.h"
#include "shaders_ours.h"
#include "tiled_core.h"

#if V3D_CL_VER != 71
#error "rpi5_tiled_target: main.c is built at V3D_CL_VER 71 (CMakeLists.txt)"
#endif

/* struct tiled_job's memory_format is the packets' */
BUILD_ASSERT((int)TILED_RASTER == (int)V3D_MEMORY_FORMAT_RASTER);
BUILD_ASSERT((int)V3D_TEX_TILING_LINEARTILE == (int)V3D_MEMORY_FORMAT_LINEARTILE);
BUILD_ASSERT((int)V3D_TEX_TILING_UBLINEAR_1_COLUMN == (int)V3D_MEMORY_FORMAT_UB_LINEAR_1_UIF_BLOCK_WIDE);
BUILD_ASSERT((int)V3D_TEX_TILING_UBLINEAR_2_COLUMN == (int)V3D_MEMORY_FORMAT_UB_LINEAR_2_UIF_BLOCKS_WIDE);
BUILD_ASSERT((int)V3D_TEX_TILING_UIF_NO_XOR == (int)V3D_MEMORY_FORMAT_UIF_NO_XOR);
BUILD_ASSERT((int)V3D_TEX_TILING_UIF_XOR == (int)V3D_MEMORY_FORMAT_UIF_XOR);

#define PAGE 4096u

/* The GPU's view, as rpi5_clear: one page table from VA 0, VA 0 unmapped. */
#define PT_ENTRIES 4096u
#define VA_FIRST   0x00100000u

#define CL_BYTES         PAGE
#define CODE_SLOT        0x200u /* FS, VS, CS each at a 512-byte slot */
#define VTX_BYTES        PAGE
#define TILE_ALLOC_BYTES (256u * 1024u)
#define TILE_STATE_BYTES (256u * 1024u)
#define OVERFLOW_BYTES   (256u * 1024u)
/* The bound of a job's binning, and of its rendering. All of them running
 * into it, with the resets, must end well before the watchdog
 * (CONFIG_YAKOGL_RPI5_WDOG_HOLD_S). */
#define WAIT_US          200000u

/* the words of a generated code array (Zephyr's ARRAY_SIZE does not compile
 * on them in this unit, as in rpi5_cube_ours) */
#define CODE_WORDS(a) ((uint32_t)(sizeof(a) / sizeof((a)[0])))

BUILD_ASSERT(sizeof(rpi5_tiled_pattern_fs_code) <= CODE_SLOT);
BUILD_ASSERT(sizeof(rpi5_tiled_pattern_vs_code) <= CODE_SLOT);
BUILD_ASSERT(sizeof(rpi5_tiled_pattern_cs_code) <= CODE_SLOT);
BUILD_ASSERT(TILED_MAX_RECTS * 6u * 16u <= VTX_BYTES);

static uint32_t pt[PT_ENTRIES] __aligned(PAGE);
static uint8_t scratch[PAGE] __aligned(PAGE);
static uint8_t cls[3][CL_BYTES] __aligned(PAGE); /* binning, render, indirect */
static uint8_t code[PAGE] __aligned(PAGE);
static float vtx[VTX_BYTES / 4u] __aligned(PAGE);
static uint8_t tile_alloc[TILE_ALLOC_BYTES] __aligned(PAGE);
static uint8_t tile_state[TILE_STATE_BYTES] __aligned(PAGE);
static uint8_t overflow[OVERFLOW_BYTES] __aligned(PAGE);
static uint32_t image[TILED_BUF_BYTES / 4u] __aligned(PAGE);

static uint32_t va_next = VA_FIRST;
static uint32_t va_cl[3], va_code, va_vtx, va_ta, va_ts, va_ov, va_image;

static struct v3d_regs r = { .soc = V3D_SOC_BCM2712 };
static uint64_t pt_pa, scratch_pa;

static struct v3d_fs_prog fs_prog;
static struct v3d_vs_prog vs_prog, cs_prog;

static uint32_t gpu_map(void *cpu, uint32_t bytes)
{
	uint32_t va = va_next;
	uint64_t pa = k_mem_phys_addr(cpu);
	int rc = v3d_pte_map(pt, PT_ENTRIES, va, pa, bytes, true);

	if (rc) {
		printk("gpu_map: refused %u bytes at PA 0x%llx (VA 0x%08x): %d\n", bytes,
		       (unsigned long long)pa, va, rc);
		return 0;
	}
	va_next = va + ROUND_UP(bytes, PAGE);
	return va;
}

static int clean(void *p, size_t bytes)
{
	int rc = sys_cache_data_flush_and_invd_range(p, bytes);

	if (rc)
		printk("cache clean of %u bytes: %d\n", (unsigned int)bytes, rc);
	return rc;
}

static int inval(void *p, size_t bytes)
{
	int rc = sys_cache_data_invd_range(p, bytes);

	if (rc)
		printk("cache invalidate of %u bytes: %d\n", (unsigned int)bytes, rc);
	return rc;
}

static int clock_set(void *ctx, bool on)
{
	ARG_UNUSED(ctx);
	return rpi_clock_state(RPI_FW_CLK_V3D, on);
}

static const struct v3d_clock_ops clk = { .set = clock_set, .ctx = NULL };

/* ---- one job ------------------------------------------------------------- */

static void place(uint32_t slot, const uint64_t *w, uint32_t n)
{
	memcpy(code + slot * CODE_SLOT, w, n * 8u); /* little-endian, as the QPU reads it */
}

static void prog_place(void)
{
	memset(code, 0, sizeof(code));
	place(0, rpi5_tiled_pattern_fs_code, CODE_WORDS(rpi5_tiled_pattern_fs_code));
	place(1, rpi5_tiled_pattern_vs_code, CODE_WORDS(rpi5_tiled_pattern_vs_code));
	place(2, rpi5_tiled_pattern_cs_code, CODE_WORDS(rpi5_tiled_pattern_cs_code));
	fs_prog = rpi5_tiled_pattern_fs;
	vs_prog = rpi5_tiled_pattern_vs;
	cs_prog = rpi5_tiled_pattern_cs;
	fs_prog.code = va_code;
	vs_prog.code = va_code + CODE_SLOT;
	cs_prog.code = va_code + 2u * CODE_SLOT;
}

/* Two triangles a rectangle. An edge lies between two pixels and a pixel is
 * covered by its centre, so the rounding of the division cannot move one. */
static void put_vertices(const struct tiled_job *j)
{
	static const uint8_t corner[6][2] = { { 0, 0 }, { 1, 0 }, { 1, 1 }, { 0, 0 }, { 1, 1 }, { 0, 1 } };
	float *p = vtx;

	for (uint32_t i = 0; i < j->rects; i++) {
		const struct tiled_rect *q = &j->rect[i];

		for (int v = 0; v < 6; v++) {
			*p++ = 2.0f * (float)(corner[v][0] ? q->x1 : q->x0) / (float)j->width - 1.0f;
			*p++ = 2.0f * (float)(corner[v][1] ? q->y1 : q->y0) / (float)j->height - 1.0f;
			*p++ = 0.0f;
			*p++ = 1.0f;
		}
	}
}

/* A stage did not end: its registers, then a power cycle and the MMU on the
 * same page table. */
static bool gpu_dead;

static const char *stopped(const char *stage, int rc, const struct v3d_stall *st)
{
	static char said[120];

	printk("%s: %d, core_sts 0x%08x hub_sts 0x%08x ct0 0x%08x..0x%08x ct1 0x%08x..0x%08x\n", stage, rc,
	       st->core_int_sts, st->hub_int_sts, st->ct0ca, st->ct0ra, st->ct1ca, st->ct1ra);
	printk("%s: err_stat 0x%08x mmu_ctl 0x%08x vio_addr 0x%08x vio_id 0x%08x\n", stage, st->err_stat,
	       st->mmu_ctl, st->mmu_vio_addr, st->mmu_vio_id);
	const int reset = v3d_reset(&r, &clk, pt_pa, scratch_pa);
	/* the GPU may be without power, where a register access need not return */
	gpu_dead = reset != 0;
	snprintk(said, sizeof(said), "%s: %s; GPU reset: %d", stage,
		 rc == -ENOMEM   ? "out of memory"
		 : rc == -EFAULT ? "MMU fault"
				 : "timeout",
		 reset);
	return said;
}

static const char *run_job(const struct tiled_job *tj)
{
	const float alpha = (float)tj->tag / 255.0f;
	uint32_t alpha_bits;
	struct v3d_stall st = { 0 };
	struct v3d_cl bcl, rcl, ind;
	static struct v3d_job71 j;
	static struct v3d_job71_target t;
	static struct v3d_job71_clear c;
	static struct v3d_job71_state js;
	int rc;

	if (gpu_dead)
		return "not run: no GPU after a reset";

	memset(&js, 0, sizeof(js));
	/* not flipped: window y is the image's row, for gl_FragCoord too */
	v3d_viewport_gl(0, 0, (float)tj->width, (float)tj->height, 0, 1, false, tj->height, &js.vp);
	v3d_wpos_gl(false, tj->height, &js.wpos);
	js.line_width = 1.0f;
	js.depth_func = V3D_COMPARE_FUNC_ALWAYS;
	js.colormask = 0xf;
	js.sample_mask = 0xf;
	memset(&t, 0, sizeof(t));
	t.width = tj->width;
	t.height = tj->height;
	t.tile_alloc = va_ta;
	t.rts = 1;
	t.depth_type = V3D_INTERNAL_TYPE_DEPTH_32F; /* no depth buffer */
	t.rt[0].address = va_image + tj->offset;
	t.rt[0].format = V3D_OUTPUT_IMAGE_FORMAT_RGBA8;
	t.rt[0].memory_format = tj->memory_format;
	t.rt[0].height_in_ub_or_stride = tj->size_field;
	memset(&c, 0, sizeof(c));
	c.load_rts = tj->load ? 1u : 0u;
	c.color[0][0] = tj->clear;
	c.z = 1.0f;

	memcpy(&alpha_bits, &alpha, sizeof(alpha_bits));
	const struct v3d_vertex_attr attr = { .address = va_vtx, .stride = 16, .components = 4 };
	const struct v3d_job71_draw d = {
		.st = &js,
		.fs = &fs_prog,
		.vs = &vs_prog,
		.cs = &cs_prog,
		.fs_storage = { .words = &alpha_bits, .count = 1 },
		.attrs = &attr,
		.num_attrs = RPI5_TILED_PATTERN_ATTRS,
		.prim = V3D_PRIM_TRIANGLES,
		.count = tj->rects * 6u,
	};

	put_vertices(tj);
	memset(cls, 0, sizeof(cls));
	v3d_cl_init(&bcl, cls[0], va_cl[0], CL_BYTES);
	v3d_cl_init(&rcl, cls[1], va_cl[1], CL_BYTES);
	v3d_cl_init(&ind, cls[2], va_cl[2], CL_BYTES);
	if (!v3d_job71_begin(&j, &t, &bcl, &rcl, &ind))
		return "v3d_job71_begin refused the target";
	rc = v3d_job71_draw(&j, &d, NULL);
	if (rc != V3D_JOB71_OK)
		return rc == V3D_JOB71_FULL ? "v3d_job71_draw: a list is full" : "v3d_job71_draw refused the draw";
	if (!v3d_job71_end(&j, &c, NULL, NULL))
		return "v3d_job71_end refused the job";
	uint32_t ta_size, ts_size;
	v3d_job71_alloc_sizes(&j, PAGE, &ta_size, &ts_size);
	if (ta_size > TILE_ALLOC_BYTES || ts_size > TILE_STATE_BYTES)
		return "the tile memory is too small";

	memset(tile_state, 0, sizeof(tile_state));
	if (clean(cls, sizeof(cls)) || clean(vtx, sizeof(vtx)) || clean(tile_alloc, sizeof(tile_alloc)) ||
	    clean(tile_state, sizeof(tile_state)) || clean(overflow, sizeof(overflow)))
		return "cache clean";
	v3d_caches_invalidate(&r);

	uint32_t ov_blocks[1] = { va_ov };
	struct v3d_bin_overflow ov = { .blocks = ov_blocks, .nblocks = 1, .block_size = OVERFLOW_BYTES, .used = 0 };
	v3d_submit_bin(&r, bcl.gpu, bcl.gpu + bcl.used, va_ta, ta_size, va_ts);
	rc = v3d_wait_bin(&r, WAIT_US, &st, &ov);
	if (rc)
		return stopped("bin", rc, &st);
	v3d_submit_render(&r, rcl.gpu, rcl.gpu + rcl.used);
	rc = v3d_wait(&r, V3D_CTL_0_INT_STS_INT_FRDONE_SET, WAIT_US, &st);
	if (rc)
		return stopped("render", rc, &st);
	printk("job: %s, %u rectangles, tile %ux%u, BCL %u / RCL %u / indirect %u bytes, overflow blocks %u, "
	       "ERR_STAT 0x%08x\n",
	       tj->load ? "load" : "clear", tj->rects, j.tiling.tile_w, j.tiling.tile_h, bcl.used, rcl.used,
	       ind.used, ov.used, sys_read32(r.core + V3D_ERR_0_STAT));
	if (v3d_caches_clean(&r))
		return "GPU cache clean";
	return NULL;
}

/* ---- the steps before the cases ------------------------------------------ */

/* M1 and M2: NULL, or the step that failed. */
static const char *setup(void)
{
	struct v3d_identity id;
	uint32_t hz = 0;
	int rc;

	printk("rpi5_tiled_target: build %s, %s, V3D 7.1, %u cases; watchdog armed at boot\n", RPI5_TILED_BUILD,
	       CONFIG_BOARD, TILED_CASES);

	rc = rpi_mbox_init();
	printk("M1 mailbox: %d\n", rc);
	if (rc)
		return "M1 mailbox";
	device_map(&r.hub, BCM2712_V3D_HUB_BASE, 0x4000, K_MEM_CACHE_NONE);
	device_map(&r.core, BCM2712_V3D_CORE0_BASE, 0x6000, K_MEM_CACHE_NONE);
	device_map(&r.pm, BCM2712_PM_BASE, 0x1000, K_MEM_CACHE_NONE);
	device_map(&r.sms, BCM2712_V3D_SMS_BASE, 0x700, K_MEM_CACHE_NONE);
	rc = v3d_power_on(&r, &clk);
	printk("M1 power_on: %d, PM_GRAFX 0x%08x\n", rc, sys_read32(r.pm + BCM2712_PM_GRAFX));
	if (rc)
		return "M1 power-on";
	rc = rpi_clock_rate(RPI_FW_CLK_V3D, &hz);
	printk("M1 V3D clock: rate %d (%u Hz)\n", rc, hz);
	rc = v3d_identify(&r, &id);
	printk("M1 identity: V3D %u.%u, HUB_IDENT1 0x%08x HUB_IDENT3 0x%08x CTL_IDENT1 0x%08x: %d\n", id.ver / 10,
	       id.ver % 10, id.hub_ident[1], id.hub_ident[3], id.ctl_ident[1], rc);
	if (rc)
		return "M1 identity";

	memset(pt, 0, sizeof(pt));
	memset(scratch, 0, sizeof(scratch));
	const struct {
		void *p;
		uint32_t bytes;
		uint32_t *va;
	} maps[] = {
		{ cls[0], CL_BYTES, &va_cl[0] },
		{ cls[1], CL_BYTES, &va_cl[1] },
		{ cls[2], CL_BYTES, &va_cl[2] },
		{ code, sizeof(code), &va_code },
		{ vtx, sizeof(vtx), &va_vtx },
		{ tile_alloc, sizeof(tile_alloc), &va_ta },
		{ tile_state, sizeof(tile_state), &va_ts },
		{ overflow, sizeof(overflow), &va_ov },
		{ image, sizeof(image), &va_image },
	};
	for (size_t i = 0; i < sizeof(maps) / sizeof(maps[0]); i++) {
		*maps[i].va = gpu_map(maps[i].p, maps[i].bytes);
		if (!*maps[i].va)
			return "M2 page table";
	}
	prog_place();
	pt_pa = k_mem_phys_addr(pt);
	scratch_pa = k_mem_phys_addr(scratch);
	printk("M2 page table: PA 0x%llx, image VA 0x%08x\n", (unsigned long long)pt_pa, va_image);
	if (clean(pt, sizeof(pt)) || clean(scratch, sizeof(scratch)) || clean(code, sizeof(code)))
		return "M2 cache clean";
	v3d_irq_quiesce(&r);
	v3d_caches_init(&r);
	rc = v3d_mmu_init(&r, pt_pa, scratch_pa);
	printk("M2 mmu_init: %d\n", rc);
	return rc ? "M2 MMU" : NULL;
}

int main(void)
{
	static const struct tiled_ops ops = { .clean = clean, .inval = inval, .run = run_job };
	static struct tiled_report rep;
	static char said[240];
	bool pass = false;
	const char *why = setup();

	if (why) {
		tiled_not_run(why);
		snprintk(said, sizeof(said), "%s", why);
	} else {
		tiled_run_all(&ops, image, &rep);
		pass = tiled_summary(&rep, said, sizeof(said));
	}
	printk("rpi5_tiled_target: %s (%s)\n", pass ? "PASS" : "FAIL", said);
	/* tools/board.sh's result and end line */
	printk(YK_RECORD_LINE_FMT, YK_RECORD_MAGIC | YK_RECORD_KIND_APP << 8 | 1u,
	       pass ? YK_RECORD_STATUS_PASS : YK_RECORD_STATUS_FAIL, 0u, 0u);
	/* nothing more: the watchdog resets the SoC, tryboot brings Linux back */
	k_sleep(K_FOREVER);
	return 0;
}
